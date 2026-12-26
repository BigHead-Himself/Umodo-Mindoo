//! Screen and microphone recording with ffmpeg, for a recodoo session (as python\recodoo\screen.py).
//!
//! Two ffmpeg processes. In one process, with the screen as its other input, ffmpeg lost about half of the
//! microphone's samples (measured 2026-11-28: 2.2-3.2 s of sound kept out of 5.7 s; alone it keeps all of them):
//! - screen.mkv (screen.log): Desktop Duplication (ddagrab, on the GPU) encoded by NVENC, 10 frames a second by
//!   default, the mouse pointer drawn in; gdigrab + libx264 when the GPU path fails. After the session the
//!   processing adds voice.flac to it as its sound track, in sync (add_voice), for watching.
//! - voice.flac (voice.log): the default Windows microphone (DirectShow), 16 kHz mono, lossless, every sample;
//!   Whisper's word times come from it (words.py).
//!
//! Each input gets wall-clock timestamps, so each log says when its first frame / sound packet arrived
//! ("start: <epoch seconds>"), which maps the video and the sound onto the session's clock.
//!
//! Pauses (Mindoo's menu, 2026-12-01): both recordings end at a pause and start again at Continue as segments of
//! their own (screen-2.mkv / voice-2.flac with screen-2.log / voice-2.log, ...). At the end merge() puts them back
//! into one screen.mkv and one voice.flac on the session's clock: the video jumps over each pause (no frames in it),
//! the voice has silence there, so a time in either file still means start + that time, as without pauses.
//!
//! A screen recording that stops by itself (2026-12-04: ddagrab's `AcquireNextFrame failed: 887a0026`,
//! DXGI_ERROR_ACCESS_LOST, at Ctrl+Alt+Delete; also a display mode change or a driver reset) is started again in the
//! same segment as soon as the screen can be captured (`restart_screen`, every 2 s): screen-<n>r<k>.mkv with its own
//! log, merged with the others at the end (the gap jumped over, as a pause).
//!
//! No recording outlives the capture process (2026-12-25): its ffmpegs are in a job Windows ends with it. (2026-12-23
//! the capture went within seconds of its start and ffmpeg recorded the screen for 2 h 43 min, unseen.)

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::{config, util, win};

/// DirectShow delivers the microphone in packets this long; a packet's time stamp is its end.
pub const AUDIO_BUFFER_MS: f64 = 50.0;

/// The Windows default microphone's endpoint GUID (the console role), "" when there is none.
pub fn default_mic_id() -> String {
    use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eConsole};
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
    unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED);
        let id = (|| -> windows::core::Result<String> {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let dev = en.GetDefaultAudioEndpoint(eCapture, eConsole)?;
            let p = dev.GetId()?;
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as _));
            Ok(s)
        })()
        .unwrap_or_default();
        if init.is_ok() {
            CoUninitialize();
        }
        // "{0.0.1.00000000}.{guid}": the last {...}
        let id = id.trim_end();
        match (id.rfind('{'), id.ends_with('}')) {
            (Some(i), true) if id.len() - i == 38 => id[i + 1..id.len() - 1].to_uppercase(),
            _ => String::new(),
        }
    }
}

fn ffmpeg() -> Command {
    let mut c = Command::new(config::FFMPEG);
    c.args(["-hide_banner"]);
    c
}

pub use crate::util::{run, wait};

/// (name, alternative name) of the DirectShow audio capture devices.
pub fn dshow_audio_devices() -> Vec<(String, String)> {
    let mut c = ffmpeg();
    c.args(["-list_devices", "true", "-f", "dshow", "-i", "dummy"]);
    let Some((_, _, err)) = run(c, Duration::from_secs(20)) else { return Vec::new() };
    let text = String::from_utf8_lossy(&err);
    let mut out = Vec::new();
    let mut cur: Option<String> = None;
    for line in text.lines() {
        if let (Some(a), true) = (line.find("] \""), line.trim_end().ends_with("\" (audio)")) {
            let rest = &line[a + 3..];
            if let Some(b) = rest.rfind("\" (audio)") {
                cur = Some(rest[..b].to_string());
                continue;
            }
        }
        if let Some(i) = line.find("Alternative name \"") {
            let rest = &line[i + 18..];
            if let (Some(b), Some(name)) = (rest.rfind('"'), cur.take()) {
                out.push((name, rest[..b].to_string()));
            }
        }
    }
    out
}

