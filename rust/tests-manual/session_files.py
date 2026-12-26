"""Reads the files of a session for the manual tests (formats/recodoo.md, track.md and kinds.md in Umodo-Core)."""
import json
from pathlib import Path


def recodoo(folder, name='_.recodoo'):
    """What the file says, or {} while there is none."""
    try:
        return json.loads((Path(folder) / name).read_text(encoding='utf-8'))
    except (OSError, ValueError):
        return {}


def track(folder, name):
    """The records of a track: (microseconds since 1970, what it says). Without its first line, which is about the track."""
    p = Path(folder) / f'{name}.tcore'
    lines = p.read_text(encoding='utf-8').splitlines() if p.exists() else []
    if lines:
        assert json.loads(lines[0])['umodo'] == 'track/1', f'{p} begins with {lines[0][:80]}'
    return [(r['t'], r['v']) for r in map(json.loads, lines[1:])]


def said(folder, name):
    return [v for _, v in track(folder, name)]
