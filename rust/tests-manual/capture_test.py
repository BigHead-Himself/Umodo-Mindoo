"""The Rust capture on its own (no daemon): mindoo.exe capture <folder> for ~16 s with a pause in the middle.

Puts a text and then a small picture on the clipboard (the clipboard is put back as it was, every format), pauses
(the pause file) for 4 s, continues, stops (the stop file), then checks: capture.json (2 segments, not running),
the streams (pause / continue in input.jsonl, the clipboard records, mouse, windows), and that screen.mkv and
voice.flac were merged on the session clock (one file each, the pause a gap in the video and silence in the voice).

python capture_test.py [mindoo.exe] [folder]   (the folder is deleted first; default: %TEMP%\\mindoo-capture-test)
"""
import json
import os
import shutil
import struct
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from dictation_test import save_clip, restore_clip  # noqa: E402

import win32clipboard as wc  # noqa: E402

# The installed Mindoo (install.ps1; MINDOO_ROOT overrides it). Until 2026-12-03: C:\Users\Anon\speech2text-claude.
ROOT = Path(os.environ.get('MINDOO_ROOT') or Path(os.environ['LOCALAPPDATA'], 'Umodo', 'Mindoo'))
RUST = Path(__file__).resolve().parents[1]  # apps\mindoo\rust in the Umodo repository: the builds
EXE = Path(sys.argv[1]) if len(sys.argv) > 1 else RUST / 'target' / 'debug' / 'mindoo.exe'
DIR = Path(sys.argv[2]) if len(sys.argv) > 2 else Path(os.environ['TEMP']) / 'mindoo-capture-test'
FFPROBE = r'F:\SOFTWARE\FFMPEG\bin\ffprobe.exe'


def jsonl(name):
    p = DIR / f'{name}.jsonl'
    return [json.loads(x) for x in p.read_text(encoding='utf-8').splitlines() if x.strip()] if p.exists() else []


def duration(p):
    r = subprocess.run([FFPROBE, '-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', str(p)],
                       capture_output=True, text=True)
    try:
        return float(r.stdout.strip())
    except ValueError:
        return 0.0


def frame_times(p):
    r = subprocess.run([FFPROBE, '-v', 'error', '-select_streams', 'v', '-show_entries', 'frame=pts_time', '-of', 'csv=p=0',
                        str(p)], capture_output=True, text=True)
    return [float(x) for x in r.stdout.split() if x.strip()]


def set_clip(fmt, data):
    for _ in range(40):
        try:
            wc.OpenClipboard(0)
            break
        except Exception:
            time.sleep(0.05)
    try:
        wc.EmptyClipboard()
        wc.SetClipboardData(fmt, data)
    finally:
        wc.CloseClipboard()


def dib(w=4, h=3):
    head = struct.pack('<IiiHHIIiiII', 40, w, h, 1, 32, 0, w * h * 4, 2835, 2835, 0, 0)
    return head + bytes([30, 160, 250, 255] * (w * h))


def main():
    shutil.rmtree(DIR, ignore_errors=True)
    DIR.mkdir(parents=True)
    saved = save_clip()
    fails = []
    t0 = time.time()
    p = subprocess.Popen([str(EXE), 'capture', str(DIR)], creationflags=0x08000000)
    try:
        time.sleep(4)
        set_clip(wc.CF_UNICODETEXT, 'mindoo capture test 123')
        time.sleep(0.6)
        set_clip(wc.CF_DIB, dib())
        time.sleep(1.4)
        (DIR / 'pause').write_text('pause')
        pause_at = time.time()
        time.sleep(4)
        cj = json.loads((DIR / 'capture.json').read_text(encoding='utf-8'))
        if not cj['segments'] or cj['segments'][0].get('ended') is None:
            fails.append('segment 1 not ended during the pause')
        (DIR / 'pause').unlink()
        cont_at = time.time()
        time.sleep(6)
        (DIR / 'stop').write_text('stop')
        p.wait(90)
    finally:
        restore_clip(saved)
        print('clipboard restored')
        if p.poll() is None:
            p.kill()
            fails.append('capture did not end')
    cj = json.loads((DIR / 'capture.json').read_text(encoding='utf-8'))
    print('capture.json:', json.dumps({k: cj[k] for k in ('running', 'screen', 'voice', 'counts', 'errors', 'pauses')}, indent=1))
    for s in cj['segments']:
        print('segment', s)
    if cj['running']:
        fails.append('capture.json still running')
    if len(cj['segments']) != 2:
        fails.append(f'{len(cj["segments"])} segments, wanted 2')
    inp = jsonl('input')
    evs = [r['ev'] for r in inp]
    if 'pause' not in evs or 'continue' not in evs:
        fails.append('no pause / continue in input.jsonl')
    clip = jsonl('clipboard')
    print('clipboard.jsonl:', clip)
    if not any(r.get('text') == 'mindoo capture test 123' for r in clip):
        fails.append('the copied text is not in clipboard.jsonl')
    img = [r for r in clip if r.get('image')]
    if not img or not (DIR / img[0]['image']).exists() or img[0].get('size') != [4, 3]:
        fails.append('the copied picture is not saved (or the wrong size)')
    if not jsonl('mouse'):
        fails.append('mouse.jsonl empty')
    win = jsonl('windows')
    if not any(r.get('ev') == 'list' for r in win) or not any('hwnd' in r and 'class' in r for r in win):
        fails.append('windows.jsonl lacks the window in front or the list')
    # after the continue, the window in front is written again
    pause_t = next((r['t'] for r in inp if r['ev'] == 'continue'), None)
    if pause_t is not None and not any('class' in r and r['t'] >= pause_t for r in win):
        fails.append('the window in front was not written again after continue')
    files = sorted(x.name for x in DIR.iterdir())
    print('files:', files)
    for f in ('screen-1.mkv', 'screen-2.mkv', 'voice-1.flac', 'voice-2.flac'):
        if f in files:
            fails.append(f'{f} left (merge failed?)')
    vs, s2 = cj['segments'][0].get('video_start'), cj['segments'][1].get('video_start') if len(cj['segments']) > 1 else None
    if (DIR / 'screen.mkv').exists() and vs and s2:
        ft = frame_times(DIR / 'screen.mkv')
        gaps = [(a, b) for a, b in zip(ft, ft[1:]) if b - a > 1.0]
        print(f'screen.mkv: {duration(DIR / "screen.mkv"):.2f} s, {len(ft)} frames, gaps {gaps}; segment 2 starts at {s2 - vs:.2f} s')
        if len(gaps) != 1 or abs(gaps[0][1] - (s2 - vs)) > 0.15:
            fails.append('the video has no single gap where segment 2 starts')
    else:
        fails.append('no screen.mkv or no video starts')
    a1, a2 = cj['segments'][0].get('voice_start'), cj['segments'][1].get('voice_start') if len(cj['segments']) > 1 else None
    if (DIR / 'voice.flac').exists() and a1 and a2:
        d = duration(DIR / 'voice.flac')
        print(f'voice.flac: {d:.2f} s; segment 2 starts at {a2 - a1:.2f} s; session {time.time() - t0:.1f} s; '
              f'paused {cont_at - pause_at:.1f} s')
        if d < (a2 - a1) + 3:
            fails.append('voice.flac too short')
    elif cj['voice'].get('mic'):
        fails.append('no voice.flac or no voice starts')
    print('FAIL: ' + '; '.join(fails) if fails else 'PASS')
    return 1 if fails else 0


if __name__ == '__main__':
    sys.exit(main())