/// (name, the DirectShow input to use) per config [recodoo] audio: default / off / a device name.
pub fn microphone(devices: &mut Option<Vec<(String, String)>>) -> (String, String) {
    let want = config::setting("recodoo", "audio");
    if want.eq_ignore_ascii_case("off") {
        return (String::new(), String::new());
    }
    let guid = default_mic_id();
    for attempt in 0..2 {
        if devices.is_none() || attempt == 1 {
            *devices = Some(dshow_audio_devices());
        }
        let devs = devices.as_ref().unwrap();
        if !want.eq_ignore_ascii_case("default") && !want.is_empty() {
            if let Some((n, a)) = devs.iter().find(|(n, _)| n.eq_ignore_ascii_case(&want)) {
                return (n.clone(), a.clone());
            }
        }
        if !guid.is_empty() {
            if let Some((n, a)) = devs.iter().find(|(_, a)| a.to_uppercase().contains(&guid)) {
                return (n.clone(), a.clone());
            }
        }
        if attempt == 1 {
            return devs.first().cloned().unwrap_or_default();
        }
    }
    (String::new(), String::new())
}

/// One stretch of recording between pauses: segment 1 writes screen.mkv / voice.flac (and screen.log / voice.log),
/// segment n >= 2 screen-n.mkv / voice-n.flac (screen-n.log / voice-n.log).
pub struct Segment {
    pub n: u32,
    pub screen: Option<Child>,
    pub voice: Option<Child>,
    pub mode: String,
    pub mic: String,
    /// Epoch seconds: asked to start, stopped.
    pub started: f64,
    pub ended: Option<f64>,
    pub screen_ok: bool,
    pub voice_ok: bool,
    /// The screen recording started again after it stopped by itself: (video, log) of each new part, in order.
    pub screen_extra: Vec<(String, String)>,
    /// When the running screen recording was found stopped (None while it runs), and the last try to restart it.
    pub screen_lost: Option<Instant>,
    pub screen_try: Option<Instant>,
}

pub fn names(n: u32) -> (String, String, String, String) {
    if n <= 1 {
        ("screen.mkv".into(), "screen.log".into(), "voice.flac".into(), "voice.log".into())
    } else {
        (format!("screen-{n}.mkv"), format!("screen-{n}.log"), format!("voice-{n}.flac"), format!("voice-{n}.log"))
    }
}

impl Segment {
    pub fn files(&self) -> (String, String, String, String) {
        names(self.n)
    }

    pub fn video_start(&self, dir: &Path) -> Option<f64> {
        log_start(&dir.join(self.files().1))
    }

    pub fn voice_start(&self, dir: &Path) -> Option<f64> {
        log_start(&dir.join(self.files().3)).map(|t| ((t - AUDIO_BUFFER_MS / 1000.0) * 10000.0).round() / 10000.0)
    }

    /// The segment's screen recordings with their first frame's time: the first one, then those started again.
    pub fn screen_parts(&self, dir: &Path) -> Vec<(String, f64)> {
        let mut out = Vec::new();
        if self.screen_ok {
            if let Some(t) = self.video_start(dir) {
                out.push((self.files().0, t));
            }
        }
        for (f, l) in &self.screen_extra {
            if let Some(t) = log_start(&dir.join(l)) {
                out.push((f.clone(), t));
            }
        }
        out
    }

