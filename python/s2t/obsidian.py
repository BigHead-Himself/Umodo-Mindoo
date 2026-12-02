"""Dictations into Obsidian through the AdHoc plugin (0.11.0): a marker at the cursor, then the text in its place.

- mark(id, kind): obsidian://adhoc-s2t-mark?vault=N-ALL&id=<id>&kind=<tidydoo|markodoo> puts 🎙️N (tidydoo) or
  📝N (markodoo) at the cursor of the note being worked on; AdHoc answers in <plugin>\\s2t\\<id>.txt (file=, n=,
  or error=), kept in state\\<id>.target for the delivery.
- replace(id, text): a queue request {"action": "s2t-replace", "file", "n", "kind", "text"} in <plugin>\\queue
  (handled at once while Obsidian runs, else when it next opens the vault); "" takes the marker out.
"""
from __future__ import annotations

import json
import os
import time

from . import win
from .common import ADHOC, STATE, log, read_fields, write_fields, write_text

MARKS = {'tidydoo': '🎙️', 'markodoo': '📝'}


def obsidian_running() -> bool:
    import psutil
    return any((p.info['name'] or '').lower() == 'obsidian.exe' for p in psutil.process_iter(['name']))


def mark(cid: str, kind: str) -> bool:
    """Blocks up to 2 s for AdHoc's answer (run it off the controller thread)."""
    answer = ADHOC / 's2t' / f'{cid}.txt'
    try:
        answer.unlink()
    except OSError:
        pass
    try:
        os.startfile(f'obsidian://adhoc-s2t-mark?vault=N-ALL&id={cid}&kind={kind}')
    except OSError as e:
        log(f'no marker: {e}')
        return False
    t0 = time.monotonic()
    while not answer.exists() and time.monotonic() - t0 < 2:
        time.sleep(0.03)
    time.sleep(0.02)
    r = read_fields(answer)
    try:
        answer.unlink()
    except OSError:
        pass
    n = int(r.get('n') or 0)
    if r.get('file') and n > 0:
        write_fields(STATE / f'{cid}.target', {'file': r['file'], 'n': n, 'kind': kind})
        log(f'marker {MARKS.get(kind, "?")}{n} in {r["file"]}')
        return True
    log(f'no marker: {r.get("error") or "no answer from AdHoc"}')
    return False


def replace(cid: str, text: str) -> str:
    """Hands the text to AdHoc for the dictation's marker. Returns "→ <note> 🎙️N" while Obsidian runs, ""
    when there was no marker, and "closed" when Obsidian isn't running (the note gets it when it opens)."""
    target = STATE / f'{cid}.target'
    t = read_fields(target)
    try:
        target.unlink()
    except OSError:
        pass
    n = int(t.get('n') or 0)
    if not t.get('file') or n <= 0:
        return ''
    kind = {'tidy': 'tidydoo', 'synthesize': 'markodoo'}.get(t.get('kind', ''), t.get('kind') or 'tidydoo')
    q = ADHOC / 'queue'
    q.mkdir(exist_ok=True)
    write_text(q / f's2t-{cid}.json', json.dumps({'action': 's2t-replace', 'file': t['file'], 'n': n, 'kind': kind,
                                                  'text': text}, ensure_ascii=False))
    log(f'to Obsidian: {MARKS.get(kind, "?")}{n} in {t["file"]} ({len(text)} characters)')
    if not obsidian_running():
        return 'closed'
    note = os.path.splitext(os.path.basename(t['file']))[0]
    return f'→ {note} {MARKS.get(kind, "?")}{n}'
