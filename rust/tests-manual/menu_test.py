r"""Manual test of the menu window in a --test daemon: opens it (command 17), clicks through it with posted mouse
messages (the real pointer is not moved), and takes screenshots (the test instance doesn't hide its windows from
captures). C:\Anaconda\envs\py312\python.exe menu_test.py <out folder> [mindoo.exe]
"""
import ctypes
import ctypes.wintypes as W
import subprocess
import sys
import time
from pathlib import Path

from PIL import ImageGrab

ROOT = Path(r'C:\Users\Anon\speech2text-claude')
OUT = Path(sys.argv[1])
EXE = Path(sys.argv[2]) if len(sys.argv) > 2 else ROOT / 'rust' / 'target' / 'debug' / 'mindoo.exe'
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


def menu():
    return u.FindWindowW('Mindoo_Menu', None)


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


# Layout at 100 % (menu.rs): margin 14, pad 8, top row 32 high, buttons 48.25 wide with gaps of 5.
M, P = 14, 8
TOP_Y = M + P + 16
def top(i):
    return M + P + i * 53.25 + 24, TOP_Y


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    p = subprocess.Popen([str(EXE), '--test'])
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
        click(*top(2))                       # recodoo
        shot('2-recodoo')
        # the project box: row 4 (y = 14+8+32+5 + 2*(24+5) + 12)
        y_proj = M + P + 32 + 5 + 2 * 29 + 12
        click(110, y_proj)
        shot('3-project-list')
        click(110, y_proj + 24 + 20 * 2 + 3)   # the third item
        shot('4-project-chosen')
        click(*top(3))                       # the eye: reduced
        shot('5-widget')
        l, t, r, b = rect(menu())
        click(22, 22, right=True)            # right-click: full again
        shot('6-full-again')
        assert rect(menu())[2] - rect(menu())[0] > 100, 'full menu again'
        # Quit (the left bottom button while nothing records): y = bottom row centre
        y_btn = M + P + 32 + 5 + 5 * 29 + 16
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
