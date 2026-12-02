"""Screen and microphone recording with ffmpeg, for a recodoo session.

Two ffmpeg processes. In one process, with the screen as its other input, ffmpeg lost about half of the
microphone's samples (measured 2026-11-28: 2.2-3.2 s of sound kept out of 5.7 s; alone it keeps all of them):
- screen.mkv (screen.log): Desktop Duplication (ddagrab, on the GPU) encoded by NVENC, 10 frames a second by
  default, the mouse pointer drawn in; gdigrab + libx264 when the GPU path fails. After the session the
  processing adds voice.flac to it as its sound track, in sync (add_voice), for watching.
- voice.flac (voice.log): the default Windows microphone (DirectShow), 16 kHz mono, lossless, every sample;
  Whisper's word times come from it (words.py).
Both files are written to the session's staging folder on C: (fast) and moved to O: with the rest at the end.
Each input gets wall-clock timestamps, so each log says when its first frame / sound packet arrived
("start: <epoch seconds>"), which maps the video and the sound onto the session's clock.
"""
from __future__ import annotations

import json
import os
import re
import subprocess
import time
from pathlib import Path

from s2t import win
from s2t.common import FFMPEG, FFPROBE, setting

AUDIO_BUFFER_MS = 50  # DirectShow delivers the microphone in packets this long; a packet's time stamp is its end


def default_mic_id() -> str:
    """The Windows default microphone's endpoint GUID (the console role), '' when there is none."""
    import ctypes
    import comtypes
    from comtypes import COMMETHOD, GUID, HRESULT, IUnknown

    class IMMDevice(IUnknown):
        _iid_ = GUID('{D666063F-1587-4E43-81F1-B948E807363F}')
        _methods_ = [
            COMMETHOD([], HRESULT, 'Activate', (['in'], ctypes.POINTER(GUID)), (['in'], ctypes.c_uint),
                      (['in'], ctypes.c_void_p), (['out'], ctypes.POINTER(ctypes.c_void_p))),
            COMMETHOD([], HRESULT, 'OpenPropertyStore', (['in'], ctypes.c_uint), (['out'], ctypes.POINTER(ctypes.c_void_p))),
            COMMETHOD([], HRESULT, 'GetId', (['out'], ctypes.POINTER(ctypes.c_wchar_p))),
            COMMETHOD([], HRESULT, 'GetState', (['out'], ctypes.POINTER(ctypes.c_uint))),
        ]

    class IMMDeviceEnumerator(IUnknown):
        _iid_ = GUID('{A95664D2-9614-4F35-A746-DE8DB63617E6}')
        _methods_ = [
            COMMETHOD([], HRESULT, 'EnumAudioEndpoints', (['in'], ctypes.c_uint), (['in'], ctypes.c_uint),
                      (['out'], ctypes.POINTER(ctypes.c_void_p))),
            COMMETHOD([], HRESULT, 'GetDefaultAudioEndpoint', (['in'], ctypes.c_uint), (['in'], ctypes.c_uint),
                      (['out'], ctypes.POINTER(ctypes.POINTER(IMMDevice)))),
        ]

    comtypes.CoInitialize()
    try:
        en = comtypes.CoCreateInstance(GUID('{BCDE0395-E52F-467C-8E3D-C4579291692E}'), IMMDeviceEnumerator,
                                       comtypes.CLSCTX_INPROC_SERVER)
        dev = en.GetDefaultAudioEndpoint(1, 0)  # eCapture, eConsole
        m = re.search(r'\{([0-9a-fA-F-]{36})\}\s*$', dev.GetId() or '')
        return m.group(1).upper() if m else ''
    except Exception:
        return ''


def dshow_audio_devices() -> list[tuple[str, str]]:
    """(name, alternative name) of the DirectShow audio capture devices."""
    r = subprocess.run([str(FFMPEG), '-hide_banner', '-list_devices', 'true', '-f', 'dshow', '-i', 'dummy'],
                       capture_output=True, timeout=20, creationflags=win.CREATE_NO_WINDOW)
    out, cur = [], None
    for line in r.stderr.decode('utf-8', 'replace').splitlines():
        m = re.search(r'\] "(.+)" \(audio\)', line)
        if m:
            cur = m.group(1)
            continue
        m = re.search(r'Alternative name "(.+)"', line)
        if m and cur:
            out.append((cur, m.group(1)))
            cur = None
    return out


