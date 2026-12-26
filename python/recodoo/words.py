"""Recodoo word times: Whisper on the session's voice.flac after the session, for WHEN each word was said.

    python recodoo_words.pyw <session folder> [--device auto|cpu|cuda:<n>] [--model small] [--language en|auto]
                             [--align] [--why <why that device>]

The processing (mindoo.exe process: rust/src/process.rs, run_words) starts it after every session with what Mindoo's
settings say (SETTINGS.md, recodoo/whisper-...), on the least burdened of the GPUs (pick_device: nvidia-smi; the GPU
is chosen by CUDA_VISIBLE_DEVICES in PCI bus order) or on the CPU when no GPU has the memory free. The voice chats
(Claude Code's voice mode) give the better text but no word times; this says when each word was said: faster-whisper
with its VAD and word timestamps; a word starting in a silence is moved onto the speech onset (snap_to_onsets). With
--align, WhisperX's wav2vec2 alignment places the words.
Measured 2026-11-28 on 60 TTS words with known times: Whisper's own times, snapped: median error 35 ms, 90 %
within 82 ms, worst 155 ms; aligned: steadier (sd 32 ms) but 0.1 s late on average - so off by default.

Writes, in the session folder:
- words.tcore: a track in Umodo's format (formats/track.md in Umodo-Core), one word per line: `t` when it began and `d`
  how long it lasted, in microseconds, and in `v` the `word`, how `sure` Whisper is of it, the `phrase` it is in, and
  `aligned` if the alignment placed it. The first line says under `source` what ran (the model, the device and why, the
  language, how much was found, how long it took), or the `error`
- words.md: for AI1 - each phrase with its start-end, then every word with the time it starts
- words.log
"""
from __future__ import annotations

import difflib
import json
import os
import re
import subprocess
import time
import traceback
from datetime import datetime, timezone
from pathlib import Path

AUDIO_BUFFER_MS = 50  # DirectShow delivers the microphone in packets this long; a packet's time stamp is its end


def write_log(folder: Path, what: str) -> None:
    now = datetime.now()
    with open(folder / 'words.log', 'a', encoding='utf-8') as f:
        f.write(f'{now:%Y-%m-%d %H:%M:%S}.{now.microsecond // 1000:03d} {what}\n')


def write_text(path: Path, text: str) -> None:
    """Whole file at once (a new file beside it takes its place), so a reader never sees half of it."""
    tmp = path.with_name(f'{path.name}.{os.getpid()}.tmp')
    tmp.write_text(text, encoding='utf-8', newline='')
    os.replace(tmp, path)


def read_recodoo(path: Path) -> dict:
    try:
        return json.loads(path.read_text(encoding='utf-8'))
    except (OSError, ValueError):
        return {}


def seconds(time: str | None) -> float:
    """A time in a file ("2026-12-26T09:12:03.05Z") as seconds since 1970; 0 if there is none."""
    return datetime.fromisoformat(time).timestamp() if time else 0.0


def voice_start(folder: Path) -> float | None:
    """When voice.flac's first sample was: the first packet's arrival (the "start: <seconds since 1970>" of the last
    ffmpeg run in voice.log) minus its length (as rust/src/screen.rs voice_start; capture.recodoo has it too)."""
    try:
        text = (Path(folder) / 'voice.log').read_text(encoding='utf-8', errors='replace')
    except OSError:
        return None
    starts = re.findall(r'Input #0,.*?\n\s*Duration: [^,]+, start: ([0-9.]+)', text)
    return round(float(starts[-1]) - AUDIO_BUFFER_MS / 1000, 4) if starts else None


CREATE_NO_WINDOW = 0x08000000
SR = 16000


def fmt_t(ms: float) -> str:
    s = max(0.0, ms / 1000)
    return f'{int(s // 60):02d}:{s % 60:04.1f}'


def norm(word: str) -> str:
    """A word for comparing: lower case, no punctuation (inner apostrophes kept)."""
    return re.sub(r"[^\w']+", '', word.lower()).strip("'")


def match_words(a: list[str], b: list[str]) -> list[tuple[int, int]]:
    """(i, j) pairs of the same word in a and b, in order: difflib over the normalized words; a run replaced by
    a run as long (a mis-heard word) is paired up too."""
    na, nb = [norm(x) for x in a], [norm(x) for x in b]
    pairs = []
    for tag, i1, i2, j1, j2 in difflib.SequenceMatcher(None, na, nb, autojunk=False).get_opcodes():
        if tag == 'equal' or (tag == 'replace' and i2 - i1 == j2 - j1):
            pairs += list(zip(range(i1, i2), range(j1, j2)))
    return pairs


# --- the device ---------------------------------------------------------------------------------------------

