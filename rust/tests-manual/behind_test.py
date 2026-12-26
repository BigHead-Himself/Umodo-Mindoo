r"""Manual test (2026-12-25): what the capture says of the programs behind Drawdoo's pictures, and the clipboard keys on a
snip. About 25 s on the real screen, so it waits until nobody has touched the computer for 30 s (--idle=<s>; gives up
after --wait=<s>, 600), and stops when it can't have the front. It moves the pointer and shows a small window, then a
picture of the whole screen for some seconds.

A Drawdoo of its own (--test: its hooks take only marked input; its own folders) beside the user's, a small window with a
button and a text field, `mindoo capture` on a temporary folder:
1 a snip over the window: behind.tcore has the window, the button and the text; an image is on the clipboard;
2 a click on the snip where the button is: "sticky", and what was behind it (the button is not pressed);
3 Ctrl+V with the pointer on the snip reaches the window's text field, no letter typed;
4 CapsLock & D's picture of the whole screen: the windows behind it, the click on it with the button behind it, the
  clipboard as it was; 5 it goes: a record that nothing is covered; 6 timeline.md and behind.md (mindoo process
  --no-ai1, without Whisper, nothing moved).
The clipboard and the pointer are put back, the folders (a screen recording, the microphone) deleted (--keep: not).
C:\Anaconda\envs\py312\python.exe behind_test.py <drawdoo.exe> [mindoo.exe]
"""
import ctypes
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from ctypes import wintypes
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from dictation_test import restore_clip, save_clip  # noqa: E402
from session_files import said, track  # noqa: E402

import win32clipboard as wc  # noqa: E402

ARGS = [a for a in sys.argv[1:] if not a.startswith('--')]
OPTS = dict((a[2:].split('=', 1) + [''])[:2] for a in sys.argv[1:] if a.startswith('--'))
RUST = Path(__file__).resolve().parents[1]
DRAWDOO = Path(ARGS[0])
MINDOO = Path(ARGS[1]) if len(ARGS) > 1 else RUST / 'target' / 'debug' / 'mindoo.exe'
MARK = 0x0D0DD00D
u = ctypes.windll.user32
u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
u.FindWindowExW.restype = u.GetForegroundWindow.restype = ctypes.c_void_p
u.FindWindowExW.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_wchar_p, ctypes.c_wchar_p]
u.GetWindowThreadProcessId.argtypes = [ctypes.c_void_p, ctypes.POINTER(wintypes.DWORD)]
u.SendMessageW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_size_t, ctypes.c_ssize_t]
u.SetForegroundWindow.argtypes = [ctypes.c_void_p]


class MI(ctypes.Structure):
    _fields_ = [('dx', ctypes.c_long), ('dy', ctypes.c_long), ('data', wintypes.DWORD), ('flags', wintypes.DWORD), ('time', wintypes.DWORD),
                ('extra', ctypes.c_size_t)]


class KI(ctypes.Structure):
    _fields_ = [('vk', wintypes.WORD), ('scan', wintypes.WORD), ('flags', wintypes.DWORD), ('time', wintypes.DWORD), ('extra', ctypes.c_size_t)]


class IU(ctypes.Union):
    _fields_ = [('mi', MI), ('ki', KI)]


class INPUT(ctypes.Structure):
    _fields_ = [('type', wintypes.DWORD), ('u', IU)]


class LII(ctypes.Structure):
    _fields_ = [('size', ctypes.c_uint), ('time', wintypes.DWORD)]


def send(i):
    u.SendInput(1, ctypes.byref(i), ctypes.sizeof(INPUT))
    time.sleep(0.02)


def move(x, y, mark=MARK):
    w, h, l, t = (u.GetSystemMetrics(k) for k in (78, 79, 76, 77))
    send(INPUT(0, IU(mi=MI(round((x - l) * 65535 / (w - 1)), round((y - t) * 65535 / (h - 1)), 0, 0xC001, 0, mark))))


def click(mark=MARK):
    send(INPUT(0, IU(mi=MI(0, 0, 0, 2, 0, mark))))
    send(INPUT(0, IU(mi=MI(0, 0, 0, 4, 0, mark))))


def key(vk, down):
    send(INPUT(1, IU(ki=KI(vk, u.MapVirtualKeyW(vk, 0), 0 if down else 2, 0, MARK))))


def idle():
    l = LII(8, 0)
    u.GetLastInputInfo(ctypes.byref(l))
    return ((ctypes.windll.kernel32.GetTickCount() - l.time) & 0xFFFFFFFF) / 1000


