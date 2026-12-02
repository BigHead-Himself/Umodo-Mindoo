"""The Mindoo daemon (speech2text-claude): one pythonw process (s2t_daemon.pyw) that AutoHotkey's hotkeys talk to.

Mindoo is the whole setup; its modes are tidydoo, markodoo and recodoo (teledoo will come with Neuralink).
AutoHotkey keeps only the hotkeys (Master AHK V1.ahk) and posts them to this process's hidden window
(class S2T_Daemon, message 0x8531: wParam = the command, lParam = AutoHotkey's window); this process posts
its state back (0x8532: wParam bits 1 = a dictation is recording, 2 = a recodoo session is on, 4 = a
dictation is starting), which the #If of AutoHotkey's cancel and AI2 keys reads. Commands (since 2026-11-28):
  0 hello (AutoHotkey started)   9 quit
  11 CapsLock & LCtrl: tidydoo   12 CapsLock & LWin: markodoo   13 CapsLock & LAlt: recodoo
  14 CapsLock & RAlt: recodoo, then AI2 by itself  (11-14 only start: while one runs they just say so)
  16 CapsLock & vkC0: stop what runs and send it   2 CapsLock & Delete: cancel what runs (nothing sent)
  15 CapsLock & Insert: during a recodoo session, AI2 by itself on / off
  (1 and 3, the old CapsLock & Space and CapsLock & RAlt, still work as 11 and 13.)

- tidydoo / markodoo (dictation): records in a ready chat (chats.py) until vkC0 (16); Delete cancels;
  max_minutes sends it by itself. tidydoo: tidied by the speech2text-claude skill (🎙); markodoo: the main
  ideas in Markdown (📝). The result goes on the clipboard (tooltip by the mouse), or in Obsidian replaces a
  🎙️N / 📝N marker.
- recodoo: ..\\recodoo (session.py).

Threads: the main thread runs the window, the tooltips and the tray balloon (all Win32 UI lives there);
the controller thread owns all state and does the work, so a slow step never holds the UI up.
"""
from __future__ import annotations

import collections
import ctypes
import ctypes.wintypes as W
import os
import queue
import sys
import threading
import time
import traceback

import win32api
import win32con
import win32event
import win32gui
import winerror

from . import chats, deliver, obsidian, win
from .common import STATE, OUT, log, setting_num

WM_CMD = 0x8531
WM_STATE = 0x8532
WM_TRAY = 0x8533
CLASS = 'S2T_Daemon'
CMD_NAMES = {0: 'hello', 1: 'CapsLock & Space (old: tidydoo)', 2: 'CapsLock & Delete (cancel)',
             15: 'CapsLock & Insert (AI2 by itself on / off)', 16: 'CapsLock & vkC0 (stop and send)',
             3: 'CapsLock & RAlt (old: recodoo)', 9: 'quit', 11: 'CapsLock & LCtrl (tidydoo)',
             12: 'CapsLock & LWin (markodoo)', 13: 'CapsLock & LAlt (recodoo)', 14: 'CapsLock & RAlt (recodoo + AI2)'}
MODES = {11: 'tidydoo', 12: 'markodoo', 13: 'recodoo', 14: 'recodoo+ai2'}
ICONS = {'tidydoo': '🎙', 'markodoo': '📝'}


class Dictation:
    def __init__(self, press_t: float, obsidian_front: bool, mode: str):
        self.press_t = press_t
        self.obsidian = obsidian_front
        self.mode = mode   # tidydoo | markodoo
        self.phase = 'waiting'   # waiting (for a chat) -> recording -> releasing
        self.chat: chats.Chat | None = None
        self.helper = None
        self.rec_t = 0.0
        self.marked = False
        self.stop_t = 0.0
        self.why = ''
        self.cancel = False
        self.notice = False