def gpus(samples: int = 5) -> list[dict]:
    """nvidia-smi's GPUs, numbered in PCI bus order (as CUDA_DEVICE_ORDER=PCI_BUS_ID numbers them): name, MB
    free (the lowest seen) and % busy (the mean) over about a second. [] without nvidia-smi."""
    seen: dict[int, dict] = {}
    for i in range(samples):
        try:
            r = subprocess.run(['nvidia-smi', '--query-gpu=index,name,memory.used,memory.total,utilization.gpu',
                                '--format=csv,noheader,nounits'], capture_output=True, timeout=15,
                               creationflags=CREATE_NO_WINDOW)
        except (OSError, subprocess.TimeoutExpired):
            return []
        for line in r.stdout.decode('utf-8', 'replace').splitlines():
            p = [x.strip() for x in line.split(',')]
            if len(p) != 5 or not p[0].isdigit():
                continue
            try:
                used, total, util = float(p[2]), float(p[3]), float(p[4])
            except ValueError:
                continue
            g = seen.setdefault(int(p[0]), {'name': p[1], 'free': [], 'util': []})
            g['free'].append(total - used)
            g['util'].append(util)
        if i < samples - 1:
            time.sleep(0.2)
    return [{'index': k, 'name': g['name'], 'free_mb': min(g['free']), 'util': round(sum(g['util']) / len(g['util']), 1)}
            for k, g in sorted(seen.items()) if g['free']]


def need_mb(model: str) -> int:
    """GPU memory for Whisper (float16) and the wav2vec2 aligner, with room to spare."""
    m = model.lower()
    return 6000 if 'large' in m else 4000 if 'medium' in m else 2500


def choose_gpu(gs: list[dict], need: float) -> dict | None:
    """The least burdened GPU that has `need` MB free: the least busy one; of those within 10 points of it,
    the one with the most memory free."""
    ok = [g for g in gs if g['free_mb'] >= need]
    if not ok:
        return None
    low = min(g['util'] for g in ok)
    return max((g for g in ok if g['util'] <= low + 10), key=lambda g: g['free_mb'])


def pick_device(spec: str, model: str) -> tuple[str, str]:
    """('cuda:<n>' or 'cpu', why) for --device: auto (the least burdened GPU), cuda:<n>, cpu."""
    spec = (spec or 'auto').strip().lower()
    if spec == 'cpu' or re.fullmatch(r'cuda:\d+', spec):
        return spec, f'--device {spec}'
    gs = gpus()
    if not gs:
        return 'cpu', 'no GPU (nvidia-smi gave none)'
    state = '; '.join(f'GPU {g["index"]} {g["name"]}: {g["util"]:.0f} % busy, {g["free_mb"] / 1024:.1f} GB free' for g in gs)
    g = choose_gpu(gs, need_mb(model))
    if g is None:
        return 'cpu', f'no GPU has {need_mb(model) / 1024:.1f} GB free ({state})'
    return f'cuda:{g["index"]}', f'the least burdened GPU ({state})'


# --- Whisper and the alignment ------------------------------------------------------------------------------

def load_voice(path: Path):
    """voice.flac as 16 kHz mono float32 samples (numpy), all of them in order. A file ffmpeg didn't get to
    finish (killed) is read as far as it goes."""
    import av
    import numpy as np
    parts = []
    with av.open(str(path)) as c:
        rs = av.AudioResampler(format='flt', layout='mono', rate=SR)
        try:
            for frame in c.decode(c.streams.audio[0]):
                for f in rs.resample(frame):
                    parts.append(f.to_ndarray().reshape(-1))
        except av.error.FFmpegError:
            pass
        for f in rs.resample(None):
            parts.append(f.to_ndarray().reshape(-1))
    return np.concatenate(parts).astype(np.float32) if parts else np.zeros(0, np.float32)


# The Whisper models loaded (never freed: see transcribe).
_KEEP: list = []


