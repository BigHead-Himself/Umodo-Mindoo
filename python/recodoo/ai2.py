"""AI2 by itself (a recodoo session started with CapsLock & RAlt): once AI1 has written the recodoo, it opens in a
new Claude Code chat, in a new tab of the Windows Terminal window with the most tabs, without taking the focus
from whatever the user is doing.

Windows Terminal brings a window to the front whenever a tab opens in it, and `wt -w 0 nt` opens the tab in
the Terminal window used last. So: wait until the keyboard has rested 1.5 s (keys typed meanwhile would land in
that window), make the busiest window the one used last (to the front for a moment), open the tab and select
again the tab that was selected (`; ft -t <i>`), then give the focus back to the window that had it (and
minimize the Terminal window again if it was minimized). No Terminal window: a new one, minimized. The tab runs
ai2.ps1.

start-ai2.cmd (a double-click in the recodoo's folder) comes here too, through recodoo_ai2.pyw, with focus=True:
the same tab in the same window, but brought to the front and left there. It used to run `wt -w 0 nt` itself,
which crashed Windows Terminal (2026-11-28, every tab closed): the .cmd's own console opens in Terminal, and
"the window used last" was that window, closing as the .cmd ended. Now the tab opens only once the .cmd's
window is gone, and in a window chosen here.
"""
from __future__ import annotations

import ctypes
import ctypes.wintypes as W
import os
import subprocess
import time
from pathlib import Path

import comtypes

from s2t import win
from s2t.common import PYDIR
from recodoo import trust, uia

user32 = ctypes.windll.user32
kernel32 = ctypes.windll.kernel32
WT_CLASS = 'CASCADIA_HOSTING_WINDOW_CLASS'
CREATE_NO_WINDOW = 0x08000000
SW_RESTORE, SW_SHOWMINNOACTIVE = 9, 7
WNDENUMPROC = ctypes.WINFUNCTYPE(ctypes.c_bool, W.HWND, W.LPARAM)


def wt_exe() -> str:
    p = Path(os.environ.get('LOCALAPPDATA', '')) / 'Microsoft' / 'WindowsApps' / 'wt.exe'
    return str(p) if p.exists() else 'wt.exe'


def terminal_windows() -> list[int]:
    """Visible Windows Terminal windows, topmost first (the hidden speech2text-claude one of the AHK version
    left out)."""
    out: list[int] = []

    def cb(h, lp):
        if win.class_name(h) == WT_CLASS and user32.IsWindowVisible(h) and win.title(h) != 'speech2text-claude':
            out.append(int(h))
        return True
    user32.EnumWindows(WNDENUMPROC(cb), 0)
    return out


def tabs(hwnd: int) -> tuple[int, int]:
    """(how many tabs, the index of the selected one or -1)."""
    try:
        items = uia.find_all(hwnd, 50019)  # TabItem
    except Exception:
        return 0, -1
    sel = -1
    for i, el in enumerate(items):
        try:
            if el.GetCurrentPropertyValue(30079):  # SelectionItemIsSelected
                sel = i
        except Exception:
            pass
    return len(items), sel


def activate(hwnd: int) -> bool:
    """Brings a window to the front from a background process (input attached to the foreground thread's)."""
    if not hwnd or not user32.IsWindow(hwnd):
        return False
    if user32.GetForegroundWindow() == hwnd:
        return True
    msg = W.MSG()
    user32.PeekMessageW(ctypes.byref(msg), 0, 0, 0, 0)  # a message queue, which AttachThreadInput needs
    if user32.IsIconic(hwnd):
        user32.ShowWindow(hwnd, SW_RESTORE)
    fg = user32.GetForegroundWindow()
    me = kernel32.GetCurrentThreadId()
    other = user32.GetWindowThreadProcessId(fg, None) if fg else 0
    attached = bool(other and other != me and user32.AttachThreadInput(me, other, True))
    try:
        user32.BringWindowToTop(hwnd)
        user32.SetForegroundWindow(hwnd)
    finally:
        if attached:
            user32.AttachThreadInput(me, other, False)
    for _ in range(25):
        if user32.GetForegroundWindow() == hwnd:
            return True
        time.sleep(0.02)
    return False


