"""Drawdoo, as recodoo sees it (C:\\WORKSPACE\\UMOD\\crates\\drawdoo, built 2026-11-29).

Drawdoo draws points, lines, arrows, rectangles, ellipses and free-hand lines over the screen (CapsLock & d on and
off, CapsLock & f hide / show, CapsLock & g a new file). While a recodoo session records, its drawing window is in
the screen recording (the editing marks are not), its keys never reach recodoo's raw input (its hooks swallow them),
and clicks while it is on are drawing gestures, not clicks on programs.

Its files (folder in its state.json, "dir"; O:\\Mindoos\\Drawdoos by default):
- <name>.json: the drawing now, each object with "derived" fields: looks_like, bbox, center, targets (the window and
  UI element under the shape's centre, an arrow's head, a line's ends and middle)
- <name>.ops.jsonl: every operation (t = Unix ms, the session clock's epoch): drew / moved / deleted-points ... with
  the objects before and after; "targets" lines say what an object points at
- events.jsonl: activated / deactivated / hidden / shown / peek / file, with the file open

- state(recording): its state bits now (1 on, 2 shown, 4 peeking, 8 has objects, 16 glitch pixels, 32 names,
  64 scribbles, 128 plain strokes shown for a recording); None when it isn't running. recording=True (the capture,
  five times a second) also tells it a recodoo records: for 2.5 s after each, everyone sees plain strokes, so the
  video never shows its artistic looks (F5 glitch pixels, F6 scribbles); the looks come back after.
- recording_ended(): the looks back at once (the capture, once the screen recorder has stopped)
- info(): its state.json
- for_session(start_ms, end_ms): the events and operations between two Unix times, and the files they touched
- describe(snapshot, until_ms, out): the drawing as it was at until_ms (drawdoo.exe --describe)
"""
from __future__ import annotations

import ctypes
import ctypes.wintypes as W
import json
import os
import subprocess
from pathlib import Path

APP_DIR = Path(os.environ.get('LOCALAPPDATA', r'C:\Users\Anon\AppData\Local')) / 'Umodo' / 'Drawdoo'
STATE_JSON = APP_DIR / 'state.json'
MSG_CMD = 0x8541
SMTO_ABORTIFHUNG = 0x0002

_user32 = ctypes.WinDLL('user32', use_last_error=True)
_user32.FindWindowW.argtypes = [W.LPCWSTR, W.LPCWSTR]
_user32.FindWindowW.restype = W.HWND
_user32.SendMessageTimeoutW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM, W.UINT, W.UINT, ctypes.POINTER(ctypes.c_size_t)]
_user32.SendMessageTimeoutW.restype = ctypes.c_ssize_t


# Drawdoo's state bits
ACTIVE, VISIBLE, PEEK, OBJECTS, GLITCH, NAMES, SCRIBBLES, PLAIN = 1, 2, 4, 8, 16, 32, 64, 128


def _send(cmd: int) -> int | None:
    h = _user32.FindWindowW('Drawdoo', None)
    if not h:
        return None
    res = ctypes.c_size_t(0)
    if not _user32.SendMessageTimeoutW(h, MSG_CMD, cmd, 0, SMTO_ABORTIFHUNG, 100, ctypes.byref(res)):
        return None
    return int(res.value)


def state(recording: bool = False) -> int | None:
    """Drawdoo's state bits (1 active, 2 visible, 4 peeking, 8 has objects, 16 glitch, 32 names, 64 scribbles,
    128 plain strokes shown for a recording), None when it isn't running or busy. recording=True: a recodoo records
    (command 20): plain strokes, no artistic look, for the next 2.5 s."""
    return _send(20 if recording else 10)


def recording_ended() -> None:
    """The recording is over (command 21): Drawdoo's artistic look, if one is on, comes back at once."""
    _send(21)


def wait_plain(timeout: float = 0.6) -> bool:
    """Before the screen recorder starts: tells Drawdoo a recodoo records and waits until it has drawn plain
    strokes (bit 128). True at once when it isn't running."""
    import time
    end = time.perf_counter() + timeout
    while True:
        bits = state(recording=True)
        if bits is None or bits & PLAIN:
            return True
        if time.perf_counter() >= end:
            return False
        time.sleep(0.03)


def info() -> dict:
    try:
        return json.loads(STATE_JSON.read_text(encoding='utf-8'))
    except (OSError, ValueError):
        return {}


def data_dir() -> Path | None:
    d = info().get('dir')
    if d and Path(d).is_dir():
        return Path(d)
    for p in (Path(r'O:\Mindoos\Drawdoos'), Path.home() / 'Documents' / 'Drawdoos'):
        if p.is_dir():
            return p
    return None


