"""start-ai2.cmd's launcher: pythonw recodoo_ai2.pyw <recodoo folder> [--script <test .ps1>].

Opens AI2 on the recodoo in a new tab of the Windows Terminal window with the most tabs, in front (recodoo/ai2.py,
focus=True), once start-ai2.cmd and its own console window are gone. Log: state/ai2.log."""
import ctypes
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from s2t.common import log  # noqa: E402


def say(what: str) -> None:
    log(what, name='ai2.log')


def wait_for_parent(limit: float = 10.0) -> None:
    """start-ai2.cmd (the parent) ends right after starting this; its console tab closes with it."""
    k32 = ctypes.windll.kernel32
    h = k32.OpenProcess(0x00100000, False, os.getppid())  # SYNCHRONIZE
    if h:
        k32.WaitForSingleObject(h, int(limit * 1000))
        k32.CloseHandle(h)


def main(argv: list[str]) -> int:
    script = None
    if '--script' in argv:
        i = argv.index('--script')
        script = Path(argv[i + 1])
        del argv[i:i + 2]
    folder = Path(argv[0]).resolve()
    say(f'start-ai2.cmd: {folder}')
    try:
        info = json.loads((folder / 'recodoo.json').read_text(encoding='utf-8'))
        wait_for_parent()
        from recodoo import ai2
        ai2.settle_windows(say)
        where = ai2.launch(folder, info.get('cwd') or '', say, script=script, focus=True)
        say(f'start-ai2.cmd: AI2 in {where or "nothing"}')
        return 0
    except Exception as e:  # nothing shows otherwise: no console
        say(f'start-ai2.cmd failed: {e!r}')
        ctypes.windll.user32.MessageBoxW(0, f"AI2 didn't start for {folder}:\n{e!r}\n\nLog: state\\ai2.log",
                                         'Mindoo: start-ai2.cmd', 0x10 | 0x40000)
        return 1


sys.exit(main(sys.argv[1:]))
