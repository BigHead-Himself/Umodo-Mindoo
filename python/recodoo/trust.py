"""AI2's folder trusted in both accounts beforehand, so its chat starts without Claude Code's "Accessing workspace
... Is this a project you created or one you trust?" dialog (2026-12-01: AI2 in C:\\WORKSPACE\\UMOD stopped there
under claude-c, which had never opened that folder; claude-b trusts all of C:\\WORKSPACE).

Claude Code keeps the trust in <config dir>\\.claude.json, projects["C:/path/with/slashes"].hasTrustDialogAccepted,
and a folder counts as trusted when it or any folder above it is. A folder not trusted yet gets the same entry the
dialog's "Yes, I trust this folder" writes. Running chats rewrite .claude.json too, so: an atomic replace, and the
entry checked again after a moment (written again if a chat's own save dropped it)."""
from __future__ import annotations

import json
import os
import time
from pathlib import Path

ACCOUNTS = ('c', 'b')
NEW_ENTRY = {
    'allowedTools': [], 'mcpContextUris': [], 'mcpServers': {}, 'enabledMcpjsonServers': [],
    'disabledMcpjsonServers': [], 'hasTrustDialogAccepted': True,
    'hasClaudeMdExternalIncludesApproved': False, 'hasClaudeMdExternalIncludesWarningShown': False,
}


def key_of(folder: str) -> str:
    p = os.path.abspath(folder).replace('\\', '/').rstrip('/')
    if len(p) >= 2 and p[1] == ':':
        p = p[0].upper() + p[1:]
    return p if len(p) > 2 else p + '/'  # a drive root: "C:/"


def chain(key: str) -> list[str]:
    """The folder and every folder above it, as .claude.json keys."""
    out, k = [], key
    while True:
        out.append(k)
        up = k.rstrip('/').rsplit('/', 1)[0]
        if not up or up == k.rstrip('/'):
            break
        k = up + '/' if len(up) == 2 and up[1] == ':' else up
        if k in out:
            break
    return out


def trusted(projects: dict, key: str) -> bool:
    lower = {k.lower(): v for k, v in projects.items()}
    return any(isinstance(v := lower.get(k.lower()), dict) and v.get('hasTrustDialogAccepted') for k in chain(key))


def _read(path: Path) -> dict:
    return json.loads(path.read_text(encoding='utf-8'))


def _write(path: Path, data: dict) -> None:
    tmp = path.with_name(path.name + f'.mindoo-{os.getpid()}.tmp')
    tmp.write_text(json.dumps(data, indent=2, ensure_ascii=False), encoding='utf-8')
    for _ in range(20):
        try:
            os.replace(tmp, path)
            return
        except PermissionError:  # a chat has it open right now
            time.sleep(0.1)
    tmp.unlink(missing_ok=True)
    raise PermissionError(f'{path} stayed locked')


def _wait_lock(path: Path, limit: float = 3.0) -> None:
    """A chat saving .claude.json may hold <file>.lock (a directory or a file); wait for it, unless it is stale."""
    lock = path.with_name(path.name + '.lock')
    t0 = time.monotonic()
    while lock.exists() and time.monotonic() - t0 < limit:
        try:
            if time.time() - lock.stat().st_mtime > 10:
                return
        except OSError:
            return
        time.sleep(0.1)


def ensure(folder: str, log=print, accounts=ACCOUNTS, home: Path | None = None) -> list[str]:
    """Trusts folder in each account that doesn't trust it (or a folder above it) yet. Returns the accounts
    changed. Never raises: at worst the dialog shows as before."""
    key = key_of(folder)
    changed = []
    for acct in accounts:
        path = (home or Path.home()) / f'.claude-{acct}' / '.claude.json'
        try:
            if not path.exists() or trusted(_read(path).get('projects') or {}, key):
                continue
            for attempt in range(3):
                _wait_lock(path)
                data = _read(path)
                projects = data.setdefault('projects', {})
                if not trusted(projects, key):
                    entry = projects.get(key)
                    if isinstance(entry, dict):
                        entry['hasTrustDialogAccepted'] = True
                    else:
                        projects[key] = dict(NEW_ENTRY)
                    _write(path, data)
                time.sleep(1.0)  # a chat saving its own copy meanwhile would drop the entry
                if trusted(_read(path).get('projects') or {}, key):
                    changed.append(acct)
                    log(f'AI2: {key} trusted in claude-{acct}')
                    break
            else:
                log(f'AI2: {key} could not be trusted in claude-{acct} (its chats kept writing over it)')
        except Exception as e:
            log(f'AI2: trusting {key} in claude-{acct} failed: {e!r}')
    return changed