    pub fn json(&self, dir: &Path) -> serde_json::Value {
        let (sv, _, vf, _) = self.files();
        serde_json::json!({
            "n": self.n, "started": self.started, "ended": self.ended, "mode": self.mode, "mic": self.mic,
            "screen": if self.screen_ok { Some(sv) } else { None }, "video_start": self.video_start(dir),
            "voice": if self.voice_ok { Some(vf) } else { None }, "voice_start": if self.voice_ok { self.voice_start(dir) } else { None },
            "screen_restarts": self.screen_extra.iter().map(|(f, l)| serde_json::json!({"file": f, "video_start": log_start(&dir.join(l))})).collect::<Vec<_>>(),
        })
    }
}

pub struct Recorder {
    pub dir: PathBuf,
    devices: Option<Vec<(String, String)>>,
    /// Ends the ffmpegs with this process, however it ends.
    job: Option<win::Job>,
}

impl Recorder {
    pub fn new(dir: &Path) -> Recorder {
        let job = win::Job::new();
        if job.is_none() {
            util::log_in(dir, "capture.log", "no job for the recordings: they would run on if the capture crashed");
        }
        Recorder { dir: dir.to_path_buf(), devices: None, job }
    }

    fn video_args(&self, gpu: bool, file: &str) -> Vec<String> {
        let fps = config::setting("recodoo", "fps");
        let fps = if fps.is_empty() { "10".to_string() } else { fps };
        let mut a: Vec<String> = ["-nostats", "-loglevel", "info", "-y", "-use_wallclock_as_timestamps", "1"].map(String::from).to_vec();
        if gpu {
            a.extend(["-f".into(), "lavfi".into(), "-i".into(), format!("ddagrab=output_idx=0:framerate={fps}:draw_mouse=1")]);
            a.extend(["-c:v", "h264_nvenc", "-preset", "p4", "-rc", "vbr", "-cq", "30"].map(String::from));
        } else {
            a.extend(["-f", "gdigrab", "-framerate", &fps, "-draw_mouse", "1", "-i", "desktop"].map(String::from));
            a.extend(["-c:v", "libx264", "-preset", "ultrafast", "-crf", "30", "-pix_fmt", "yuv420p"].map(String::from));
        }
        let gop = (fps.parse::<f64>().unwrap_or(10.0) as i64 * 5).to_string();
        a.extend(["-g".into(), gop, "-fps_mode".into(), "passthrough".into(), file.to_string()]);
        a
    }

    fn voice_args(&self, mic_input: &str, file: &str) -> Vec<String> {
        let mut a: Vec<String> = ["-nostats", "-loglevel", "info", "-y", "-use_wallclock_as_timestamps", "1"].map(String::from).to_vec();
        a.extend(["-f".into(), "dshow".into(), "-audio_buffer_size".into(), (AUDIO_BUFFER_MS as i64).to_string()]);
        a.extend(["-i".into(), format!("audio={mic_input}")]);
        a.extend(["-ac", "1", "-ar", "16000", "-c:a", "flac", file].map(String::from));
        a
    }

    /// ffmpeg with its output appended to `log`; 'q' on its stdin ends it.
    fn spawn(&self, args: &[String], log: &str) -> std::io::Result<Child> {
        let logf = std::fs::OpenOptions::new().create(true).append(true).open(self.dir.join(log))?;
        let mut c = ffmpeg();
        c.args(args).current_dir(&self.dir).stdin(Stdio::piped()).stdout(Stdio::from(logf.try_clone()?)).stderr(Stdio::from(logf));
        let p = win::spawn(&mut c, true)?;
        if self.job.as_ref().is_some_and(|j| !j.add(&p)) {
            util::log_in(&self.dir, "capture.log", &format!("ffmpeg {} is not in the job: it would run on if the capture crashed", p.id()));
        }
        Ok(p)
    }

