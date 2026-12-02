"""Win32 helpers (ctypes, pywin32): windows, processes, the clipboard, tooltips, a tray balloon.

The tooltips are the same control AutoHotkey's ToolTip uses (tooltips_class32, tracking, common controls 6),
so they look like the user's other tooltips; they are also kept out of screen captures (recodoo's recording).
Call the tooltip and tray functions from the thread that runs the message loop (the daemon's UI thread).
"""
from __future__ import annotations

import ctypes
import ctypes.wintypes as W
import os
import subprocess
import time
from pathlib import Path

import psutil

user32 = ctypes.WinDLL('user32', use_last_error=True)
kernel32 = ctypes.WinDLL('kernel32', use_last_error=True)
comctl32 = ctypes.WinDLL('comctl32', use_last_error=True)

LRESULT = ctypes.c_ssize_t
user32.SendMessageW.restype = LRESULT
user32.SendMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]
user32.PostMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]
user32.CreateWindowExW.restype = W.HWND
user32.CreateWindowExW.argtypes = [W.DWORD, W.LPCWSTR, W.LPCWSTR, W.DWORD, ctypes.c_int, ctypes.c_int,
                                   ctypes.c_int, ctypes.c_int, W.HWND, W.HMENU, W.HINSTANCE, W.LPVOID]
user32.InternalGetWindowText.argtypes = [W.HWND, W.LPWSTR, ctypes.c_int]
user32.GetWindowThreadProcessId.argtypes = [W.HWND, ctypes.POINTER(W.DWORD)]
user32.GetWindowThreadProcessId.restype = W.DWORD
user32.SetWindowPos.argtypes = [W.HWND, W.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, W.UINT]
user32.MonitorFromPoint.argtypes = [W.POINT, W.DWORD]
user32.MonitorFromPoint.restype = W.HMONITOR
user32.GetAncestor.argtypes = [W.HWND, W.UINT]
user32.GetAncestor.restype = W.HWND
user32.WindowFromPoint.argtypes = [W.POINT]
user32.WindowFromPoint.restype = W.HWND
user32.FindWindowW.argtypes = [W.LPCWSTR, W.LPCWSTR]
user32.FindWindowW.restype = W.HWND
user32.SetWindowDisplayAffinity.argtypes = [W.HWND, W.DWORD]
user32.SetLayeredWindowAttributes.argtypes = [W.HWND, W.DWORD, ctypes.c_ubyte, W.DWORD]

CREATE_NO_WINDOW = 0x08000000
DETACHED_PROCESS = 0x00000008
CREATE_NEW_PROCESS_GROUP = 0x00000200
CREATE_BREAKAWAY_FROM_JOB = 0x01000000


def dpi_aware() -> None:
    """Physical pixels everywhere (cursor, windows, the screen recording)."""
    try:
        user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))  # per monitor v2
    except Exception:
        try:
            ctypes.windll.shcore.SetProcessDpiAwareness(2)
        except Exception:
            pass


# --- windows and processes --------------------------------------------------------------------------------

def foreground() -> int:
    return user32.GetForegroundWindow() or 0


def title(hwnd: int) -> str:
    """The window's title without sending it a message (a hung window can't stall us)."""
    buf = ctypes.create_unicode_buffer(1024)
    user32.InternalGetWindowText(hwnd, buf, 1024)
    return buf.value


def class_name(hwnd: int) -> str:
    buf = ctypes.create_unicode_buffer(256)
    user32.GetClassNameW(hwnd, buf, 256)
    return buf.value


def window_pid(hwnd: int) -> int:
    pid = W.DWORD()
    user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
    return pid.value


def window_thread(hwnd: int) -> int:
    return user32.GetWindowThreadProcessId(hwnd, None)


_exe_cache: dict[int, tuple[float, str]] = {}


def exe_name(pid: int) -> str:
    hit = _exe_cache.get(pid)
    if hit and time.monotonic() - hit[0] < 60:
        return hit[1]
    try:
        name = psutil.Process(pid).name()
    except (psutil.Error, OSError):
        name = ''
    _exe_cache[pid] = (time.monotonic(), name)
    return name


