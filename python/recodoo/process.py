"""Recodoo processing: a captured session folder -> word times, timeline, transcript, frames -> O: -> AI1 -> the recodoo folder.

pythonw recodoo_process.pyw <session folder> [--no-ai1] [--again]   (--again: word times, timeline and frames anew)
1. words.jsonl/.md/.json: Whisper on voice.flac (recodoo_words.pyw, words.py) on the least burdened GPU, for
   when each word was said
2. transcript.md/.json from voice\\ (the chats' logs: interim text with times, then the final text per chunk);
   each sentence timed by Whisper's times of its words (else by when it showed in the live transcription)
3. timeline.md: speech, windows, web pages, Explorer selections, clicks (with the UI element), typing,
   shortcuts, the clipboard and the drawings made with Drawdoo (✏️) in one list, with the frames taken at those
   moments; drawdoos.md, drawdoo-ops.jsonl and drawdoos\\: what was drawn in the session (recodoo\\drawdoo.py)
4. frames\\ + frames.md: screenshots from screen.mkv at clicks (+ a crop around the pointer), window changes,
   sentences, the words "this / these / those / here" (+ a crop around the pointer) and every 20 s
5. voice.flac into screen.mkv as its sound track (in sync), for watching
6. the folder moves from the staging dir on C: to [recodoo] raw_dir (O:\\Mindoos\\raw)
7. AI1: `claude -p` with [recodoo] ai1_model / ai1_effort on the account with the most usage left, no
   transcript kept (--no-session-persistence), no hooks or mods, reading anything and writing only into
   raw\\<id>\\recodoo (prompts\\recodoo-ai1.md, with [recodoo] projects): recodoo.md (the task), recodoo.json
   (project, name, title, cwd), maybe more files
8. O:\\Mindoos\\<PROJECT>__<name>\\: recodoo-#####.md (numbers go on rising across all the folders: one more than
   the highest ever given, kept in O:\\Mindoos\\.last-recodoo-number), screenshots\\, AI1's other files,
   recodoo.json, start-ai2.cmd (double-click: AI2, a visible chat named <name>), and "raw stream.lnk"; a balloon
   says it's ready
9. A session started with CapsLock & RAlt (session.json auto_ai2): AI2 starts on it by itself (ai2.py: a new tab
   in the Windows Terminal window with the most tabs, the focus left where it is)
"""
from __future__ import annotations

import bisect
import json
import os
import re
import shutil
import subprocess
import sys
import time
import traceback
import unicodedata
from pathlib import Path

from s2t import win
from s2t.common import (ROOT, PROMPTS, PYDIR, PYTHON, PYTHONW, STATE, best_account, claude_exe, clean_env, log as common_log,
                        read_json, setting, setting_num, usage_left, write_json, write_text)
from recodoo import drawdoo, screen
from recodoo.words import fmt_t, match_words, norm as norm_word, pick_device

# Drawdoo operations that change what is drawn (a frame is taken once each is done)
DRAWN = {'drew', 'extended', 'inserted', 'moved', 'rotated', 'scaled', 'deleted-points', 'deleted-segments', 'pasted',
         'joined', 'closed', 'arrow', 'aligned', 'colour', 'thickness', 'curvature', 'undo', 'redo', 'dissolved',
         'simplified', 'names'}



def projects() -> list[str]:
    """[recodoo] projects in config.ini (UNKW always among them)."""
    ps = [p.strip().upper() for p in setting('recodoo', 'projects').split(',') if p.strip()]
    return ps + ([] if 'UNKW' in ps else ['UNKW'])

POINTING = {'this', 'these', 'those', 'here'}  # said while pointing: a frame (and a crop around the pointer) then
DEAD = {'´': '\u0301', '`': '\u0300', '^': '\u0302', '~': '\u0303', '¨': '\u0308', "'": '\u0301', '"': '\u0308'}
VK_NAMES = {0x08: 'Backspace', 0x09: 'Tab', 0x0D: 'Enter', 0x1B: 'Esc', 0x20: 'Space', 0x21: 'PgUp', 0x22: 'PgDn',
            0x23: 'End', 0x24: 'Home', 0x25: 'Left', 0x26: 'Up', 0x27: 'Right', 0x28: 'Down', 0x2D: 'Insert',
            0x2E: 'Delete', 0x5B: 'Win', 0x5C: 'Win', 0x14: 'CapsLock'}


def jsonl(path: Path) -> list:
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


def vk_name(vk: int) -> str:
    if vk in VK_NAMES:
        return VK_NAMES[vk]
    if 0x30 <= vk <= 0x39 or 0x41 <= vk <= 0x5A:
        return chr(vk)
    if 0x70 <= vk <= 0x87:
        return f'F{vk - 0x6F}'
    return f'vk{vk:02X}'


