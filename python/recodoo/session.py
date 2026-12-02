"""Recodoo sessions, the daemon's side (CapsLock & LAlt, or CapsLock & RAlt for AI2 by itself afterwards: on;
CapsLock & vkC0: off, on to AI1; CapsLock & Delete: cancelled, nothing kept; CapsLock & Insert: AI2 by itself
on / off). See ..\\..\\README.md.

On: a session folder in the staging dir on C: (yyyy-mm-dd__hh-mm-ss-mmm), the capture process
(recodoo_capture.pyw: screen + microphone, input, windows, URLs, Explorer, clipboard) and the voice: a ready
dictation chat with role=recodoo holds Space (as a dictation does) and its mod logs what is said, as it is
said, into voice\\<chat>.jsonl. A chat records one chunk: every voice_chunk_minutes, at a pause, the next
chat starts and the previous one stops a second later (they overlap, so no words are lost). The 🧠 tooltip
(🧠⚡ when AI2 starts by itself) sits in the bottom right corner.
Off: the voice stops, then the capture; once the last chat has handed in its transcript the processing
(recodoo_process.pyw: Whisper's word times, timeline, frames, move to O:, AI1, the recodoo folder) runs as a
process of its own.
"""
from __future__ import annotations

import json
import os
import shutil
import time
from pathlib import Path

from s2t import chats, win
from s2t.common import PYDIR, PYTHONW, STATE, log, now_ms, read_fields, read_json, setting, setting_num, write_json

OVERLAP_S = 1.0
QUIET_S = 1.5