def exe() -> Path | None:
    for p in (info().get('exe'), APP_DIR / 'drawdoo.exe', Path(r'C:\WORKSPACE\UMOD\target\release\drawdoo.exe'),
              Path(r'C:\WORKSPACE\UMOD\target\debug\drawdoo.exe')):
        if p and Path(p).is_file():
            return Path(p)
    return None


def _jsonl(path: Path) -> list:
    out = []
    try:
        with open(path, encoding='utf-8') as f:
            for line in f:
                line = line.strip()
                if line:
                    try:
                        out.append(json.loads(line))
                    except ValueError:
                        pass
    except OSError:
        pass
    return out


def for_session(start_ms: float, end_ms: float) -> dict:
    """{'dir', 'events': [...], 'ops': [{'file': name, ...op}], 'files': {name: {'snapshot', 'ops'}}} between two
    Unix times (ms)."""
    d = data_dir()
    out = {'dir': str(d) if d else None, 'events': [], 'ops': [], 'files': {}}
    if not d:
        return out
    evs = _jsonl(d / 'events.jsonl')
    out['events'] = [e for e in evs if start_ms - 2000 <= e.get('t', 0) <= end_ms + 2000]
    # Which drawing had the active point when the session began (selected before it started).
    prior = [e for e in evs if e.get('ev') == 'selection' and e.get('t', 0) < start_ms - 2000]
    if prior:
        out['events'].insert(0, dict(prior[-1], before=True))
    # Drawdoos live in idexes (folders with an idex.json) since 2026-12-01; older ones in the folder itself.
    folders = [d, d / '.deleted'] + sorted(p for p in d.iterdir() if p.is_dir() and (p / 'idex.json').exists())
    for folder in folders:
        for p in folder.glob('*.ops.jsonl'):
            try:
                if p.stat().st_mtime * 1000 < start_ms - 5000:
                    continue
            except OSError:
                continue
            name = p.name[:-len('.ops.jsonl')]
            hits = [op for op in _jsonl(p) if start_ms <= op.get('t', 0) <= end_ms]
            if hits:
                out['files'][name] = {'snapshot': str(folder / f'{name}.json'), 'ops': str(p)}
                out['ops'] += [dict(op, file=name) for op in hits]
    out['ops'].sort(key=lambda o: (o['t'], o.get('seq', 0)))
    return out


def describe(snapshot: Path, until_ms: float, out: Path) -> bool:
    """The drawing as it was at until_ms (later operations taken back), with what each object looked like and pointed
    at, written to `out` by drawdoo.exe --describe. Without the program: the snapshot as it is now."""
    x = exe()
    if x:
        try:
            r = subprocess.run([str(x), '--describe', str(snapshot), '--until', str(int(until_ms)), '--out', str(out)],
                               timeout=60, creationflags=0x08000000)
            if r.returncode == 0 and out.exists():
                return True
        except (OSError, subprocess.TimeoutExpired):
            pass
    try:
        out.write_bytes(Path(snapshot).read_bytes())
        return True
    except OSError:
        return False


def _xy(p) -> str:
    return f'({round(p[0])}, {round(p[1])})'


def target_words(targets: list | None) -> str:
    """'on "Fat" (slider) in "Blender" (blender.exe)' from an object's targets."""
    if not targets:
        return ''
    t = targets[0]
    for cand in targets:  # an arrow's head or a shape's centre first
        if cand.get('at') in ('head', 'centre', 'point'):
            t = cand
            break
    el, win = t.get('element') or {}, t.get('window') or {}
    parts = []
    name = (el.get('name') or (el.get('parent') or {}).get('name') or '').strip()
    if name or el.get('type'):
        parts.append(f'"{name[:80]}" ({el.get("type", "")})' if name else f'a {el.get("type")}')
    if win.get('title') or win.get('exe'):
        parts.append(f'in "{(win.get("title") or "")[:80]}" ({win.get("exe", "")})')
    return ' '.join(parts)


def shape_words(o: dict | None) -> str:
    """Where an object is, from its points: a closed shape around its centre, an arrow to its head, a line between
    its ends, a point at itself."""
    if not o or not o.get('points'):
        return ''
    pts = [(p['x'], p['y']) for p in o['points']]
    xs, ys = [p[0] for p in pts], [p[1] for p in pts]
    if len(pts) == 1:
        return f'at {_xy(pts[0])}'
    if o.get('closed') and len(pts) >= 3:
        return f'around {_xy(((min(xs) + max(xs)) / 2, (min(ys) + max(ys)) / 2))}, {round(max(xs) - min(xs))} x {round(max(ys) - min(ys))}'
    if o.get('arrow'):
        return f'from {_xy(pts[0])} pointing at {_xy(pts[-1])}'
    return f'from {_xy(pts[0])} to {_xy(pts[-1])}'
