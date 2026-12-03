"""Shared paths, settings, logging and account choice for Mindoo (tidydoo, markodoo, recodoo).

Everything here is plain Python (no Win32). Since 2026-12-02 Mindoo is Rust (rust\\, bin\\mindoo.exe) except
Whisper's word times (recodoo\\words.py, recodoo_words.pyw), the one user of this file; the rest of the old Python
is in .old\\2026-12-02 python before rust process.
"""
from __future__ import annotations

import configparser
import json
import os
import shutil
import threading
import time
from pathlib import Path

# Mindoo's folder: MINDOO_ROOT, else the one above python\ (2026-12-03: installed in %LOCALAPPDATA%\Umodo\Mindoo).
ROOT = Path(os.environ.get('MINDOO_ROOT') or Path(__file__).resolve().parents[2])
STATE = ROOT / 'state'
OUT = ROOT / 'out'
PROMPTS = ROOT / 'prompts'
PYDIR = ROOT / 'python'
PYTHONW = Path(r'C:\Anaconda\envs\py312\pythonw.exe')
PYTHON = Path(r'C:\Anaconda\envs\py312\python.exe')
HOME = Path.home()
ACCOUNTS = {'c': HOME / '.claude-c', 'b': HOME / '.claude-b'}
MEMORY_DIR = HOME / '.claude-c' / 'projects' / 'C--Users-Anon' / 'memory'
MISSPELLINGS = MEMORY_DIR / 'voice-transcription-misspellings.md'
ADHOC = Path(r'C:\WORKSPACE\N-ALL\.obsidian\plugins\adhoc')
FFMPEG = Path(r'F:\SOFTWARE\FFMPEG\bin\ffmpeg.exe')
FFPROBE = Path(r'F:\SOFTWARE\FFMPEG\bin\ffprobe.exe')


def claude_exe() -> str:
    return shutil.which('claude') or str(HOME / '.local' / 'bin' / 'claude.exe')


def now_ms() -> int:
    return int(time.time() * 1000)


def new_id() -> str:
    """yyyymmddhhmmssmmm, the local time: ids sort in the order they were made (as AutoHotkey's A_Now A_MSec)."""
    t = time.time()
    return time.strftime('%Y%m%d%H%M%S', time.localtime(t)) + f'{int(t * 1000) % 1000:03d}'


# --- settings (config.ini, read at each use) -------------------------------------------------------------

DEFAULTS = {
    'speech2text-claude': {
        'max_minutes': '10',          # a forgotten dictation is sent by itself after this
        'ready_chats': '1',           # chats kept ready for the next dictation
        'chat_max_age_minutes': '30', # a ready chat older than this is replaced (account choice stays current)
    },
    'tidydoo': {
        'model': 'haiku',             # the hidden chats' model and effort (the skill tidies in the chat itself)
        'effort': 'low',
    },
    'markodoo': {
        'model': 'sonnet',            # one completion by the chat's mod (prompts\markodoo.md)
        'effort': 'medium',
    },
    'recodoo': {
        'raw_dir': r'O:\Mindoos\raw',
        'out_dir': r'O:\Mindoos',
        'staging_dir': r'C:\Users\Anon\AppData\Local\Mindoo\raw',
        'max_minutes': '60',
        'voice_chunk_minutes': '4',
        'fps': '10',
        'audio': 'default',           # default (the Windows default microphone), off, or a DirectShow device name
        'no_keys_in': 'KeePass.exe, KeePassXC.exe, 1Password.exe, Bitwarden.exe, CredentialUIBroker.exe, consent.exe, LogonUI.exe',
        'whisper_model': 'small',     # word times after the session (recodoo\words.py)
        'whisper_language': 'en',     # or auto
        'whisper_device': 'auto',     # the least burdened GPU; cuda:<n>; cpu
        'whisper_align': 'off',       # on: WhisperX's wav2vec2 alignment places the words
        'whisper_timeout_minutes': '20',
        'ai1_model': 'opus',
        'ai1_effort': 'xhigh',
        'ai1_timeout_minutes': '45',
        'ai2_default_cwd': r'C:\Users\Anon',
        'ai2_model': '',              # empty: the account's own default (settings.json)
        'ai2_effort': '',
        'projects': 'UMOD, META, HPPY, POLO, BIGH, OPNX, UNKW',
    },
}


