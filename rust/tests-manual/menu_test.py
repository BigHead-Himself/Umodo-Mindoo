r"""Manual test of the menu window in a --test daemon: opens it (command 17), clicks through it with posted mouse
messages (the real pointer is not moved), and takes screenshots (the test instance doesn't hide its windows from
captures). C:\Anaconda\envs\py312\python.exe menu_test.py <out folder> [mindoo.exe]
"""
import ctypes
import ctypes.wintypes as W
import subprocess
import sys
import time
import os
from pathlib import Path

from PIL import ImageGrab

# The installed Mindoo (install.ps1; MINDOO_ROOT overrides it). Until 2026-12-03: C:\Users\Anon\speech2text-claude.
ROOT = Path(os.environ.get('MINDOO_ROOT') or Path(os.environ['LOCALAPPDATA'], 'Umodo', 'Mindoo'))
RUST = Path(__file__).resolve().parents[1]  # apps\mindoo\rust in the Umodo repository: the builds
OUT = Path(sys.argv[1])
EXE = Path(sys.argv[2]) if len(sys.argv) > 2 else RUST / 'target' / 'debug' / 'mindoo.exe'
u = ctypes.windll.user32
u.FindWindowW.restype = ctypes.c_void_p
u.FindWindowW.argtypes = [ctypes.c_wchar_p, ctypes.c_void_p]
u.PostMessageW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_size_t, ctypes.c_ssize_t]
u.GetWindowRect.argtypes = [ctypes.c_void_p, ctypes.POINTER(W.RECT)]
u.IsWindowVisible.argtypes = [ctypes.c_void_p]
u.GetDpiForWindow.argtypes = [ctypes.c_void_p]
u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))


def daemon():
    return u.FindWindowW('S2T_Daemon_Test', None)


PID = [0]


def menu():
    """The test daemon's menu window (the running daemon has one of the same class)."""
    found = []
    proc = ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)

    def cb(h, _):
        pid = W.DWORD()
        u.GetWindowThreadProcessId(ctypes.c_void_p(h), ctypes.byref(pid))
        buf = ctypes.create_unicode_buffer(64)
        u.GetClassNameW(ctypes.c_void_p(h), buf, 64)
        if pid.value == PID[0] and buf.value == 'Mindoo_Menu':
            found.append(h)
        return True
    u.EnumWindows(proc(cb), 0)
    return found[0] if found else None


def rect(h):
    r = W.RECT()
    u.GetWindowRect(h, ctypes.byref(r))
    return r.left, r.top, r.right, r.bottom


def shot(name):
    time.sleep(0.4)
    h = menu()
    l, t, r, b = rect(h)
    img = ImageGrab.grab(bbox=(l - 10, t - 10, r + 10, b + 10), all_screens=True)
    img.save(OUT / f'{name}.png')
    print(name, (l, t, r, b), 'visible' if u.IsWindowVisible(h) else 'hidden')


def click(x, y, right=False):
    h = menu()
    s = u.GetDpiForWindow(h) / 96
    x, y = int(x * s), int(y * s)
    lp = (y << 16) | x
    down, up = (0x0204, 0x0205) if right else (0x0201, 0x0202)
    u.PostMessageW(h, 0x0200, 0, lp)
    time.sleep(0.05)
    u.PostMessageW(h, down, 1, lp)
    time.sleep(0.05)
    u.PostMessageW(h, up, 0, lp)
    time.sleep(0.25)


def post(cmd):
    u.PostMessageW(daemon(), 0x8531, cmd, 0)


# Layout at 100 % (menu.rs, 2026-12-02): margin 14, gap 5, the grip bar 8 high on top, the top row 32 high (buttons
# 48.25 wide with gaps of 5), rows 24 high + 5; recodoo: the Dual Stage | Issues row (two halves), then two sections
# 56 high + 5 (on) or two slider rows (off), then project, branch, name.
M, P, G = 14, 8, 5
GRIP_Y = M + G + 4
TOP_Y = M + G + 8 + G + 16
ROWS_Y = M + G + 8 + G + 32 + G          # the first row under the top row
def top(i):
    return M + P + i * 53.25 + 24, TOP_Y


