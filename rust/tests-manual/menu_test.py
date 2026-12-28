r"""Manual test of the menu window in a --test daemon: opens it (command 17), clicks through it with posted mouse
messages (the real pointer is not moved), and takes screenshots (the test instance doesn't hide its windows from
captures). C:\Anaconda\envs\py312\python.exe menu_test.py <out folder> [mindoo.exe]
"""
import ctypes
import ctypes.wintypes as W
import json
import shutil
import subprocess
import sys
import time
import os
from pathlib import Path

from PIL import ImageGrab

# The installed Mindoo (install.ps1; MINDOO_ROOT overrides it). Until 2026-12-03: C:\Users\Anon\speech2text-claude.
ROOT = Path(os.environ.get('MINDOO_ROOT') or Path(os.environ['LOCALAPPDATA'], 'Umodo', 'Mindoo'))
RUST = Path(__file__).resolve().parents[1]  # rust\ in the Umodo-Mindoo repository: the builds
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


# Layout at 100 % (menu.rs, 2026-12-04): margin 14, gap 5, the grip bar 16 high on top, the top row 32 high (buttons
# 48.25 wide with gaps of 5), the line under it with a gap above and below, rows 24 high + 5; recodoo: the Dual
# Stage | AI2 at once | Issues | Screenshots | Recording buttons (37.6 wide), then two sections 59 high + 5 (on) or one (off: SOLO
# AI), then a frame per project/branch pair, 30 high + 5, or 59 + 5 with the Branch box, which only a project with a
# repository has (2026-12-26; its rows 3 px in; with several pairs a remove button 16 wide at its right), the plus
# button 16 high + 5, and the name. The functions below take the pairs above as a string: r = with a repository, n = not.
M, P, G = 14, 8, 5
GRIP_Y = M + G + 8
TOP_Y = M + G + 16 + G + 16
ROWS_Y = M + G + 16 + G + 32 + G + G     # the first row under the top row's line
SEC = 59 + G
PAIR = {'n': 30 + G, 'r': SEC}
PAIRS_Y = ROWS_Y + 29 + 2 * SEC          # the first pair's frame (Dual Stage on)
PLUS = 16 + G
def top(i):
    return M + P + i * 53.25 + 24, TOP_Y


DUAL, AI2, ISSUES, SCREENSHOTS, RECORDING = range(5)


def toggle(i):
    return M + P + i * 42.6 + 19, ROWS_Y + 12


def project_y(above=''):
    return PAIRS_Y + sum(PAIR[p] for p in above) + 3 + 12


def branch_y(above=''):
    return project_y(above) + 29


def plus_y(pairs):
    return PAIRS_Y + sum(PAIR[p] for p in pairs) + 8


def wheel(x, y, steps):
    """The wheel over a place of the menu (steps > 0: down the list)."""
    h = menu()
    s = u.GetDpiForWindow(h) / 96
    l, t, _, _ = rect(h)
    lp = (((t + int(y * s)) & 0xFFFF) << 16) | ((l + int(x * s)) & 0xFFFF)
    for _ in range(abs(steps)):
        u.PostMessageW(h, 0x020A, ((-120 if steps > 0 else 120) & 0xFFFF) << 16, lp)
        time.sleep(0.15)


def until(cond, what, secs=10):
    t0 = time.time()
    while not cond():
        assert time.time() - t0 < secs, what
        time.sleep(0.2)


def height():
    l, t, r, b = rect(menu())
    return b - t


# The button for the recodoos that wait for AI2, under the row with the time and the microphone, and its list above it
WAIT_Y = PAIRS_Y + PAIR['n'] + PLUS + 2 * 29 + 12


def wait_button(row, rows, which):
    """The copy or the run button of a row of the list (the newest recodoo is row 0)."""
    return M + P + {'copy': 161, 'run': 189}[which], WAIT_Y - 12 - 2 - (rows * 32 + 6) + 3 + row * 32 + 16


def recodoo(base, n, project, name, ai2='waits'):
    folder = base / f'{project}__{name}'
    folder.mkdir(parents=True, exist_ok=True)
    (folder / f'recodoo-{n:05}.md').write_text('# A test', encoding='utf-8')
    (folder / '_.recodoo').write_text(json.dumps({
        'umodo': 'recodoo/1', 'id': f'recodoo-{n:05}', 'title': f'The test {n}', 'from': '2026-12-26T09:12:03Z', 'task': f'recodoo-{n:05}.md',
        'places': [{'title': project}], 'mindoo:ai2': ai2, 'mindoo:created': '2026-12-27T21:00:00Z'}), encoding='utf-8')
    return folder