class UI:
    """The hidden window, the tooltips (a recording one that follows the mouse, timed ones by the mouse, the
    recodoo indicator in the bottom right corner) and a tray balloon for finished recodoo sessions."""

    def __init__(self):
        self.hwnd = 0
        self.controller: Controller | None = None
        self.view = {'rec': None, 'corner': None}
        self.flashes: collections.deque = collections.deque()
        self.balloons: collections.deque = collections.deque()
        self.flash_until = 0.0
        self.tips = {}
        self.balloon_open = None
        self.tray = False

    def run(self) -> None:
        win.use_common_controls_6(STATE)
        inst = win32api.GetModuleHandle(None)
        wc = win32gui.WNDCLASS()
        wc.lpszClassName = CLASS
        wc.lpfnWndProc = self.wndproc
        wc.hInstance = inst
        win32gui.RegisterClass(wc)
        self.hwnd = win32gui.CreateWindowEx(0, CLASS, 'speech2text-claude daemon', win32con.WS_POPUP,
                                            0, 0, 0, 0, 0, 0, inst, None)
        try:  # let AutoHotkey's posts through whatever the integrity levels
            ctypes.windll.user32.ChangeWindowMessageFilterEx(self.hwnd, WM_CMD, 1, None)
        except Exception:
            pass
        self.tips = {'rec': win.Tooltip(), 'flash': win.Tooltip(), 'corner': win.Tooltip()}
        ctypes.windll.user32.SetTimer(self.hwnd, 1, 50, None)
        self.controller.ready.set()
        win32gui.PumpMessages()

    def wndproc(self, hwnd, msg, wparam, lparam):
        if msg == WM_CMD:
            if self.controller:
                self.controller.q.put(('cmd', int(wparam), int(lparam), time.monotonic()))
            return 0
        if msg == win32con.WM_TIMER:
            try:
                self.refresh()
            except Exception:
                log('ui: ' + traceback.format_exc().replace('\n', ' | '))
            return 0
        if msg == WM_TRAY:
            ev = lparam & 0xFFFF
            if ev in (0x405, win32con.WM_LBUTTONUP):  # NIN_BALLOONUSERCLICK, a click on the icon
                if self.balloon_open:
                    try:
                        os.startfile(self.balloon_open)
                    except OSError:
                        pass
                self.remove_tray()
            elif ev == 0x404:  # NIN_BALLOONTIMEOUT
                self.remove_tray()
            return 0
        if msg == win32con.WM_DESTROY:
            self.remove_tray()
            win32gui.PostQuitMessage(0)
            return 0
        return win32gui.DefWindowProc(hwnd, msg, wparam, lparam)

    def flash(self, text: str, seconds: float = 3.0) -> None:
        self.flashes.append((text, seconds))

    def balloon(self, title: str, text: str, open_path: str | None = None) -> None:
        self.balloons.append((title, text, open_path))

    def refresh(self) -> None:
        mx, my = win.cursor()
        rec = self.view.get('rec')
        if rec:
            self.tips['rec'].show(rec, mx + 18, my + 22)
        else:
            self.tips['rec'].hide()
        while self.flashes:
            text, secs = self.flashes.popleft()
            if not text:
                self.tips['flash'].hide()
                self.flash_until = 0.0
                continue
            self.tips['flash'].show(text, mx + 16, my + 16 + (48 if rec else 0))
            self.flash_until = time.monotonic() + secs
        if self.flash_until and time.monotonic() > self.flash_until:
            self.tips['flash'].hide()
            self.flash_until = 0.0
        corner = self.view.get('corner')
        if corner:  # the bottom right corner of the primary monitor's work area (clicks go through it)
            l, t, r, b = win.work_area(0, 0, primary=True)
            self.tips['corner'].show(corner, r - 4, b - 4, near_cursor=False)
        else:
            self.tips['corner'].hide()
        while self.balloons:
            self.show_balloon(*self.balloons.popleft())

    def show_balloon(self, title: str, text: str, open_path: str | None) -> None:
        self.balloon_open = open_path
        icon = win32gui.LoadIcon(0, win32con.IDI_INFORMATION)
        flags = win32gui.NIF_ICON | win32gui.NIF_MESSAGE | win32gui.NIF_TIP | win32gui.NIF_INFO
        data = (self.hwnd, 1, flags, WM_TRAY, icon, 'Mindoo', text[:250], 10, title[:60],
                win32gui.NIIF_INFO)
        try:
            win32gui.Shell_NotifyIcon(win32gui.NIM_MODIFY if self.tray else win32gui.NIM_ADD, data)
            self.tray = True
        except Exception as e:
            log(f'balloon failed: {e}')

    def remove_tray(self) -> None:
        if self.tray:
            try:
                win32gui.Shell_NotifyIcon(win32gui.NIM_DELETE, (self.hwnd, 1))
            except Exception:
                pass
            self.tray = False