def transcribe(audio, device: str, model_name: str, language: str | None) -> tuple[list[dict], dict]:
    """faster-whisper with its VAD (no hallucinated words in the silences) and word timestamps:
    [{start, end, text, words: [{s, e, w, sure}]}] in seconds of the audio, and what it found."""
    kind = 'cuda' if device.startswith('cuda') else 'cpu'
    if kind == 'cuda':
        import torch  # noqa: F401  (puts torch's CUDA libraries, which CTranslate2 also needs, on the DLL path)
    from faster_whisper import WhisperModel

    def load(local_only: bool):
        return WhisperModel(model_name, device=kind, device_index=0, compute_type='float16' if kind == 'cuda' else 'int8',
                            local_files_only=local_only)
    try:
        model = load(True)
    except Exception:
        model = load(False)  # not on disk yet: downloaded once
    # Kept until the process ends: after a long run with word timestamps on CUDA, freeing the model crashed
    # (a C++ exception in its destructor, the process aborted with 0xC0000409 before writing anything; 2026-12-04,
    # a 31-minute session). recodoo_words.pyw ends with os._exit, so it is never freed.
    _KEEP.append(model)
    segs, info = model.transcribe(audio, language=language, beam_size=5, word_timestamps=True, vad_filter=True,
                                  condition_on_previous_text=False)
    out = []
    for s in segs:
        ws = [{'s': float(w.start), 'e': float(w.end), 'w': w.word.strip(), 'sure': round(float(w.probability), 3)}
              for w in (s.words or []) if w.word.strip()]
        if ws:
            out.append({'start': float(s.start), 'end': float(s.end), 'text': s.text.strip(), 'words': ws})
    return out, {'language': info.language, 'language-sure': round(float(info.language_probability), 3),
                 'audio-seconds': round(float(info.duration), 1),
                 'speech-seconds': round(float(getattr(info, 'duration_after_vad', 0) or 0), 1)}


def snap_to_onsets(segments: list[dict], audio) -> int:
    """A word whose start falls in a silence starts where the speech does: Whisper stretches a word over the
    pause before it, and a phrase's first word starts where the VAD's padded chunk does (up to 0.4 s early).
    Speech onsets from Silero VAD (faster-whisper's), unpadded but for 30 ms. Returns how many starts moved."""
    import bisect
    from faster_whisper.vad import VadOptions, get_speech_timestamps
    regions = get_speech_timestamps(audio, VadOptions(speech_pad_ms=30, min_silence_duration_ms=150,
                                                      min_speech_duration_ms=0))
    onsets = [r['start'] / SR for r in regions]
    moved = 0
    for seg in segments:
        for w in seg['words']:
            i = bisect.bisect_right(onsets, w['s'] + 0.03)
            if i < len(onsets) and onsets[i] < w['e'] - 0.03:
                w['s'] = onsets[i]
                moved += 1
    return moved


def align(segments: list[dict], audio, language: str, device: str, log) -> int:
    """WhisperX's wav2vec2 alignment, phrase by phrase: a word it places gets its start and end from it (aligned); the
    rest keep Whisper's own. Returns how many words it placed."""
    import torch
    from whisperx.alignment import align as wx_align, load_align_model
    dev = 'cuda' if device.startswith('cuda') else 'cpu'
    model, meta = load_align_model(language_code=language, device=dev)
    placed = 0
    for seg in segments:
        ws = seg['words']
        try:
            res = wx_align([{'start': seg['start'], 'end': seg['end'], 'text': seg['text']}], model, meta, audio, dev,
                           return_char_alignments=False)
        except Exception as e:
            log(f'align: the phrase at {seg["start"]:.1f} s: {e}')
            continue
        aw = [w for s in res.get('segments', []) for w in s.get('words', [])]
        for i, j in match_words([w['w'] for w in ws], [w.get('word', '') for w in aw]):
            a = aw[j]
            s0, e0 = a.get('start'), a.get('end')
            if s0 is None or e0 is None or not (seg['start'] - 0.5 <= s0 <= e0 <= seg['end'] + 0.5):
                continue
            ws[i].update({'s': float(s0), 'e': float(e0), 'aligned': True})
            placed += 1
        for k in range(1, len(ws)):  # in order, whatever mix of sources
            if ws[k]['s'] < ws[k - 1]['s']:
                ws[k]['s'] = ws[k - 1]['s']
            ws[k]['e'] = max(ws[k]['e'], ws[k]['s'])
    del model
    if dev == 'cuda':
        torch.cuda.empty_cache()
    return placed


# --- output -------------------------------------------------------------------------------------------------

def line(record: dict) -> str:
    return json.dumps(record, ensure_ascii=False, separators=(',', ':')) + '\n'


def write_track(folder: Path, segs: list[dict], voice_from: float, info: dict) -> None:
    """words.tcore: what ran, then the words with the time that each was said."""
    device = ''.join(c if c.isalnum() or c == '-' else '-' for c in os.environ.get('COMPUTERNAME', '').strip().lower())
    text = line({'umodo': 'track/1', 'track': f'{device or "this-device"}/mindoo/mindoo.word', 'kind': 'mindoo.word/1',
                 'shape': 'event', 'source': {'program': 'mindoo', **info}})
    for k, seg in enumerate(segs, 1):
        for w in seg['words']:
            t, end = (round((voice_from + s) * 1e6) for s in (w['s'], w['e']))
            v = {'word': w['w'], 'sure': w['sure'], 'phrase': k}
            if w.get('aligned'):
                v['aligned'] = True
            text += line({'t': t, 'd': max(0, end - t), 'v': v})
    write_text(folder / 'words.tcore', text)


