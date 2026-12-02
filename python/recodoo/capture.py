"""Recodoo capture: one process per session (pythonw recodoo_capture.pyw <session folder>), until <folder>\\stop.

Streams, one JSON-lines file each in the session folder, every record with t = milliseconds since the
session clock's origin (capture.json: epoch0); see ..\\..\\README.md for the layout:
- screen.mkv: the screen at 10 fps with the mouse pointer (screen.py, ffmpeg; the processing adds the voice to it)
- voice.flac: the default microphone, 16 kHz mono, every sample (a second ffmpeg; Whisper's word times come from it)
- input.jsonl: keys (down/up, virtual key, the character it typed), mouse buttons (with the window under the
  pointer) and the wheel, from Raw Input (delivered to our own window: never slows the user's input down);
  "element" records: what UI Automation says was under each click (name, control type, bounds)
- mouse.jsonl: [t, x, y] of the pointer, 30 times a second while it moves
- windows.jsonl: the window in front (title, program, class, position) at each change; "list" records: the
  visible windows
- browser.jsonl: the address bar of the browser in front (Chrome, Edge, Firefox, ...)
- explorer.jsonl: the folder and the selected files of the File Explorer tab in front (the ACTIVE tab)
- clipboard.jsonl (+ clipboard\\*.png, *.txt): what was copied, by which program
- drawdoo.jsonl: Drawdoo's state at each change (running, active, visible, peek, the file open). While it is active,
  clicks are drawing gestures ("dd": 1 in input.jsonl, and no UI Automation lookup, which would only find Drawdoo's
  own window), and its keys never reach raw input (its hooks swallow them); its own log says what was drawn
  (recodoo\\drawdoo.py)
Keys typed while a password manager or a Windows credential prompt is in front are logged without the key
([recodoo] no_keys_in in config.ini).
"""
from __future__ import annotations

import ctypes
import ctypes.wintypes as W
import json
import os
import queue
import sys
import threading
import time
import traceback
from pathlib import Path

import win32api
import win32con
import win32gui

from s2t import win
from s2t.common import log as common_log, setting, write_json
from recodoo import drawdoo, screen

# Drawdoo's windows: its two see-through layers and its message window (never the active window, not listed).
DRAWDOO_CLASSES = ('DrawdooLayer', 'Drawdoo')

user32 = ctypes.WinDLL('user32', use_last_error=True)
user32.GetRawInputData.argtypes = [W.HANDLE, W.UINT, ctypes.c_void_p, ctypes.POINTER(W.UINT), W.UINT]
user32.GetRawInputData.restype = W.UINT
user32.ToUnicodeEx.argtypes = [W.UINT, W.UINT, ctypes.c_char_p, W.LPWSTR, ctypes.c_int, W.UINT, W.HKL]
user32.GetKeyboardLayout.argtypes = [W.DWORD]
user32.GetKeyboardLayout.restype = W.HKL
user32.RegisterRawInputDevices.argtypes = [ctypes.c_void_p, W.UINT, W.UINT]
user32.AddClipboardFormatListener.argtypes = [W.HWND]
user32.GetClipboardOwner.restype = W.HWND

BROWSERS = {'chrome.exe', 'msedge.exe', 'brave.exe', 'firefox.exe', 'opera.exe', 'vivaldi.exe', 'arc.exe'}
WM_INPUT = 0x00FF
WM_CLIPBOARDUPDATE = 0x031D
RID_INPUT = 0x10000003
RIM_TYPEMOUSE, RIM_TYPEKEYBOARD = 0, 1
RIDEV_INPUTSINK = 0x00000100
BUTTONS = [(0x0001, 'L', 'down'), (0x0002, 'L', 'up'), (0x0004, 'R', 'down'), (0x0008, 'R', 'up'),
           (0x0010, 'M', 'down'), (0x0020, 'M', 'up'), (0x0040, 'X1', 'down'), (0x0080, 'X1', 'up'),
           (0x0100, 'X2', 'down'), (0x0200, 'X2', 'up')]