class Recodoo:
    def __init__(self, ctl):
        self.ctl = ctl
        self.s: dict | None = None
        self.processing: list = []
        self.note = ('', 0.0)

    # --- for the daemon ---------------------------------------------------------------------------------------

    def active(self) -> bool:
        return self.s is not None and self.s['phase'] == 'recording'

    def extra_chats(self) -> int:
        return 1 if self.s is not None else 0

    def indicator(self) -> str | None:
        s = self.s
        if s and s['phase'] == 'recording':
            secs = int(time.monotonic() - s['t0'])
            v = s.get('voice')
            voice = '🎙' if v else '🎙…'
            return f'{"🧠⚡" if s.get("auto_ai2") else "🧠"} recodoo {secs // 60}:{secs % 60:02d} {voice}'
        if s:
            return '🧠 recodoo: stopping…'
        self.processing = [p for p in self.processing if p.poll() is None]
        if self.processing:
            return '🧠 recodoo: Whisper, then AI1, writing the recodoo…'
        if self.note[0] and time.monotonic() < self.note[1]:
            return self.note[0]
        return None

    def toggle_ai2(self) -> None:
        """CapsLock & Insert during a session: whether AI2 starts by itself once AI1 is done (kept in session.json,
        which the processing reads)."""
        s = self.s
        s['auto_ai2'] = not s.get('auto_ai2')
        info = read_json(s['dir'] / 'session.json', {}) or {}
        info['auto_ai2'] = s['auto_ai2']
        write_json(s['dir'] / 'session.json', info)
        log(f'recodoo {s["id"]}: AI2 by itself {"on" if s["auto_ai2"] else "off"}')
        self.ctl.ui.flash('🧠⚡ recodoo: AI2 will start by itself once AI1 is done' if s['auto_ai2']
                          else "🧠 recodoo: AI2 won't start by itself (start-ai2.cmd in the recodoo's folder)", 2.5)

    def cancel(self) -> None:
        """CapsLock & Delete: the session ends without AI1; its folder goes once the capture has stopped."""
        s = self.s
        if s and s['phase'] == 'recording':
            s['cancel'] = True
            self.stop()

    # --- start / stop -----------------------------------------------------------------------------------------

    def start(self, auto_ai2: bool = False) -> None:
        """auto_ai2 (CapsLock & RAlt): once AI1 has written the recodoo, AI2 starts on it by itself
        (process.py, ai2.py)."""
        if self.s is not None:
            self.ctl.ui.flash('🧠 recodoo: the last session is still finishing, try again in a moment', 3)
            return
        t = time.time()
        sid = time.strftime('%Y-%m-%d__%H-%M-%S-', time.localtime(t)) + f'{int(t * 1000) % 1000:03d}'
        staging = Path(setting('recodoo', 'staging_dir')) / sid
        raw = Path(setting('recodoo', 'raw_dir')) / sid
        try:
            (staging / 'voice').mkdir(parents=True)
        except OSError as e:
            self.ctl.ui.flash(f'Recodoo: no session folder ({e})', 4)
            return
        write_json(staging / 'session.json', {
            'id': sid, 'status': 'recording', 'start': t, 'start_local': time.strftime('%Y-%m-%d %H:%M:%S', time.localtime(t)),
            'staging': str(staging), 'raw': str(raw), 'monitors': win.monitors(),
            'foreground_at_start': {'title': win.title(win.foreground()), 'exe': win.window_exe(win.foreground())},
            'auto_ai2': auto_ai2,
        })
        try:
            cap = win.spawn([str(PYTHONW), '-X', 'utf8', str(PYDIR / 'recodoo_capture.pyw'), str(staging)], cwd=PYDIR)
        except OSError as e:
            self.ctl.ui.flash(f'Recodoo: the capture did not start ({e})', 4)
            return
        self.s = {'id': sid, 'dir': staging, 'raw': raw, 'cap': cap, 't0': time.monotonic(), 'start': t,
                  'phase': 'recording', 'voice': None, 'ending': [], 'chunk': 0, 'chats': [], 'stop_t': 0.0,
                  'auto_ai2': auto_ai2}
        log(f'recodoo {sid}: on (capture {cap.pid}){", AI2 by itself afterwards" if auto_ai2 else ""}')
        self.ctl.ui.flash(f'{"🧠⚡" if auto_ai2 else "🧠"} recodoo on: voice, screen, input, windows…{" then AI2 by itself" if auto_ai2 else ""}'
                          '\nCapsLock+vkC0: stop · CapsLock+Delete: cancel · CapsLock+Insert: AI2 by itself on/off', 4)
        self.voice_start()

    def stop(self) -> None:
        s = self.s
        s['phase'] = 'stopping'
        s['stop_t'] = time.monotonic()
        s['end'] = time.time()
        if s.get('voice'):
            self.voice_stop(s['voice'], cancel=bool(s.get('cancel')))
            s['voice'] = None
        try:
            (s['dir'] / 'stop').write_text('stop', encoding='utf-8')
        except OSError:
            pass
        log(f'recodoo {s["id"]}: {"cancelled" if s.get("cancel") else "off"} after {s["end"] - s["start"]:.0f} s')
        if s.get('cancel'):
            self.ctl.ui.flash('🧠 recodoo cancelled: nothing kept', 2)
            s['discard'] = True
        elif s['end'] - s['start'] < 3:
            self.ctl.ui.flash('🧠 recodoo: under 3 s, discarded', 2)
            s['discard'] = True
        else:
            self.ctl.ui.flash('🧠 recodoo off: finishing the recording…', 2)

    # --- voice ------------------------------------------------------------------------------------------------

    def voice_start(self) -> bool:
        s = self.s
        c = self.ctl.pool.virgin(min_age_ms=1500)
        if c is None:
            return False
        self.ctl.pool.take(c)
        s['chunk'] += 1
        chats.set_role(c.id, 'recodoo', session=str(s['dir']), chunk=s['chunk'])
        helper = chats.start_holder(c, setting_num('recodoo', 'max_minutes') * 60 + 900)
        if helper is None:
            return False
        v = {'chat': c.id, 'helper': helper, 't0': time.monotonic(), 'start': time.time(), 'chunk': s['chunk'],
             'account': c.account}
        s['voice'] = v
        s['chats'].append(c.id)
        self.voice_index({'chunk': v['chunk'], 'chat': c.id, 'account': c.account, 'start': v['start']})
        log(f'recodoo {s["id"]}: voice chunk {v["chunk"]} in {c.id} (account {c.account})')
        return True

    def voice_stop(self, v: dict, cancel: bool = False) -> None:
        chats.stop_holder(v['chat'], cancel=cancel)
        v['cancel'] = cancel
        v['stop_t'] = time.monotonic()
        v['end'] = time.time()
        self.s['ending'].append(v)
        self.voice_index({'chunk': v['chunk'], 'chat': v['chat'], 'end': v['end']})

    def voice_index(self, rec: dict) -> None:
        try:
            with open(self.s['dir'] / 'voice' / 'chunks.jsonl', 'a', encoding='utf-8') as f:
                f.write(json.dumps(rec) + '\n')
        except OSError:
            pass

    def quiet(self, v: dict) -> bool:
        """No change to what this chat heard for QUIET_S (its log is rewritten at most once a second)."""
        p = self.s['dir'] / 'voice' / f'{v["chat"]}.jsonl'
        try:
            return time.time() - p.stat().st_mtime >= QUIET_S + 1.0
        except OSError:
            return True

    # --- every 50 ms ------------------------------------------------------------------------------------------

    def tick(self) -> None:
        s = self.s
        if s is None:
            return
        now = time.monotonic()
        for v in list(s['ending']):  # chunks let go: the release file once their holder stopped
            if not v.get('released') and (v['helper'].poll() is not None or now - v['stop_t'] > 1.0):
                chats.write_release(v['chat'], 'recodoo chunk end', v.get('cancel', False), 'recodoo')
                v['released'] = True
        if s['phase'] == 'recording':
            if s['cap'].poll() is not None:
                log(f'recodoo {s["id"]}: the capture process ended by itself ({s["cap"].returncode})')
                self.stop()
                return
            if now - s['t0'] > setting_num('recodoo', 'max_minutes') * 60:
                log(f'recodoo {s["id"]}: max_minutes reached')
                self.stop()
                return
            v = s.get('voice')
            if v is None:
                self.voice_start()
            elif v['helper'].poll() is not None:
                log(f'recodoo {s["id"]}: voice holder of {v["chat"]} stopped ({v["helper"].returncode}); next chunk')
                self.voice_stop(v)
                s['voice'] = None
                self.voice_start()
            else:
                chunk_s = setting_num('recodoo', 'voice_chunk_minutes') * 60
                age = now - v['t0']
                if age > chunk_s and (self.quiet(v) or age > chunk_s * 1.5):
                    if 'next' not in v:
                        old = v
                        if self.voice_start():
                            s['voice']['prev'] = old
                            old['next'] = s['voice']['chat']
                elif 'prev' in v and now - v['t0'] >= OVERLAP_S:
                    self.voice_stop(v.pop('prev'))
            return
        # stopping: capture ended and every chat of the session done (or 45 s)
        if s['cap'].poll() is None and now - s['stop_t'] > 25:
            win.kill_tree(s['cap'].pid)
        cs = chats.chats()
        waiting = [cid for cid in s['chats'] if cid in cs and cs[cid].alive and cs[cid].status not in ('done', 'nothing')]
        if (s['cap'].poll() is None or waiting) and now - s['stop_t'] < 45:
            return
        if waiting:
            log(f'recodoo {s["id"]}: no transcript from {", ".join(waiting)} after 45 s')
        self.s = None
        if s.get('discard'):
            shutil.rmtree(s['dir'], ignore_errors=True)
            return
        info = read_json(s['dir'] / 'session.json', {}) or {}
        info.update({'status': 'captured', 'end': s['end'], 'chats': s['chats'],
                     'duration_s': round(s['end'] - s['start'], 1)})
        write_json(s['dir'] / 'session.json', info)
        try:
            p = win.spawn([str(PYTHONW), '-X', 'utf8', str(PYDIR / 'recodoo_process.pyw'), str(s['dir'])], cwd=PYDIR)
            self.processing.append(p)
            log(f'recodoo {s["id"]}: processing (pid {p.pid})')
        except OSError as e:
            log(f'recodoo {s["id"]}: processing did not start: {e}')
            self.ctl.ui.flash(f'Recodoo: processing did not start ({e})', 5)

    def notifications(self) -> None:
        """state\\notify-*.json from the processing: a balloon (a click opens the folder)."""
        try:
            names = [n for n in os.listdir(STATE) if n.startswith('notify-') and n.endswith('.json')]
        except OSError:
            return
        for n in sorted(names):
            j = read_json(STATE / n, {}) or {}
            try:
                os.remove(STATE / n)
            except OSError:
                pass
            if j:
                self.ctl.ui.balloon(j.get('title', 'Mindoo'), j.get('text', ''), j.get('open'))
                self.note = ('🧠 ' + j.get('title', 'Mindoo'), time.monotonic() + 8)