def write_md(folder: Path, segs: list[dict], to_ms, info: dict) -> None:
    md = []
    for seg in segs:
        ws = seg['words']
        md.append(f'- [{fmt_t(to_ms(ws[0]["s"]))}–{fmt_t(to_ms(ws[-1]["e"]))}] {seg["text"]}')
        md.append('  ' + ' · '.join(f'{fmt_t(to_ms(w["s"]))} {w["w"]}' for w in ws))
    how = ('word times placed by wav2vec2 alignment (WhisperX; about 0.1 s late), the rest Whisper\'s own'
           if info.get('aligned') else 'word times Whisper\'s own (within about 0.1 s for most words)')
    head = ['# Words, timed (Whisper)', '',
            f'Whisper {info.get("whisper")} on voice.flac (the microphone, recorded during the session), {how}. '
            'FOR TIMING ONLY: the words can be wrong, names especially; transcript.md has the better text. '
            'Times are minutes:seconds from the session start, as in timeline.md. Each phrase: start-end and its '
            'text, then every word with the time it starts.', '']
    if not md:
        md = ['(Whisper heard no speech)']
    write_text(folder / 'words.md', '\n'.join(head + md) + '\n')


def main(argv: list[str]) -> int:
    folder = Path(argv[0])

    def arg(name: str, default: str) -> str:
        return argv[argv.index(name) + 1] if name in argv and argv.index(name) + 1 < len(argv) else default
    dev = arg('--device', 'auto')

    def log(what: str) -> None:
        write_log(folder, what)

    t0 = time.time()
    model_name = arg('--model', '') or 'small'
    lang = (arg('--language', '') or 'en').strip().lower()
    language = None if lang in ('', 'auto') else lang
    why = arg('--why', '--device ' + dev)
    if dev in ('auto', 'cuda'):
        dev, why = pick_device('auto', model_name)
    if dev.startswith('cuda:'):  # before torch / CTranslate2 load: the chosen GPU is the only one they see
        os.environ['CUDA_DEVICE_ORDER'] = 'PCI_BUS_ID'
        os.environ['CUDA_VISIBLE_DEVICES'] = dev.split(':', 1)[1]
    info = {'whisper': model_name, 'device': dev, 'why': why, 'language': language or 'auto',
            'started': datetime.fromtimestamp(t0, timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')}
    try:
        cap = read_recodoo(folder / 'capture.recodoo')
        epoch0 = seconds(cap.get('from') or read_recodoo(folder / '_.recodoo').get('from'))
        astart = next((seconds(m.get('from')) for m in cap.get('media', []) if m.get('shows') == 'voice'), 0) or voice_start(folder)
        voice = folder / 'voice.flac'
        if not voice.exists() or not astart or not epoch0:
            raise RuntimeError(f'no voice.flac, or no time for it (voice start {astart}, session start {epoch0})')
        audio = load_voice(voice)
        log(f'voice.flac: {len(audio) / SR:.1f} s; Whisper {model_name} on {dev} ({why})')
        try:
            segs, found = transcribe(audio, dev, model_name, language)
        except Exception as e:
            if dev == 'cpu':
                raise
            log(f'Whisper on {dev} failed ({str(e)[:300]}); again on the CPU')
            dev = 'cpu'
            info['device'] = f'cpu (the GPU failed: {str(e)[:200]})'
            segs, found = transcribe(audio, 'cpu', model_name, language)
        info.update(found)
        info['whisper-seconds'] = round(time.time() - t0, 1)
        info['aligned'] = 0
        if segs and '--align' in argv:
            try:
                info['aligned'] = align(segs, audio, language or found['language'], dev, log)
            except Exception:
                log('alignment failed, Whisper\'s own word times kept: ' + traceback.format_exc(limit=4).replace('\n', ' | '))
        try:
            info['snapped'] = snap_to_onsets(segs, audio) if segs else 0
        except Exception:
            log('snapping to the speech onsets failed: ' + traceback.format_exc(limit=4).replace('\n', ' | '))
        info['words'] = sum(len(s['words']) for s in segs)
        info['phrases'] = len(segs)
        info['seconds'] = round(time.time() - t0, 1)
        write_md(folder, segs, lambda s: (astart + s - epoch0) * 1000, info)
        write_track(folder, segs, astart, info)
        log(f'{info["words"]} words in {len(segs)} phrases ({info["aligned"]} aligned), language {info.get("language")}, '
            f'{info["seconds"]} s')
        return 0
    except Exception:
        info['error'] = traceback.format_exc(limit=6)
        info['seconds'] = round(time.time() - t0, 1)
        write_track(folder, [], 0, info)
        log('failed: ' + info['error'].replace('\n', ' | '))
        return 1
