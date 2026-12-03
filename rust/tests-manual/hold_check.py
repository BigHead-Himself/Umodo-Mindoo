r"""Checks that `mindoo hold` really holds Space in a hidden chat: starts a tidydoo in a --test daemon and reads the
chat's console screen while it records (voice mode shows that it listens), then cancels.
C:\Anaconda\envs\py312\python.exe hold_check.py
"""
import ctypes, ctypes.wintypes as W, subprocess, sys, time
import os
from pathlib import Path
import psutil
# The installed Mindoo (install.ps1; MINDOO_ROOT overrides it). Until 2026-12-03: C:\Users\Anon\speech2text-claude.
ROOT = Path(os.environ.get('MINDOO_ROOT') or Path(os.environ['LOCALAPPDATA'], 'Umodo', 'Mindoo'))
RUST = Path(__file__).resolve().parents[1]  # apps\mindoo\rust in the Umodo repository: the builds
STATE = ROOT / 'state-test'
EXE = RUST / 'target' / 'debug' / 'mindoo.exe'
u = ctypes.windll.user32
u.FindWindowW.restype = ctypes.c_void_p
u.FindWindowW.argtypes = [ctypes.c_wchar_p, ctypes.c_void_p]
u.PostMessageW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_size_t, ctypes.c_ssize_t]
def post(c): u.PostMessageW(u.FindWindowW('S2T_Daemon_Test', None), 0x8531, c, 0)
def fields(p):
    try: return dict(l.split('=', 1) for l in p.read_text(encoding='utf-8').splitlines() if '=' in l)
    except OSError: return {}
def screen(claude_pid):
    out = subprocess.run([sys.executable, str(Path(__file__).with_name('read_screen.py')), str(claude_pid)], capture_output=True, text=True, encoding='utf-8')
    return out.stdout
p = subprocess.Popen([str(EXE), '--test'])
try:
    t0 = time.time()
    while time.time() - t0 < 90 and not any(fields(t).get('status') == 'ready' for t in STATE.glob('*.txt') if t.stem.isdigit()):
        time.sleep(0.3)
    time.sleep(1.6)
    post(11); time.sleep(0.2); post(18)
    time.sleep(3)
    cid = next(r.stem for r in STATE.glob('*.role') if not (STATE / f'{r.stem}.release').exists())
    pid = int(fields(STATE / f'{cid}.txt')['pid'])
    s = screen(pid)
    lines = [l for l in s.splitlines() if l.strip()]
    print('\n'.join(lines[-8:]))
    print('LISTENING' if any(w in s.lower() for w in ('listening', 'recording', 'speak')) else 'no voice indicator seen')
    post(2)
    time.sleep(2)
finally:
    post(9); time.sleep(1)
    if p.poll() is None: p.kill()
    for t in STATE.glob('*.tab'):
        pid = fields(t).get('conhost')
        if pid: subprocess.run(['taskkill', '/T', '/F', '/PID', pid], capture_output=True)
