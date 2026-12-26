r"""Manual test of a recodoo session in a --test daemon (phase 4: the Rust session with the capture and processing
processes): start (13 + 18), the voice chat records (a transcript handed in through .submit), pause and continue
(19), send (16); then the session folder: session.json (pauses, choices), voice\, the processing (--no-ai1 in a
test instance). The raw folder it makes is deleted at the end (it holds a screen recording and key presses).
C:\Anaconda\envs\py312\python.exe recodoo_test.py [mindoo.exe] [--capture=rust|python] [--process=rust|python] [--keep]
(--capture / --process: the daemon's [recodoo] capture / process for this run only, through MINDOO_SET_*; --keep: the
folders stay, to look at)
"""
import os
import ctypes
import json
import shutil
import subprocess
import sys
import time
from pathlib import Path

# The installed Mindoo (install.ps1; MINDOO_ROOT overrides it). Until 2026-12-03: C:\Users\Anon\speech2text-claude.
ROOT = Path(os.environ.get('MINDOO_ROOT') or Path(os.environ['LOCALAPPDATA'], 'Umodo', 'Mindoo'))
RAW = Path(os.environ.get('MINDOO_SET_RECODOO_RAW_DIR') or r'O:\Mindoos\raw')  # where the processing moves the session
RUST = Path(__file__).resolve().parents[1]  # rust\ in the Umodo-Mindoo repository: the builds
STATE = ROOT / 'state-test'
ARGS = [a for a in sys.argv[1:] if not a.startswith('--')]
OPTS = dict((a[2:].split('=', 1) + [''])[:2] for a in sys.argv[1:] if a.startswith('--'))
EXE = Path(ARGS[0]) if ARGS else RUST / 'target' / 'debug' / 'mindoo.exe'
u = ctypes.windll.user32
u.FindWindowW.restype = ctypes.c_void_p
u.FindWindowW.argtypes = [ctypes.c_wchar_p, ctypes.c_void_p]
u.PostMessageW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_size_t, ctypes.c_ssize_t]


def post(cmd):
    u.PostMessageW(u.FindWindowW('S2T_Daemon_Test', None), 0x8531, cmd, 0)


def fields(p):
    try:
        return dict(l.split('=', 1) for l in p.read_text(encoding='utf-8').splitlines() if '=' in l)
    except OSError:
        return {}


def wait(cond, secs, what):
    t0 = time.time()
    while time.time() - t0 < secs:
        r = cond()
        if r:
            return r
        time.sleep(0.2)
    raise TimeoutError(what)


def voice_chats(session):
    out = []
    for p in STATE.glob('*.role'):
        r = fields(p)
        if r.get('role') == 'recodoo' and r.get('session', '').endswith(session):
            out.append((int(r.get('chunk', 0)), p.stem))
    return [c for _, c in sorted(out)]


def log_lines(since):
    return [l for l in (STATE / 'daemon.log').read_text(encoding='utf-8').splitlines() if l[:23] >= since]


def main():
    staging = Path(r'C:\Users\Anon\AppData\Local\Mindoo\raw')
    before = set(staging.glob('*')) if staging.exists() else set()
    t_start = time.strftime('%Y-%m-%d %H:%M:%S')
    env = dict(os.environ)
    for k in ('capture', 'process'):
        if OPTS.get(k):
            env[f'MINDOO_SET_RECODOO_{k.upper()}'] = OPTS[k]
    p = subprocess.Popen([str(EXE), '--test'], env=env)
    ok = True
    sess = None
    try:
        wait(lambda: u.FindWindowW('S2T_Daemon_Test', None), 10, 'daemon')
        wait(lambda: any(fields(t).get('status') == 'ready' for t in STATE.glob('*.txt') if t.stem.isdigit()), 90, 'ready chat')
        time.sleep(1.6)
        post(13)
        time.sleep(0.2)
        post(18)
        sess = wait(lambda: next((d for d in staging.glob('*') if d not in before), None), 20, 'session folder')
        print('session', sess.name)
        a = wait(lambda: (voice_chats(sess.name) or [None])[0], 30, 'voice chunk 1')
        print('voice chunk 1 in', a)
        (STATE / f'{a}.submit').write_text('this is a test of the recodoo pause, nothing to do', encoding='utf-8')
        time.sleep(3)
        post(19)  # pause
        wait(lambda: (sess / 'pause').exists(), 5, 'pause file')
        print('paused; pause file there')
        time.sleep(2)
        post(19)  # continue
        b = wait(lambda: next((c for c in voice_chats(sess.name) if c != a), None), 40, 'voice chunk 2')
        print('voice chunk 2 in', b, '; pause file gone:', not (sess / 'pause').exists())
        (STATE / f'{b}.submit').write_text('second chunk after the pause', encoding='utf-8')
        time.sleep(3)
        post(16)  # send
        raw = RAW / sess.name
        def moved():
            try:
                return str(json.loads((raw / 'session.json').read_text(encoding='utf-8')).get('status', '')).startswith(('processed', 'ai1'))
            except (OSError, ValueError):
                return False
        wait(moved, 150, f'processing moved the session to {RAW} and finished')
        info = json.loads((raw / 'session.json').read_text(encoding='utf-8'))
        print('session.json:', {k: info.get(k) for k in ('status', 'pauses', 'project', 'name', 'ai2_model', 'ai2_effort', 'paused_s', 'duration_s', 'daemon')})
        print('voice files:', sorted(x.name for x in (raw / 'voice').iterdir()))
        ok &= len(info.get('pauses') or []) == 1 and 'end' in info['pauses'][0]
        ok &= info.get('ai2_model') == 'opus'
        cap = json.loads((raw / 'capture.json').read_text(encoding='utf-8'))
        print('capture.json:', {k: cap.get(k) for k in ('capture', 'screen', 'voice', 'counts', 'errors', 'pauses')})
        print('segments:', cap.get('segments'))
        print('raw files:', sorted(x.name for x in raw.iterdir()))
        if OPTS.get('capture') == 'rust':
            ok &= cap.get('capture') == 'rust' and len(cap.get('segments') or []) == 2
            ok &= not any((raw / f).exists() for f in ('screen-1.mkv', 'screen-2.mkv', 'voice-1.flac', 'voice-2.flac'))
        if (raw / 'process.log').exists():
            print('process.log:', (raw / 'process.log').read_text(encoding='utf-8')[-1500:])
    except Exception as e:
        ok = False
        print('FAILED:', e)
    finally:
        post(9)
        time.sleep(1)
        if p.poll() is None:
            p.kill()
        for t in STATE.glob('*.tab'):
            pid = fields(t).get('conhost')
            if pid:
                subprocess.run(['taskkill', '/T', '/F', '/PID', pid], capture_output=True)
    print('\n'.join(log_lines(t_start)[-30:]))
    if sess is not None and 'keep' not in OPTS:
        for d in (sess, RAW / sess.name):
            if d.exists():
                shutil.rmtree(d, ignore_errors=True)
                print('deleted', d)
    print('PASS' if ok else 'FAIL')


main()