def window_of(pid, cls):
    h, p = None, wintypes.DWORD()
    while True:
        h = u.FindWindowExW(None, h, cls, None)
        if not h:
            return None
        u.GetWindowThreadProcessId(h, ctypes.byref(p))
        if p.value == pid:
            return h


def wait(cond, secs, what):
    end = time.time() + secs
    while time.time() < end:
        r = cond()
        if r:
            return r
        time.sleep(0.1)
    raise TimeoutError(what)


FORM = r'''
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$log = $env:FORM_LOG
$f = New-Object Windows.Forms.Form -Property @{Text='Behind test window'; StartPosition='Manual'; Location='500,250'; Size='620,420'; TopMost=$true}
$b = New-Object Windows.Forms.Button -Property @{Text='Send the report'; Location='60,60'; Size='180,50'; Name='sendButton'}
$t = New-Object Windows.Forms.TextBox -Property @{Text='quarterly numbers'; Location='60,160'; Size='300,30'; Name='subject'}
$b.Add_Click({ Add-Content $log 'button' })
$t.Add_KeyDown({ param($s,$e) if ($e.KeyCode -eq 'V') { Add-Content $log ("V ctrl=" + $e.Control + " image=" + [Windows.Forms.Clipboard]::ContainsImage()) } })
$f.Controls.AddRange(@($b,$t))
$f.Add_Shown({ $f.Activate(); $t.Focus(); $r = $b.RectangleToScreen($b.ClientRectangle); $q = $t.RectangleToScreen($t.ClientRectangle)
  Add-Content $log ("at " + ($r.X+90) + " " + ($r.Y+25) + " " + ($q.X+280) + " " + ($q.Y+10)) })
$k = New-Object Windows.Forms.Timer -Property @{Interval=60000}; $k.Add_Tick({ $f.Close() }); $k.Start()
[Windows.Forms.Application]::Run($f)
'''
OK = True


def check(what, ok, more=''):
    global OK
    OK &= bool(ok)
    print('ok  ' if ok else 'FAIL', what, more, flush=True)


end = time.time() + float(OPTS.get('wait') or 600)
while idle() < float(OPTS.get('idle') or 30):
    if time.time() > end:
        print('NOT RUN: the computer was in use')
        sys.exit(3)
    time.sleep(1)
root = Path(tempfile.mkdtemp(prefix='mindoo-behind-'))
ses, app, log = root / 'session', root / 'app', root / 'form.txt'
ses.mkdir()
saved, procs = save_clip(), []
front, at = u.GetForegroundWindow(), wintypes.POINT()
u.GetCursorPos(ctypes.byref(at))


def lines(p=log):
    return p.read_text(encoding='utf-8-sig').splitlines() if p.exists() else []


def covered(what):
    return next((r for r in reversed(said(ses, 'behind')) if any(c['what'] == what for c in r['covers'])), None)