class Session:
    def __init__(self, folder: Path):
        self.dir = Path(folder)
        self.info = read_json(self.dir / 'session.json', {}) or {}
        self.cap = read_json(self.dir / 'capture.json', {}) or {}
        self.epoch0 = float(self.cap.get('epoch0') or self.info.get('start') or 0)
        self._words: list | None = None
        self._mouse: list | None = None

    def log(self, what: str) -> None:
        common_log(what, 'process.log', self.dir)

    # --- word times (Whisper) -------------------------------------------------------------------------------

    def run_words(self) -> None:
        """recodoo_words.pyw (a process of its own: CUDA, and the GPU's memory is freed when it ends) on the least
        burdened GPU, or the CPU: words.jsonl / words.md / words.json. Without them everything else still works."""
        self._words = None
        for name in ('words.jsonl', 'words.md', 'words.json'):
            (self.dir / name).unlink(missing_ok=True)
        if not (self.dir / 'voice.flac').exists():
            self.log('words: no voice.flac (no microphone in this session)')
            return
        model = setting('recodoo', 'whisper_model')
        device, why = pick_device(setting('recodoo', 'whisper_device'), model)
        self.log(f'words: Whisper {model} on {device}: {why}')
        t0 = time.time()
        args = [str(PYTHON), '-X', 'utf8', str(PYDIR / 'recodoo_words.pyw'), str(self.dir), '--device', device, '--why', why]
        try:
            r = subprocess.run(args, cwd=PYDIR, capture_output=True, creationflags=win.CREATE_NO_WINDOW,
                               timeout=setting_num('recodoo', 'whisper_timeout_minutes') * 60)
            code = r.returncode
            if code:
                (self.dir / 'words.err').write_bytes(r.stderr[-20000:])
        except subprocess.TimeoutExpired:
            code = 'timeout'
        info = read_json(self.dir / 'words.json', {}) or {}
        self.log(f'words: exit {code} after {time.time() - t0:.0f} s: {info.get("words", 0)} words, '
                 f'{info.get("aligned", 0)} placed by the alignment, on {info.get("device", device)}'
                 + (f'; error: {info["error"][-300:]}' if info.get('error') else ''))

    def load_words(self) -> list[dict]:
        """words.jsonl: [{t, end, w, p, src, seg}], ms on the session clock; [] when Whisper didn't run."""
        if self._words is None:
            self._words = [w for w in jsonl(self.dir / 'words.jsonl') if isinstance(w, dict) and 't' in w]
        return self._words

    def pointer_at(self, t: float) -> tuple[int, int] | None:
        """Where the mouse pointer was at t (mouse.jsonl: [t, x, y] while it moves)."""
        if self._mouse is None:
            self._mouse = [r for r in jsonl(self.dir / 'mouse.jsonl') if isinstance(r, list) and len(r) >= 3]
            self._mouse_t = [r[0] for r in self._mouse]
        i = bisect.bisect_right(self._mouse_t, t) - 1
        return (int(self._mouse[i][1]), int(self._mouse[i][2])) if i >= 0 else None

    def add_voice(self) -> None:
        """voice.flac into screen.mkv as its sound track, in sync (screen.add_voice)."""
        vstart = (self.cap.get('screen') or {}).get('video_start') or screen.video_start(self.dir)
        astart = (self.cap.get('voice') or {}).get('start') or screen.voice_start(self.dir)
        if not (self.dir / 'voice.flac').exists() or not vstart or not astart:
            return
        why = screen.add_voice(self.dir, vstart, astart)
        d = astart - vstart
        self.log(f'screen.mkv: voice.flac added as its sound track (the voice starts {abs(d):.3f} s '
                 f'{"after" if d >= 0 else "before"} the video)' if not why else f'screen.mkv: no sound track added: {why}')

    # --- voice --------------------------------------------------------------------------------------------

    def transcript(self) -> list[dict]:
        """[{t, end, chunk, text, timed}] what the voice chats heard, sentence by sentence, and transcript.md.
        A sentence whose words match what Whisper heard around then gets Whisper's times (start of its first
        word, end of its last; timed 'whisper'); the others the time their words first showed in the live
        transcription (timed 'live', about 0.5-1 s late; no end)."""
        chunks = {}
        for r in jsonl(self.dir / 'voice' / 'chunks.jsonl'):
            c = chunks.setdefault(r['chat'], {'chat': r['chat']})
            c.update({k: v for k, v in r.items() if k != 'chat'})
        words = self.load_words()
        out = []
        for chat, c in sorted(chunks.items(), key=lambda kv: kv[1].get('start', 0)):
            lines = jsonl(self.dir / 'voice' / f'{chat}.jsonl')
            snaps, text, final = [], '', None
            for r in lines:
                if 'k' in r:
                    text = text[:r['k']] + r.get('add', '')
                    snaps.append((r['ms'], text))
                elif 'final' in r:
                    final = r['final']
                    snaps.append((r['ms'], final))
            if final is None:
                final = text
            final = (final or '').strip()
            c['final'] = final
            if not final:
                continue
            start_ms = (c.get('start') or (snaps[0][0] / 1000 if snaps else self.epoch0)) * 1000
            # time of word k = when the interim text first had k+1 words
            reached = []
            for ms, t in snaps:
                n = len(t.split())
                while len(reached) < n:
                    reached.append(ms)
            said = final.split()
            # what Whisper heard around this chunk (chunks overlap by a second; speech can run on a moment)
            c0 = ((c.get('start') or self.epoch0) - self.epoch0) * 1000 - 3000
            c1 = ((c['end'] - self.epoch0) * 1000 + 5000) if c.get('end') else float('inf')
            heard = [w for w in words if c0 <= w['t'] <= c1]
            pairs = dict(match_words(said, [w['w'] for w in heard])) if heard else {}
            k, used = 0, -1
            for sent in re.split(r'(?<=[.!?…])\s+', final):
                n = len(sent.split())
                if not n:
                    continue
                live = (reached[min(k, len(reached) - 1)] if reached else start_ms) - self.epoch0 * 1000
                rec = {'t': round(live, 1), 'end': None, 'chunk': c.get('chunk'), 'text': sent.strip(), 'timed': 'live'}
                hit = [i for i in range(k, k + n) if i in pairs]
                if hit:
                    # unmatched words at the sentence's ends (mis-heard): as many of Whisper's words next to the matches
                    j0 = min(pairs[hit[0]], max(used + 1, pairs[hit[0]] - (hit[0] - k)))
                    later = [j for i, j in pairs.items() if i >= k + n]
                    j1 = min(pairs[hit[-1]] + (k + n - 1 - hit[-1]), (min(later) - 1) if later else len(heard) - 1)
                    j1 = max(j1, pairs[hit[-1]])
                    t0, t1 = heard[j0]['t'], heard[j1]['end']
                    if not reached or live - 8000 <= t0 <= live + 1500:  # not a lone common word matched elsewhere
                        rec.update({'t': t0, 'end': t1, 'timed': 'whisper'})
                        used = j1
                out.append(rec)
                k += n
        out.sort(key=lambda r: r['t'])
        timed = sum(1 for r in out if r['timed'] == 'whisper')
        md = ['# Transcript', '',
              f'Session {self.info.get("id", self.dir.name)}, voice through Claude Code\'s voice mode (hidden chats, '
              'one per chunk; chunks overlap by about a second, so a phrase may repeat at a boundary). Times: '
              '[start–end] from Whisper\'s word times (words.md; within about 0.1 s); [~time] when Whisper\'s '
              'words did not match: when the sentence first showed in the live transcription (about 0.5-1 s '
              'after it was said).', '']
        last_chunk = None
        for r in out:
            if r['chunk'] != last_chunk:
                md += ['', f'**Chunk {r["chunk"]}**', '']
                last_chunk = r['chunk']
            when = f'{fmt_t(r["t"])}–{fmt_t(r["end"])}' if r['timed'] == 'whisper' else f'~{fmt_t(r["t"])}'
            md.append(f'- [{when}] {r["text"]}')
        if not out:
            md.append('(nothing was said, or the voice chats handed in nothing'
                      + ('; Whisper heard speech: see words.md)' if words else ')'))
        self.log(f'transcript: {len(out)} sentences, {timed} timed by Whisper')
        write_text(self.dir / 'transcript.md', '\n'.join(md) + '\n')
        write_json(self.dir / 'transcript.json', out)
        return out

    # --- typing ---------------------------------------------------------------------------------------------

    def typing(self, inputs: list, windows: list) -> list[dict]:
        """Typing bursts ({t, end, text, window}) and shortcuts ({t, keys, window}) from the key events."""
        def window_at(t):
            w = None
            for r in windows:
                if 'hwnd' in r and r['t'] <= t:
                    w = r
                elif r['t'] > t:
                    break
            return w or {}

        out, burst, dead = [], None, ''
        for r in inputs:
            if r.get('ev') != 'key':
                continue
            if r.get('hidden'):
                if burst:
                    burst['text'] += '•'
                continue
            w = window_at(r['t'])
            wkey = (w.get('hwnd'), w.get('title'))
            mods = r.get('mods', '')
            ch = r.get('ch', '')
            if ('c' in mods or 'a' in mods or 'w' in mods) and not ch:
                if r.get('vk') not in (0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C):
                    keys = '+'.join([{'c': 'Ctrl', 'a': 'Alt', 's': 'Shift', 'w': 'Win'}[m] for m in mods] + [vk_name(r.get('vk', 0))])
                    out.append({'t': r['t'], 'kind': 'shortcut', 'keys': keys, 'window': w.get('title', ''), 'exe': w.get('exe', '')})
                continue
            if not ch and r.get('vk') not in (0x25, 0x27, 0x2E):
                continue
            if burst and (r['t'] - burst['end'] > 2500 or burst['wkey'] != wkey):
                out.append(burst)
                burst = None
            if burst is None:
                burst = {'t': r['t'], 'end': r['t'], 'text': '', 'kind': 'typed', 'wkey': wkey,
                         'window': w.get('title', ''), 'exe': w.get('exe', '')}
            burst['end'] = r['t']
            if ch.startswith('◌'):
                dead = ch[1:]
                continue
            if ch == '\b':
                burst['text'] = burst['text'][:-1]
            elif ch:
                if dead and ch.isalpha():
                    ch = unicodedata.normalize('NFC', ch + DEAD.get(dead, ''))
                elif dead:
                    ch = dead + ch
                dead = ''
                burst['text'] += ch
            else:
                burst['text'] += {0x25: '←', 0x27: '→', 0x2E: '⌦'}.get(r.get('vk'), '')
        if burst:
            out.append(burst)
        for b in out:
            b.pop('wkey', None)
        return [b for b in out if b['kind'] == 'shortcut' or b['text'].strip(' ←→⌦')]

    # --- Drawdoo ---------------------------------------------------------------------------------------------

    def drawdoo(self) -> dict:
        """What was drawn on the screen with Drawdoo during the session (recodoo\\drawdoo.py): the intervals it was on
        (session ms), its operations (with 'ts', session ms), drawdoo-ops.jsonl, drawdoos\\<file>.json (each file as it
        was when the session ended) and drawdoos.md."""
        start = self.epoch0 * 1000
        end = float(self.cap.get('ended') or time.time()) * 1000
        found = drawdoo.for_session(start, end)
        stream = jsonl(self.dir / 'drawdoo.jsonl')
        intervals, on = [], None
        for r in stream:
            if r.get('active') and on is None:
                on = r['t']
            elif not r.get('active') and on is not None:
                intervals.append((on, r['t']))
                on = None
        if not stream:  # no stream from the capture: Drawdoo's own events
            for e in found['events']:
                t = e['t'] - start
                if e.get('ev') == 'activated' and on is None:
                    on = max(0.0, t)
                elif e.get('ev') == 'deactivated' and on is not None:
                    intervals.append((on, t))
                    on = None
        if on is not None:
            intervals.append((on, end - start))
        ops = [dict(op, ts=round(op['t'] - start, 1)) for op in found['ops']]
        events = [dict(e, ts=round(e['t'] - start, 1)) for e in found['events']]
        # Files shown during the session (old drawings on screen) count too, even without operations.
        files = dict(found['files'])
        d = drawdoo.data_dir()
        for r in stream:
            if r.get('file') and r.get('visible') and r.get('objects') and r['file'] not in files and r.get('path'):
                files[r['file']] = {'snapshot': r['path']}
        out = {'intervals': intervals, 'ops': ops, 'events': events, 'files': {}}
        for name in ('drawdoo-ops.jsonl', 'drawdoos.md'):
            (self.dir / name).unlink(missing_ok=True)
        if not ops and not files and not intervals:
            return out
        if ops:
            with open(self.dir / 'drawdoo-ops.jsonl', 'w', encoding='utf-8') as f:
                for op in ops:
                    f.write(json.dumps(op, ensure_ascii=False) + '\n')
        described = {}
        if files:
            (self.dir / 'drawdoos').mkdir(exist_ok=True)
            for name, f in files.items():
                dst = self.dir / 'drawdoos' / f'{name}.json'
                if Path(f['snapshot']).exists() and drawdoo.describe(Path(f['snapshot']), end, dst):
                    described[name] = read_json(dst, {}) or {}
        out['files'] = described
        # What each object pointed at, as found right after it was drawn or moved.
        targets = {}
        for op in ops:
            if op.get('action') == 'targets' and op.get('data'):
                targets[(op['file'], op['data'].get('object'))] = op['data'].get('targets')
        out['targets'] = targets
        md = ['# Drawings (Drawdoo)', '',
              f'Session {self.info.get("id", self.dir.name)}. While recording, the user drew on the screen with Drawdoo '
              '(points, lines, arrows, rectangles, ellipses, circles, free-hand lines) to point at things or mark regions. '
              'The drawings are in the screen recording (the frames show them); the point marks and menus Drawdoo shows '
              'while editing are not. Coordinates are screen pixels. Objects are named by what they were when drawn and '
              'their order in the file (circle-4, arrow-7): the user may say those names. "Points at" is the window and '
              'UI element under a closed shape\'s centre, an arrow\'s head, or a line\'s ends and middle, looked up just '
              'after it was drawn.', '']
        if intervals:
            md.append('Drawdoo was on (drawing; clicks and keys then were drawing, not work in programs): '
                      + ', '.join(f'{fmt_t(a)}–{fmt_t(b)}' for a, b in intervals) + '.')
            md.append('')
        for name, snap in described.items():
            back = snap.get('operations_taken_back') or 0
            md += [f'## {name} (as it was when the session ended' + (f'; {back} later changes not shown' if back else '') + ')', '']
            objs = snap.get('objects') or []
            if not objs:
                md.append('(empty)')
            for o in objs:
                dv = o.get('derived') or {}
                tw = drawdoo.target_words(dv.get('targets'))
                col = o.get('color') or [0, 0, 100, 100]
                colour = '' if col[1] < 10 and col[2] > 90 else f', colour HSV {round(col[0])}/{round(col[1])}/{round(col[2])}'
                md.append(f'- {o.get("name")}: {dv.get("looks_like", "")}{colour}' + (f' — points at {tw}' if tw else ''))
            md.append('')
        if ops:
            md += ['## What was done, in order', '']
            for op in ops:
                if op.get('action') in ('targets',):
                    continue
                md.append(f'- [{fmt_t(op["ts"])}] {self.op_words(op, targets)}')
        active = self.active_lines(events)
        if active:
            md += ['', '## Which drawing was active', '',
                   'The drawing with the active point (the one last clicked or drawn; yellow on the user\'s screen, not in '
                   'the recording) is what "this shape", "this one" or "make it bigger" usually means.', '']
            md += [f'- [{fmt_t(t)}] {text.removeprefix("✏️ ")}' for t, text in active]
        write_text(self.dir / 'drawdoos.md', '\n'.join(md) + '\n')
        self.log(f'drawdoo: {len(ops)} operations, {len(described)} files, on {len(intervals)} times')
        return out

    @staticmethod
    def active_lines(events: list) -> list:
        """(session ms, '✏️ active: circle-4 (point 2 of 4)...') whenever the drawing with the active point, or what is
        selected, changes (Drawdoo's 'selection' events; the first may be from before the session)."""
        out, last, file = [], None, None
        for e in events:
            if e.get('ev') != 'selection':
                continue
            # A new file gets its name at its first save: the same drawing before and after (None, then the name).
            was = file
            file = e.get('file') or file
            a = e.get('active') or {}
            sel = e.get('selected') or []
            key = (a.get('object'), tuple(sorted(x.get('object') or 0 for x in sel)))
            if key == last and (was is None or was == file):
                continue
            last = key
            others = [x for x in sel if x.get('object') != a.get('object')]
            if a:
                text = f'✏️ active: {a.get("name")} (point {(a.get("index") or 0) + 1} of {a.get("points")})'
                if others:
                    text += '; also selected: ' + ', '.join(f'{x.get("name")} ({x.get("selected")} of {x.get("of")} points)' for x in others)
            elif sel:
                text = '✏️ selected, none active: ' + ', '.join(f'{x.get("name")} ({x.get("selected")} of {x.get("of")} points)' for x in sel)
            else:
                text = '✏️ nothing selected'
            if e.get('before'):
                text += ' (since before the recording)'
            out.append((max(0.0, e.get('ts', 0.0)), text + (f'  [{file}]' if file else '')))
        return out

    @staticmethod
    def op_words(op: dict, targets: dict) -> str:
        """'drew circle-4 around (812, 440), 120 x 120 — on "Fat" (slider) in "Blender" (blender.exe)'."""
        text = op.get('note') or op.get('action', '')
        if op.get('action') == 'file':
            return f'{text} (Drawdoo)'
        ch = [c for c in op.get('changes') or [] if c.get('after')]
        if len(ch) == 1 and op.get('action') in DRAWN:
            o = ch[0]['after']
            where = drawdoo.shape_words(o)
            if where:
                text += f' {where}'
            tw = drawdoo.target_words(targets.get((op.get('file'), o.get('id'))))
            if tw:
                text += f' — on {tw}'
        return text

    # --- frames ---------------------------------------------------------------------------------------------

    def frames(self, inputs: list, windows: list, speech: list, dd: dict | None = None) -> list[dict]:
        """Frames from screen.mkv at the moments that matter: frames\\f0001.jpg (+ -crop.jpg around a click)."""
        video = self.dir / 'screen.mkv'
        vstart = (self.cap.get('screen') or {}).get('video_start') or screen.video_start(self.dir)
        if not video.exists() or not vstart:
            self.log('no video or no video start time: no frames')
            return []
        wanted = []  # pri: which moment a frame is taken at when several fall within 1.5 s (lowest wins)
        dd = dd or {}
        in_dd = lambda t: any(a <= t <= b for a, b in dd.get('intervals', []))
        for r in inputs:
            if r.get('ev') == 'down' and r.get('btn') in ('L', 'R', 'M') and not r.get('dd') and not in_dd(r['t']):
                wanted.append({'t': r['t'], 'pri': 0, 'why': f'{r["btn"]} click', 'x': r['x'], 'y': r['y']})
        for op in dd.get('ops', []):
            # Once a shape is drawn (or changed), a frame that shows it; the crop around it.
            if op.get('action') in DRAWN:
                f = {'t': op['ts'] + 250, 'pri': 0, 'why': f'✏️ {op.get("note", "")}'}
                ch = [c for c in op.get('changes') or [] if c.get('after') and c['after'].get('points')]
                if ch:
                    pts = ch[0]['after']['points']
                    f['x'] = round((min(p['x'] for p in pts) + max(p['x'] for p in pts)) / 2)
                    f['y'] = round((min(p['y'] for p in pts) + max(p['y'] for p in pts)) / 2)
                wanted.append(f)
        for w in self.load_words():
            if norm_word(w['w']) in POINTING:
                f = {'t': w['t'], 'pri': 1, 'why': f'said "{norm_word(w["w"])}"'}
                xy = self.pointer_at(w['t'])
                if xy:
                    f['x'], f['y'] = xy
                    f['why'] += f' (pointer at {xy[0]}, {xy[1]})'
                wanted.append(f)
        for r in windows:
            if 'hwnd' in r and r.get('class'):
                wanted.append({'t': r['t'] + 700, 'pri': 2, 'why': f'window: {r.get("title", "")[:60]}'})
        for r in speech:
            wanted.append({'t': r['t'], 'pri': 3, 'why': 'speech'})
        end_ms = (float(self.cap.get('ended') or time.time()) - self.epoch0) * 1000
        t = 0.0
        while t < end_ms:
            wanted.append({'t': t, 'pri': 4, 'why': 'every 20 s'})
            t += 20000
        wanted.sort(key=lambda w: (w['t'], w['pri']))
        merged = []
        for w in wanted:
            m = merged[-1] if merged else None
            # within 1.5 s of a frame's first moment: the same frame, taken at the most exact of its moments (a
            # click, then a pointing word...); a second click 0.4 s or more after one gets a frame of its own
            if m and w['t'] - m['t0'] < 1500 and not (w['pri'] == 0 and m['pri'] == 0 and w['t'] - m['t'] >= 400):
                m['items'].append(w)
                if w['pri'] < m['pri']:
                    m['t'], m['pri'] = w['t'], w['pri']
                    if 'x' in w:
                        m['x'], m['y'] = w['x'], w['y']
                elif 'x' in w and 'x' not in m:
                    m['x'], m['y'] = w['x'], w['y']
                continue
            merged.append(dict(w, t0=w['t'], items=[w]))
        merged.sort(key=lambda m: m['t'])
        for m in merged:  # the other moments it stands for, with their times when they differ
            parts = []
            for w in m['items']:
                p = w['why'] + (f' at {fmt_t(w["t"])}' if abs(w['t'] - m['t']) >= 200 else '')
                if p not in parts:
                    parts.append(p)
            m['why'] = '; '.join(parts)
        if len(merged) > 160:  # keep clicks, window changes and pointing words, thin the rest
            keep = [m for m in merged if 'click' in m['why'] or 'window' in m['why'] or 'said "' in m['why'] or '✏️' in m['why']]
            rest = [m for m in merged if m not in keep]
            step = max(1, len(rest) // max(1, 160 - len(keep)))
            merged = sorted(keep + rest[::step], key=lambda m: m['t'])[:200]
        (self.dir / 'frames').mkdir(exist_ok=True)
        import av
        out = []
        try:
            with av.open(str(video)) as c:
                vs = c.streams.video[0]
                vs.thread_type = 'AUTO'
                i = 0
                prev = None
                for frame in c.decode(vs):
                    if frame.time is None:
                        continue
                    ft = (vstart + frame.time - self.epoch0) * 1000
                    while i < len(merged) and ft >= merged[i]['t']:
                        target = merged[i]
                        use = prev if prev is not None and ft - target['t'] > 150 else frame
                        img = use.to_image()
                        n = len(out) + 1
                        name = f'f{n:04d}.jpg'
                        img.save(self.dir / 'frames' / name, quality=85)
                        rec = {'id': f'f{n:04d}', 't': target['t'], 'why': target['why'], 'file': f'frames/{name}'}
                        if 'x' in target:
                            x, y = target['x'], target['y']
                            W_, H_ = img.size
                            l = min(max(0, x - 400), max(0, W_ - 800))
                            tp = min(max(0, y - 225), max(0, H_ - 450))
                            img.crop((l, tp, l + 800, tp + 450)).save(self.dir / 'frames' / f'f{n:04d}-crop.jpg', quality=90)
                            rec['crop'] = f'frames/f{n:04d}-crop.jpg'
                            rec['pointer'] = [x, y]
                        out.append(rec)
                        i += 1
                    prev = frame
                    if i >= len(merged):
                        break
        except Exception:
            self.log('frames: ' + traceback.format_exc().replace('\n', ' | '))
        md = ['# Frames', '', 'Screenshots from screen.mkv (the whole screen, the mouse pointer drawn in), at clicks, '
              'window changes, the words "this", "these", "those" and "here", sentences and every 20 s. For clicks and '
              'those words also an 800x450 crop around the pointer (-crop.jpg). Times from the session start; a frame '
              'stands for every moment listed in its row (each with its own time when it differs).', '',
              '| frame | time | why | files |', '| --- | --- | --- | --- |']
        for r in out:
            md.append(f'| {r["id"]} | {fmt_t(r["t"])} | {r["why"]} | {r["file"]}{" , " + r["crop"] if "crop" in r else ""} |')
        write_text(self.dir / 'frames.md', '\n'.join(md) + '\n')
        write_json(self.dir / 'frames.json', out)
        return out

    # --- timeline -------------------------------------------------------------------------------------------

    def timeline(self) -> None:
        inputs = jsonl(self.dir / 'input.jsonl')
        windows = jsonl(self.dir / 'windows.jsonl')
        browser = jsonl(self.dir / 'browser.jsonl')
        explorer = jsonl(self.dir / 'explorer.jsonl')
        clip = jsonl(self.dir / 'clipboard.jsonl')
        speech = self.transcript()
        typing = self.typing(inputs, windows)
        try:
            dd = self.drawdoo()
        except Exception:
            dd = {}
            self.log('drawdoo: ' + traceback.format_exc().replace('\n', ' | '))
        frames = self.frames(inputs, windows, speech, dd)
        elements = {r['t']: r.get('el', {}) for r in inputs if r.get('ev') == 'element'}
        in_dd = lambda t: any(a <= t <= b for a, b in dd.get('intervals', []))
        ev = []
        for a, b in dd.get('intervals', []):
            ev.append((a, '✏️ Drawdoo on: drawing over the screen (clicks and keys until it goes off are drawing, '
                          'not work in programs; drawdoos.md lists the drawings)'))
            ev.append((b, '✏️ Drawdoo off'))
        for e in dd.get('events', []):
            if e.get('ev') == 'names':
                ev.append((e['ts'], '✏️ names shown above the selected drawings (Space+N)' if e.get('on') else '✏️ names hidden'))
            elif e.get('ev') == 'artistic':
                look = e.get('look') or ('glitch' if e.get('on') else 'none')
                ev.append((e['ts'], {'glitch': '✏️ the user sees the drawings as glitchy pixels (F5; the video shows plain strokes)',
                                     'scribbles': '✏️ the user sees the drawings as pencil scribbles (F6; the video shows plain strokes)'}
                           .get(look, '✏️ the drawings are smooth strokes again')))
            if e.get('ev') in ('hidden', 'shown', 'peek', 'unpeek'):
                ev.append((e['ts'], {'hidden': '✏️ drawings hidden', 'shown': '✏️ drawings shown',
                                     'peek': '✏️ drawings hidden while CapsLock & f is held',
                                     'unpeek': '✏️ drawings back'}[e['ev']]))
        for op in dd.get('ops', []):
            if op.get('action') != 'targets':
                ev.append((op['ts'], f'✏️ {self.op_words(op, dd.get("targets", {}))}  [{op.get("file")}]'))
        ev += self.active_lines(dd.get('events', []))
        for r in speech:
            ev.append((r['t'], f'🗣 "{r["text"]}"' + (f' (to {fmt_t(r["end"])})' if r.get('end') is not None
                                                      else ' (time approximate: from the live transcription)')))
        for r in windows:
            if 'hwnd' in r:
                ev.append((r['t'], f'🪟 {"window" if r.get("class") else "title"}: "{r.get("title", "")}" ({r.get("exe", "")})'))
        for r in browser:
            ev.append((r['t'], f'🌐 {r.get("url", "")}  ("{r.get("title", "")[:80]}")'))
        for r in explorer:
            sel = r.get('selected') or []
            names = ', '.join(os.path.basename(p) for p in sel[:12]) + (f' (+{len(sel) - 12})' if len(sel) > 12 else '')
            ev.append((r['t'], f'📁 Explorer: {r.get("folder")}' + (f' — selected: {names}' if sel else ' — nothing selected')))
        for r in inputs:
            if r.get('ev') == 'down' and (r.get('dd') or in_dd(r['t'])):
                continue  # a Drawdoo gesture: the ✏️ lines say what it drew
            if r.get('ev') == 'down':
                el = elements.get(r['t'], {})
                what = ''
                if el.get('name') or el.get('type'):
                    what = f' on {el.get("type", "")} "{el.get("name", "")}"'.replace(' ""', '')
                    if not el.get('name') and el.get('parent', {}).get('name'):
                        what += f' (in "{el["parent"]["name"]}")'
                ev.append((r['t'], f'🖱 {r["btn"]} click at ({r["x"]}, {r["y"]}){what} in "{r.get("title", "")[:80]}" ({r.get("exe", "")})'))
            elif r.get('ev') in ('wheel', 'hwheel'):
                pass
        for r in typing:
            if r['kind'] == 'typed':
                ev.append((r['t'], f'⌨ typed "{r["text"]}" in "{r["window"][:80]}" ({r["exe"]})'))
            else:
                ev.append((r['t'], f'⌨ {r["keys"]} in "{r["window"][:80]}" ({r["exe"]})'))
        for r in clip:
            if r.get('text') is not None:
                txt = r['text'].replace('\n', '⏎')
                ev.append((r['t'], f'📋 copied text ({len(r["text"])} chars) from {r.get("exe") or "?"}: "{txt[:300]}{"…" if len(txt) > 300 else ""}"'
                                   + (f' (full text: {r["file"]})' if r.get('file') else '')))
            if r.get('files'):
                ev.append((r['t'], f'📋 copied files from {r.get("exe") or "?"}: {", ".join(r["files"][:10])}'))
            if r.get('image'):
                ev.append((r['t'], f'📋 copied an image {r.get("size")} from {r.get("exe") or "?"}: {r["image"]}'))
        for r in frames:
            ev.append((r['t'] + 0.01, f'🎞 {r["id"]} ({r["why"]}): {r["file"]}' + (f' + {r["crop"]}' if 'crop' in r else '')))
        ev.sort(key=lambda e: e[0])
        dur = self.info.get('duration_s') or ''
        md = ['# Timeline', '',
              f'recodoo session {self.info.get("id", self.dir.name)}, started {self.info.get("start_local", "")}, {dur} s. '
              'Times are minutes:seconds from the start. 🗣 speech (a sentence from when its first word was said to '
              'when its last one ended, from Whisper\'s word times; words.md has every word\'s time), 🪟 window in '
              'front, 🌐 address bar, 📁 File Explorer (active tab), 🖱 click (with the UI element under it), ⌨ typing '
              'and shortcuts, 📋 clipboard, ✏️ a drawing made with Drawdoo over the screen (drawdoos.md: the drawings '
              'and what they point at), 🎞 frame.', '']
        md += [f'- [{fmt_t(t)}] {text}' for t, text in ev]
        write_text(self.dir / 'timeline.md', '\n'.join(md) + '\n')
        self.log(f'timeline: {len(ev)} entries, {len(speech)} sentences, {len(frames)} frames')


# --- moving, AI1, the recodoo folder ---------------------------------------------------------------------------

def move_to_raw(src: Path) -> Path:
    info = read_json(src / 'session.json', {}) or {}
    dst = Path(info.get('raw') or (Path(setting('recodoo', 'raw_dir')) / src.name))
    if src.resolve() == dst.resolve():
        return dst
    try:
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copytree(src, dst, dirs_exist_ok=True)
        shutil.rmtree(src, ignore_errors=True)
        try:
            src.parent.rmdir() if not any(src.parent.iterdir()) else None
        except OSError:
            pass
        return dst
    except OSError as e:
        common_log(f'move to {dst} failed ({e}); the session stays in {src}', 'process.log', src)
        return src


def run_ai1(s: Session) -> tuple[bool, str]:
    out = s.dir / 'recodoo'
    if out.exists():
        shutil.rmtree(out, ignore_errors=True)
    out.mkdir()
    acct = best_account()
    tpl = (PROMPTS / 'recodoo-ai1.md').read_text(encoding='utf-8')
    prompt = (tpl.replace('{{RAW}}', str(s.dir)).replace('{{OUT}}', str(out))
              .replace('{{SESSION}}', s.info.get('id', s.dir.name)).replace('{{START}}', s.info.get('start_local', ''))
              .replace('{{DURATION}}', str(s.info.get('duration_s', '')))
              .replace('{{PROJECTS}}', ', '.join(projects())))
    model, effort = setting('recodoo', 'ai1_model'), setting('recodoo', 'ai1_effort')
    args = [claude_exe(), '-p', '--model', model, '--effort', effort, '--settings', str(ROOT / 'ai1-settings.json'),
            '--strict-mcp-config', '--permission-mode', 'acceptEdits', '--no-session-persistence',
            '--allowedTools', 'Read', 'Glob', 'Grep',  # writing: only in its working folder (acceptEdits)
            '--disallowedTools', 'Bash', 'PowerShell', 'WebFetch', 'WebSearch', 'Agent', 'Task', 'NotebookEdit',
            '--output-format', 'json', '--max-turns', '80']
    env = clean_env(acct, {'CLAUDE_CODE_SKIP_PROMPT_HISTORY': '1', 'CLAUDE_CODE_DISABLE_TERMINAL_TITLE': '1'})
    s.log(f'AI1: {model} {effort} on account {acct} ({usage_left(acct):.0f} % left)')
    t0 = time.time()
    try:
        r = subprocess.run(args, input=prompt.encode('utf-8'), cwd=out, env=env, capture_output=True,
                           timeout=setting_num('recodoo', 'ai1_timeout_minutes') * 60, creationflags=win.CREATE_NO_WINDOW)
    except subprocess.TimeoutExpired:
        return False, 'AI1 took too long'
    (s.dir / 'ai1.json').write_bytes(r.stdout)
    if r.stderr:
        (s.dir / 'ai1.err').write_bytes(r.stderr)
    res = {}
    try:
        res = json.loads(r.stdout.decode('utf-8', 'replace'))
    except ValueError:
        pass
    s.log(f'AI1 done in {time.time() - t0:.0f} s, exit {r.returncode}, error {res.get("is_error")}, '
          f'turns {res.get("num_turns")}, cost {res.get("total_cost_usd")}')
    if not (out / 'recodoo.md').exists():
        return False, f'AI1 wrote no recodoo.md ({str(res.get("result", r.stderr[-300:]))[:300]})'
    return True, acct


def slug(text: str) -> str:
    t = unicodedata.normalize('NFKD', text).encode('ascii', 'ignore').decode().lower()
    t = re.sub(r'[^a-z0-9]+', '-', t).strip('-')
    return '-'.join(t.split('-')[:8])[:60].strip('-') or 'untitled-task'


def next_number(base: Path) -> int:
    """One more than the highest recodoo number ever given, across all the project folders: the highest
    recodoo-#####.md under base, or the one kept in base\\.last-recodoo-number (so deleting the newest recodoo
    never brings its number back)."""
    top = 0
    for pattern in ('*/recodoo-[0-9][0-9][0-9][0-9][0-9].md', '*/mindoo-[0-9][0-9][0-9][0-9][0-9].md'):  # (mindoo-: until 2026-11-28)
        for p in base.glob(pattern):
            top = max(top, int(p.stem[-5:]))
    for counter in ('.last-recodoo-number', '.last-mindoo-number'):
        try:
            top = max(top, int((base / counter).read_text(encoding='utf-8').strip() or 0))
        except (OSError, ValueError):
            pass
    n = top + 1
    try:
        (base / '.last-recodoo-number').write_text(f'{n}\n', encoding='utf-8')
    except OSError:
        pass
    return n


def shortcut(lnk: Path, target: Path) -> None:
    import pythoncom
    import win32com.client
    pythoncom.CoInitialize()
    sh = win32com.client.Dispatch('WScript.Shell').CreateShortcut(str(lnk))
    sh.TargetPath = str(target)
    sh.Save()


def start_ai2_cmd(n: int, project: str, name: str, cwd: str) -> str:
    """start-ai2.cmd: hands the folder to recodoo_ai2.pyw (recodoo/ai2.py, the window with the most tabs, in
    front). Not `wt -w 0 nt` itself: that crashed Windows Terminal (the .cmd's own console window was the one
    used last, closing). Without the Python: a new Terminal window, which has no such race."""
    ps1 = PYDIR / 'recodoo' / 'ai2.ps1'
    pyw = PYDIR / 'recodoo_ai2.pyw'
    return ('@echo off\r\n'
            f'rem Recodoo {n:05d} ({project}): opens it in a new Claude Code chat (AI2) named "{name}", in a new tab of\r\n'
            f'rem the Windows Terminal window with the most tabs, started in {cwd}, on the account with the most usage left.\r\n'
            f'rem See {pyw} and {ps1}\r\n'
            f'if exist "{PYTHONW}" (\r\n'
            f'  start "" "{PYTHONW}" -X utf8 "{pyw}" "%~dp0."\r\n'
            ') else (\r\n'
            f'  start "" wt.exe -w new nt -p "PowerShell 7" -d "{cwd}" pwsh.exe -NoExit -ExecutionPolicy Bypass -File "{ps1}" "%~dp0."\r\n'
            ')\r\n')


def build_folder(s: Session, acct: str) -> Path:
    src = s.dir / 'recodoo'
    meta = read_json(src / 'recodoo.json', {}) or {}
    project = str(meta.get('project', 'UNKW')).upper().strip()
    if project not in projects():
        project = 'UNKW'
    name = slug(str(meta.get('name') or meta.get('title') or 'untitled-task'))
    base = Path(setting('recodoo', 'out_dir'))
    folder = base / f'{project}__{name}'
    k = 2
    while folder.exists():
        folder = base / f'{project}__{name}-{k}'
        k += 1
    name = folder.name.split('__', 1)[1]
    folder.mkdir(parents=True)
    n = next_number(base)
    md_name = f'recodoo-{n:05d}.md'
    text = (src / 'recodoo.md').read_text(encoding='utf-8')
    # the frames it shows: copied next to it, links rewritten
    shots = folder / 'screenshots'
    used = []

    def relink(m):
        rel = m.group(2).replace('\\', '/')
        rel = re.sub(r'^(\.\./)+', '', rel)
        if rel.startswith('frames/'):
            p = s.dir / rel
            if p.exists():
                shots.mkdir(exist_ok=True)
                shutil.copy2(p, shots / p.name)
                used.append(p.name)
                return f'{m.group(1)}(screenshots/{p.name})'
        return m.group(0)

    text = re.sub(r'(!\[[^\]]*\])\(([^)\s]+)\)', relink, text)
    head = (f'---\nrecodoo: {n:05d}\nproject: {project}\nname: {name}\ncreated: {time.strftime("%Y-%m-%d %H:%M:%S")}\n'
            f'session: {s.info.get("id", s.dir.name)}\nraw: \'{str(s.dir).replace(chr(39), chr(39) * 2)}\'\n---\n\n')  # single quotes: YAML reads \ literally
    tail = (f'\n\n---\n\nRaw stream (screen recording, voice, input, windows, URLs, Explorer, clipboard; timeline.md first): '
            f'`{s.dir}`\n')
    (folder / md_name).write_text(head + text.rstrip() + tail, encoding='utf-8', newline='')
    extra = []
    for p in src.iterdir():
        if p.name in ('recodoo.md', 'recodoo.json'):
            continue
        dst = folder / p.name
        (shutil.copytree if p.is_dir() else shutil.copy2)(p, dst)
        extra.append(p.name)
    cwd = str(meta.get('cwd') or setting('recodoo', 'ai2_default_cwd'))
    if not os.path.isdir(cwd):
        cwd = setting('recodoo', 'ai2_default_cwd')
    info = {'recodoo': n, 'file': md_name, 'project': project, 'name': name, 'title': meta.get('title', ''),
            'summary': meta.get('summary', ''), 'cwd': cwd, 'created': time.time(), 'session': s.info.get('id', s.dir.name),
            'raw': str(s.dir), 'screenshots': used, 'files': extra, 'ai1': {'account': acct, 'model': setting('recodoo', 'ai1_model'),
                                                                               'effort': setting('recodoo', 'ai1_effort')}}
    # AI2's model and effort chosen in the Rust daemon's menu (session.json), else config.ini's (2026-12-01)
    info['ai2_model'] = s.info.get('ai2_model') or setting('recodoo', 'ai2_model')
    info['ai2_effort'] = s.info.get('ai2_effort') or setting('recodoo', 'ai2_effort')
    write_json(folder / 'recodoo.json', info)
    (folder / 'start-ai2.cmd').write_text(start_ai2_cmd(n, project, name, cwd), encoding='utf-8', newline='')
    try:
        shortcut(folder / 'raw stream.lnk', s.dir)
    except Exception:
        (folder / 'raw stream.txt').write_text(str(s.dir) + '\n', encoding='utf-8')
    return folder


def notify(title: str, text: str, open_path: str | None) -> None:
    write_json(STATE / f'notify-{int(time.time() * 1000)}.json', {'title': title, 'text': text, 'open': open_path})


def main(argv: list[str]) -> int:
    src = Path(argv[0])
    no_ai1 = '--no-ai1' in argv
    s = Session(src)
    try:
        again = '--again' in argv
        if again or not (src / 'words.json').exists():
            s.run_words()
        if again or not (src / 'timeline.md').exists():
            s.timeline()
        s.add_voice()  # after the frames; once (a screen.mkv with sound is left alone)
        dst = move_to_raw(src)
        s = Session(dst)
        info = read_json(dst / 'session.json', {}) or {}
        info['status'] = 'processed-no-ai1' if no_ai1 else 'ai1'
        write_json(dst / 'session.json', info)
        if no_ai1:
            notify('recodoo: session captured', f'{dst.name} (no AI1)', str(dst))
            return 0
        ok, acct = run_ai1(s)
        if not ok:
            info['status'] = 'ai1-failed'
            info['error'] = acct
            write_json(dst / 'session.json', info)
            s.log(f'AI1 failed: {acct}')
            notify('recodoo: AI1 failed', f'{acct[:200]} — the raw session is kept', str(dst))
            return 1
        folder = build_folder(s, acct)
        info['status'] = 'processed'
        info['recodoo'] = str(folder)
        write_json(dst / 'session.json', info)
        s.log(f'recodoo: {folder}')
        meta = read_json(folder / 'recodoo.json', {}) or {}
        if info.get('auto_ai2'):  # CapsLock & RAlt: AI2 by itself, in a tab of the busiest Windows Terminal window
            from recodoo import ai2
            try:
                where = ai2.launch(folder, meta.get('cwd') or setting('recodoo', 'ai2_default_cwd'), s.log)
            except Exception:
                where = ''
                s.log('AI2 did not start: ' + traceback.format_exc().replace('\n', ' | '))
            notify(f'Recodoo ready, AI2 started: {folder.name}' if where else f'Recodoo ready: {folder.name} (AI2 did not start)',
                   f'recodoo-{meta.get("recodoo", 0):05d}: {meta.get("title", "")[:120]} — '
                   + (f'AI2 runs in {where}' if where else 'double-click start-ai2.cmd to hand it to AI2'), str(folder))
            return 0
        notify(f'Recodoo ready: {folder.name}', f'recodoo-{meta.get("recodoo", 0):05d}: {meta.get("title", "")[:120]} — '
               'double-click start-ai2.cmd to hand it to AI2', str(folder))
        return 0
    except Exception:
        s.log('processing failed: ' + traceback.format_exc().replace('\n', ' | '))
        notify('recodoo: processing failed', f'see process.log in {s.dir}', str(s.dir))
        return 1