def window_exe(hwnd: int) -> str:
    return exe_name(window_pid(hwnd)) if hwnd else ''


def root_window(hwnd: int) -> int:
    return user32.GetAncestor(hwnd, 2) or hwnd  # GA_ROOT


def window_at(x: int, y: int) -> int:
    return root_window(user32.WindowFromPoint(W.POINT(x, y)) or 0)


def window_rect(hwnd: int) -> tuple[int, int, int, int]:
    r = W.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(r))
    return r.left, r.top, r.right, r.bottom


def is_visible(hwnd: int) -> bool:
    return bool(user32.IsWindowVisible(hwnd))


def is_minimized(hwnd: int) -> bool:
    return bool(user32.IsIconic(hwnd))


def cursor() -> tuple[int, int]:
    p = W.POINT()
    user32.GetCursorPos(ctypes.byref(p))
    return p.x, p.y


class MONITORINFO(ctypes.Structure):
    _fields_ = [('cbSize', W.DWORD), ('rcMonitor', W.RECT), ('rcWork', W.RECT), ('dwFlags', W.DWORD)]


def work_area(x: int, y: int, primary: bool = False) -> tuple[int, int, int, int]:
    h = user32.MonitorFromPoint(W.POINT(0, 0) if primary else W.POINT(x, y), 2)  # MONITOR_DEFAULTTONEAREST
    mi = MONITORINFO()
    mi.cbSize = ctypes.sizeof(mi)
    user32.GetMonitorInfoW(h, ctypes.byref(mi))
    r = mi.rcWork
    return r.left, r.top, r.right, r.bottom


def monitors() -> list[dict]:
    out = []
    proc = ctypes.WINFUNCTYPE(ctypes.c_int, W.HMONITOR, W.HDC, ctypes.POINTER(W.RECT), W.LPARAM)

    def cb(h, hdc, rc, lp):
        mi = MONITORINFO()
        mi.cbSize = ctypes.sizeof(mi)
        user32.GetMonitorInfoW(h, ctypes.byref(mi))
        dx, dy = ctypes.c_uint(), ctypes.c_uint()
        try:
            ctypes.windll.shcore.GetDpiForMonitor(h, 0, ctypes.byref(dx), ctypes.byref(dy))
        except Exception:
            dx.value = 96
        m, w = mi.rcMonitor, mi.rcWork
        out.append({'rect': [m.left, m.top, m.right, m.bottom], 'work': [w.left, w.top, w.right, w.bottom],
                    'primary': bool(mi.dwFlags & 1), 'dpi': dx.value})
        return 1

    user32.EnumDisplayMonitors(0, 0, proc(cb), 0)
    return out


class LASTINPUTINFO(ctypes.Structure):
    _fields_ = [('cbSize', W.UINT), ('dwTime', W.DWORD)]


def idle_ms() -> int:
    li = LASTINPUTINFO()
    li.cbSize = ctypes.sizeof(li)
    user32.GetLastInputInfo(ctypes.byref(li))
    return (kernel32.GetTickCount() - li.dwTime) & 0xFFFFFFFF


def alive(pid: int) -> bool:
    try:
        return bool(pid) and psutil.pid_exists(int(pid)) and psutil.Process(int(pid)).status() != psutil.STATUS_ZOMBIE
    except (psutil.Error, ValueError):
        return False


def kill_tree(pid: int) -> None:
    try:
        p = psutil.Process(int(pid))
    except (psutil.Error, ValueError):
        return
    procs = p.children(recursive=True) + [p]
    for q in procs:
        try:
            q.kill()
        except psutil.Error:
            pass


def spawn(args: list[str], cwd: str | Path | None = None, env: dict | None = None, console: bool = False,
          stdin=None, stdout=None, stderr=None) -> subprocess.Popen:
    """A process of our own, outside any job, with no window. console: give it a hidden console of its own
    (CREATE_NO_WINDOW) instead of none at all (DETACHED_PROCESS)."""
    flags = (CREATE_NO_WINDOW if console else DETACHED_PROCESS) | CREATE_NEW_PROCESS_GROUP
    try:
        return subprocess.Popen(args, cwd=cwd, env=env, creationflags=flags | CREATE_BREAKAWAY_FROM_JOB,
                                stdin=stdin, stdout=stdout, stderr=stderr)
    except OSError:  # a job that doesn't allow breaking away
        return subprocess.Popen(args, cwd=cwd, env=env, creationflags=flags, stdin=stdin, stdout=stdout, stderr=stderr)


