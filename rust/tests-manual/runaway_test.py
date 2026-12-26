r"""Manual test: no recording runs on once Mindoo is gone (2026-12-23: 2 h 43 min of screen recorded unseen).
1 the capture process killed while it records, 2 killed while it still starts, 3 its owner (the daemon) gone: every
ffmpeg must end within seconds, and in 3 the capture ends as at a stop, its files merged and readable.
C:\Anaconda\envs\py312\python.exe runaway_test.py [mindoo.exe] [--only=1]   (~20 s; its folders are deleted)
"""
import ctypes
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from session_files import recodoo  # noqa: E402

ARGS = [a for a in sys.argv[1:] if not a.startswith('--')]
ONLY = next((a.split('=')[1] for a in sys.argv[1:] if a.startswith('--only=')), '123')
EXE = Path(ARGS[0]) if ARGS else Path(__file__).resolve().parents[1] / 'target' / 'debug' / 'mindoo.exe'
FFPROBE = r'F:\SOFTWARE\FFMPEG\bin\ffprobe.exe'
k = ctypes.windll.kernel32


def ffmpegs(parent):
    """The ffmpegs this capture process started."""
    q = "Get-CimInstance Win32_Process -Filter \"Name='ffmpeg.exe'\" | ForEach-Object { \"$($_.ProcessId) $($_.ParentProcessId)\" }"
    out = subprocess.run(['powershell', '-NoProfile', '-Command', q], capture_output=True, text=True).stdout
    return [int(l.split()[0]) for l in out.splitlines() if l.split() and int(l.split()[1]) == parent]


def alive(pid):
    h = k.OpenProcess(0x100000, 0, pid)
    if not h:
        return False
    r = k.WaitForSingleObject(h, 0)
    k.CloseHandle(h)
    return r != 0


def until(cond, secs):
    t0 = time.time()
    while time.time() - t0 < secs:
        if cond():
            return round(time.time() - t0, 1)
        time.sleep(0.1)
    return None


def case(n):
    d = Path(tempfile.mkdtemp(prefix='mindoo-runaway-'))
    env = {a: b for a, b in os.environ.items() if a != 'MINDOO_OWNER'}
    owner = None
    if n == 3:
        owner = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(60)'])
        env['MINDOO_OWNER'] = str(owner.pid)
    cap = subprocess.Popen([str(EXE), 'capture', str(d)], env=env)
    pids = []
    try:
        if n == 2:
            until(lambda: (d / 'voice.log').exists() or (d / 'screen.log').exists(), 15)
        else:
            until(lambda: 'segment 1' in (d / 'capture.log').read_text('utf-8') if (d / 'capture.log').exists() else False, 20)
            time.sleep(1.5)
        pids = ffmpegs(cap.pid)
        (owner or cap).kill()
        took = until(lambda: not any(alive(p) for p in pids), 6)
        ok = bool(pids) and took is not None
        print(f'{n}: {len(pids)} ffmpeg, ended after {took} s' if took is not None else f'{n}: {len(pids)} ffmpeg, STILL RECORDING after 6 s')
        if n == 3:
            ended = until(lambda: cap.poll() is not None, 15)
            info = recodoo(d, 'capture.recodoo')
            r = subprocess.run([FFPROBE, '-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', str(d / 'screen.mkv')], capture_output=True, text=True)
            print('   capture ended after', ended, 's; running:', info['mindoo:running'], '; screen.mkv', r.stdout.strip(), 's')
            print('   ' + (d / 'capture.log').read_text('utf-8').strip().replace('\n', '\n   '))
            ok &= ended is not None and info['mindoo:running'] is False and info['to'] and float(r.stdout.strip() or 0) > 1
        return ok
    finally:
        for p in [owner, cap]:
            if p and p.poll() is None:
                p.kill()
        for p in pids:
            if alive(p):
                subprocess.run(['taskkill', '/F', '/PID', str(p)], capture_output=True)
        time.sleep(0.5)
        shutil.rmtree(d, ignore_errors=True)


res = [case(int(n)) for n in ONLY]
print('PASS' if all(res) else 'FAIL')
