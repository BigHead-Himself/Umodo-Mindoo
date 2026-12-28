r"""Manual test of a recodoo session in a --test daemon (phase 4: the Rust session with the capture and processing
processes): start (13 + 18), the voice chat records (a transcript handed in through .submit), pause and continue
(19), send (16); then the session folder: _.recodoo (pauses, choices), voice\, the processing (--no-ai1 in a
test instance). The raw folder it makes is deleted at the end (it holds a screen recording and key presses).
C:\Anaconda\envs\py312\python.exe recodoo_test.py [mindoo.exe] [--keep]   (--keep: the folders stay, to look at)
"""
import os
import ctypes
import shutil
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from session_files import recodoo, said, track  # noqa: E402

# The installed Mindoo (install.ps1; MINDOO_ROOT overrides it). Until 2026-12-03: C:\Users\Anon\speech2text-claude.
ROOT = Path(os.environ.get('MINDOO_ROOT') or Path(os.environ['LOCALAPPDATA'], 'Umodo', 'Mindoo'))
RAW = Path(os.environ.get('MINDOO_SET_RECODOO_RAW_FOLDER') or r'O:\Mindoos\raw')  # where the processing moves the session
STAGING = Path(os.environ.get('MINDOO_SET_RECODOO_STAGING_FOLDER') or Path(os.environ['LOCALAPPDATA'], 'Mindoo', 'raw'))  # where it records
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
    before = set(STAGING.glob('*')) if STAGING.exists() else set()
    t_start = time.strftime('%Y-%m-%d %H:%M:%S')
    p = subprocess.Popen([str(EXE), '--test'])
    ok = True
    sess = None
    try:
        wait(lambda: u.FindWindowW('S2T_Daemon_Test', None), 10, 'daemon')
        wait(lambda: any(fields(t).get('status') == 'ready' for t in STATE.glob('*.txt') if t.stem.isdigit()), 90, 'ready chat')
        time.sleep(1.6)
        post(13)
        time.sleep(0.2)
        post(18)
        sess = wait(lambda: next((d for d in STAGING.glob('*') if d not in before), None), 20, 'session folder')
        print('session', sess.name)
        a = wait(lambda: (voice_chats(sess.name) or [None])[0], 30, 'voice chunk 1')
        print('voice chunk 1 in', a)
        # CapsLock & Insert: the menu's AI2 at once button, there and back
        for on in (True, False):
            post(15)
            wait(lambda: recodoo(sess).get('mindoo:auto-ai2', False) is on, 5, f'AI2 at once {on} in the session')
        print('AI2 at once: on and off again')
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
        wait(lambda: str(recodoo(raw).get('mindoo:status', '')).startswith(('processed', 'ai1')), 150, f'processing moved the session to {RAW} and finished')
        info = recodoo(raw)
        print('_.recodoo:', info)
        print('voice files:', sorted(x.name for x in (raw / 'voice').iterdir()))
        ok &= len(info.get('pauses') or []) == 1 and len(info['pauses'][0]) == 2
        ok &= [a.get('does') for a in info.get('ai', [])] == ['write the task', 'do the task']
        cap = recodoo(raw, 'capture.recodoo')
        print('capture.recodoo:', cap)
        print('raw files:', sorted(x.name for x in raw.iterdir()))
        ok &= len(cap.get('mindoo:segments') or []) == 2 and [m['file'] for m in cap['media']] == ['screen.mkv', 'voice.flac']
        ok &= not any((raw / f).exists() for f in ('screen-1.mkv', 'screen-2.mkv', 'voice-1.flac', 'voice-2.flac'))
        # The voice: two chats that took turns, their texts as they grew, and both sentences in the transcript.
        chunks = said(raw / 'voice', 'chunks')
        print('voice/chunks.tcore:', chunks)
        ok &= [c['event'] for c in chunks if c['chunk'] == 1] == ['began', 'ended'] and {c['chunk'] for c in chunks} == {1, 2}
        ok &= any('final' in v for v in said(raw / 'voice', a))
        text = ' '.join(r['text'] for r in said(raw, 'transcript'))
        print('transcript.tcore:', text)
        ok &= 'recodoo pause' in text and 'second chunk' in text
        ok &= bool(track(raw, 'mouse')) and bool(track(raw, 'windows')) and bool(track(raw, 'git')) and (raw / 'timeline.md').exists()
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