class RAWINPUTHEADER(ctypes.Structure):
    _fields_ = [('dwType', W.DWORD), ('dwSize', W.DWORD), ('hDevice', W.HANDLE), ('wParam', W.WPARAM)]


class RAWMOUSE(ctypes.Structure):
    # usButtonFlags / usButtonData: the union's struct, which a ULONG aligns to offset 4
    _fields_ = [('usFlags', W.USHORT), ('_pad', W.USHORT), ('usButtonFlags', W.USHORT), ('usButtonData', W.USHORT),
                ('ulRawButtons', W.ULONG), ('lLastX', W.LONG), ('lLastY', W.LONG), ('ulExtraInformation', W.ULONG)]


class RAWKEYBOARD(ctypes.Structure):
    _fields_ = [('MakeCode', W.USHORT), ('Flags', W.USHORT), ('Reserved', W.USHORT), ('VKey', W.USHORT),
                ('Message', W.UINT), ('ExtraInformation', W.ULONG)]


class RAWINPUTDEVICE(ctypes.Structure):
    _fields_ = [('usUsagePage', W.USHORT), ('usUsage', W.USHORT), ('dwFlags', W.DWORD), ('hwndTarget', W.HWND)]


class Clock:
    def __init__(self):
        self.epoch0 = time.time()
        self.p0 = time.perf_counter()

    def t(self) -> float:
        return round((time.perf_counter() - self.p0) * 1000, 1)


PAUSED = threading.Event()  # the session's pause file (Mindoo's menu, 2026-12-01): no input, windows, clipboard...


class Stream:
    """One JSON-lines file, written from any thread, flushed every second by the main loop. Nothing is written
    while PAUSED (the screen and microphone recordings go on until the Rust capture, which pauses them too)."""

    def __init__(self, path: Path):
        self.f = open(path, 'a', encoding='utf-8', buffering=1 << 16)
        self.lock = threading.Lock()
        self.count = 0

    def write(self, rec, force: bool = False) -> None:
        if PAUSED.is_set() and not force:
            return
        line = json.dumps(rec, ensure_ascii=False, separators=(',', ':')) + '\n'
        with self.lock:
            self.f.write(line)
            self.count += 1

    def flush(self) -> None:
        with self.lock:
            self.f.flush()

    def close(self) -> None:
        with self.lock:
            self.f.close()


