"""The chats: ghost Claude Code chats, each in a headless console of its own, used for one recording each.

A chat is `conhost.exe --headless claude ...` (no window anywhere, so starting one never shows or activates
anything): [tidydoo] model / effort (Haiku, low) on the account with the most usage left, the session settings in
..\\settings.json (voice mode hold-to-talk with autoSubmit, notifications off, only the mod in ..\\mod),
CLAUDE_CODE_SKIP_PROMPT_HISTORY (no transcript: not in /resume), no MCP servers. Its mod (mod\\hooks\\
register.tsx) reports in state\\<id>.txt and does what state\\<id>.role says with the transcript: tidydoo (the
speech2text-claude skill tidies it), markodoo (the main ideas in Markdown), or recodoo (logged for the session).

Files in state\\ per chat id: .tab (ours: the conhost pid, start time, account), .txt (the mod's status:
ready / released / cancelled / submitted / done / nothing, and the claude pid), .role (ours, before
recording), .stop (the holder's stop file), .release (ours, once the holder let go), .target (an Obsidian
marker), .submit (a test: text the mod sends as if dictated).
"""
from __future__ import annotations

import os
import sys
import time
from pathlib import Path

from . import win
from .common import (ROOT, STATE, PYDIR, PYTHONW, best_account, claude_exe, clean_env, log, new_id, now_ms,
                     read_fields, setting, setting_num, write_fields)

CONHOST = str(Path(os.environ.get('SystemRoot', r'C:\Windows')) / 'System32' / 'conhost.exe')
HOLD = PYDIR / 's2t' / 'hold.py'


class Chat:
    __slots__ = ('id', 'status', 'pid', 'time', 'account', 'tab', 'tab_time', 'alive', 'tab_alive')

    def __init__(self, cid: str):
        self.id = cid
        self.status = ''
        self.pid = 0
        self.time = 0
        self.account = ''
        self.tab = 0
        self.tab_time = 0
        self.alive = False
        self.tab_alive = False


def chats() -> dict[str, Chat]:
    """The chats from state\\: <id>.txt is the mod's, <id>.tab ours (pwsh= in the AutoHotkey version's)."""
    out: dict[str, Chat] = {}
    try:
        names = os.listdir(STATE)
    except OSError:
        return out
    for name in names:
        cid, ext = os.path.splitext(name)
        if ext not in ('.txt', '.tab') or not cid or not cid[0].isalnum() or '.' in cid:
            continue
        c = out.setdefault(cid, Chat(cid))
        r = read_fields(STATE / name)
        if ext == '.txt':
            c.status = r.get('status', '')
            c.pid = int(r.get('pid') or 0)
            c.time = int(r.get('time') or 0)
            c.account = r.get('account', c.account)
        else:
            c.tab = int(r.get('conhost') or r.get('pwsh') or 0)
            c.tab_time = int(r.get('time') or 0)
            c.account = c.account or r.get('account', '')
    for c in out.values():
        c.alive = win.alive(c.pid)
        c.tab_alive = win.alive(c.tab)
    return out


def launch(reason: str = '') -> str:
    """A new chat in a headless console; its id."""
    cid = new_id()
    acct = best_account()
    env = clean_env(acct, {'CLAUDE_CODE_SKIP_PROMPT_HISTORY': '1', 'CLAUDE_CODE_DISABLE_TERMINAL_TITLE': '1',
                           'S2T_ID': cid, 'S2T_ACCOUNT': acct})
    model, effort = setting('tidydoo', 'model') or 'haiku', setting('tidydoo', 'effort') or 'low'
    args = [CONHOST, '--headless', claude_exe(), '--model', model, '--effort', effort,
            '--settings', str(ROOT / 'settings.json'), '--permission-mode', 'acceptEdits', '--strict-mcp-config']
    try:
        p = win.spawn(args, cwd=ROOT, env=env)
    except OSError as e:
        log(f'new chat {cid}: could not start ({e})')
        return ''
    write_fields(STATE / f'{cid}.tab', {'conhost': p.pid, 'time': now_ms(), 'account': acct})
    log(f'new chat {cid} (account {acct}, conhost {p.pid}){": " + reason if reason else ""}')
    return cid


def end(c: Chat, why: str) -> None:
    log(f'ending chat {c.id}: {why}')
    if c.tab and c.tab_alive and win.exe_name(c.tab).lower() == 'conhost.exe':
        win.kill_tree(c.tab)
    elif c.pid:
        win.kill_tree(c.pid)


def remove_files(cid: str) -> None:
    for name in os.listdir(STATE):
        if name.startswith(cid + '.'):
            try:
                os.remove(STATE / name)
            except OSError:
                pass


