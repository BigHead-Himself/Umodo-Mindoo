"""The Mindoo daemon (tidydoo, markodoo, recodoo; see s2t\\daemon.py and ..\\README.md).

C:\\Anaconda\\envs\\py312\\pythonw.exe s2t_daemon.pyw [--ahk <AutoHotkey window>] [--cmd <command>]
Started by AutoHotkey (S2T_Send in Functions AHK V1.ahk) when its hidden window isn't there; a second start
hands its command to the running one and exits.
"""
import faulthandler
import os
import sys
import traceback

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

from s2t.common import STATE, log  # noqa: E402

STATE.mkdir(exist_ok=True)
_crash = open(STATE / 'daemon-crash.log', 'a', encoding='utf-8')
faulthandler.enable(file=_crash)

try:
    from s2t.daemon import main
    sys.exit(main(sys.argv[1:]))
except SystemExit:
    raise
except BaseException:
    log('daemon died: ' + traceback.format_exc().replace('\n', ' | '))
    raise
