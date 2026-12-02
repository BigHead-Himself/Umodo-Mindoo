"""Holds Space in a chat's console without a window or the keyboard (voice mode's hold-to-talk).

pythonw -I -S hold.py <pid of a process in the chat's console (the claude pid)> <stop file> [max seconds]

Attaches to that console and writes a Space key event into its input every 30 ms: voice mode starts after
5 events at most 120 ms apart and stops 200 ms after the last. The events go into that console only, not
through Windows' keyboard input, so the window in front, held keys and hotkeys are not touched. Ends when
the stop file appears (its text "cancel": Esc first, which drops the recording), when the console is gone
(exit 5) or after max seconds (exit 4; default 600). Started by the daemon (chats.py). The same as
s2t-hold.ahk, the AutoHotkey version until 2026-11-27. Only the standard library: it starts in ~50 ms.
"""
import ctypes
import ctypes.wintypes as W
import os
import sys
import time

k32 = ctypes.WinDLL('kernel32', use_last_error=True)
k32.CreateFileW.restype = W.HANDLE
k32.CreateFileW.argtypes = [W.LPCWSTR, W.DWORD, W.DWORD, W.LPVOID, W.DWORD, W.DWORD, W.HANDLE]


class KEY_EVENT_RECORD(ctypes.Structure):
    _fields_ = [('bKeyDown', W.BOOL), ('wRepeatCount', W.WORD), ('wVirtualKeyCode', W.WORD),
                ('wVirtualScanCode', W.WORD), ('UnicodeChar', W.WCHAR), ('dwControlKeyState', W.DWORD)]


class INPUT_RECORD(ctypes.Structure):
    _fields_ = [('EventType', W.WORD), ('Event', KEY_EVENT_RECORD)]  # the union's largest member; 20 bytes


def key(h, vk: int, scan: int, ch: str) -> bool:
    recs = (INPUT_RECORD * 2)()
    for i, down in enumerate((1, 0)):
        recs[i].EventType = 1  # KEY_EVENT
        e = recs[i].Event
        e.bKeyDown, e.wRepeatCount, e.wVirtualKeyCode, e.wVirtualScanCode, e.UnicodeChar = down, 1, vk, scan, ch
    written = W.DWORD()
    return bool(k32.WriteConsoleInputW(h, recs, 2, ctypes.byref(written))) and written.value == 2


def main() -> int:
    pid, stop = int(sys.argv[1]), sys.argv[2]
    max_s = float(sys.argv[3]) if len(sys.argv) > 3 else 600.0
    k32.FreeConsole()
    if not k32.AttachConsole(pid):
        return 2
    h = k32.CreateFileW('CONIN$', 0xC0000000, 3, None, 3, 0, None)
    if not h or h == W.HANDLE(-1).value:
        return 3
    ctypes.windll.winmm.timeBeginPeriod(1)
    t0, code = time.monotonic(), 0
    try:
        while True:
            if os.path.exists(stop):
                try:
                    how = open(stop, encoding='utf-8', errors='replace').read()
                except OSError:
                    how = ''
                if 'cancel' in how:
                    key(h, 0x1B, 0x01, '\x1b')
                break
            if time.monotonic() - t0 > max_s:
                code = 4
                break
            if not key(h, 0x20, 0x39, ' '):  # the chat is gone
                code = 5
                break
            time.sleep(0.03)
    finally:
        ctypes.windll.winmm.timeEndPeriod(1)
        k32.CloseHandle(h)
        k32.FreeConsole()
    return code


if __name__ == '__main__':
    sys.exit(main())
