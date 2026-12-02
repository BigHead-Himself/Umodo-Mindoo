"""Results of the chats (out\\*.txt) to the clipboard or into Obsidian, with a tooltip by the mouse.

out\\clip-<id>.txt is a chat's answer (tidydoo: the speech2text-claude skill's Write; markodoo: the text the mod
wrote); out\\<id>-raw.txt the mod's fallback, the transcription as dictated. A file still open by its
writer waits for the next round (S2T_Deliver of the AutoHotkey version).
"""
from __future__ import annotations

import os
import re
import time

from . import obsidian, win
from .common import OUT, STATE, log


def read_closed(path: str) -> str | None:
    """The file's text, or None while another process still has it open."""
    import pywintypes
    import win32file
    try:
        h = win32file.CreateFile(path, win32file.GENERIC_READ, 0, None, win32file.OPEN_EXISTING, 0, None)
    except pywintypes.error:
        return None
    try:
        chunks = []
        while True:
            _, data = win32file.ReadFile(h, 1 << 20)
            if not data:
                break
            chunks.append(data)
    finally:
        h.Close()
    return b''.join(chunks).decode('utf-8-sig', errors='replace')


def pending() -> list[str]:
    try:
        return sorted(e.path for e in os.scandir(OUT) if e.is_file() and e.name.endswith('.txt'))
    except OSError:
        return []


def deliver(path: str, flash) -> None:
    """flash(text, seconds): a tooltip by the mouse."""
    name = os.path.basename(path)
    text = read_closed(path)
    if text is None:
        return
    text = text.strip(' \t\r\n')
    if not text:
        try:
            if time.time() - os.path.getmtime(path) < 5:
                return  # being written
            os.remove(path)
        except OSError:
            pass
        return
    try:
        os.remove(path)
    except OSError:
        return
    raw = '-raw' in name
    cid = re.sub(r'^clip-|-raw\.txt$|\.txt$', '', name)
    tip = win.wrap(win.preview(text), 90)
    if raw:
        tip = "Mindoo couldn't work on it; as dictated:\n" + tip
    if (STATE / f'{cid}.target').exists():  # dictated in Obsidian: it replaces its marker there
        where = obsidian.replace(cid, text)
        if where == 'closed':
            win.set_clipboard(text)
            tip = "Obsidian isn't running: on the clipboard (the note gets it when Obsidian opens)\n" + tip
        elif where:
            tip = where + '\n' + tip
        else:
            win.set_clipboard(text)
    else:
        win.set_clipboard(text)
    flash(tip, 3.0)
    log(f'delivered {len(text)} characters from {name}')