    /// Segment n: the microphone (unless [recodoo] audio is off), then the screen: the GPU path, else the CPU one
    /// (1.5 s each to see it keeps running).
    pub fn start(&mut self, n: u32) -> Segment {
        let (sv, sl, vf, vl) = names(n);
        let mut seg = Segment {
            n,
            screen: None,
            voice: None,
            mode: String::new(),
            mic: String::new(),
            started: util::now_s(),
            ended: None,
            screen_ok: false,
            voice_ok: false,
            screen_extra: Vec::new(),
            screen_lost: None,
            screen_try: None,
        };
        let (name, mic_input) = microphone(&mut self.devices);
        if !mic_input.is_empty() {
            seg.voice = self.spawn(&self.voice_args(&mic_input, &vf), &vl).ok();
        }
        for gpu in [true, false] {
            let Ok(mut p) = self.spawn(&self.video_args(gpu, &sv), &sl) else { continue };
            std::thread::sleep(Duration::from_millis(1500));
            if p.try_wait().ok().flatten().is_none() {
                seg.mode = if gpu { "ddagrab+nvenc" } else { "gdigrab+x264" }.into();
                seg.screen = Some(p);
                seg.screen_ok = true;
                break;
            }
        }
        if seg.voice.as_mut().is_some_and(|p| p.try_wait().ok().flatten().is_none()) {
            seg.mic = name;
            seg.voice_ok = true;
        } else {
            seg.voice = None;
        }
        seg
    }

    /// The segment's screen recording stopped by itself: one try to start it again (the way it ran: Desktop
    /// Duplication or gdigrab), into screen-<n>r<k>.mkv. True when it runs 1.5 s later. While the secure desktop
    /// (Ctrl+Alt+Delete) is shown, Desktop Duplication can't start: the caller tries again a little later.
    pub fn restart_screen(&mut self, seg: &mut Segment) -> bool {
        let k = seg.screen_extra.len() + 2;
        let (file, log) = (format!("screen-{}r{k}.mkv", seg.n), format!("screen-{}r{k}.log", seg.n));
        let gpu = !seg.mode.starts_with("gdigrab");
        let _ = std::fs::remove_file(self.dir.join(&log));
        let Ok(mut p) = self.spawn(&self.video_args(gpu, &file), &log) else { return false };
        std::thread::sleep(Duration::from_millis(1500));
        if p.try_wait().ok().flatten().is_some() {
            let _ = std::fs::remove_file(self.dir.join(&file));
            return false;
        }
        if !seg.screen_ok {
            seg.mode = if gpu { "ddagrab+nvenc" } else { "gdigrab+x264" }.into();
        }
        seg.screen = Some(p);
        seg.screen_extra.push((file, log));
        seg.screen_lost = None;
        true
    }

    /// 'q' to both (ffmpeg then finishes its file), then waits for them; killed after `timeout`.
    pub fn stop(seg: &mut Segment, timeout: Duration) {
        let mut running: Vec<Child> = [seg.screen.take(), seg.voice.take()].into_iter().flatten().collect();
        for p in running.iter_mut() {
            if let Some(mut i) = p.stdin.take() {
                let _ = i.write_all(b"q");
                let _ = i.flush();
            }
        }
        for p in running.iter_mut() {
            wait(p, timeout);
        }
        seg.ended = Some(util::now_s());
    }
}

/// The "start: <epoch>" of the last ffmpeg run's first input in this log (each start appends a run):
/// "Input #0, ..." then "  Duration: N/A, start: 1795832151.123000, bitrate: ...".
pub fn log_start(path: &Path) -> Option<f64> {
    let bytes = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let mut found = None;
    let mut after_input = false;
    for line in text.lines() {
        if line.starts_with("Input #0,") {
            after_input = true;
            continue;
        }
        if after_input {
            if let (Some(_), Some(i)) = (line.find("Duration:"), line.find(", start: ")) {
                let rest = &line[i + 9..];
                let num: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
                if let Ok(v) = num.parse::<f64>() {
                    found = Some(v);
                }
            }
            after_input = false;
        }
    }
    found
}

/// The epoch time of screen.mkv's first frame (screen.log).
pub fn video_start(dir: &Path) -> Option<f64> {
    log_start(&dir.join("screen.log"))
}