def set_role(cid: str, role: str, **extra) -> None:
    write_fields(STATE / f'{cid}.role', {'role': role, **extra, 'time': now_ms()})


def start_holder(c: Chat, max_s: float):
    """Space into the chat's console every 30 ms until state\\<id>.stop: voice mode records."""
    stop = STATE / f'{c.id}.stop'
    try:
        stop.unlink()
    except OSError:
        pass
    try:
        return win.spawn([str(PYTHONW), '-I', '-S', str(HOLD), str(c.pid), str(stop), str(int(max_s))])
    except OSError as e:
        log(f'holder for {c.id} did not start: {e}')
        return None


def stop_holder(cid: str, cancel: bool) -> None:
    try:
        (STATE / f'{cid}.stop').write_text('cancel' if cancel else 'send', encoding='utf-8')
    except OSError:
        pass


def write_release(cid: str, why: str, cancel: bool, mode: str) -> None:
    write_fields(STATE / f'{cid}.release', {'why': why, 'cancel': 1 if cancel else 0, 'mode': mode, 'time': now_ms()})


class Pool:
    """Keeps chats ready, ends stuck ones, clears finished ones' files (S2T_Upkeep of the AHK version)."""

    def __init__(self):
        self.used: set[str] = set()       # taken for a recording
        self.launched: dict[str, float] = {}  # id -> monotonic launch time
        self.tries = 0
        self.last_launch = 0.0
        self.want = 1                     # ready chats wanted (a recodoo session asks for one more)
        self.paused_until = 0.0

    def virgin(self, cs: dict[str, Chat] | None = None, min_age_ms: int = 0) -> Chat | None:
        """The newest chat that is up and unused."""
        cs = cs if cs is not None else chats()
        best = None
        now = now_ms()
        for c in cs.values():
            if c.status == 'ready' and c.alive and c.id not in self.used and now - c.time >= min_age_ms:
                if best is None or c.id > best.id:
                    best = c
        return best

    def starting(self, cs: dict[str, Chat]) -> list[str]:
        """Chats launched in the last 60 s that aren't up yet. One that is up, taken, or already gone (its files
        cleared: e.g. a recodoo voice chat cancelled at once) is no longer starting (2026-11-28: such a chat
        used to count for its whole first minute, so a dictation right after waited for a chat that never came)."""
        out = []
        for cid, t in list(self.launched.items()):
            c = cs.get(cid)
            age = time.monotonic() - t
            if age > 60 or cid in self.used or (c and c.status) or (c is None and age > 5):
                del self.launched[cid]
                continue
            out.append(cid)
        return out

    def take(self, c: Chat) -> None:
        self.used.add(c.id)

    def upkeep(self) -> dict[str, Chat]:
        cs = chats()
        now = now_ms()
        max_age = setting_num('speech2text-claude', 'chat_max_age_minutes') * 60_000
        for c in cs.values():
            age = now - c.time
            if c.status == 'nothing' and (STATE / f'{c.id}.target').exists():
                from . import obsidian
                obsidian.replace(c.id, '')  # nothing dictated: the marker comes out of the note
            role = read_fields(STATE / f'{c.id}.role').get('role', '')
            long_wait = 600_000 if role == 'recodoo' else 180_000
            if c.alive and ((c.status in ('done', 'nothing') and age > 10_000)
                            or (c.status in ('released', 'submitted', 'cancelled') and age > long_wait)):
                end(c, f'{c.status} for {age // 1000} s')
            elif c.alive and c.status == 'ready' and c.id not in self.used and age > max_age:
                end(c, f'ready but {age // 60000} min old: a fresh one instead')
            elif not c.alive and not c.tab_alive and (c.status or now - c.tab_time > 120_000):
                remove_files(c.id)
                self.used.discard(c.id)
            elif not c.status and c.tab_alive and now - c.tab_time > 120_000:
                end(c, 'never came up in 2 min')  # e.g. a question nobody can answer
        ready = [c for c in cs.values() if c.status == 'ready' and c.alive and c.id not in self.used
                 and now - c.time <= max_age]
        if ready:
            self.tries = 0
        if len(ready) + len(self.starting(cs)) < self.want and time.monotonic() >= self.paused_until:
            if self.tries >= 3 and time.monotonic() - self.last_launch < 120:
                return cs  # three launches in a row brought none up: wait two minutes before the next
            self.tries += 1
            self.last_launch = time.monotonic()
            cid = launch(f'{len(ready)} ready, {self.want} wanted')
            if cid:
                self.launched[cid] = time.monotonic()
        return cs
