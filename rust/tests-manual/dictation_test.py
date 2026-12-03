r"""Manual end-to-end test of the Rust daemon's dictation (tidydoo, markodoo with a pause) in --test mode.

C:\Anaconda\envs\py312\python.exe dictation_test.py [path to mindoo.exe]

Starts `mindoo.exe --test` (class S2T_Daemon_Test, state-test\, out-test\: the real daemon is not touched),
drives it with the commands AutoHotkey would post, hands transcripts in through state-test\<chat>.submit (as if
dictated), checks what lands on the clipboard, and puts the clipboard back as it was (every format).
"""
import ctypes
import os
import subprocess
import sys
import time
from pathlib import Path

import win32clipboard as wc

# The installed Mindoo (install.ps1; MINDOO_ROOT overrides it). Until 2026-12-03: C:\Users\Anon\speech2text-claude.
ROOT = Path(os.environ.get('MINDOO_ROOT') or Path(os.environ['LOCALAPPDATA'], 'Umodo', 'Mindoo'))
RUST = Path(__file__).resolve().parents[1]  # apps\mindoo\rust in the Umodo repository: the builds
STATE = ROOT / 'state-test'
EXE = Path(sys.argv[1]) if len(sys.argv) > 1 else RUST / 'target' / 'debug' / 'mindoo.exe'
user32 = ctypes.windll.user32
user32.FindWindowW.restype = ctypes.c_void_p
user32.FindWindowW.argtypes = [ctypes.c_wchar_p, ctypes.c_void_p]
user32.PostMessageW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_size_t, ctypes.c_ssize_t]


def save_clip():
    for _ in range(40):
        try:
            wc.OpenClipboard(0)
            break
        except Exception:
            time.sleep(0.05)
    out = []
    try:
        f = wc.EnumClipboardFormats(0)
        while f:
            if f not in (2, 3, 9, 14) and not (0x200 <= f <= 0x3FF):
                try:
                    out.append((f, wc.GetClipboardData(f)))
                except Exception:
                    pass
            f = wc.EnumClipboardFormats(f)
    finally:
        wc.CloseClipboard()
    return out


def restore_clip(saved):
    wc.OpenClipboard(0)
    try:
        wc.EmptyClipboard()
        for f, d in saved:
            try:
                wc.SetClipboardData(f, d)
            except Exception:
                pass
    finally:
        wc.CloseClipboard()


def clip_text():
    for _ in range(40):
        try:
            wc.OpenClipboard(0)
            break
        except Exception:
            time.sleep(0.05)
    try:
        return wc.GetClipboardData(wc.CF_UNICODETEXT) if wc.IsClipboardFormatAvailable(wc.CF_UNICODETEXT) else ''
    finally:
        wc.CloseClipboard()


def post(cmd):
    h = user32.FindWindowW('S2T_Daemon_Test', None)
    assert h, 'no test daemon window'
    user32.PostMessageW(h, 0x8531, cmd, 0)


def fields(p):
    try:
        return dict(l.split('=', 1) for l in p.read_text(encoding='utf-8').splitlines() if '=' in l)
    except OSError:
        return {}


def chats():
    out = {}
    for p in STATE.glob('*.txt'):
        if p.stem.isdigit():
            out[p.stem] = fields(p)
    return out


def wait(cond, secs, what):
    t0 = time.time()
    while time.time() - t0 < secs:
        r = cond()
        if r:
            return r
        time.sleep(0.1)
    raise TimeoutError(what)


def recording_chat(exclude=()):
    for cid in chats():
        if cid in exclude:
            continue
        r = fields(STATE / f'{cid}.role')
        if r.get('role') and (STATE / f'{cid}.txt').exists() and not (STATE / f'{cid}.release').exists():
            return cid
    return None


def delivered(before):
    t = clip_text()
    return t if t and t != before else None


def main():
    saved = save_clip()
    marker = 'mindoo-test-before-' + str(time.time())
    p = subprocess.Popen([str(EXE), '--test'])
    ok = True
    try:
        wait(lambda: user32.FindWindowW('S2T_Daemon_Test', None), 10, 'daemon window')
        print('daemon up; waiting for a ready chat...')
        wait(lambda: any(c.get('status') == 'ready' for c in chats().values()), 60, 'a ready chat')
        time.sleep(2)
        # 1. tidydoo
        wc.OpenClipboard(0); wc.EmptyClipboard(); wc.SetClipboardText(marker, wc.CF_UNICODETEXT); wc.CloseClipboard()
        post(11); time.sleep(0.2); post(18)
        cid = wait(recording_chat, 30, 'tidydoo recording')
        print('tidydoo records in', cid, fields(STATE / f'{cid}.role'))
        (STATE / f'{cid}.submit').write_text('so open the modo app, no wait, open the you modal app and check the node in obsidian', encoding='utf-8')
        t = wait(lambda: delivered(marker), 60, 'tidydoo result')
        print('tidydoo result:', repr(t))
        post(16)
        time.sleep(1.5)
        ok &= 'Umodo' in t
        # 2. markodoo with a pause: part 0 in chat A, part 1 in chat B
        for _ in range(3):
            if any(c.get('status') == 'ready' for c in chats().values()):
                break
            time.sleep(2)
        wc.OpenClipboard(0); wc.EmptyClipboard(); wc.SetClipboardText(marker, wc.CF_UNICODETEXT); wc.CloseClipboard()
        post(12); time.sleep(0.2); post(18)
        a = wait(recording_chat, 40, 'markodoo recording (A)')
        print('markodoo records in', a)
        h = user32.FindWindowW('S2T_Daemon_Test', None)
        # pause through the menu's action is UI-only; command 19 is the test hook for pause / continue
        post(19)
        wait(lambda: fields(STATE / f'{a}.role').get('park') == '1', 5, 'A parked by the pause')
        (STATE / f'{a}.submit').write_text('first, make the widget forty five pixels wide', encoding='utf-8')
        wait(lambda: (STATE / f'{fields(STATE / f"{a}.role")["dictation"]}.part-0.txt').exists(), 30, 'part 0 written')
        print('part 0 written; continue')
        post(19)
        b = wait(lambda: recording_chat(exclude=(a,)), 40, 'markodoo recording (B)')
        print('continued in', b, fields(STATE / f'{b}.role'))
        (STATE / f'{b}.submit').write_text('second, give the button a bevel and a salmon M D O label', encoding='utf-8')
        t = wait(lambda: delivered(marker), 90, 'markodoo result')
        post(16)
        print('markodoo result:', repr(t))
        ok &= ('45' in t or 'forty' in t.lower()) and 'bevel' in t.lower()
        time.sleep(2)
    except Exception as e:
        ok = False
        print('FAILED:', e)
    finally:
        try:
            post(9)
        except AssertionError:
            pass
        time.sleep(1)
        if p.poll() is None:
            p.kill()
        restore_clip(saved)
        print('clipboard restored')
        for t in STATE.glob('*.tab'):
            pid = fields(t).get('conhost')
            if pid:
                subprocess.run(['taskkill', '/T', '/F', '/PID', pid], capture_output=True)
    print('daemon.log tail:')
    print(''.join((STATE / 'daemon.log').read_text(encoding='utf-8').splitlines(True)[-25:]))
    print('mod.log tail:')
    try:
        print(''.join((STATE / 'mod.log').read_text(encoding='utf-8').splitlines(True)[-20:]))
    except OSError:
        pass
    print('PASS' if ok else 'FAIL')
    return 0 if ok else 1


if __name__ == '__main__':
    sys.exit(main())