def settle_windows(log=print, limit: float = 4.0) -> None:
    """Waits until no Terminal window has closed for 0.6 s (start-ai2.cmd's own window, closing as it ends)."""
    t0 = time.monotonic()
    last, since = len(terminal_windows()), time.monotonic()
    while time.monotonic() - t0 < limit:
        time.sleep(0.1)
        n = len(terminal_windows())
        if n < last:
            last, since = n, time.monotonic()
        elif time.monotonic() - since >= 0.6:
            return
    log('AI2: the Terminal windows did not settle; going on')


def launch(folder: Path, cwd: str, log=print, script: Path | None = None, focus: bool = False) -> str:
    """Opens AI2 on the recodoo in folder; says where (for the balloon), '' when nothing was started.
    script: another .ps1 for the tab (tests). focus: leave the new tab selected and its window in front (a
    double-click on start-ai2.cmd) instead of giving the focus back."""
    comtypes.CoInitialize()
    ps1 = script or PYDIR / 'recodoo' / 'ai2.ps1'
    if not cwd or not os.path.isdir(cwd):
        cwd = str(Path.home())
    if script is None:
        trust.ensure(cwd, log)  # no "Is this a project you trust?" dialog in front of the chat
    t0 = time.monotonic()
    while win.idle_ms() < 1500 and time.monotonic() - t0 < 120:
        time.sleep(0.2)
    tab = ['nt', '-p', 'PowerShell 7', '-d', cwd, 'pwsh.exe', '-NoExit', '-ExecutionPolicy', 'Bypass', '-File',
           str(ps1), str(folder)]
    fg = user32.GetForegroundWindow()
    wins = terminal_windows()
    if not wins:
        subprocess.Popen([wt_exe(), '-w', 'new'] + tab, creationflags=CREATE_NO_WINDOW)
        if focus:
            log('AI2: no Windows Terminal window: a new one')
            return 'a new Windows Terminal window'
        new, t1 = 0, time.monotonic()
        while not new and time.monotonic() - t1 < 10:
            time.sleep(0.05)
            new = next((h for h in terminal_windows() if h not in wins), 0)
        if new:
            user32.ShowWindow(new, SW_SHOWMINNOACTIVE)
        if fg:
            activate(fg)
        log('AI2: no Windows Terminal window: a new one, minimized')
        return 'a new Windows Terminal window (minimized)'
    counts = {h: tabs(h) for h in wins}
    target = max(wins, key=lambda h: counts[h][0])  # a tie: the topmost
    n, sel = counts[target]
    was_min = bool(user32.IsIconic(target))
    if target != fg and not activate(target):
        log('AI2: the busiest Terminal window did not come to the front; wt opens the tab in the one used last')
    args = [wt_exe(), '-w', '0'] + tab + ([';', 'ft', '-t', str(sel)] if sel >= 0 and not focus else [])
    subprocess.Popen(args, creationflags=CREATE_NO_WINDOW)
    t1 = time.monotonic()
    while time.monotonic() - t1 < 8 and tabs(target)[0] <= n:
        time.sleep(0.1)
    if focus:
        log(f'AI2: a new tab in "{win.title(target)}" ({n} tabs before), in front')
        return f'a new tab of "{win.title(target)}"'
    time.sleep(0.3)  # the ft that selects the old tab again
    if was_min:
        user32.ShowWindow(target, SW_SHOWMINNOACTIVE)
    if fg and fg != target:
        activate(fg)
    name = win.title(target)
    log(f'AI2: a new tab in "{name}" ({n} tabs before), the focus back to "{win.title(fg)}"')
    return f'a new tab of "{name}"'