# --- clipboard --------------------------------------------------------------------------------------------

def set_clipboard(text: str) -> bool:
    import win32clipboard
    for _ in range(40):
        try:
            win32clipboard.OpenClipboard(0)
        except Exception:
            time.sleep(0.025)
            continue
        try:
            win32clipboard.EmptyClipboard()
            win32clipboard.SetClipboardData(win32clipboard.CF_UNICODETEXT, text)
            return True
        except Exception:
            return False
        finally:
            win32clipboard.CloseClipboard()
    return False


def get_clipboard_text() -> str | None:
    import win32clipboard
    for _ in range(40):
        try:
            win32clipboard.OpenClipboard(0)
        except Exception:
            time.sleep(0.025)
            continue
        try:
            if win32clipboard.IsClipboardFormatAvailable(win32clipboard.CF_UNICODETEXT):
                return win32clipboard.GetClipboardData(win32clipboard.CF_UNICODETEXT)
            return None
        except Exception:
            return None
        finally:
            win32clipboard.CloseClipboard()
    return None


# --- common controls 6 (the look of AutoHotkey's tooltips) -------------------------------------------------

class ACTCTXW(ctypes.Structure):
    _fields_ = [('cbSize', W.ULONG), ('dwFlags', W.DWORD), ('lpSource', W.LPCWSTR),
                ('wProcessorArchitecture', W.USHORT), ('wLangId', W.USHORT), ('lpAssemblyDirectory', W.LPCWSTR),
                ('lpResourceName', W.LPCWSTR), ('lpApplicationName', W.LPCWSTR), ('hModule', W.HMODULE)]


MANIFEST = '''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
      processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
  </dependentAssembly></dependency>
</assembly>
'''


def use_common_controls_6(folder: Path) -> bool:
    """Activates common controls 6 for this thread (call before making controls), as an app manifest would."""
    path = Path(folder) / 'comctl6.manifest'
    try:
        if not path.exists():
            path.write_text(MANIFEST, encoding='utf-8')
        kernel32.CreateActCtxW.restype = W.HANDLE
        kernel32.CreateActCtxW.argtypes = [ctypes.POINTER(ACTCTXW)]
        ctx = ACTCTXW()
        ctx.cbSize = ctypes.sizeof(ctx)
        ctx.lpSource = str(path)
        h = kernel32.CreateActCtxW(ctypes.byref(ctx))
        if not h or h == W.HANDLE(-1).value:
            return False
        cookie = ctypes.c_size_t()
        kernel32.ActivateActCtx.argtypes = [W.HANDLE, ctypes.POINTER(ctypes.c_size_t)]
        ok = bool(kernel32.ActivateActCtx(h, ctypes.byref(cookie)))

        class INITCOMMONCONTROLSEX(ctypes.Structure):
            _fields_ = [('dwSize', W.DWORD), ('dwICC', W.DWORD)]
        icc = INITCOMMONCONTROLSEX(ctypes.sizeof(INITCOMMONCONTROLSEX), 0x000000FF)  # ICC_WIN95_CLASSES
        comctl32.InitCommonControlsEx(ctypes.byref(icc))
        return ok
    except Exception:
        return False


# --- tooltips ---------------------------------------------------------------------------------------------

class TOOLINFOW(ctypes.Structure):
    _fields_ = [('cbSize', W.UINT), ('uFlags', W.UINT), ('hwnd', W.HWND), ('uId', W.WPARAM), ('rect', W.RECT),
                ('hinst', W.HINSTANCE), ('lpszText', W.LPWSTR), ('lParam', W.LPARAM), ('lpReserved', W.LPVOID)]