class Controller(threading.Thread):
    def __init__(self, ui: UI, ahk: int = 0):
        super().__init__(name='controller', daemon=True)
        self.ui = ui
        self.q: queue.Queue = queue.Queue()
        self.ready = threading.Event()
        self.pool = chats.Pool()
        self.dict: Dictation | None = None
        self.releasing: list[Dictation] = []
        self.last_release = 0.0
        self.ahk = ahk
        self.state_bits = -1
        self.recodoo = None
        self.next_deliver = 0.0
        self.next_upkeep = 0.0

    # --- loop -----------------------------------------------------------------------------------------------

    def run(self) -> None:
        self.ready.wait()
        try:
            from recodoo.session import Recodoo
            self.recodoo = Recodoo(self)
        except Exception:
            log('recodoo not loaded: ' + traceback.format_exc().replace('\n', ' | '))
        self.post_state(force=True)
        while True:
            try:
                item = self.q.get(timeout=0.05)
            except queue.Empty:
                item = None
            try:
                if item and item[0] == 'cmd':
                    self.command(*item[1:])
                elif item and item[0] == 'call':
                    item[1]()
                self.tick()
            except SystemExit:
                break
            except Exception:
                log('controller: ' + traceback.format_exc().replace('\n', ' | '))

    def command(self, cmd: int, ahk: int, t: float) -> None:
        if ahk and win32gui.IsWindow(ahk):
            self.ahk = ahk
        if cmd != 0:
            log(f'command {CMD_NAMES.get(cmd, cmd)}')
        if cmd == 0:
            self.post_state(force=True)
        elif cmd in (1, 3, 11, 12, 13, 14):
            cmd = {1: 11, 3: 13}.get(cmd, cmd)
            running = self.running()
            if running:
                self.ui.flash(f'{running} is running · CapsLock+vkC0: stop and send · CapsLock+Delete: cancel', 2.5)
                return
            mode = MODES[cmd]
            if mode in ('tidydoo', 'markodoo'):
                self.start_dictation(t, mode)
            elif self.recodoo:
                self.recodoo.start(auto_ai2=mode == 'recodoo+ai2')
            else:
                self.ui.flash('recodoo could not be loaded (see state\\daemon.log)', 3)
        elif cmd == 2:
            self.cancel()
        elif cmd == 16:
            if not self.end_running(CMD_NAMES[16]):
                self.ui.flash('Mindoo: nothing is running', 1.5)
        elif cmd == 15:
            if self.recodoo and self.recodoo.active():
                self.recodoo.toggle_ai2()
            else:
                self.ui.flash('AI2 by itself: only during a recodoo session', 2)
        elif cmd == 9:
            log('quit')
            win32gui.PostMessage(self.ui.hwnd, win32con.WM_CLOSE, 0, 0)
            raise SystemExit

    def tick(self) -> None:
        now = time.monotonic()
        d = self.dict
        if d:
            if d.phase == 'waiting':
                self.try_start(d)
            elif d.phase == 'recording':
                if d.helper is not None and d.helper.poll() is not None:
                    self.release(d, 'max_minutes' if d.helper.returncode == 4 else f'the holder stopped ({d.helper.returncode})')
                elif d.obsidian and not d.marked:
                    self.mark(d)
        for r in list(self.releasing):
            if r.helper is None or r.helper.poll() is not None or now - r.stop_t > 1.0:
                chats.write_release(r.chat.id, r.why, r.cancel, r.mode)
                self.releasing.remove(r)
        self.view()
        if self.recodoo:
            self.recodoo.tick()
        if now >= self.next_deliver:
            self.next_deliver = now + 0.25
            for path in deliver.pending():
                deliver.deliver(path, self.ui.flash)
            if self.recodoo:
                self.recodoo.notifications()
        if now >= self.next_upkeep:
            self.next_upkeep = now + 1.0
            self.pool.want = int(setting_num('speech2text-claude', 'ready_chats')) + (self.recodoo.extra_chats() if self.recodoo else 0)
            self.pool.upkeep()
        self.post_state()

    # --- dictation ------------------------------------------------------------------------------------------

    def running(self) -> str:
        """The mode that runs ('' when none): a dictation recording or waiting for its chat, or a recodoo session."""
        if self.dict:
            return self.dict.mode
        if self.recodoo and self.recodoo.active():
            return 'recodoo'
        return ''

    def end_running(self, why: str) -> bool:
        """CapsLock & vkC0: ends what runs (a dictation is sent, a recodoo session stops and goes on to AI1).
        True when something was running."""
        ended = False
        d = self.dict
        if d and d.phase == 'recording':
            self.release(d, why)
            ended = True
        elif d:  # still waiting for its chat: nothing recorded yet
            self.dict = None
            self.ui.flash(f'{d.mode}: nothing recorded yet, dropped', 1.5)
            ended = True
        if self.recodoo and self.recodoo.active():
            self.recodoo.stop()
            ended = True
        return ended

    def start_dictation(self, t: float, mode: str) -> None:
        fg = win.foreground()
        self.dict = Dictation(t, win.window_exe(fg).lower() == 'obsidian.exe', mode)
        self.try_start(self.dict)

    def try_start(self, d: Dictation) -> None:
        cs = chats.chats()
        c = self.pool.virgin(cs)
        waited = time.monotonic() - d.press_t
        if c is None:
            if not self.pool.starting(cs):
                cid = chats.launch(f'{d.mode}, none ready')
                if cid:
                    self.pool.launched[cid] = time.monotonic()
            if not d.notice:
                d.notice = True
                self.ui.flash(f'{d.mode}: starting a chat...', 30)
            if waited > 30:
                self.ui.flash(f"{d.mode}: the chat didn't start in 30 s", 3)
                log('start: no chat ready after 30 s')
                self.dict = None
            return
        if chats.now_ms() - c.time < 1500:
            return  # voice mode loads a moment after the chat is up
        self.pool.take(c)
        d.chat = c
        chats.set_role(c.id, d.mode)
        d.helper = chats.start_holder(c, setting_num('speech2text-claude', 'max_minutes') * 60)
        if d.helper is None:
            self.ui.flash(f"{d.mode}: couldn't start recording", 3)
            self.dict = None
            return
        if d.notice:
            self.ui.flash('', 0)
        d.phase = 'recording'
        d.rec_t = time.monotonic()
        log(f'recording ({d.mode}) in {c.id} (account {c.account}), holder {d.helper.pid}'
            f'{", Obsidian" if d.obsidian else ""}{f", {waited:.1f} s after the press" if waited > 0.3 else ""}')

    def mark(self, d: Dictation) -> None:
        d.marked = True
        cid, kind = d.chat.id, d.mode

        def run():
            if not obsidian.mark(cid, kind):
                d.obsidian = False
        threading.Thread(target=run, name='mark', daemon=True).start()

    def release(self, d: Dictation, why: str, cancel: bool = False) -> None:
        chats.stop_holder(d.chat.id, cancel)
        d.phase, d.stop_t, d.why, d.cancel = 'releasing', time.monotonic(), why, cancel
        self.releasing.append(d)
        self.dict = None
        self.last_release = time.monotonic()
        self.ui.flash(f'{d.mode}: cancelled' if cancel else f'{d.mode}: sent, working on it...', 1.5)
        log(f'released {d.chat.id} after {time.monotonic() - d.rec_t:.1f} s: {why}{" (cancelled)" if cancel else ""}')

    def cancel(self) -> None:
        """CapsLock & Delete: whatever runs ends without sending (its Obsidian marker comes out)."""
        d = self.dict
        if d and d.phase == 'recording':
            self.release(d, CMD_NAMES[2], cancel=True)
        elif d:
            self.dict = None
            self.ui.flash(f'{d.mode}: cancelled', 1.5)
        if self.recodoo and self.recodoo.active():
            self.recodoo.cancel()

    # --- state for the UI and AutoHotkey --------------------------------------------------------------------

    def view(self) -> None:
        d = self.dict
        if d and d.phase == 'recording':
            s = int(time.monotonic() - d.rec_t)
            self.ui.view['rec'] = (f'{ICONS.get(d.mode, "🎙")} {d.mode} {s // 60}:{s % 60:02d}'
                                   f'{" (→ Obsidian)" if d.obsidian else ""}'
                                   '\nCapsLock+vkC0: send · CapsLock+Delete: cancel')
        else:
            self.ui.view['rec'] = None
        self.ui.view['corner'] = self.recodoo.indicator() if self.recodoo else None

    def post_state(self, force: bool = False) -> None:
        d = self.dict
        bits = (1 if d and d.phase == 'recording' else 0) | (4 if d and d.phase == 'waiting' else 0)
        if self.recodoo and self.recodoo.active():
            bits |= 2
        if (bits != self.state_bits or force) and self.ahk:
            self.state_bits = bits
            if not ctypes.windll.user32.PostMessageW(self.ahk, WM_STATE, bits, 0):
                self.ahk = 0  # gone (a reload): the next hello brings the new one