/// The epoch time of voice.flac's first sample: the first packet's arrival (voice.log) minus its length.
pub fn voice_start(dir: &Path) -> Option<f64> {
    log_start(&dir.join("voice.log")).map(|t| ((t - AUDIO_BUFFER_MS / 1000.0) * 10000.0).round() / 10000.0)
}

/// ffprobe's JSON about a file: format start_time/duration, streams' codec_type/name, size, start_time.
pub fn probe(path: &Path) -> serde_json::Value {
    let mut c = Command::new(config::FFPROBE);
    c.args(["-v", "error", "-show_entries", "format=start_time,duration:stream=codec_type,codec_name,width,height,start_time", "-of", "json"])
        .arg(path);
    run(c, Duration::from_secs(60))
        .and_then(|(_, out, _)| serde_json::from_slice(&out).ok())
        .unwrap_or_else(|| serde_json::json!({}))
}

fn num(v: &serde_json::Value) -> f64 {
    match v {
        serde_json::Value::String(s) => s.parse().unwrap_or(0.0),
        serde_json::Value::Number(n) => n.as_f64().unwrap_or(0.0),
        _ => 0.0,
    }
}

pub fn duration(path: &Path) -> f64 {
    num(&probe(path)["format"]["duration"])
}

/// The segments of one kind back into one file on the session's clock: `parts` = (file, start epoch) in order;
/// the result is `out` (screen.mkv / voice.flac), starting at the first part's start. The video is copied with the
/// pauses jumped over (each part's first frame at its own start); the voice is re-encoded with silence in the
/// pauses. The parts are deleted once the result checks out (its length = last start - first start + the last
/// part's length, within a second); else they stay and the first part keeps the name `out`. Returns the start.
pub fn merge(dir: &Path, parts: &[(String, f64)], out: &str, audio: bool, log: &dyn Fn(&str)) -> Option<f64> {
    if parts.is_empty() {
        return None;
    }
    let first_name = |n: &str| -> String {
        let (stem, ext) = n.rsplit_once('.').unwrap_or((n, ""));
        format!("{stem}-1.{ext}")
    };
    // The first part is recorded as `out` itself: renamed to x-1 for the merge.
    let mut parts: Vec<(String, f64)> = parts.to_vec();
    if parts.len() == 1 {
        if parts[0].0 != out {
            let _ = std::fs::rename(dir.join(&parts[0].0), dir.join(out));
        }
        return Some(parts[0].1);
    }
    if parts[0].0 == out {
        let to = first_name(out);
        if std::fs::rename(dir.join(out), dir.join(&to)).is_err() {
            log(&format!("merge {out}: could not rename the first part"));
            return Some(parts[0].1);
        }
        parts[0].0 = to;
    }
    let list_name = format!("{}-parts.txt", out.split('.').next().unwrap_or("parts"));
    let mut list = String::from("ffconcat version 1.0\n");
    for (i, (f, start)) in parts.iter().enumerate() {
        list.push_str(&format!("file '{f}'\n"));
        if let Some((_, next)) = parts.get(i + 1) {
            list.push_str(&format!("duration {:.6}\n", (next - start).max(0.0)));
        }
    }
    let _ = std::fs::write(dir.join(&list_name), &list);
    let mut c = ffmpeg();
    c.args(["-nostats", "-loglevel", "error", "-y", "-f", "concat", "-i", &list_name]);
    if audio {
        c.args(["-af", "aresample=async=1:first_pts=0", "-ac", "1", "-ar", "16000", "-c:a", "flac"]);
    } else {
        c.args(["-c", "copy"]);
    }
    c.arg(out).current_dir(dir);
    let t0 = Instant::now();
    let res = run(c, Duration::from_secs(1800));
    let want = parts.last().map(|(f, s)| s - parts[0].1 + duration(&dir.join(f))).unwrap_or(0.0);
    let got = if dir.join(out).exists() { duration(&dir.join(out)) } else { 0.0 };
    let ok = res.as_ref().is_some_and(|r| r.0 == 0) && got > 0.0 && (got - want).abs() < 1.0;
    if ok {
        for (f, _) in &parts {
            let _ = std::fs::remove_file(dir.join(f));
        }
        let _ = std::fs::remove_file(dir.join(&list_name));
        log(&format!("{out}: {} parts merged ({got:.1} s, {:.1} s to merge)", parts.len(), t0.elapsed().as_secs_f64()));
    } else {
        let why = res.map(|r| String::from_utf8_lossy(&r.2).chars().rev().take(300).collect::<String>().chars().rev().collect::<String>()).unwrap_or_else(|| "ffmpeg did not run".into());
        log(&format!("{out}: merge failed (length {got:.1} s, wanted {want:.1} s): {why}; the parts stay"));
        let _ = std::fs::remove_file(dir.join(out));
        let _ = std::fs::rename(dir.join(&parts[0].0), dir.join(out));
    }
    Some(parts[0].1)
}