try:
    (root / 'form.ps1').write_text(FORM, encoding='utf-8-sig')
    form = subprocess.Popen(['pwsh', '-NoProfile', '-STA', '-File', str(root / 'form.ps1')], env=os.environ | {'FORM_LOG': str(log)}, creationflags=0x08000000)
    procs.append(form)
    dd = subprocess.Popen([str(DRAWDOO), '--test', '--dir', str(root / 'data'), '--app-dir', str(app)])
    procs.append(dd)
    hdd = wait(lambda: window_of(dd.pid, 'Drawdoo'), 10, 'the test Drawdoo')
    env = os.environ | {'MINDOO_DRAWDOO_PID': str(dd.pid), 'MINDOO_DRAWDOO_DIR': str(app), 'S2T_STATE': str(root / 'state')}
    (root / 'state').mkdir()
    cap = subprocess.Popen([str(MINDOO), 'capture', str(ses)], env=env, creationflags=0x08000000)
    procs.append(cap)
    bx, by, tx, ty = map(int, wait(lambda: [l for l in lines() if l.startswith('at ')], 15, 'the window')[0].split()[1:])
    time.sleep(2)
    move(tx, ty, 0)
    click(0)  # the window in front, the text field with the keys
    time.sleep(0.4)
    # 1 the snip, over the button and the field
    move(bx - 130, by - 60)
    u.SendMessageW(hdd, 0x8541, 24, 0)
    u.SendMessageW(hdd, 0x8541, 25, 0)
    for k in range(1, 6):
        move(bx - 130 + 90 * k, by - 60 + 45 * k)
    click()
    def view():
        """What Drawdoo shows now: the last record of its track draw.view."""
        files = sorted(app.rglob('draw.view/*.jsonl'))
        return json.loads(files[-1].read_text(encoding='utf-8').splitlines()[-1]).get('v') or {} if files else {}
    wait(lambda: view().get('covers'), 5, 'covers in the track draw.view')
    time.sleep(3.5)  # (the streams are written out once a second)
    # 2 a click on it, over the button; 3 Ctrl+V there
    move(bx, by)
    click()
    time.sleep(0.4)
    for vk, down in ((0xA2, 1), (0x56, 1), (0x56, 0), (0xA2, 0)):
        key(vk, down)
    time.sleep(0.6)
    wc.OpenClipboard(0)
    image, seq = wc.IsClipboardFormatAvailable(wc.CF_DIB), u.GetClipboardSequenceNumber()
    wc.CloseClipboard()
    r = covered('snip')
    w = next((w for w in (r or {}).get('windows', []) if w['title'] == 'Behind test window'), {})
    els = {e.get('name') or e.get('value') or e.get('text'): e for e in w.get('elements', [])}
    check('behind the snip: the window, its button and its text', 'Send the report' in els and any('quarterly numbers' in json.dumps(e) for e in els.values()),
          f"{r and r['ms']} ms, {len(els)} elements")
    check('the snip is on the clipboard', image)
    check('Ctrl+V on the snip reaches the program, with the image there', lines()[-1:] == ['V ctrl=True image=True'], str(lines()[1:]))
    # 4 CapsLock & D's picture of the screen
    u.SendMessageW(hdd, 0x8541, 23, 0)
    time.sleep(4)
    move(bx, by)
    click()
    time.sleep(1.5)
    r = covered('screen')
    names = [w['title'] for w in (r or {}).get('windows', [])]
    check("behind CapsLock & D's picture: the windows", 'Behind test window' in names, f"{r and r['ms']} ms, {len(names)} windows")
    check('it leaves the clipboard alone', u.GetClipboardSequenceNumber() == seq)
    check('the button was never pressed', 'button' not in lines())
    # 5 Drawdoo off and hidden: nothing covered
    u.SendMessageW(hdd, 0x8541, 6, 0)
    u.SendMessageW(hdd, 0x8541, 7, 0)
    time.sleep(1.2)
    (ses / 'stop').touch()
    cap.wait(20)
    b = said(ses, 'behind')
    check('a record when nothing covers any more', b and b[-1]['covers'] == [])
    inp = track(ses, 'input')
    downs = [(t, i) for t, i in inp if i['event'] == 'button-down']
    under = {t: i for t, i in inp if i['event'] == 'behind'}
    pins = [under.get(t, {}) for t, d in downs if d.get('sticky')]
    dds = [under.get(t, {}) for t, d in downs if d.get('drawing')]
    check('the click on the snip: the button behind it', any(p.get('element', {}).get('name') == 'Send the report' and p['cover']['what'] == 'snip' for p in pins))
    check("the click on the screen picture: the button behind it", any(p.get('element', {}).get('name') == 'Send the report' for p in dds))
    # 6 the processing
    (ses / 'words.tcore').write_text('{"umodo":"track/1","kind":"mindoo.word/1"}\n')
    (ses / '_.recodoo').write_text(json.dumps({'umodo': 'recodoo/1', 'id': 'behind-test', 'from': '1970-01-01T00:00:01Z', 'mindoo:raw': ses.as_posix()}))
    subprocess.run([str(MINDOO), 'process', str(ses), '--no-ai1'], env=env, timeout=60, creationflags=0x08000000)
    tl = (ses / 'timeline.md').read_text(encoding='utf-8').splitlines() if (ses / 'timeline.md').exists() else []
    md = (ses / 'behind.md').read_text(encoding='utf-8') if (ses / 'behind.md').exists() else ''
    check('timeline.md', any('🔎 behind the snip' in l and 'Behind test window' in l for l in tl) and any('click at' in l and 'behind it there: Button "Send the report"' in l for l in tl))
    check('behind.md', 'Button "Send the report"' in md and 'quarterly numbers' in md, f'{len(md)} characters')
    if '--keep' in sys.argv:
        print(root)
finally:
    for p in procs:
        if p.poll() is None:
            p.kill()
    restore_clip(saved)
    u.SetCursorPos(at.x, at.y)
    if front:
        u.SetForegroundWindow(front)
    if '--keep' not in sys.argv:
        time.sleep(0.5)
        shutil.rmtree(root, ignore_errors=True)
print('PASS' if OK else 'FAIL')