class Capture:
    def __init__(self, folder: Path):
        self.dir = Path(folder)
        self.clock = Clock()
        self.stop_event = threading.Event()
        self.s = {name: Stream(self.dir / f'{name}.jsonl') for name in
                  ('input', 'mouse', 'windows', 'browser', 'explorer', 'clipboard', 'drawdoo')}
        (self.dir / 'clipboard').mkdir(exist_ok=True)
        self.ctx: queue.Queue = queue.Queue()
        self.errors: list[str] = []
        self.keys_down: set[int] = set()
        self.fg = {'hwnd': 0, 'title': None, 'exe': ''}
        self.no_keys = {x.strip().lower() for x in setting('recodoo', 'no_keys_in').split(',') if x.strip()}
        self.clip_n = 0
        self.hwnd = 0
        self.recorder = screen.Recorder(self.dir)
        self.dd_bits: int | None = -1
        self.dd_on = False

    def log(self, what: str) -> None:
        common_log(what, 'capture.log', self.dir)

    def error(self, where: str) -> None:
        msg = f'{where}: {traceback.format_exc(limit=3)}'.replace('\n', ' | ')
        self.errors.append(msg[:500])
        self.log(msg)

    # --- raw input and the clipboard (a window of our own) ---------------------------------------------------

    def input_thread(self) -> None:
        try:
            inst = win32api.GetModuleHandle(None)
            wc = win32gui.WNDCLASS()
            wc.lpszClassName = 'RecodooCapture'
            wc.lpfnWndProc = self.wndproc
            wc.hInstance = inst
            win32gui.RegisterClass(wc)
            self.hwnd = win32gui.CreateWindowEx(0, 'RecodooCapture', 'Recodoo capture', win32con.WS_POPUP, 0, 0, 0, 0,
                                                0, 0, inst, None)
            devs = (RAWINPUTDEVICE * 2)(RAWINPUTDEVICE(1, 6, RIDEV_INPUTSINK, self.hwnd),
                                        RAWINPUTDEVICE(1, 2, RIDEV_INPUTSINK, self.hwnd))
            if not user32.RegisterRawInputDevices(devs, 2, ctypes.sizeof(RAWINPUTDEVICE)):
                self.log(f'RegisterRawInputDevices failed: {ctypes.get_last_error()}')
            if not user32.AddClipboardFormatListener(self.hwnd):
                self.log(f'AddClipboardFormatListener failed: {ctypes.get_last_error()}')
            win32gui.PumpMessages()
        except Exception:
            self.error('input thread')

    def wndproc(self, hwnd, msg, wparam, lparam):
        if msg == WM_INPUT:
            try:
                self.raw_input(lparam)
            except Exception:
                self.error('raw input')
            return 0
        if msg == WM_CLIPBOARDUPDATE:
            ctypes.windll.user32.SetTimer(hwnd, 7, 80, None)  # read it a moment later (formats come in steps)
            return 0
        if msg == win32con.WM_TIMER and wparam == 7:
            ctypes.windll.user32.KillTimer(hwnd, 7)
            try:
                self.clipboard()
            except Exception:
                self.error('clipboard')
            return 0
        if msg == win32con.WM_CLOSE:
            win32gui.DestroyWindow(hwnd)
            return 0
        if msg == win32con.WM_DESTROY:
            win32gui.PostQuitMessage(0)
            return 0
        return win32gui.DefWindowProc(hwnd, msg, wparam, lparam)

    def raw_input(self, handle: int) -> None:
        size = W.UINT(0)
        hs = ctypes.sizeof(RAWINPUTHEADER)
        user32.GetRawInputData(handle, RID_INPUT, None, ctypes.byref(size), hs)
        buf = ctypes.create_string_buffer(size.value)
        if user32.GetRawInputData(handle, RID_INPUT, buf, ctypes.byref(size), hs) != size.value:
            return
        head = RAWINPUTHEADER.from_buffer(buf)
        t = self.clock.t()
        if head.dwType == RIM_TYPEKEYBOARD:
            self.key(t, RAWKEYBOARD.from_buffer(buf, hs))
        elif head.dwType == RIM_TYPEMOUSE:
            m = RAWMOUSE.from_buffer(buf, hs)
            flags = m.usButtonFlags
            if not flags:
                return
            x, y = win.cursor()
            for bit, btn, ev in BUTTONS:
                if flags & bit:
                    rec = {'t': t, 'ev': ev, 'btn': btn, 'x': x, 'y': y}
                    if ev == 'down':
                        if self.dd_on:
                            rec['dd'] = 1  # a Drawdoo gesture: under the pointer is Drawdoo's own window
                        else:
                            w = win.window_at(x, y)
                            rec.update({'win': w, 'title': win.title(w)[:200], 'exe': win.window_exe(w)})
                            self.ctx.put(('element', t, x, y))
                    self.s['input'].write(rec)
                    if ev == 'up' and self.fg['exe'].lower() == 'explorer.exe':
                        self.ctx.put(('explorer', self.fg['hwnd'], 0.3))
            if flags & 0x0400:
                self.s['input'].write({'t': t, 'ev': 'wheel', 'd': ctypes.c_short(m.usButtonData).value / 120, 'x': x, 'y': y})
            if flags & 0x0800:
                self.s['input'].write({'t': t, 'ev': 'hwheel', 'd': ctypes.c_short(m.usButtonData).value / 120, 'x': x, 'y': y})

    def key(self, t: float, k: RAWKEYBOARD) -> None:
        up = bool(k.Flags & 1)
        e0 = bool(k.Flags & 2)
        vk = k.VKey
        if vk in (0, 0xFF):
            return
        if vk == 0x10:
            vk = 0xA1 if k.MakeCode == 0x36 else 0xA0
        elif vk == 0x11:
            vk = 0xA3 if e0 else 0xA2
        elif vk == 0x12:
            vk = 0xA5 if e0 else 0xA4
        repeat = not up and vk in self.keys_down
        if up:
            self.keys_down.discard(vk)
        else:
            self.keys_down.add(vk)
        if self.fg['exe'].lower() in self.no_keys:
            if not up:
                self.s['input'].write({'t': t, 'ev': 'key', 'hidden': 1})
            return
        rec = {'t': t, 'ev': 'kup' if up else 'key', 'vk': vk}
        if repeat:
            rec['rep'] = 1
        mods = ''.join(c for c, vks in (('c', (0xA2, 0xA3)), ('a', (0xA4, 0xA5)), ('s', (0xA0, 0xA1)), ('w', (0x5B, 0x5C)))
                       if any(v in self.keys_down for v in vks) and vk not in vks)
        if mods:
            rec['mods'] = mods
        if not up:
            ch = self.char(vk, k.MakeCode | (0xE000 if e0 else 0))
            if ch:
                rec['ch'] = ch
        self.s['input'].write(rec)
        if up and self.fg['exe'].lower() == 'explorer.exe':
            self.ctx.put(('explorer', self.fg['hwnd'], 0.3))

    def char(self, vk: int, scan: int) -> str:
        """The character the key types with the modifiers held, in the keyboard layout of the window in front
        (ToUnicodeEx with flag 4: no change to any keyboard state, so dead keys keep working)."""
        if vk in (0x08, 0x09, 0x0D, 0x1B) or 0xA0 <= vk <= 0xA5 or vk in (0x5B, 0x5C, 0x14):
            return {0x08: '\b', 0x09: '\t', 0x0D: '\n'}.get(vk, '')
        state = (ctypes.c_ubyte * 256)()
        for v in self.keys_down:
            state[v] = 0x80
        for generic, pair in ((0x10, (0xA0, 0xA1)), (0x11, (0xA2, 0xA3)), (0x12, (0xA4, 0xA5))):
            if any(p in self.keys_down for p in pair):
                state[generic] = 0x80
        if (state[0x11] or state[0x12]) and not (state[0xA3] or state[0xA5] or (state[0x11] and state[0x12])):
            return ''  # a Ctrl or Alt shortcut, not text
        hkl = user32.GetKeyboardLayout(win.window_thread(self.fg['hwnd']) if self.fg['hwnd'] else 0)
        buf = ctypes.create_unicode_buffer(8)
        n = user32.ToUnicodeEx(vk, scan & 0xFF, ctypes.cast(state, ctypes.c_char_p), buf, 8, 4, hkl)
        if n > 0:
            s = buf.value[:n]
            return s if s.isprintable() else ''
        if n < 0:
            return '◌' + (buf.value[:1] or '')  # a dead key (its accent)
        return ''

    def clipboard(self) -> None:
        import win32clipboard as wc
        t = self.clock.t()
        owner = user32.GetClipboardOwner()
        rec = {'t': t, 'exe': win.window_exe(owner) if owner else ''}
        for _ in range(20):
            try:
                wc.OpenClipboard(0)
                break
            except Exception:
                time.sleep(0.02)
        else:
            rec['error'] = 'clipboard busy'
            self.s['clipboard'].write(rec)
            return
        try:
            fmts, f = [], 0
            while True:
                f = wc.EnumClipboardFormats(f)
                if not f:
                    break
                fmts.append(f)
            rec['formats'] = len(fmts)
            if wc.CF_UNICODETEXT in fmts:
                text = wc.GetClipboardData(wc.CF_UNICODETEXT)
                if len(text) > 20000:
                    self.clip_n += 1
                    name = f'clipboard/{self.clip_n:04d}.txt'
                    (self.dir / name).write_text(text, encoding='utf-8')
                    rec.update({'text': text[:2000], 'file': name, 'chars': len(text)})
                else:
                    rec['text'] = text
            if wc.CF_HDROP in fmts:
                rec['files'] = list(wc.GetClipboardData(wc.CF_HDROP))[:200]
            has_image = wc.CF_DIB in fmts or wc.CF_DIBV5 in fmts or wc.CF_BITMAP in fmts
        finally:
            wc.CloseClipboard()
        if has_image and 'files' not in rec:
            try:
                from PIL import ImageGrab
                img = ImageGrab.grabclipboard()
                if img is not None and hasattr(img, 'save'):
                    self.clip_n += 1
                    name = f'clipboard/{self.clip_n:04d}.png'
                    img.save(self.dir / name)
                    rec['image'] = name
                    rec['size'] = list(img.size)
            except Exception:
                rec['image_error'] = traceback.format_exc(limit=1)[-200:]
        self.s['clipboard'].write(rec)

    # --- polling: pointer, window in front --------------------------------------------------------------------

    def poll_thread(self) -> None:
        last_xy = None
        next_fg = next_list = next_browser = next_explorer = 0.0
        last_list = None
        while not self.stop_event.is_set():
            try:
                now = time.perf_counter()
                xy = win.cursor()
                if xy != last_xy:
                    self.s['mouse'].write([self.clock.t(), xy[0], xy[1]])
                    last_xy = xy
                if now >= next_fg:
                    next_fg = now + 0.2
                    self.foreground()
                    self.drawdoo()
                if now >= next_list:
                    next_list = now + 30
                    lst = self.windows()
                    if lst != last_list:
                        self.s['windows'].write({'t': self.clock.t(), 'ev': 'list', 'windows': lst})
                        last_list = lst
                exe = self.fg['exe'].lower()
                if exe in BROWSERS and now >= next_browser:
                    next_browser = now + 1.0
                    self.ctx.put(('browser', self.fg['hwnd'], exe))
                if exe == 'explorer.exe' and now >= next_explorer:
                    next_explorer = now + 1.0
                    self.ctx.put(('explorer', self.fg['hwnd'], 0))
            except Exception:
                self.error('poll')
                time.sleep(0.5)
            time.sleep(0.033)

    def foreground(self) -> None:
        h = win.foreground()
        # Drawdoo's own windows (its layers, its message window) never count as the active window.
        if h and win.class_name(h) in DRAWDOO_CLASSES:
            return
        title = win.title(h) if h else ''
        # The active window's place and size: written whenever they change, so drawings and clicks can be
        # put in its coordinates.
        rect = list(win.window_rect(h)) if h else None
        if h == self.fg['hwnd'] and title == self.fg['title']:
            if h and rect != self.fg.get('rect'):
                self.fg['rect'] = rect
                self.s['windows'].write({'t': self.clock.t(), 'ev': 'moved', 'hwnd': h, 'rect': rect,
                                         'max': bool(ctypes.windll.user32.IsZoomed(h))})
            return
        changed_window = h != self.fg['hwnd']
        exe = win.window_exe(h) if h else ''
        self.fg = {'hwnd': h, 'title': title, 'exe': exe, 'rect': rect}
        rec = {'t': self.clock.t(), 'hwnd': h, 'title': title[:300], 'exe': exe}
        if h:
            rec['rect'] = rect
        if changed_window and h:
            rec['class'] = win.class_name(h)
            rec['max'] = bool(ctypes.windll.user32.IsZoomed(h))
            if exe.lower() in BROWSERS:
                self.ctx.put(('browser', h, exe.lower()))
            if exe.lower() == 'explorer.exe':
                self.ctx.put(('explorer', h, 0.2))
        self.s['windows'].write(rec)

    def drawdoo(self) -> None:
        """Drawdoo's state (recodoo\\drawdoo.py), written at each change. Asking also tells it we record: it keeps
        to plain strokes (no artistic look) while we ask."""
        bits = drawdoo.state(recording=True)
        if bits == self.dd_bits:
            return
        self.dd_bits = bits
        self.dd_on = bool(bits is not None and bits & 1)
        rec = {'t': self.clock.t(), 'running': bits is not None}
        if bits is not None:
            rec.update({'active': bool(bits & 1), 'visible': bool(bits & 2), 'peek': bool(bits & 4), 'objects': bool(bits & 8),
                        'plain': bool(bits & drawdoo.PLAIN)})
            i = drawdoo.info()
            if i.get('file'):
                rec['file'] = i['file']
            if i.get('path'):
                rec['path'] = i['path']
        self.s['drawdoo'].write(rec)

    def windows(self) -> list:
        out = []

        def cb(h, _):
            if win32gui.IsWindowVisible(h) and not win32gui.GetWindow(h, win32con.GW_OWNER):
                t = win.title(h)
                if t and win.class_name(h) not in ('Progman', 'WorkerW', 'Shell_TrayWnd', 'tooltips_class32') + DRAWDOO_CLASSES:
                    out.append({'title': t[:200], 'exe': win.window_exe(h), 'rect': list(win.window_rect(h)),
                                'min': win.is_minimized(h)})
            return True
        win32gui.EnumWindows(cb, None)
        return out[:80]

    # --- UI Automation and the shell (COM, one thread) --------------------------------------------------------

    def context_thread(self) -> None:
        import comtypes
        import pythoncom
        pythoncom.CoInitialize()
        comtypes.CoInitialize()
        from recodoo import explorer, uia
        last_url: dict[int, str] = {}
        last_sel = None
        delayed: list[tuple[float, tuple]] = []
        while not self.stop_event.is_set() or not self.ctx.empty():
            try:
                timeout = 0.1
                if delayed:
                    timeout = max(0.0, min(d[0] for d in delayed) - time.perf_counter())
                try:
                    item = self.ctx.get(timeout=min(timeout, 0.2))
                except queue.Empty:
                    item = None
                now = time.perf_counter()
                due = [d for d in delayed if d[0] <= now]
                delayed = [d for d in delayed if d[0] > now]
                items = [d[1] for d in due] + ([item] if item else [])
                for it in items:
                    kind = it[0]
                    if kind == 'element':
                        _, t, x, y = it
                        self.s['input'].write({'t': t, 'ev': 'element', 'x': x, 'y': y, 'el': uia.element_at(x, y)})
                    elif kind == 'browser':
                        _, h, exe = it
                        url = uia.address_bar(h, exe)
                        if url is not None and url != last_url.get(h):
                            last_url[h] = url
                            self.s['browser'].write({'t': self.clock.t(), 'hwnd': h, 'exe': exe, 'title': win.title(h)[:300], 'url': url})
                    elif kind == 'explorer':
                        _, h, delay = it
                        if delay:
                            delayed.append((time.perf_counter() + delay, ('explorer', h, 0)))
                            continue
                        sel = explorer.selection(h)
                        if sel is not None:
                            key = (h, sel.get('folder'), tuple(sel.get('selected', [])))
                            if key != last_sel:
                                last_sel = key
                                self.s['explorer'].write({'t': self.clock.t(), 'hwnd': h, **sel})
            except Exception:
                self.error('context')
                time.sleep(0.2)

    # --- the session -----------------------------------------------------------------------------------------

    def run(self) -> int:
        win.dpi_aware()
        self.log(f'capture started (pid {os.getpid()})')
        threads = [threading.Thread(target=self.input_thread, name='input', daemon=True),
                   threading.Thread(target=self.poll_thread, name='poll', daemon=True),
                   threading.Thread(target=self.context_thread, name='context', daemon=True)]
        for th in threads:
            th.start()
        self.write_info(running=True, screen_ok=False)
        # Drawdoo draws plain strokes for the video before the first frame (its artistic looks are for the user).
        try:
            if not drawdoo.wait_plain():
                self.log('drawdoo: no plain strokes after 0.6 s (recording anyway)')
        except Exception:
            self.error('drawdoo plain')
        ok = self.recorder.start()
        self.log(f'screen: {self.recorder.mode or "FAILED"}; microphone: {self.recorder.mic or "none"}')
        self.write_info(running=True, screen_ok=ok)
        stop_file = self.dir / 'stop'
        max_s = float(setting('recodoo', 'max_minutes') or 60) * 60
        voice_ok = self.recorder.aproc is not None
        pause_file = self.dir / 'pause'
        while not stop_file.exists() and time.perf_counter() - self.clock.p0 < max_s + 30:
            time.sleep(0.25)
            if pause_file.exists() != PAUSED.is_set():
                ev = 'pause' if pause_file.exists() else 'continue'
                if ev == 'pause':
                    self.s['input'].write({'t': self.clock.t(), 'ev': ev}, force=True)
                    PAUSED.set()
                else:
                    PAUSED.clear()
                    self.s['input'].write({'t': self.clock.t(), 'ev': ev}, force=True)
                self.log(f'{ev} (pause file)')
            if int(time.perf_counter() * 4) % 4 == 0:
                for s in self.s.values():
                    s.flush()
            if self.recorder.proc is not None and self.recorder.proc.poll() is not None and ok:
                self.log(f'ffmpeg (screen) stopped by itself (exit {self.recorder.proc.returncode})')
                ok = False
            if voice_ok and self.recorder.aproc.poll() is not None:
                self.log(f'ffmpeg (microphone) stopped by itself (exit {self.recorder.aproc.returncode})')
                voice_ok = False
        self.stop_event.set()
        self.recorder.stop()
        try:
            drawdoo.recording_ended()
        except Exception:
            self.error('drawdoo ended')
        if self.hwnd:
            win32gui.PostMessage(self.hwnd, win32con.WM_CLOSE, 0, 0)
        for th in threads:
            th.join(5)
        try:
            self.s['windows'].write({'t': self.clock.t(), 'ev': 'list', 'windows': self.windows()})
        except Exception:
            pass
        for s in self.s.values():
            s.close()
        self.write_info(running=False, screen_ok=ok)
        self.log('capture stopped')
        return 0

    def write_info(self, running: bool, screen_ok: bool) -> None:
        write_json(self.dir / 'capture.json', {
            'epoch0': self.clock.epoch0, 'running': running, 'ended': None if running else time.time(),
            'monitors': win.monitors(), 'screen': {'ok': screen_ok, 'mode': self.recorder.mode, 'mic': self.recorder.mic,
                                                   'video_start': screen.video_start(self.dir)},
            'voice': {'mic': self.recorder.mic, 'file': 'voice.flac' if self.recorder.mic else None,
                      'start': screen.voice_start(self.dir) if self.recorder.mic else None},
            'counts': {k: s.count for k, s in self.s.items()}, 'errors': self.errors[-20:], 'pid': os.getpid(),
        })


def main(argv: list[str]) -> int:
    folder = Path(argv[0])
    folder.mkdir(parents=True, exist_ok=True)
    try:
        return Capture(folder).run()
    except Exception:
        common_log('capture died: ' + traceback.format_exc().replace('\n', ' | '), 'capture.log', folder)
        return 1