def forward(cmd: int, ahk: int) -> bool:
    """Hands the command to the daemon that is already running; False when there is none."""
    hwnd = win32gui.FindWindow(CLASS, None)
    if not hwnd:
        return False
    win32gui.PostMessage(hwnd, WM_CMD, cmd, ahk)
    return True


def main(argv: list[str]) -> int:
    cmd, ahk = 0, 0
    for i, a in enumerate(argv):
        if a == '--cmd' and i + 1 < len(argv):
            cmd = int(argv[i + 1])
        if a == '--ahk' and i + 1 < len(argv):
            ahk = int(argv[i + 1], 0)
    mutex = win32event.CreateMutex(None, False, 'Local\\S2T_Daemon')
    if win32api.GetLastError() == winerror.ERROR_ALREADY_EXISTS:
        for _ in range(40):  # the other one may still be making its window
            if forward(cmd, ahk):
                return 0
            time.sleep(0.05)
        return 1
    win.dpi_aware()
    STATE.mkdir(exist_ok=True)
    OUT.mkdir(exist_ok=True)
    log(f'daemon started (pid {os.getpid()}, python {sys.version.split()[0]})')
    ui = UI()
    ctl = Controller(ui, ahk)
    ui.controller = ctl
    ctl.start()
    if cmd:
        ctl.q.put(('cmd', cmd, ahk, time.monotonic()))
    try:
        ui.run()
    finally:
        log('daemon stopped')
        del mutex
    return 0