def setting(section: str, key: str) -> str:
    # The user's own user.ini (%APPDATA%\Mindoo, outside Mindoo's folder; MINDOO_USER_INI overrides it) wins over
    # config.ini, as in the Rust code (config.rs).
    user_ini = os.environ.get('MINDOO_USER_INI') or os.path.join(os.environ.get('APPDATA', ''), 'Mindoo', 'user.ini')
    for ini in (user_ini, ROOT / 'config.ini'):
        cp = configparser.ConfigParser(interpolation=None, inline_comment_prefixes=(';',))
        try:
            cp.read(ini, encoding='utf-8')
        except Exception:
            continue
        v = cp.get(section, key, fallback=None)
        if v is not None and v.strip() != '':
            return v.strip()
    return DEFAULTS.get(section, {}).get(key, '').strip()


def setting_num(section: str, key: str) -> float:
    try:
        return float(setting(section, key))
    except ValueError:
        return float(DEFAULTS[section][key])


# --- logging ---------------------------------------------------------------------------------------------

_log_lock = threading.Lock()


def log(what: str, name: str = 'daemon.log', folder: Path | None = None) -> None:
    path = (folder or STATE) / name
    t = time.time()
    line = time.strftime('%Y-%m-%d %H:%M:%S', time.localtime(t)) + f'.{int(t * 1000) % 1000:03d} {what}\n'
    with _log_lock:
        try:
            path.parent.mkdir(parents=True, exist_ok=True)
            if path.exists() and path.stat().st_size > 300_000:
                os.replace(path, str(path) + '.old')
            with open(path, 'a', encoding='utf-8') as f:
                f.write(line)
        except OSError:
            pass


# --- small files ------------------------------------------------------------------------------------------

def read_fields(path: Path) -> dict:
    """key=value lines (the chats' state files)."""
    out = {}
    try:
        text = Path(path).read_text(encoding='utf-8-sig')
    except OSError:
        return out
    for line in text.splitlines():
        k, sep, v = line.partition('=')
        if sep:
            out[k.strip()] = v.strip()
    return out


def write_text(path: Path, text: str) -> None:
    """Whole file at once (a temp file, then renamed), so a reader never sees half of it."""
    path = Path(path)
    tmp = path.with_name(path.name + f'.{os.getpid()}.tmp')
    tmp.write_text(text, encoding='utf-8', newline='')  # line ends as given (\n), not translated to \r\n
    os.replace(tmp, path)


def write_fields(path: Path, fields: dict) -> None:
    write_text(path, ''.join(f'{k}={str(v).replace(chr(10), " ").replace(chr(13), " ")}\n' for k, v in fields.items()))


def write_json(path: Path, data) -> None:
    write_text(path, json.dumps(data, ensure_ascii=False, indent=2))


def read_json(path: Path, default=None):
    try:
        return json.loads(Path(path).read_text(encoding='utf-8-sig'))
    except (OSError, ValueError):
        return default


# --- accounts ---------------------------------------------------------------------------------------------

def usage_left(account: str) -> float:
    """100 minus the higher of the 5-hour and 7-day figures in <config>\\usage\\latest.json (written by the
    status line, ~\\.claude-c\\usage\\statusline.js); a window whose reset time has passed counts as 0 %.
    No file: -1."""
    j = read_json(ACCOUNTS[account] / 'usage' / 'latest.json')
    if not isinstance(j, dict):
        return -1
    now = time.time()
    used = 0.0
    for w in ('five_hour', 'seven_day'):
        x = j.get(w) or {}
        try:
            if x.get('used_percentage') is not None and float(x.get('resets_at') or 0) > now:
                used = max(used, float(x['used_percentage']))
        except (TypeError, ValueError):
            pass
    return 100 - used


def best_account() -> str:
    """The account with the most usage left (a tie: c), as s2t-tab.ps1 chose it."""
    return 'b' if usage_left('b') > usage_left('c') else 'c'


def clean_env(account: str, extra: dict | None = None) -> dict:
    """An environment for a claude of our own: the account's config dir, and none of the variables a Claude
    Code session hands its children (a chat started with them keeps no transcript or mixes up its parent)."""
    env = dict(os.environ)
    for v in ('CLAUDECODE', 'CLAUDE_CODE_CHILD_SESSION', 'CLAUDE_CODE_ENTRYPOINT', 'CLAUDE_CODE_SESSION_KIND',
              'CLAUDE_PID', 'CLAUDE_CODE_SSE_PORT', 'CLAUDE_CODE_SESSION_ID', 'CLAUDE_AGENT_SDK_VERSION'):
        env.pop(v, None)
    env['CLAUDE_CONFIG_DIR'] = str(ACCOUNTS[account])
    if extra:
        env.update({k: str(v) for k, v in extra.items()})
    return env