def microphone() -> tuple[str, str]:
    """(name, the DirectShow input to use) per config [recodoo] audio: default / off / a device name."""
    want = setting('recodoo', 'audio')
    if want.lower() == 'off':
        return '', ''
    devs = dshow_audio_devices()
    if want.lower() != 'default':
        for name, alt in devs:
            if name.lower() == want.lower():
                return name, alt
    guid = default_mic_id()
    for name, alt in devs:
        if guid and guid in alt.upper():
            return name, alt
    return (devs[0][0], devs[0][1]) if devs else ('', '')


class Recorder:
    """Two ffmpeg processes: the screen -> <folder>\\screen.mkv (screen.log), the microphone ->
    <folder>\\voice.flac (voice.log)."""

    def __init__(self, folder: Path):
        self.folder = Path(folder)
        self.proc: subprocess.Popen | None = None   # the screen
        self.aproc: subprocess.Popen | None = None  # the microphone
        self.mic = ''
        self.mode = ''
        self.started = 0.0

    def video_args(self, gpu: bool) -> list[str]:
        fps = setting('recodoo', 'fps') or '10'
        a = [str(FFMPEG), '-hide_banner', '-nostats', '-loglevel', 'info', '-y', '-use_wallclock_as_timestamps', '1']
        if gpu:
            a += ['-f', 'lavfi', '-i', f'ddagrab=output_idx=0:framerate={fps}:draw_mouse=1',
                  '-c:v', 'h264_nvenc', '-preset', 'p4', '-rc', 'vbr', '-cq', '30']
        else:
            a += ['-f', 'gdigrab', '-framerate', fps, '-draw_mouse', '1', '-i', 'desktop',
                  '-c:v', 'libx264', '-preset', 'ultrafast', '-crf', '30', '-pix_fmt', 'yuv420p']
        return a + ['-g', str(int(float(fps)) * 5), '-fps_mode', 'passthrough', str(self.folder / 'screen.mkv')]

    def voice_args(self, mic_input: str) -> list[str]:
        return [str(FFMPEG), '-hide_banner', '-nostats', '-loglevel', 'info', '-y', '-use_wallclock_as_timestamps', '1',
                '-f', 'dshow', '-audio_buffer_size', str(AUDIO_BUFFER_MS), '-i', f'audio={mic_input}',
                '-ac', '1', '-ar', '16000', '-c:a', 'flac', str(self.folder / 'voice.flac')]

    def spawn(self, args: list[str], log_name: str) -> subprocess.Popen:
        logf = open(self.folder / log_name, 'ab')
        try:
            return win.spawn(args, cwd=self.folder, stdin=subprocess.PIPE, stdout=logf, stderr=logf, console=True)
        finally:
            logf.close()  # the child has its own handle

    def start(self) -> bool:
        """The microphone (unless [recodoo] audio is off), then the screen: the GPU path, else the CPU one.
        True when the screen records (the microphone is in self.mic: '' when it doesn't)."""
        try:
            name, mic_input = microphone()
        except Exception:
            name, mic_input = '', ''
        if mic_input:
            try:
                self.aproc = self.spawn(self.voice_args(mic_input), 'voice.log')
            except OSError:
                self.aproc = None
        ok = False
        for gpu in (True, False):
            try:
                self.proc = self.spawn(self.video_args(gpu), 'screen.log')
            except OSError:
                self.proc = None
                continue
            self.started = time.time()
            time.sleep(1.5)
            if self.proc.poll() is None:
                self.mode = 'ddagrab+nvenc' if gpu else 'gdigrab+x264'
                ok = True
                break
        if not ok:
            self.proc = None
        if self.aproc is not None and self.aproc.poll() is None:
            self.mic = name
        else:
            self.aproc = None
        return ok

    def stop(self, timeout: float = 15.0) -> None:
        """'q' to both (ffmpeg then finishes its file), then wait for them; killed after timeout."""
        running = [p for p in (self.proc, self.aproc) if p and p.poll() is None]
        for p in running:
            try:
                p.stdin.write(b'q')
                p.stdin.flush()
                p.stdin.close()
            except OSError:
                pass
        for p in running:
            try:
                p.wait(timeout)
            except subprocess.TimeoutExpired:
                p.kill()