/// voice.flac into screen.mkv as its sound track, in sync (the video is copied as it is, so its times keep their
/// meaning). "" when done, else why not. Not twice: a screen.mkv with sound is left alone.
pub fn add_voice(dir: &Path, vstart: f64, astart: f64) -> String {
    let (video, voice, tmp) = (dir.join("screen.mkv"), dir.join("voice.flac"), dir.join("screen.tmp.mkv"));
    if !video.exists() || !voice.exists() {
        return "no screen.mkv or no voice.flac".into();
    }
    let before = probe(&video);
    let kinds = |p: &serde_json::Value| -> Vec<String> {
        p["streams"].as_array().map(|a| a.iter().map(|s| s["codec_type"].as_str().unwrap_or("").to_string()).collect()).unwrap_or_default()
    };
    if kinds(&before).iter().any(|k| k == "audio") {
        return "screen.mkv has a sound track already".into();
    }
    let d = astart - vstart; // where the voice's first sample falls in the video
    let mut c = ffmpeg();
    c.args(["-nostats", "-loglevel", "error", "-y", "-i"]).arg(&video);
    if d >= 0.0 {
        c.args(["-itsoffset", &format!("{d:.3}")]);
    } else {
        c.args(["-ss", &format!("{:.3}", -d)]);
    }
    c.arg("-i").arg(&voice);
    c.args(["-map", "0:v:0", "-map", "1:a:0", "-c:v", "copy", "-c:a", "aac", "-b:a", "64k"]).arg(&tmp);
    let Some((code, _, err)) = run(c, Duration::from_secs(1800)) else {
        let _ = std::fs::remove_file(&tmp);
        return "ffmpeg took too long".into();
    };
    let after = if tmp.exists() { probe(&tmp) } else { serde_json::json!({}) };
    let k = kinds(&after);
    let (dur0, dur1) = (num(&before["format"]["duration"]), num(&after["format"]["duration"]));
    let vstart_of = |p: &serde_json::Value| -> Option<f64> {
        p["streams"].as_array()?.iter().find(|s| s["codec_type"] == "video").map(|s| num(&s["start_time"]))
    };
    if code != 0 || k.iter().filter(|x| *x == "video").count() != 1 || !k.iter().any(|x| x == "audio") || dur1 < dur0 - 1.0 {
        let _ = std::fs::remove_file(&tmp);
        let e = String::from_utf8_lossy(&err);
        let tail: String = e.chars().rev().take(300).collect::<Vec<_>>().into_iter().rev().collect();
        return format!("ffmpeg exit {code}: {tail}");
    }
    let (v0, v1) = (vstart_of(&before), vstart_of(&after));
    if v0 != v1 && (v0.unwrap_or(0.0) - v1.unwrap_or(0.0)).abs() > 0.002 {
        let _ = std::fs::remove_file(&tmp);
        return format!("the video would have moved ({v0:?} -> {v1:?})");
    }
    if std::fs::rename(&tmp, &video).is_err() {
        let _ = std::fs::remove_file(&video);
        if std::fs::rename(&tmp, &video).is_err() {
            return "could not replace screen.mkv".into();
        }
    }
    String::new()
}