def clipboard(text=None):
    """The clipboard's text (None: something else is on it), or puts one there."""
    import win32clipboard as c
    c.OpenClipboard()
    try:
        if text is not None:
            c.EmptyClipboard()
            c.SetClipboardText(text, 13)
        return c.GetClipboardData(13) if c.IsClipboardFormatAvailable(13) else None
    finally:
        c.CloseClipboard()


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    base = OUT / 'recodoos'
    shutil.rmtree(base, ignore_errors=True)
    base.mkdir()
    # the projects and repositories: settings of the test's own (UMOD-General has no repository, UMOD-Drawdoo has)
    own = OUT / 'settings.json'
    own.write_text(json.dumps({'umodo': 'settings/1', 'of': 'mindoo', 'set': {
        'projects': [{'project': p} for p in ('UMOD-General', 'UMOD-Drawdoo', 'META')],
        'repositories': [{'repository': 'BigHead-Himself/Umodo-Drawdoo', 'project': 'UMOD-Drawdoo', 'folder': 'C:/WORKSPACE/UMOD/apps/drawdoo'}],
    }}), encoding='utf-8')
    p = subprocess.Popen([str(EXE), '--test'], env=dict(os.environ, MINDOO_SETTINGS=str(own), MINDOO_SET_RECODOO_FOLDER=base.as_posix()))
    PID[0] = p.pid
    state = ROOT / 'state-test' / 'menu.json'
    state.unlink(missing_ok=True)           # Dual Stage starts as it comes (on)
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
        click(*toggle(DUAL))                    # Dual Stage: off (SOLO AI)
        shot('2b-recodoo-single')
        h_single = height()
        assert h_tidy < h_single < h_dual, f'heights tidydoo {h_tidy} < single {h_single} < dual {h_dual}'
        assert '"dual":false' in state.read_text().replace(' ', ''), 'Dual Stage off kept in menu.json'
        click(*toggle(AI2))                  # dim without Dual Stage
        assert '"ai2":true' not in state.read_text().replace(' ', ''), 'AI2 at once stays off without Dual Stage'
        click(*toggle(DUAL))                    # on again
        assert height() == h_dual, 'Dual Stage on again'
        click(*toggle(AI2))
        assert '"ai2":true' in state.read_text().replace(' ', ''), 'AI2 at once kept in menu.json'
        shot('2c-ai2-at-once')
        click(*toggle(AI2))
        assert '"ai2":false' in state.read_text().replace(' ', ''), 'AI2 at once off again'
        click(110, GRIP_Y)                   # a click on the grip: nothing changes
        assert height() == h_dual and u.IsWindowVisible(menu()), 'the grip does nothing on a click'
        # the project box: after the buttons' row and the two sections
        y_proj = project_y()
        click(110, y_proj)
        shot('3-project-list')
        click(110, y_proj + 24 + 20 * 1 + 3)   # the second item (UMOD-General: no GitHub repository)
        shot('4-project-chosen')
        assert height() == h_dual, 'AUTO and a project without a repository: no Branch box'
        # Issues starts off (github/issues); UMOD-General has no GitHub repository: a click changes nothing
        click(*toggle(ISSUES))
        time.sleep(0.3)
        assert '"issues":false' in state.read_text().replace(' ', ''), 'Issues stays off without a repository'
        click(*toggle(SCREENSHOTS))                    # Screenshots: only with Issues on
        time.sleep(0.3)
        assert '"screenshots":false' in state.read_text().replace(' ', ''), 'Screenshots stays off without Issues'
        click(110, y_proj)                   # the project list again: UMOD-Drawdoo (the third item)
        click(110, y_proj + 24 + 20 * 2 + 3)
        time.sleep(0.2)
        s = u.GetDpiForWindow(menu()) / 96
        tall = lambda pairs: h_dual + (sum(PAIR[p] for p in pairs) - PAIR['n']) * s     # the height with these pairs
        fits = lambda pairs: abs(height() - tall(pairs)) <= 2
        assert fits('r'), f'the Branch box comes with a repository: {h_dual} -> {height()}'
        click(*toggle(ISSUES))                    # Issues on (UMOD-Drawdoo has a repository)
        time.sleep(0.3)
        assert '"issues":true' in state.read_text().replace(' ', ''), 'Issues on kept in menu.json'
        click(*toggle(SCREENSHOTS))                    # Screenshots on
        time.sleep(0.3)
        assert '"screenshots":true' in state.read_text().replace(' ', ''), 'Screenshots on kept in menu.json'
        shot('4b-issues-screenshots-on')
        y_branch = branch_y()
        click(110, y_branch)                 # the Branch list (read in the background: open it again once read)
        time.sleep(2.5)
        click(110, y_branch)
        click(110, y_branch)
        time.sleep(0.5)
        shot('4c-branch-list')
        click(110, y_branch + 24 + 20 * 2 + 3)   # the third entry: the branch checked out
        shot('4d-branch-chosen')
        # The plus button: a second pair, its project chosen (META, no repository), a third, and that one taken out
        click(110, plus_y('r'))
        time.sleep(0.2)
        assert fits('rn'), f'one pair more: {h_dual} -> {height()}'
        click(110, project_y('r'))
        shot('4e-second-project-list')
        click(110, project_y('r') + 24 + 20 * 3 + 3)   # the fourth item (META)
        assert fits('rn'), 'no Branch box for META'
        # The wheel over the second pair's project: back to UMOD-Drawdoo, then to UMOD-General
        wheel(110, project_y('r'), -1)
        time.sleep(0.2)
        shot('4e2-second-project-by-wheel')
        assert fits('rr'), 'the wheel to UMOD-Drawdoo brings the Branch box'
        wheel(110, project_y('r'), -1)
        time.sleep(0.2)
        assert fits('rn'), 'the wheel to UMOD-General takes it away'
        click(110, plus_y('rn'))
        time.sleep(0.2)
        assert fits('rnn'), 'a third pair'
        shot('4f-three-pairs')
        click(M + P + 208 - 3 - 8, project_y('rn') + 2)    # its remove button
        time.sleep(0.2)
        assert fits('rn'), 'two pairs again'
        shot('4g-two-pairs')
        pairs = 'rn'
        for _ in range(8):                   # never more than six
            click(110, plus_y(pairs))
            pairs = (pairs + 'n')[:6]
        assert fits('rnnnnn'), 'six pairs at most'
        shot('4h-six-pairs')
        for i in range(5, 0, -1):
            click(M + P + 208 - 3 - 8, project_y('rnnnn'[:i]) + 2)
        time.sleep(0.2)
        assert fits('r'), 'one pair again'
        shot('4i-one-pair-again')
        click(110, y_proj)                   # AUTO again: the Branch box goes
        click(110, y_proj + 24 + 3)
        time.sleep(0.2)
        assert height() == h_dual, 'no Branch box for AUTO'
        # Recodoos that wait for AI2: no button without one; it comes and goes while the menu is open
        s = u.GetDpiForWindow(menu()) / 96
        taller = lambda: abs(height() - h_dual - 29 * s) <= 2
        recodoo(base, 3, 'META', 'done-already', 'started')
        a, b = recodoo(base, 11, 'UMOD-Core', 'tiling-demo-plus-bullets'), recodoo(base, 12, 'META', 'notes')
        until(taller, 'the button comes with the first recodoos that wait')
        shot('4j-two-wait')
        click(110, WAIT_Y)
        shot('4k-their-list')
        before = clipboard()
        if before is None:
            print('SKIPPED: copying (the clipboard holds something else than text)')
        else:
            click(*wait_button(1, 2, 'copy'))
            got = clipboard()
            clipboard(before)
            assert got == 'recodoo-UMOD-Core__tiling-demo-plus-bullets', f'copied: {got}'
        shot('4l-copied')
        assert taller(), 'copying does not take it out of the list'
        recodoo(base, 12, 'META', 'notes', 'taken')
        time.sleep(6)
        shot('4m-one-waits')
        assert taller(), 'the other one still waits'
        shutil.rmtree(a)
        until(lambda: height() == h_dual, 'the button goes with the last one')
        shot('4n-none-waits')
        click(*top(3))                       # the eye: reduced
        shot('5-widget')
        l, t, r, b = rect(menu())
        click(22, 22, right=True)            # right-click: full again
        shot('6-full-again')
        assert rect(menu())[2] - rect(menu())[0] > 100, 'full menu again'
        # Quit (the left bottom button while nothing records): y = bottom row centre
        y_btn = PAIRS_Y + PAIR['n'] + PLUS + 2 * 29 + 16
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