def height():
    l, t, r, b = rect(menu())
    return b - t


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    p = subprocess.Popen([str(EXE), '--test'])
    PID[0] = p.pid
    state = ROOT / 'state-test' / 'menu.json'
    state.unlink(missing_ok=True)           # Dual Stage starts as config.ini says (on)
    ok = True
    try:
        for _ in range(50):
            if daemon():
                break
            time.sleep(0.1)
        post(17)
        time.sleep(0.6)
        assert u.IsWindowVisible(menu()), 'the menu shows after command 17'
        shot('1-full')
        h_tidy = height()
        click(*top(2))                       # recodoo
        shot('2-recodoo-dual')
        h_dual = height()
        DUAL_X, ISSUES_X = M + P + 50, M + P + 101.5 + G + 50
        click(DUAL_X, ROWS_Y + 12)           # Dual Stage: off
        shot('2b-recodoo-single')
        h_single = height()
        assert h_tidy < h_single < h_dual, f'heights tidydoo {h_tidy} < single {h_single} < dual {h_dual}'
        assert '"dual":false' in state.read_text().replace(' ', ''), 'Dual Stage off kept in menu.json'
        click(DUAL_X, ROWS_Y + 12)           # on again
        assert height() == h_dual, 'Dual Stage on again'
        click(110, GRIP_Y)                   # a click on the grip: nothing changes
        assert height() == h_dual and u.IsWindowVisible(menu()), 'the grip does nothing on a click'
        # the project box: after the Dual Stage row and the two sections
        y_proj = ROWS_Y + 29 + 2 * 61 + 12
        click(110, y_proj)
        shot('3-project-list')
        click(110, y_proj + 24 + 20 * 2 + 3)   # the third item (META: no GitHub repository)
        shot('4-project-chosen')
        # Issues starts off ([github] issues); META has no GitHub repository: a click changes nothing
        click(ISSUES_X, ROWS_Y + 12)
        time.sleep(0.3)
        assert '"issues":false' in state.read_text().replace(' ', ''), 'Issues stays off without a repository'
        click(110, y_proj)                   # the project list again: UMOD (the second item)
        click(110, y_proj + 24 + 20 * 1 + 3)
        click(ISSUES_X, ROWS_Y + 12)         # Issues on (UMOD has repositories)
        time.sleep(0.3)
        assert '"issues":true' in state.read_text().replace(' ', ''), 'Issues on kept in menu.json'
        shot('4b-issues-on')
        y_branch = y_proj + 29
        click(110, y_branch)                 # the Branch list (read in the background: open it again once read)
        time.sleep(2.5)
        click(110, y_branch)
        click(110, y_branch)
        time.sleep(0.5)
        shot('4c-branch-list')
        click(110, y_branch + 24 + 20 * 2 + 3)   # the third entry: the branch checked out
        shot('4d-branch-chosen')
        click(*top(3))                       # the eye: reduced
        shot('5-widget')
        l, t, r, b = rect(menu())
        click(22, 22, right=True)            # right-click: full again
        shot('6-full-again')
        assert rect(menu())[2] - rect(menu())[0] > 100, 'full menu again'
        # Quit (the left bottom button while nothing records): y = bottom row centre
        y_btn = ROWS_Y + 29 + 2 * 61 + 4 * 29 + 16
        click(M + P + 30, y_btn)
        time.sleep(0.3)
        assert not u.IsWindowVisible(menu()), 'Quit hides the menu'
        print('quit hid the menu')
    except Exception as e:
        ok = False
        print('FAILED:', e)
    finally:
        post(9)
        time.sleep(0.8)
        if p.poll() is None:
            p.kill()
    print('PASS' if ok else 'FAIL')


main()