WM_USER = 0x0400
TTM_TRACKACTIVATE = WM_USER + 17
TTM_TRACKPOSITION = WM_USER + 18
TTM_SETMAXTIPWIDTH = WM_USER + 24
TTM_ADDTOOLW = WM_USER + 50
TTM_UPDATETIPTEXTW = WM_USER + 57
TTF_TRACK = 0x0020
TTF_ABSOLUTE = 0x0080
WDA_EXCLUDEFROMCAPTURE = 0x11


class Tooltip:
    """One tracking tooltip (like AutoHotkey's ToolTip, WhichToolTip n): show(text, x, y), hide()."""

    def __init__(self):
        # WS_EX_TOPMOST | TOOLWINDOW | NOACTIVATE, and TRANSPARENT | LAYERED: clicks go through to what is under it
        self.hwnd = user32.CreateWindowExW(0x08 | 0x80 | 0x08000000 | 0x20 | 0x80000, 'tooltips_class32', None,
                                           0x80000000 | 0x01 | 0x02,  # WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX
                                           0, 0, 0, 0, None, None, None, None)
        user32.SetLayeredWindowAttributes(self.hwnd, 0, 255, 2)  # LWA_ALPHA, opaque
        self.text = ctypes.create_unicode_buffer(4096)
        self.ti = TOOLINFOW()
        self.ti.cbSize = ctypes.sizeof(TOOLINFOW)
        self.ti.uFlags = TTF_TRACK | TTF_ABSOLUTE
        self.ti.lpszText = ctypes.cast(self.text, W.LPWSTR)
        user32.SendMessageW(self.hwnd, TTM_ADDTOOLW, 0, ctypes.addressof(self.ti))
        user32.SendMessageW(self.hwnd, TTM_SETMAXTIPWIDTH, 0, 2000)  # lines break at "\n" only
        try:
            user32.SetWindowDisplayAffinity(self.hwnd, WDA_EXCLUDEFROMCAPTURE)  # not in screen recordings
        except Exception:
            pass
        self.shown = ''
        self.pos = None

    def show(self, text: str, x: int, y: int, near_cursor: bool = True) -> None:
        if text != self.shown:
            self.text.value = text[:4000]
            self.ti.lpszText = ctypes.cast(self.text, W.LPWSTR)
            user32.SendMessageW(self.hwnd, TTM_UPDATETIPTEXTW, 0, ctypes.addressof(self.ti))
        if not self.shown:
            user32.SendMessageW(self.hwnd, TTM_TRACKACTIVATE, 1, ctypes.addressof(self.ti))
        self.shown = text
        # Keep it on the monitor: left of / above the point when it would leave the work area
        l, t, r, b = work_area(x, y)
        wl, wt, wr, wb = window_rect(self.hwnd)
        w, h = wr - wl, wb - wt
        if x + w > r:
            x = max(l, (x - w - 36) if near_cursor else r - w)
        if y + h > b:
            y = max(t, (y - h - 44) if near_cursor else b - h)
        if (x, y) != self.pos:
            user32.SendMessageW(self.hwnd, TTM_TRACKPOSITION, 0, (y << 16) | (x & 0xFFFF))
            self.pos = (x, y)
        user32.SetWindowPos(self.hwnd, -1, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010)  # HWND_TOPMOST, no size/move/activate

    def hide(self) -> None:
        if self.shown:
            user32.SendMessageW(self.hwnd, TTM_TRACKACTIVATE, 0, ctypes.addressof(self.ti))
            self.shown = ''
            self.pos = None


def wrap(text: str, width: int = 90) -> str:
    """Breaks lines longer than width at spaces (for a tooltip only), as S2T_Wrap did."""
    out = []
    for line in text.replace('\r', '').split('\n'):
        while len(line) > width:
            cut = line.rfind(' ', 0, width + 1)
            if cut < width // 2:
                cut = width
            out.append(line[:cut].rstrip())
            line = line[cut:].lstrip()
        out.append(line)
    return '\n'.join(out)


def preview(text: str, limit: int = 200) -> str:
    """The first characters, "...+" when there is more (the delivery tooltip)."""
    return text[:limit] + ('...+' if len(text) > limit else '')