def _log_start(path: Path) -> float | None:
    """The "start: <epoch>" of the last ffmpeg run's first input in this log (each start appends a run)."""
    try:
        text = Path(path).read_text(encoding='utf-8', errors='replace')
    except OSError:
        return None
    starts = re.findall(r'Input #0,.*?\n\s*Duration: [^,]+, start: ([0-9.]+)', text)
    return float(starts[-1]) if starts else None


def video_start(folder: Path) -> float | None:
    """The epoch time of the video's first frame, from ffmpeg's log ("Input #0 ... start: 1795832151.123")."""
    return _log_start(Path(folder) / 'screen.log')


def voice_start(folder: Path) -> float | None:
    """The epoch time of voice.flac's first sample: the first packet's arrival (voice.log) minus its length."""
    t = _log_start(Path(folder) / 'voice.log')
    return None if t is None else round(t - AUDIO_BUFFER_MS / 1000, 4)


def probe(path: Path) -> dict:
    r = subprocess.run([str(FFPROBE), '-v', 'error', '-show_entries',
                        'format=start_time,duration:stream=codec_type,codec_name,width,height,start_time',
                        '-of', 'json', str(path)], capture_output=True, timeout=60, creationflags=win.CREATE_NO_WINDOW)
    try:
        return json.loads(r.stdout.decode('utf-8', 'replace'))
    except ValueError:
        return {}


def add_voice(folder: Path, vstart: float, astart: float) -> str:
    """voice.flac into screen.mkv as its sound track, in sync (the video is copied as it is, so its times keep
    their meaning). Returns '' when done, else why not. Not twice: a screen.mkv with sound is left alone."""
    folder = Path(folder)
    video, voice, tmp = folder / 'screen.mkv', folder / 'voice.flac', folder / 'screen.tmp.mkv'
    if not video.exists() or not voice.exists():
        return 'no screen.mkv or no voice.flac'
    before = probe(video)
    if any(s.get('codec_type') == 'audio' for s in before.get('streams', [])):
        return 'screen.mkv has a sound track already'
    d = astart - vstart  # where the voice's first sample falls in the video
    a = [str(FFMPEG), '-hide_banner', '-nostats', '-loglevel', 'error', '-y', '-i', str(video)]
    a += (['-itsoffset', f'{d:.3f}'] if d >= 0 else ['-ss', f'{-d:.3f}']) + ['-i', str(voice)]
    a += ['-map', '0:v:0', '-map', '1:a:0', '-c:v', 'copy', '-c:a', 'aac', '-b:a', '64k', str(tmp)]
    try:
        r = subprocess.run(a, capture_output=True, timeout=1800, creationflags=win.CREATE_NO_WINDOW)
    except subprocess.TimeoutExpired:
        tmp.unlink(missing_ok=True)
        return 'ffmpeg took too long'
    after = probe(tmp) if tmp.exists() else {}
    kinds = [s.get('codec_type') for s in after.get('streams', [])]

    def num(x) -> float:
        try:
            return float(x)
        except (TypeError, ValueError):
            return 0.0
    dur0, dur1 = num(before.get('format', {}).get('duration')), num(after.get('format', {}).get('duration'))
    v0 = [num(s.get('start_time')) for s in before.get('streams', []) if s.get('codec_type') == 'video'][:1]
    v1 = [num(s.get('start_time')) for s in after.get('streams', []) if s.get('codec_type') == 'video'][:1]
    if r.returncode != 0 or kinds.count('video') != 1 or 'audio' not in kinds or dur1 < dur0 - 1:
        tmp.unlink(missing_ok=True)
        return f'ffmpeg exit {r.returncode}: {r.stderr.decode("utf-8", "replace")[-300:]}'
    if v0 != v1 and abs((v0 or [0])[0] - (v1 or [0])[0]) > 0.002:  # the frames' times must keep their meaning
        tmp.unlink(missing_ok=True)
        return f'the video would have moved ({v0} -> {v1})'
    os.replace(tmp, video)
    return ''
