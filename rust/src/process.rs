//! Recodoo processing: a captured session folder -> word times, timeline, transcript, frames -> O: -> AI1 -> the
//! recodoo folder (the port of python\recodoo\process.py, 2026-12-02).
//!
//! mindoo process <session folder> [--no-ai1] [--again]   (--again: word times, timeline and frames anew)
//! mindoo process --file <raw session folder>              (the single-stage AI1 files its recodoo: step 8)
//! 1. words.tcore/.md: Whisper on voice.flac (python recodoo_words.pyw: Whisper stays Python) on the least
//!    burdened GPU, for when each word was said
//! 2. transcript.md/.tcore from voice\ (the chats' logs: interim text with times, then the final text per chunk);
//!    each sentence timed by Whisper's times of its words (else by when it showed in the live transcription)
//! 3. timeline.md: speech, windows, web pages, Explorer selections, clicks (with the UI element), typing,
//!    shortcuts, the clipboard, pauses and the drawings made with Drawdoo (✏️) in one list, with the frames taken at
//!    those moments; drawdoos.md, drawdoo-steps.tcore and drawdoos\: what was drawn in the session
//! 4. frames\ + frames.md: screenshots from screen.mkv at clicks (+ a crop around the pointer), window changes,
//!    sentences, the words "this / these / those / here" (+ a crop around the pointer) and every 20 s (not in pauses)
//! 5. voice.flac into screen.mkv as its sound track (in sync), for watching
//! 6. the folder moves from the staging dir on C: to recodoo/raw-folder (O:\Mindoos\raw)
//! 7. AI1: `claude -p` with the menu's (or recodoo/ai1-model, recodoo/ai1-effort) on the account with the most usage left, no
//!    transcript kept (--no-session-persistence), no hooks or mods, reading anything and writing only into
//!    raw\<id>\recodoo (prompts\recodoo-ai1.md, with the settings' projects): recodoo.md (the task), _.recodoo
//!    (title, summary, places, mindoo:name), maybe more files
//! 8. O:\Mindoos\<PROJECT>__<name>\: recodoo-#####.md (numbers go on rising across all the folders: one more than
//!    the highest ever given, kept in O:\Mindoos\.last-recodoo-number), screenshots\, AI1's other files,
//!    _.recodoo, start-ai2.cmd (double-click: AI2, a visible chat named <name>), and "raw stream.lnk"; a balloon
//!    says it's ready. The project and name chosen in Mindoo's menu (the session's _.recodoo) win over AI1's.
//! 9. With the menu's "AI2 at once" button on (the session's _.recodoo mindoo:auto-ai2): AI2 starts on it by itself
//!    (ai2.rs: a new tab in the Windows Terminal window with the most tabs, the focus left where it is). Off: recodoo-<the
//!    folder's name> goes to the clipboard, for any chat to take it over, and it waits in the menu's list (handover.rs)
//!
//! Dual Stage off in the menu (the session's _.recodoo has one AI that does both, 2026-12-02): no hidden AI1 and no AI2.
//! Steps 7-9 become one visible chat (scripts\ai1.ps1 in a new tab, as AI2's; the menu's AI1 model and effort): it writes recodoo.md
//! and _.recodoo as AI1 does, files them with `mindoo process --file <raw>` (step 8; it prints the folder), then
//! carries the task out itself. The AI1 model and effort chosen in the menu are
//! used in both cases.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use crate::util::{cut, show, truthy};
use crate::words::{fmt_t, match_words, norm};
use crate::accounts::{Accounts, Wait};
use crate::{accounts, ai2, behind, config, drawdoo, files, github, handover, screen, targets, util, win};

/// Drawdoo operations that change what is drawn (a frame is taken once each is done)
const DRAWN: [&str; 20] = [
    "drew", "extended", "inserted", "moved", "rotated", "scaled", "deleted-points", "deleted-segments", "pasted", "joined",
    "closed", "arrow", "aligned", "colour", "thickness", "curvature", "took back", "did again", "dissolved", "simplified",
];
/// said while pointing: a frame (and a crop around the pointer) then
const POINTING: [&str; 4] = ["this", "these", "those", "here"];

/// The user's projects, in their order and spelt as in their settings, and UNKW. Compared ignoring case.
pub fn projects() -> Vec<String> {
    let mut ps: Vec<String> = config::setting_things("projects", "project").iter().filter_map(|p| Some(p["project"].as_str()?.trim().to_string())).collect();
    if !ps.iter().any(|p| p.eq_ignore_ascii_case("UNKW")) {
        ps.push("UNKW".into());
    }
    ps
}

/// A project as the user spells it (`p` in any case), else `p` in upper case.
pub fn canonical_project(p: &str) -> String {
    let p = p.trim();
    projects().into_iter().find(|x| x.eq_ignore_ascii_case(p)).unwrap_or_else(|| p.to_uppercase())
}

/// What AI1 is told about each project: `- NAME - about`, one line each (UNKW left out: the prompt has it).
fn projects_text() -> String {
    let mut t = String::new();
    for p in config::setting_things("projects", "project") {
        let (name, about) = (show(&p["project"]), p["about"].as_str().unwrap_or("").trim().to_string());
        if !name.eq_ignore_ascii_case("UNKW") {
            t.push_str(&if about.is_empty() { format!("     - {name}\n") } else { format!("     - {name} - {about}\n") });
        }
    }
    t
}

fn dead_mark(accent: &str) -> &'static str {
    match accent {
        "´" | "'" => "\u{301}",
        "`" => "\u{300}",
        "^" => "\u{302}",
        "~" => "\u{303}",
        "¨" | "\"" => "\u{308}",
        _ => "",
    }
}

/// Unicode NFC (a letter and its accent as one character), through Windows.
fn nfc(s: &str) -> String {
    use windows_sys::Win32::Globalization::{NormalizationC, NormalizeString};
    let src: Vec<u16> = s.encode_utf16().collect();
    let mut dst = vec![0u16; src.len() * 3 + 8];
    let n = unsafe { NormalizeString(NormalizationC, src.as_ptr(), src.len() as i32, dst.as_mut_ptr(), dst.len() as i32) };
    if n <= 0 { s.to_string() } else { String::from_utf16_lossy(&dst[..n as usize]) }
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// Splits after . ! ? … followed by white space (Python: re.split(r'(?<=[.!?…])\s+', text)).
fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() && cur.chars().last().is_some_and(|p| ".!?…".contains(p)) {
            out.push(std::mem::take(&mut cur));
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            continue;
        }
        cur.push(c);
        i += 1;
    }
    out.push(cur);
    out
}

fn base_name(p: &str) -> String {
    p.rsplit(['\\', '/']).next().unwrap_or(p).to_string()
}

/// A frame wanted at a moment (pri: which moment a frame is taken at when several fall within 1.5 s, lowest wins).
#[derive(Clone)]
struct Want {
    t: f64,
    pri: u8,
    why: String,
    xy: Option<(i64, i64)>,
}

struct Frame {
    t: f64,
    t0: f64,
    pri: u8,
    xy: Option<(i64, i64)>,
    items: Vec<Want>,
    why: String,
}

/// A session gets at most this many frames per minute of it (and at least FRAMES_MIN, however short it is).
const FRAMES_PER_MIN: usize = 20;
const FRAMES_MIN: usize = 200;

/// Two frames of a video less than this apart, in seconds, count as one: they have the same time.
const SAME: f64 = 0.0005;

fn frame_limit(ms: f64) -> usize {
    ((ms / 60000.0 * FRAMES_PER_MIN as f64).ceil() as usize).max(FRAMES_MIN)
}

/// At most `limit` of the frames (sorted by time), from the session's start to its end: sentences and the ones every
/// 20 s go first, then drawings, clicks, words said while pointing and window changes; each time the one closest to
/// another frame, so crowded moments get thinner and quiet ones keep theirs. (Until 2026-12-26 a fixed 200, and what
/// came after the 200th was cut off: the last 18 minutes of a 48-minute session had no frame.)
fn thin(mut v: Vec<Frame>, limit: usize) -> Vec<Frame> {
    while v.len() > limit.max(1) {
        let gap = |i: usize| {
            let before = if i > 0 { v[i].t - v[i - 1].t } else { f64::MAX };
            let after = if i + 1 < v.len() { v[i + 1].t - v[i].t } else { f64::MAX };
            before.min(after)
        };
        let i = (0..v.len()).min_by(|&a, &b| (v[a].pri <= 2).cmp(&(v[b].pri <= 2)).then(gap(a).total_cmp(&gap(b)))).unwrap_or(0);
        v.remove(i);
    }
    v
}

#[derive(Default)]
struct Drawn {
    intervals: Vec<(f64, f64)>,
    ops: Vec<Value>,
    selections: Vec<Value>,
    /// How the user saw the drawings, whenever that changed.
    seen: Vec<(f64, String)>,
    targets: HashMap<String, Value>,
}

impl Drawn {
    fn on(&self, t: f64) -> bool {
        self.intervals.iter().any(|(a, b)| *a <= t && t <= *b)
    }
}

fn target_key(file: &Value, object: &Value) -> String {
    format!("{}\u{1}{}", show(file), show(object))
}

pub struct Session {
    pub dir: PathBuf,
    info: Value,
    cap: Value,
    epoch0: f64,
    words: Option<Vec<Value>>,
    mouse: Option<Vec<(f64, i64, i64)>>,
}

impl Session {
    pub fn new(dir: &Path) -> Session {
        let info = files::session(dir).unwrap_or_else(|| json!({}));
        let cap = files::capture(dir).unwrap_or_else(|| json!({}));
        let epoch0 = cap["epoch0"].as_f64().or(info["start"].as_f64()).unwrap_or(0.0);
        Session { dir: dir.to_path_buf(), info, cap, epoch0, words: None, mouse: None }
    }

    fn log(&self, what: &str) {
        util::log_in(&self.dir, "process.log", what);
    }

    /// The records of one of its tracks, their times in milliseconds since it began.
    /// When the session began, in microseconds since 1970: what its times count from.
    fn clock(&self) -> i64 {
        files::micros(self.epoch0)
    }

    fn records(&self, name: &str) -> Vec<Value> {
        files::records(&files::track(&self.dir, name), self.clock())
    }

    fn write_track(&self, name: &str, records: &[Value]) {
        let _ = files::write_track(&self.dir, name, records, self.clock());
    }

    fn id(&self) -> String {
        self.info["id"].as_str().map(String::from).unwrap_or_else(|| win::file_name(&self.dir))
    }

    fn ended(&self) -> f64 {
        self.cap["ended"].as_f64().or(self.info["end"].as_f64()).unwrap_or_else(util::now_s)
    }

    fn video_start(&self) -> Option<f64> {
        self.cap["screen"]["video_start"].as_f64().or_else(|| screen::video_start(&self.dir))
    }

    fn voice_start(&self) -> Option<f64> {
        self.cap["voice"]["start"].as_f64().or_else(|| screen::voice_start(&self.dir))
    }

    /// The pauses (session ms): the capture's, else the daemon's (the session's _.recodoo).
    fn pauses(&self) -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        if let Some(a) = self.cap["pauses"].as_array().filter(|a| !a.is_empty()) {
            for p in a {
                if let Some(t) = p["t"].as_f64() {
                    out.push((t, p["t_end"].as_f64().unwrap_or((self.ended() - self.epoch0) * 1000.0)));
                }
            }
        } else if let Some(a) = self.info["pauses"].as_array() {
            for p in a {
                if let Some(s) = p["start"].as_f64() {
                    let e = p["end"].as_f64().unwrap_or(self.ended());
                    out.push(((s - self.epoch0) * 1000.0, (e - self.epoch0) * 1000.0));
                }
            }
        }
        out
    }

    // --- word times (Whisper) -----------------------------------------------------------------------------------

    /// python recodoo_words.pyw (a process of its own: CUDA, and the GPU's memory is freed when it ends; it picks
    /// the least burdened GPU, or the CPU): words.tcore / words.md. Without them everything else still
    /// works.
    fn run_words(&mut self) {
        self.words = None;
        for n in ["words.tcore", "words.md"] {
            let _ = std::fs::remove_file(self.dir.join(n));
        }
        if !self.dir.join("voice.flac").exists() {
            self.log("words: no voice.flac (no microphone in this session)");
            return;
        }
        let dev = config::setting("recodoo/whisper-device");
        let dev = if dev.is_empty() { "auto".to_string() } else { dev.to_lowercase() };
        let mut why = if dev != "auto" { format!("the setting whisper-device: {dev}") } else { String::new() };
        let mut dev = dev;
        // On the processor it can take about as long as somebody spoke.
        let limit = (config::setting_num("recodoo/whisper-timeout-minutes").max(1.0) * 60.0).max(self.ended() - self.epoch0);
        for attempt in 0..2 {
            let mut c = Command::new(config::PYTHON);
            // faulthandler: a crash in Whisper's native code still leaves the Python stack in words.err.
            c.args(["-X", "utf8", "-X", "faulthandler"]).arg(config::python_dir().join("recodoo_words.pyw")).arg(&self.dir).current_dir(config::python_dir());
            c.args(["--device", &dev, "--model", &config::setting("recodoo/whisper-model"), "--language", &config::setting("recodoo/whisper-language")]);
            if config::setting_on("recodoo/whisper-align") {
                c.arg("--align");
            }
            if !why.is_empty() {
                c.args(["--why", &why]);
            }
            let t0 = Instant::now();
            let res = util::run(c, Duration::from_secs_f64(limit));
            let (code, died) = match &res {
                None => ("did not start".to_string(), false),
                Some((code, _, err)) => {
                    if *code != 0 {
                        let tail = &err[err.len().saturating_sub(20000)..];
                        let _ = std::fs::write(self.dir.join("words.err"), tail);
                    }
                    if t0.elapsed().as_secs_f64() >= limit - 1.0 {
                        ("timeout".to_string(), false)
                    } else {
                        // 0 done, 1 failed with its error in words.tcore's first line; anything else: the process died (2026-12-04:
                        // -1073740791, 0xC0000409, an abort inside CTranslate2 before anything was written).
                        (code.to_string(), *code != 0 && *code != 1)
                    }
                }
            };
            let i = files::source(&files::track(&self.dir, "words")).unwrap_or_else(|| json!({}));
            let mut line = format!(
                "words: exit {code} after {:.0} s: {} words, {} placed by the alignment, on {} ({})",
                t0.elapsed().as_secs_f64(),
                i["words"].as_i64().unwrap_or(0),
                i["aligned"].as_i64().unwrap_or(0),
                i["device"].as_str().unwrap_or(&dev),
                i["why"].as_str().unwrap_or("")
            );
            if let Some(e) = i["error"].as_str() {
                line.push_str(&format!("; error: {}", util::tail(e, 300)));
            }
            self.log(&line);
            // The process died before writing anything: once more on the CPU (slower, but without the GPU's libraries).
            if attempt == 0 && died && i.get("words").is_none() && dev != "cpu" {
                why = format!("the run on {} died (exit {code})", if dev == "auto" { "the GPU" } else { dev.as_str() });
                dev = "cpu".to_string();
                self.log(&format!("words: {why}: again on the CPU"));
                continue;
            }
            break;
        }
    }

    /// words.tcore: [{t, end, word, sure, phrase}], ms on the session clock; [] when Whisper did not run.
    fn load_words(&mut self) -> &Vec<Value> {
        if self.words.is_none() {
            self.words = Some(self.records("words"));
        }
        self.words.as_ref().unwrap()
    }

    /// Where the mouse pointer was at t (mouse.tcore: [t, x, y] while it moves).
    fn pointer_at(&mut self, t: f64) -> Option<(i64, i64)> {
        if self.mouse.is_none() {
            self.mouse = Some(
                self.records("mouse")
                    .iter()
                    .filter_map(|r| {
                        let a = r.as_array()?;
                        Some((a.first()?.as_f64()?, a.get(1)?.as_f64()? as i64, a.get(2)?.as_f64()? as i64))
                    })
                    .collect(),
            );
        }
        let m = self.mouse.as_ref().unwrap();
        let i = m.partition_point(|r| r.0 <= t);
        if i == 0 { None } else { Some((m[i - 1].1, m[i - 1].2)) }
    }

    /// voice.flac into screen.mkv as its sound track, in sync (screen::add_voice).
    fn add_voice(&self) {
        let (Some(vstart), Some(astart)) = (self.video_start(), self.voice_start()) else { return };
        if !self.dir.join("voice.flac").exists() {
            return;
        }
        let why = screen::add_voice(&self.dir, vstart, astart);
        let d = astart - vstart;
        self.log(&if why.is_empty() {
            format!(
                "screen.mkv: voice.flac added as its sound track (the voice starts {:.3} s {} the video)",
                d.abs(),
                if d >= 0.0 { "after" } else { "before" }
            )
        } else {
            format!("screen.mkv: no sound track added: {why}")
        });
    }

    // --- voice ----------------------------------------------------------------------------------------------------

    /// [{t, end, chunk, text, timed}] what the voice chats heard, sentence by sentence, and transcript.md. A sentence
    /// whose words match what Whisper heard around then gets Whisper's times (start of its first word, end of its
    /// last; timed 'whisper'); the others the time their words first showed in the live transcription (timed 'live',
    /// about 0.5-1 s late; no end).
    fn transcript(&mut self) -> Vec<Value> {
        let mut chunks: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
        let voice = self.dir.join("voice");
        for mut r in files::records(&files::track(&voice, "chunks"), 0) {
            // When it began to listen, and when it ended, in seconds.
            let at = f(&r["t"]) / 1000.0;
            let when = if r["event"] == "ended" { "end" } else { "start" };
            r[when] = at.into();
            let Some(chat) = r["chat"].as_str() else { continue };
            let c = chunks.entry(chat.to_string()).or_insert_with(|| {
                let mut m = Map::new();
                m.insert("chat".into(), chat.into());
                m
            });
            if let Some(o) = r.as_object() {
                for (k, v) in o {
                    if k != "chat" {
                        c.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        let words = self.load_words().clone();
        let epoch0 = self.epoch0;
        let mut order: Vec<(String, Map<String, Value>)> = chunks.into_iter().collect();
        order.sort_by(|a, b| f(&a.1.get("start").cloned().unwrap_or(Value::Null)).total_cmp(&f(&b.1.get("start").cloned().unwrap_or(Value::Null))));
        let mut out: Vec<Value> = Vec::new();
        for (chat, c) in &order {
            let mut snaps: Vec<(f64, String)> = Vec::new();
            let mut text: Vec<char> = Vec::new();
            let mut fin: Option<String> = None;
            for r in files::records(&files::track(&voice, chat), 0) {
                if let Some(k) = r.get("keep").and_then(|k| k.as_u64()) {
                    text.truncate(k as usize);
                    text.extend(r["add"].as_str().unwrap_or("").chars());
                    snaps.push((f(&r["t"]), text.iter().collect()));
                } else if let Some(fv) = r.get("final") {
                    let s = fv.as_str().unwrap_or("").to_string();
                    snaps.push((f(&r["t"]), s.clone()));
                    fin = Some(s);
                }
            }
            let fin = fin.unwrap_or_else(|| text.iter().collect()).trim().to_string();
            if fin.is_empty() {
                continue;
            }
            let c_start = c.get("start").and_then(|v| v.as_f64()).filter(|v| *v != 0.0);
            let start_ms = c_start.unwrap_or_else(|| snaps.first().map(|s| s.0 / 1000.0).unwrap_or(epoch0)) * 1000.0;
            // time of word k = when the interim text first had k+1 words
            let mut reached: Vec<f64> = Vec::new();
            for (ms, t) in &snaps {
                let n = t.split_whitespace().count();
                while reached.len() < n {
                    reached.push(*ms);
                }
            }
            let said: Vec<String> = fin.split_whitespace().map(String::from).collect();
            // what Whisper heard around this chunk (chunks overlap by a second; speech can run on a moment)
            let c0 = (c_start.unwrap_or(epoch0) - epoch0) * 1000.0 - 3000.0;
            let c1 = c.get("end").and_then(|v| v.as_f64()).map(|e| (e - epoch0) * 1000.0 + 5000.0).unwrap_or(f64::INFINITY);
            let heard: Vec<&Value> = words.iter().filter(|w| (c0..=c1).contains(&f(&w["t"]))).collect();
            let hw: Vec<String> = heard.iter().map(|w| w["word"].as_str().unwrap_or("").to_string()).collect();
            let pairs: HashMap<usize, usize> = if heard.is_empty() { HashMap::new() } else { match_words(&said, &hw).into_iter().collect() };
            let (mut k, mut used) = (0usize, -1i64);
            for sent in sentences(&fin) {
                let n = sent.split_whitespace().count();
                if n == 0 {
                    continue;
                }
                let live = (if reached.is_empty() { start_ms } else { reached[k.min(reached.len() - 1)] }) - epoch0 * 1000.0;
                let mut rec = json!({"t": r1(live), "end": null, "chunk": c.get("chunk").cloned().unwrap_or(Value::Null),
                                     "text": sent.trim(), "timed": "live"});
                let hit: Vec<usize> = (k..k + n).filter(|i| pairs.contains_key(i)).collect();
                if let (Some(&h0), Some(&h1)) = (hit.first(), hit.last()) {
                    // unmatched words at the sentence's ends (mis-heard): as many of Whisper's words next to the matches
                    let p0 = pairs[&h0] as i64;
                    let p1 = pairs[&h1] as i64;
                    let j0 = p0.min((used + 1).max(p0 - (h0 - k) as i64));
                    let later = pairs.iter().filter(|(i, _)| **i >= k + n).map(|(_, j)| *j as i64).min();
                    let j1 = (p1 + (k + n - 1 - h1) as i64).min(later.map(|l| l - 1).unwrap_or(heard.len() as i64 - 1)).max(p1);
                    let (t0, t1) = (f(&heard[j0.max(0) as usize]["t"]), f(&heard[j1.max(0) as usize]["end"]));
                    if reached.is_empty() || (live - 8000.0 <= t0 && t0 <= live + 1500.0) {
                        rec["t"] = t0.into();
                        rec["end"] = t1.into();
                        rec["timed"] = "whisper".into();
                        used = j1;
                    }
                }
                out.push(rec);
                k += n;
            }
        }
        out.sort_by(|a, b| f(&a["t"]).total_cmp(&f(&b["t"])));
        let timed = out.iter().filter(|r| r["timed"] == "whisper").count();
        let mut md = vec![
            "# Transcript".to_string(),
            String::new(),
            format!(
                "Session {}, voice through Claude Code's voice mode (hidden chats, one per chunk; chunks overlap by about a \
                 second, so a phrase may repeat at a boundary). Times: [start–end] from Whisper's word times (words.md; within \
                 about 0.1 s); [~time] when Whisper's words did not match: when the sentence first showed in the live \
                 transcription (about 0.5-1 s after it was said).",
                self.id()
            ),
            String::new(),
        ];
        let mut last_chunk: Option<Value> = None;
        for r in &out {
            if last_chunk.as_ref() != Some(&r["chunk"]) {
                md.extend([String::new(), format!("**Chunk {}**", show(&r["chunk"])), String::new()]);
                last_chunk = Some(r["chunk"].clone());
            }
            let when = if r["timed"] == "whisper" {
                format!("{}–{}", fmt_t(f(&r["t"])), fmt_t(f(&r["end"])))
            } else {
                format!("~{}", fmt_t(f(&r["t"])))
            };
            md.push(format!("- [{when}] {}", r["text"].as_str().unwrap_or("")));
        }
        if out.is_empty() {
            md.push(format!(
                "(nothing was said, or the voice chats handed in nothing{}",
                if words.is_empty() { ")" } else { "; Whisper heard speech: see words.md)" }
            ));
        }
        self.log(&format!("transcript: {} sentences, {timed} timed by Whisper", out.len()));
        let _ = util::write_text(&self.dir.join("transcript.md"), &(md.join("\n") + "\n"));
        self.write_track("transcript", &out);
        out
    }

    // --- typing ---------------------------------------------------------------------------------------------------

    /// Typing bursts ({t, end, text, title, app}) and shortcuts ({t, keys, title, app}) from the key events.
    fn typing(inputs: &[Value], windows: &[Value]) -> Vec<Value> {
        let window_at = |t: f64| -> Value {
            let mut w = Value::Null;
            for r in windows {
                if f(&r["t"]) > t {
                    break;
                }
                if r.get("window").is_some() && r["event"] != "moved" {
                    w = r.clone();
                }
            }
            if w.is_null() { json!({}) } else { w }
        };
        let mut out: Vec<Value> = Vec::new();
        let mut burst: Option<Map<String, Value>> = None;
        let mut dead = String::new();
        for r in inputs {
            if r["event"] != "key-down" {
                continue;
            }
            if truthy(&r["hidden"]) {
                if let Some(b) = burst.as_mut() {
                    let t = format!("{}•", b["text"].as_str().unwrap_or(""));
                    b.insert("text".into(), t.into());
                }
                continue;
            }
            let t = f(&r["t"]);
            let w = window_at(t);
            let wkey = json!([w["window"], w["title"]]);
            let with: Vec<&str> = r["with"].as_array().into_iter().flatten().filter_map(|k| k.as_str()).collect();
            let mut ch = r["typed"].as_str().unwrap_or("").to_string();
            let vk = r["code"].as_i64().unwrap_or(0);
            let title = w["title"].as_str().unwrap_or("").to_string();
            let app = w["app"].as_str().unwrap_or("").to_string();
            if ["Ctrl", "Alt", "Win"].iter().any(|k| with.contains(k)) && ch.is_empty() {
                if ![0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C].contains(&vk) {
                    let mut keys = with;
                    let key = win::key_name(vk as u16);
                    keys.push(&key);
                    out.push(json!({"t": t, "kind": "shortcut", "keys": keys.join("+"), "title": title, "app": app}));
                }
                continue;
            }
            if ch.is_empty() && ![0x25, 0x27, 0x2E].contains(&vk) {
                continue;
            }
            if let Some(b) = &burst {
                if t - f(&b["end"]) > 2500.0 || b["wkey"] != wkey {
                    out.push(Value::Object(burst.take().unwrap()));
                }
            }
            let b = burst.get_or_insert_with(|| {
                let mut m = Map::new();
                for (k, v) in [
                    ("t", json!(t)),
                    ("end", json!(t)),
                    ("text", json!("")),
                    ("kind", json!("typed")),
                    ("wkey", wkey.clone()),
                    ("title", json!(title)),
                    ("app", json!(app)),
                ] {
                    m.insert(k.into(), v);
                }
                m
            });
            b.insert("end".into(), t.into());
            if let Some(acc) = ch.strip_prefix('◌') {
                dead = acc.to_string();
                continue;
            }
            let mut text = b["text"].as_str().unwrap_or("").to_string();
            if ch == "\u{8}" {
                text.pop();
            } else if !ch.is_empty() {
                if !dead.is_empty() && ch.chars().all(|c| c.is_alphabetic()) {
                    ch = nfc(&format!("{ch}{}", dead_mark(&dead)));
                } else if !dead.is_empty() {
                    ch = format!("{dead}{ch}");
                }
                dead.clear();
                text.push_str(&ch);
            } else {
                text.push_str(match vk {
                    0x25 => "←",
                    0x27 => "→",
                    _ => "⌦",
                });
            }
            b.insert("text".into(), text.into());
        }
        if let Some(b) = burst {
            out.push(Value::Object(b));
        }
        out.into_iter()
            .map(|mut b| {
                if let Some(o) = b.as_object_mut() {
                    o.remove("wkey");
                }
                b
            })
            .filter(|b| b["kind"] == "shortcut" || !b["text"].as_str().unwrap_or("").trim_matches([' ', '←', '→', '⌦']).is_empty())
            .collect()
    }

    // --- Drawdoo --------------------------------------------------------------------------------------------------

    /// What was drawn on the screen with Drawdoo during the session: the intervals it was on (session ms), its
    /// steps (with 'ts', session ms), drawdoo-steps.tcore, drawdoos\<name>.draw (each as it was when the session ended)
    /// and drawdoos.md.
    fn drawdoo(&self) -> Drawn {
        let start = self.epoch0 * 1000.0;
        let end = self.ended() * 1000.0;
        let found = drawdoo::for_session(start, end);
        let stream = self.records("drawdoo");
        let mut out = Drawn::default();
        let mut on: Option<f64> = None;
        let mut turn = |t: f64, active: bool| {
            if active && on.is_none() {
                on = Some(t);
            } else if !active && on.is_some() {
                out.intervals.push((on.take().unwrap(), t));
            }
        };
        if stream.is_empty() {
            // no stream from the capture: what Drawdoo noted itself
            found.views.iter().for_each(|(t, v)| turn((t - start).max(0.0), truthy(&v["on"])));
        } else {
            stream.iter().for_each(|r| turn(f(&r["t"]), truthy(&r["on"])));
        }
        if let Some(o) = on {
            out.intervals.push((o, end - start));
        }
        let with_ts = |mut v: Value| -> Value {
            v["ts"] = r1(f(&v["t"]) - start).into();
            v
        };
        out.ops = found.steps.into_iter().map(with_ts).collect();
        out.selections = found.selections.into_iter().map(with_ts).collect();
        out.seen = drawdoo::seen_lines(&found.views).into_iter().map(|(t, l)| (r1(t - start), l.to_string())).collect();
        // Drawdoos shown during the session (old drawings on screen) count too, even without steps.
        let mut shown = found.files;
        for r in &stream {
            if let Some(path) = r["drawdoo"].as_str() {
                if truthy(&r["shown"]) && truthy(&r["objects"]) {
                    shown.entry(drawdoo::name_of(path)).or_insert_with(|| path.into());
                }
            }
        }
        for n in ["drawdoo-steps.tcore", "drawdoos.md"] {
            let _ = std::fs::remove_file(self.dir.join(n));
        }
        if out.ops.is_empty() && shown.is_empty() && out.intervals.is_empty() {
            return out;
        }
        if !out.ops.is_empty() {
            let _ = files::write_steps(&self.dir, &out.ops);
        }
        let mut described: Vec<(String, Value, usize)> = Vec::new();
        for (name, path) in &shown {
            let _ = std::fs::create_dir_all(self.dir.join("drawdoos"));
            let dst = self.dir.join("drawdoos").join(format!("{name}.draw"));
            if path.exists() && drawdoo::describe(path, end, &dst) {
                described.push((name.clone(), util::read_json(&dst).unwrap_or_else(|| json!({})), drawdoo::later(path, end)));
            }
        }
        // What each object pointed at, as found right after it was drawn or moved.
        for op in out.ops.iter().filter(|op| op["did"] == "targets") {
            for c in op["changes"].as_array().into_iter().flatten() {
                out.targets.insert(target_key(&op["file"], &c["id"]), c["now"]["points-at"].clone());
            }
        }
        let mut md = vec![
            "# Drawings (Drawdoo)".to_string(),
            String::new(),
            format!(
                "Session {}. While recording, the user drew on the screen with Drawdoo (points, lines, arrows, rectangles, \
                 ellipses, circles, free-hand lines) to point at things or mark regions. The drawings are in the screen \
                 recording (the frames show them); the point marks and menus Drawdoo shows while editing are not. Coordinates \
                 are screen pixels. Objects are named by what they were when drawn and their order in the file (circle-4, \
                 arrow-7): the user may say those names. \"Points at\" is the window and UI element under a closed shape's \
                 centre, an arrow's head, or a line's ends and middle, looked up just after it was drawn.",
                self.id()
            ),
            String::new(),
        ];
        if !out.intervals.is_empty() {
            md.push(format!(
                "Drawdoo was on (drawing; clicks and keys then were drawing, not work in programs): {}.",
                out.intervals.iter().map(|(a, b)| format!("{}–{}", fmt_t(*a), fmt_t(*b))).collect::<Vec<_>>().join(", ")
            ));
            md.push(String::new());
        }
        for (name, snap, back) in &described {
            md.push(format!(
                "## {name} (as it was when the session ended{})",
                if *back > 0 { format!("; {back} later changes not shown") } else { String::new() }
            ));
            md.push(String::new());
            let objs = snap["objects"].as_array().cloned().unwrap_or_default();
            if objs.is_empty() {
                md.push("(empty)".into());
            }
            for o in objs {
                let tw = drawdoo::target_words(&o["points-at"]);
                let colour = match o["color"].as_str() {
                    None | Some("#ffffff") => String::new(),
                    Some(c) => format!(", colour {c}"),
                };
                md.push(format!(
                    "- {}: {}{colour}{}",
                    show(&o["name"]),
                    o["looks"]["like"].as_str().unwrap_or(""),
                    if tw.is_empty() { String::new() } else { format!(" — points at {tw}") }
                ));
            }
            md.push(String::new());
        }
        if !out.ops.is_empty() {
            md.extend(["## What was done, in order".to_string(), String::new()]);
            for op in &out.ops {
                if op["did"] == "targets" {
                    continue;
                }
                md.push(format!("- [{}] {}", fmt_t(f(&op["ts"])), op_words(op, &out.targets)));
            }
        }
        let active = active_lines(&out.selections);
        if !active.is_empty() {
            md.extend([
                String::new(),
                "## Which drawing was active".to_string(),
                String::new(),
                "The drawing with the active point (the one last clicked or drawn; yellow on the user's screen, not in the \
                 recording) is what \"this shape\", \"this one\" or \"make it bigger\" usually means."
                    .to_string(),
                String::new(),
            ]);
            for (t, text) in &active {
                md.push(format!("- [{}] {}", fmt_t(*t), text.trim_start_matches("✏️ ")));
            }
        }
        let _ = util::write_text(&self.dir.join("drawdoos.md"), &(md.join("\n") + "\n"));
        self.log(&format!("drawdoo: {} operations, {} files, on {} times", out.ops.len(), described.len(), out.intervals.len()));
        out
    }

    // --- frames ---------------------------------------------------------------------------------------------------

    /// Frames from screen.mkv at the moments that matter: frames\f0001.jpg (+ -crop.jpg around a click).
    fn frames(&mut self, inputs: &[Value], windows: &[Value], speech: &[Value], dd: &Drawn) -> Vec<Value> {
        let video = self.dir.join("screen.mkv");
        let Some(vstart) = self.video_start().filter(|_| video.exists()) else {
            self.log("no video or no video start time: no frames");
            return Vec::new();
        };
        let mut wanted: Vec<Want> = Vec::new();
        for r in inputs {
            let button = r["button"].as_str().unwrap_or("");
            if r["event"] == "button-down" && ["left", "right", "middle"].contains(&button) && !truthy(&r["drawing"]) && !dd.on(f(&r["t"])) {
                wanted.push(Want {
                    t: f(&r["t"]),
                    pri: 0,
                    why: format!("{button} click"),
                    xy: Some((r["x"].as_i64().unwrap_or(0), r["y"].as_i64().unwrap_or(0))),
                });
            }
        }
        for op in &dd.ops {
            // Once a shape is drawn (or changed), a frame that shows it; the crop around it.
            if DRAWN.contains(&op["did"].as_str().unwrap_or("")) {
                let mut w = Want { t: f(&op["ts"]) + 250.0, pri: 0, why: format!("✏️ {}", op["note"].as_str().unwrap_or("")), xy: None };
                w.xy = drawdoo::middle(&op["object"]).map(|(x, y)| (x.round_ties_even() as i64, y.round_ties_even() as i64));
                wanted.push(w);
            }
        }
        let words = self.load_words().clone();
        for w in &words {
            let n = norm(w["word"].as_str().unwrap_or(""));
            if POINTING.contains(&n.as_str()) {
                let t = f(&w["t"]);
                let mut x = Want { t, pri: 1, why: format!("said \"{n}\""), xy: None };
                if let Some(xy) = self.pointer_at(t) {
                    x.xy = Some(xy);
                    x.why.push_str(&format!(" (pointer at {}, {})", xy.0, xy.1));
                }
                wanted.push(x);
            }
        }
        for r in windows {
            if r.get("window").is_some() && truthy(&r["class"]) {
                wanted.push(Want { t: f(&r["t"]) + 700.0, pri: 2, why: format!("window: {}", cut(r["title"].as_str().unwrap_or(""), 60)), xy: None });
            }
        }
        for r in speech {
            wanted.push(Want { t: f(&r["t"]), pri: 3, why: "speech".into(), xy: None });
        }
        let end_ms = (self.ended() - self.epoch0) * 1000.0;
        let pauses = self.pauses();
        let mut t = 0.0;
        while t < end_ms {
            if !pauses.iter().any(|(a, b)| *a <= t && t <= *b) {
                wanted.push(Want { t, pri: 4, why: "every 20 s".into(), xy: None });
            }
            t += 20000.0;
        }
        wanted.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.pri.cmp(&b.pri)));
        let mut merged: Vec<Frame> = Vec::new();
        for w in wanted {
            if let Some(m) = merged.last_mut() {
                // within 1.5 s of a frame's first moment: the same frame, taken at the most exact of its moments (a
                // click, then a pointing word...); a second click 0.4 s or more after one gets a frame of its own
                if w.t - m.t0 < 1500.0 && !(w.pri == 0 && m.pri == 0 && w.t - m.t >= 400.0) {
                    if w.pri < m.pri {
                        m.t = w.t;
                        m.pri = w.pri;
                        if w.xy.is_some() {
                            m.xy = w.xy;
                        }
                    } else if w.xy.is_some() && m.xy.is_none() {
                        m.xy = w.xy;
                    }
                    m.items.push(w);
                    continue;
                }
            }
            merged.push(Frame { t: w.t, t0: w.t, pri: w.pri, xy: w.xy, items: vec![w], why: String::new() });
        }
        merged.sort_by(|a, b| a.t.total_cmp(&b.t));
        for m in merged.iter_mut() {
            // the other moments it stands for, with their times when they differ
            let mut parts: Vec<String> = Vec::new();
            for w in &m.items {
                let p = format!("{}{}", w.why, if (w.t - m.t).abs() >= 200.0 { format!(" at {}", fmt_t(w.t)) } else { String::new() });
                if !parts.contains(&p) {
                    parts.push(p);
                }
            }
            m.why = parts.join("; ");
        }
        let (n, limit) = (merged.len(), frame_limit(end_ms));
        let merged = thin(merged, limit);
        if merged.len() < n {
            self.log(&format!("frames: {} of {n} moments (at most {FRAMES_PER_MIN} a minute)", merged.len()));
        }
        let _ = std::fs::create_dir_all(self.dir.join("frames"));
        let out = match self.grab(&video, vstart, &merged) {
            Ok(o) => o,
            Err(e) => {
                self.log(&format!("frames: {e}"));
                Vec::new()
            }
        };
        let mut md = vec![
            "# Frames".to_string(),
            String::new(),
            "Screenshots from screen.mkv (the whole screen, the mouse pointer drawn in), at clicks, window changes, the \
             words \"this\", \"these\", \"those\" and \"here\", sentences and every 20 s (none while the recording was \
             paused). For clicks and those words also an 800x450 crop around the pointer (-crop.jpg). Times from the \
             session start; a frame stands for every moment listed in its row (each with its own time when it differs)."
                .to_string(),
            String::new(),
            "| frame | time | why | files |".to_string(),
            "| --- | --- | --- | --- |".to_string(),
        ];
        for r in &out {
            md.push(format!(
                "| {} | {} | {} | {}{} |",
                show(&r["id"]),
                fmt_t(f(&r["t"])),
                show(&r["why"]),
                show(&r["file"]),
                r.get("crop").map(|c| format!(" , {}", show(c))).unwrap_or_default()
            ));
        }
        let _ = util::write_text(&self.dir.join("frames.md"), &(md.join("\n") + "\n"));
        self.write_track("frames", &out);
        out
    }

    /// The frames themselves: the video's frame times (ffprobe), for each wanted moment the first frame at or after
    /// it (the one before when that is more than 150 ms late), then one ffmpeg pass that hands just those frames over
    /// as pixels; JPEGs (and the crops) written with Skia.
    fn grab(&self, video: &Path, vstart: f64, merged: &[Frame]) -> Result<Vec<Value>, String> {
        let mut c = Command::new(config::FFPROBE);
        c.args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height:packet=pts_time", "-of", "json"]).arg(video);
        let (_, outb, _) = util::run(c, Duration::from_secs(300)).ok_or("ffprobe did not run")?;
        let j: Value = serde_json::from_slice(&outb).map_err(|e| format!("ffprobe: {e}"))?;
        let (w, h) = (j["streams"][0]["width"].as_u64().unwrap_or(0) as usize, j["streams"][0]["height"].as_u64().unwrap_or(0) as usize);
        let mut pts: Vec<f64> = j["packets"]
            .as_array()
            .map(|a| a.iter().filter_map(|p| p["pts_time"].as_str().and_then(|s| s.parse().ok())).collect())
            .unwrap_or_default();
        // The recorder sometimes gives two frames the same time. Only the first of them counts: ffmpeg hands over one picture for each
        // time that is asked for (see select below), otherwise all pictures after it would be one behind.
        pts.sort_by(|a, b| a.total_cmp(b));
        pts.dedup_by(|b, a| (*b - *a).abs() < SAME);
        if w == 0 || h == 0 || pts.is_empty() {
            return Err(format!("no frames in the video ({w}x{h}, {} packets)", pts.len()));
        }
        let ft: Vec<f64> = pts.iter().map(|p| (vstart + p - self.epoch0) * 1000.0).collect();
        // (frame index, target) for each target that has a frame
        let mut picks: Vec<(usize, &Frame)> = Vec::new();
        for m in merged {
            let k = ft.partition_point(|x| *x < m.t);
            if k == ft.len() {
                continue;
            }
            let k = if k > 0 && ft[k] - m.t > 150.0 { k - 1 } else { k };
            picks.push((k, m));
        }
        let mut uniq: Vec<usize> = picks.iter().map(|p| p.0).collect();
        uniq.sort();
        uniq.dedup();
        if uniq.is_empty() {
            return Ok(Vec::new());
        }
        let expr: Vec<String> = uniq.iter().map(|k| format!("lt(abs(t-{:.6})\\,{SAME})", pts[*k])).collect();
        let script = self.dir.join("frames").join("select.txt");
        let _ = std::fs::write(&script, format!("select='({})*(isnan(prev_selected_t)+gt(t-prev_selected_t\\,{SAME}))',format=rgba", expr.join("+")));
        let mut c = Command::new(config::FFMPEG);
        c.args(["-hide_banner", "-nostats", "-loglevel", "error", "-copyts", "-i"])
            .arg(video)
            .arg("-/vf")
            .arg(&script)
            .args(["-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"]);
        use std::os::windows::process::CommandExt;
        let mut child = c
            .creation_flags(win::CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(std::fs::File::create(self.dir.join("frames").join("ffmpeg.log")).map_err(|e| e.to_string())?))
            .spawn()
            .map_err(|e| format!("ffmpeg: {e}"))?;
        let mut stdout = child.stdout.take().ok_or("no pipe")?;
        let mut buf = vec![0u8; w * h * 4];
        let mut out: Vec<Value> = Vec::new();
        let mut pi = 0;
        let mut err = None;
        for &k in &uniq {
            if let Err(e) = stdout.read_exact(&mut buf) {
                err = Some(format!("ffmpeg handed over {} of {} frames ({e}; frames\\ffmpeg.log)", out.len(), uniq.len()));
                break;
            }
            while pi < picks.len() && picks[pi].0 == k {
                let m = picks[pi].1;
                let n = out.len() + 1;
                let name = format!("f{n:04}.jpg");
                if !save_jpeg(&buf, w, h, (0, 0, w, h), 85, &self.dir.join("frames").join(&name)) {
                    err = Some(format!("{name} not written"));
                }
                let mut rec = json!({"id": format!("f{n:04}"), "t": m.t, "why": m.why, "file": format!("frames/{name}")});
                if let Some((x, y)) = m.xy {
                    let l = (x - 400).max(0).min((w as i64 - 800).max(0)) as usize;
                    let tp = (y - 225).max(0).min((h as i64 - 450).max(0)) as usize;
                    let crop = format!("f{n:04}-crop.jpg");
                    save_jpeg(&buf, w, h, (l, tp, 800.min(w - l), 450.min(h - tp)), 90, &self.dir.join("frames").join(&crop));
                    rec["crop"] = format!("frames/{crop}").into();
                    rec["pointer"] = json!([x, y]);
                }
                out.push(rec);
                pi += 1;
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_file(&script);
        if std::fs::metadata(self.dir.join("frames").join("ffmpeg.log")).map(|m| m.len() == 0).unwrap_or(false) {
            let _ = std::fs::remove_file(self.dir.join("frames").join("ffmpeg.log"));
        }
        if let Some(e) = err {
            self.log(&format!("frames: {e}"));
        }
        Ok(out)
    }

    // --- timeline -------------------------------------------------------------------------------------------------

    fn timeline(&mut self) {
        let inputs = self.records("input");
        let windows = self.records("windows");
        let browser = self.records("browser");
        let explorer = self.records("explorer");
        let clip = self.records("clipboard");
        let speech = self.transcript();
        let typing = Session::typing(&inputs, &windows);
        let dd = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.drawdoo())) {
            Ok(d) => d,
            Err(_) => {
                self.log("drawdoo: failed (panic)");
                Drawn::default()
            }
        };
        let frames = self.frames(&inputs, &windows, &speech, &dd);
        let elements: HashMap<String, Value> =
            inputs.iter().filter(|r| r["event"] == "element").map(|r| (r["t"].to_string(), r["element"].clone())).collect();
        // What was under a click on one of Drawdoo's pictures (behind.rs).
        let under: HashMap<String, &Value> = inputs.iter().filter(|r| r["event"] == "behind").map(|r| (r["t"].to_string(), r)).collect();
        let mut ev: Vec<(f64, String)> = Vec::new();
        let _ = std::fs::remove_file(self.dir.join("behind.md"));
        if let Some((md, lines)) = behind::report(&self.records("behind"), &fmt_t) {
            let _ = util::write_text(&self.dir.join("behind.md"), &md);
            ev.extend(lines);
        }
        for (a, b) in &dd.intervals {
            ev.push((
                *a,
                "✏️ Drawdoo on: drawing over the screen (clicks and keys until it goes off are drawing, not work in programs; \
                 drawdoos.md lists the drawings)"
                    .into(),
            ));
            ev.push((*b, "✏️ Drawdoo off".into()));
        }
        ev.extend(dd.seen.iter().cloned());
        for op in &dd.ops {
            if op["did"] != "targets" {
                ev.push((f(&op["ts"]), format!("✏️ {}  [{}]", op_words(op, &dd.targets), show(&op["file"]))));
            }
        }
        ev.extend(active_lines(&dd.selections));
        for (a, b) in self.pauses() {
            ev.push((a, format!("⏸ paused: nothing recorded (no voice, screen or input) until {}", fmt_t(b))));
            ev.push((b, "▶ recording again".into()));
        }
        for r in &speech {
            ev.push((
                f(&r["t"]),
                format!(
                    "🗣 \"{}\"{}",
                    show(&r["text"]),
                    if r["end"].is_null() { " (time approximate: from the live transcription)".to_string() } else { format!(" (to {})", fmt_t(f(&r["end"]))) }
                ),
            ));
        }
        for r in &windows {
            if r.get("window").is_some() && r["event"] != "moved" {
                ev.push((
                    f(&r["t"]),
                    format!(
                        "🪟 {}: \"{}\" ({})",
                        if truthy(&r["class"]) { "window" } else { "title" },
                        r["title"].as_str().unwrap_or(""),
                        r["app"].as_str().unwrap_or("")
                    ),
                ));
            }
        }
        for r in &browser {
            ev.push((f(&r["t"]), format!("🌐 {}  (\"{}\")", r["url"].as_str().unwrap_or(""), cut(r["title"].as_str().unwrap_or(""), 80))));
        }
        for r in &explorer {
            let sel: Vec<String> = r["selected"].as_array().map(|a| a.iter().filter_map(|p| p.as_str()).map(base_name).collect()).unwrap_or_default();
            let mut names = sel.iter().take(12).cloned().collect::<Vec<_>>().join(", ");
            if sel.len() > 12 {
                names.push_str(&format!(" (+{})", sel.len() - 12));
            }
            ev.push((
                f(&r["t"]),
                format!(
                    "📁 Explorer: {}{}",
                    show(&r["folder"]),
                    if sel.is_empty() { " — nothing selected".to_string() } else { format!(" — selected: {names}") }
                ),
            ));
        }
        for r in &inputs {
            if r["event"] != "button-down" {
                continue;
            }
            let t = f(&r["t"]);
            if truthy(&r["drawing"]) || dd.on(t) {
                continue; // a Drawdoo gesture: the ✏️ lines say what it drew
            }
            if truthy(&r["sticky"]) {
                let what = behind::click_words(under.get(&r["t"].to_string()).copied().unwrap_or(&Value::Null));
                ev.push((t, format!("🖱 {} click at ({}, {}) {what}", show(&r["button"]), show(&r["x"]), show(&r["y"]))));
                continue;
            }
            let el = elements.get(&r["t"].to_string()).cloned().unwrap_or(Value::Null);
            let mut what = String::new();
            let (name, typ) = (el["name"].as_str().unwrap_or(""), el["type"].as_str().unwrap_or(""));
            if !name.is_empty() || !typ.is_empty() {
                what = format!(" on {typ} \"{name}\"").replace(" \"\"", "");
                if name.is_empty() {
                    if let Some(p) = el["parent"]["name"].as_str().filter(|p| !p.is_empty()) {
                        what.push_str(&format!(" (in \"{p}\")"));
                    }
                }
            }
            ev.push((
                t,
                format!(
                    "🖱 {} click at ({}, {}){what} in \"{}\" ({})",
                    show(&r["button"]),
                    show(&r["x"]),
                    show(&r["y"]),
                    cut(r["title"].as_str().unwrap_or(""), 80),
                    r["app"].as_str().unwrap_or("")
                ),
            ));
        }
        for r in &typing {
            let (title, app) = (cut(r["title"].as_str().unwrap_or(""), 80), r["app"].as_str().unwrap_or(""));
            if r["kind"] == "typed" {
                ev.push((f(&r["t"]), format!("⌨ typed \"{}\" in \"{title}\" ({app})", show(&r["text"]))));
            } else {
                ev.push((f(&r["t"]), format!("⌨ {} in \"{title}\" ({app})", show(&r["keys"]))));
            }
        }
        for r in &clip {
            let from = r["app"].as_str().filter(|s| !s.is_empty()).unwrap_or("?");
            if let Some(text) = r["text"].as_str() {
                let txt = text.replace('\n', "⏎");
                ev.push((
                    f(&r["t"]),
                    format!(
                        "📋 copied text ({} chars) from {from}: \"{}{}\"{}",
                        text.chars().count(),
                        cut(&txt, 300),
                        if txt.chars().count() > 300 { "…" } else { "" },
                        r["file"].as_str().map(|f| format!(" (full text: {f})")).unwrap_or_default()
                    ),
                ));
            }
            if let Some(files) = r["files"].as_array().filter(|a| !a.is_empty()) {
                let list: Vec<String> = files.iter().take(10).map(show).collect();
                ev.push((f(&r["t"]), format!("📋 copied files from {from}: {}", list.join(", "))));
            }
            if let Some(img) = r["image"].as_str() {
                let size = r["size"].as_array().map(|a| format!("[{}]", a.iter().map(show).collect::<Vec<_>>().join(", "))).unwrap_or_else(|| "None".into());
                ev.push((f(&r["t"]), format!("📋 copied an image {size} from {from}: {img}")));
            }
        }
        for r in &frames {
            ev.push((
                f(&r["t"]) + 0.01,
                format!(
                    "🎞 {} ({}): {}{}",
                    show(&r["id"]),
                    show(&r["why"]),
                    show(&r["file"]),
                    r.get("crop").map(|c| format!(" + {}", show(c))).unwrap_or_default()
                ),
            ));
        }
        ev.sort_by(|a, b| a.0.total_cmp(&b.0));
        let dur = self.info["duration_s"].as_f64().map(|d| d.to_string()).unwrap_or_default();
        let mut md = vec![
            "# Timeline".to_string(),
            String::new(),
            format!(
                "recodoo session {}, started {}, {dur} s. Times are minutes:seconds from the start. 🗣 speech (a sentence from \
                 when its first word was said to when its last one ended, from Whisper's word times; words.md has every word's \
                 time), 🪟 window in front, 🌐 address bar, 📁 File Explorer (active tab), 🖱 click (with the UI element under \
                 it), ⌨ typing and shortcuts, 📋 clipboard, ✏️ a drawing made with Drawdoo over the screen (drawdoos.md: the \
                 drawings and what they point at), 🔎 the programs behind a picture Drawdoo showed over them (behind.md: what was \
                 in them), ⏸ ▶ the user paused the recording and went on, 🎞 frame.",
                self.id(),
                self.info["start_local"].as_str().unwrap_or("")
            ),
            String::new(),
        ];
        md.extend(ev.iter().map(|(t, text)| format!("- [{}] {text}", fmt_t(*t))));
        let _ = util::write_text(&self.dir.join("timeline.md"), &(md.join("\n") + "\n"));
        let last = frames.last().map(|r| format!(" (the last at {}, the session's end {})", fmt_t(f(&r["t"])), fmt_t((self.ended() - self.epoch0) * 1000.0)));
        self.log(&format!("timeline: {} entries, {} sentences, {} frames{}", ev.len(), speech.len(), frames.len(), last.unwrap_or_default()));
    }
}

fn save_jpeg(rgba: &[u8], w: usize, h: usize, rect: (usize, usize, usize, usize), quality: u32, path: &Path) -> bool {
    let (x0, y0, cw, ch) = rect;
    if cw == 0 || ch == 0 {
        return false;
    }
    let mut px = vec![0u8; cw * ch * 4];
    for y in 0..ch {
        let src = ((y0 + y) * w + x0) * 4;
        px[y * cw * 4..(y + 1) * cw * 4].copy_from_slice(&rgba[src..src + cw * 4]);
    }
    let _ = h;
    let info = skia_safe::ImageInfo::new((cw as i32, ch as i32), skia_safe::ColorType::RGBA8888, skia_safe::AlphaType::Opaque, None);
    let Some(pm) = skia_safe::Pixmap::new(&info, &mut px, cw * 4) else { return false };
    let mut out = Vec::new();
    let opts = skia_safe::jpeg_encoder::Options { quality, ..Default::default() };
    skia_safe::jpeg_encoder::encode(&pm, &mut out, &opts) && std::fs::write(path, out).is_ok()
}

/// (session ms, '✏️ active: circle-4 (point 2 of 4)...') whenever the drawing with the active point, or what is
/// selected, changes (Drawdoo's `draw.selection`; the first may be from before the session).
fn active_lines(events: &[Value]) -> Vec<(f64, String)> {
    let mut out = Vec::new();
    let mut last: Option<String> = None;
    let mut file: Option<String> = None;
    for e in events {
        // A new file gets its name at its first save: the same drawing before and after (None, then the name).
        let was = file.clone();
        if let Some(fl) = e["file"].as_str().filter(|s| !s.is_empty()) {
            file = Some(fl.to_string());
        }
        let a = &e["active"];
        let sel: Vec<Value> = e["selected"].as_array().cloned().unwrap_or_default();
        let mut ids: Vec<&str> = sel.iter().map(|x| x["object"].as_str().unwrap_or("")).collect();
        ids.sort();
        let key = format!("{}|{:?}", show(&a["object"]), ids);
        if last.as_deref() == Some(key.as_str()) && (was.is_none() || was == file) {
            continue;
        }
        last = Some(key);
        let others: Vec<&Value> = sel.iter().filter(|x| x["object"] != a["object"]).collect();
        let pts = |x: &Value| format!("{} ({} of {} points)", show(&x["name"]), show(&x["selected"]), show(&x["points"]));
        let mut text = if truthy(a) {
            let mut t = format!(
                "✏️ active: {} (point {} of {})",
                show(&a["name"]),
                a["point"].as_i64().unwrap_or(0) + 1,
                show(&a["points"])
            );
            if !others.is_empty() {
                t.push_str(&format!("; also selected: {}", others.iter().map(|x| pts(x)).collect::<Vec<_>>().join(", ")));
            }
            t
        } else if !sel.is_empty() {
            format!("✏️ selected, none active: {}", sel.iter().map(pts).collect::<Vec<_>>().join(", "))
        } else {
            "✏️ nothing selected".to_string()
        };
        if truthy(&e["before"]) {
            text.push_str(" (since before the recording)");
        }
        if let Some(fl) = &file {
            text.push_str(&format!("  [{fl}]"));
        }
        out.push((f(&e["ts"]).max(0.0), text));
    }
    out
}

/// 'drew circle-4 around (812, 440), 120 x 120 — on "Fat" (slider) in "Blender" (blender.exe)'.
fn op_words(op: &Value, targets: &HashMap<String, Value>) -> String {
    let mut text = op["note"].as_str().filter(|s| !s.is_empty()).or(op["did"].as_str()).unwrap_or("").to_string();
    // Taking a step back is told by what it was.
    if matches!(op["did"].as_str(), Some("took back" | "did again")) {
        text = format!("{}: {text}", op["did"].as_str().unwrap_or(""));
    }
    let o = &op["object"];
    if o.is_object() && DRAWN.contains(&op["did"].as_str().unwrap_or("")) {
        let where_ = drawdoo::shape_words(o);
        if !where_.is_empty() {
            text.push_str(&format!(" {where_}"));
        }
        let tw = targets.get(&target_key(&op["file"], &o["id"])).map(drawdoo::target_words).unwrap_or_default();
        if !tw.is_empty() {
            text.push_str(&format!(" — on {tw}"));
        }
    }
    text
}

// --- moving, AI1, the recodoo folder ---------------------------------------------------------------------------------

fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        let (s, d) = (e.path(), dst.join(e.file_name()));
        if e.file_type()?.is_dir() {
            copy_dir(&s, &d)?;
        } else {
            std::fs::copy(&s, &d)?;
        }
    }
    Ok(())
}

fn move_to_raw(src: &Path) -> PathBuf {
    let info = files::session(src).unwrap_or_else(|| json!({}));
    let dst = info["raw"]
        .as_str()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(config::setting_folder("recodoo/raw-folder")).join(win::file_name(src)));
    let same = |a: &Path, b: &Path| a.to_string_lossy().trim_end_matches('\\').eq_ignore_ascii_case(b.to_string_lossy().trim_end_matches('\\'));
    if same(src, &dst) {
        return dst;
    }
    match copy_dir(src, &dst) {
        Ok(()) => {
            let _ = std::fs::remove_dir_all(src);
            if let Some(parent) = src.parent() {
                if std::fs::read_dir(parent).map(|mut r| r.next().is_none()).unwrap_or(false) {
                    let _ = std::fs::remove_dir(parent);
                }
            }
            dst
        }
        Err(e) => {
            util::log_in(src, "process.log", &format!("move to {} failed ({e}); the session stays in {}", dst.display(), src.display()));
            src.to_path_buf()
        }
    }
}

/// What the menu chose for a session (ai1_model, ai1_effort, ai2_model, ai2_effort), else what the settings say.
pub fn ai1_choice(info: &Value, key: &str) -> String {
    info[key].as_str().filter(|x| !x.trim().is_empty()).map(String::from).unwrap_or_else(|| config::setting(&format!("recodoo/{}", key.replace('_', "-"))))
}

/// Dual Stage (the session's _.recodoo dual_stage; a session from before the switch: on).
fn dual_stage(info: &Value) -> bool {
    info["dual_stage"].as_bool().unwrap_or(true)
}

/// The issues are filed, and nobody works on them yet (the menu's "File only", with Issues on). AI1 then runs hidden and only
/// writes, whatever Dual Stage says.
pub fn file_only(info: &Value) -> bool {
    truthy(&info["file_only"]) && github::files_issues(info)
}

/// One "=== <key>" section of prompts\recodoo-stages.md (the parts of AI1's prompt that differ between Dual Stage on
/// and off).
fn stage_text(all: &str, key: &str) -> Option<String> {
    let mut it = all.split("\n=== ").skip(1);
    it.find_map(|sec| {
        let (head, body) = sec.split_once('\n')?;
        (head.trim() == key).then(|| body.trim().to_string())
    })
}

/// One of the user's trigger words (`triggers` in the settings). `said`: the ways it is said (as speech recognition may
/// write it); `means`: what it asks for (told to AI1); `command`: put in front of the prompt of the chat that carries the
/// recodoo out (e.g. a skill's slash command).
#[derive(Clone, Debug, PartialEq)]
pub struct Trigger {
    pub key: String,
    pub said: Vec<String>,
    pub means: String,
    pub command: String,
}

pub fn triggers() -> Vec<Trigger> {
    config::setting_things("triggers", "trigger")
        .into_iter()
        .map(|t| {
            let get = |k: &str| t[k].as_str().unwrap_or("").trim().to_string();
            let mut said = config::texts(&t["said"]);
            if said.is_empty() {
                said.push(get("trigger"));
            }
            Trigger { key: get("trigger"), said, means: get("means"), command: get("command") }
        })
        .collect()
}

/// The part of AI1's prompt about the user's trigger words ("" when there are none).
fn triggers_text(ts: &[Trigger]) -> String {
    if ts.is_empty() {
        return String::new();
    }
    let mut t = String::from(
        "## The user's trigger words\n\n\
         The user has set up these spoken trigger words (in their own settings). Speech recognition may write them a\n\
         little differently (a space for a hyphen, a plural, a near-miss, other capitals): go by what the user means.\n\
         When the user says one as an instruction about this task (not just mentioning the word), put its key in\n\
         _.recodoo as `\"mindoo:triggers\": [\"<key>\"]` (leave it out otherwise), write the requests so that they suit it,\n\
         and say in recodoo.md's Notes that the trigger was said. Mindoo then starts the chat that carries the recodoo\n\
         out with the trigger's command.\n\n",
    );
    for tr in ts {
        let said = tr.said.iter().map(|x| format!("\"{x}\"")).collect::<Vec<_>>().join(", ");
        t.push_str(&format!("- `{}` - said as {said}.", tr.key));
        if !tr.means.is_empty() {
            t.push_str(&format!(" It means: {}", tr.means.trim_end_matches('.')));
            t.push('.');
        }
        if !tr.command.is_empty() {
            t.push_str(&format!(" Command: `{}`.", tr.command));
        }
        t.push('\n');
    }
    t
}

/// The triggers AI1 listed in _.recodoo that the user has set up (by key, any case), in AI1's order.
fn fired(meta: &Value, ts: &[Trigger]) -> Vec<Trigger> {
    let mut out: Vec<Trigger> = Vec::new();
    for k in meta["triggers"].as_array().map(|a| a.to_vec()).unwrap_or_default() {
        let Some(k) = k.as_str() else { continue };
        if let Some(t) = ts.iter().find(|t| t.key.eq_ignore_ascii_case(k.trim())) {
            if !out.contains(t) {
                out.push(t.clone());
            }
        }
    }
    out
}

/// AI1's prompt: prompts\recodoo-ai1.md with the session's values, and its role and ending for one stage or two.
fn ai1_prompt(s: &Session, out: &Path, single: bool) -> Result<String, String> {
    let tpl = std::fs::read_to_string(config::prompts().join("recodoo-ai1.md")).map_err(|e| format!("no prompt: {e}"))?;
    let stages = std::fs::read_to_string(config::prompts().join("recodoo-stages.md")).map_err(|e| format!("no prompt: {e}"))?;
    let stages = format!("\n{}", stages.replace("\r\n", "\n"));
    let which = if single { "single" } else { "dual" };
    let part = |k: &str| stage_text(&stages, &format!("{which}-{k}")).ok_or_else(|| format!("recodoo-stages.md has no {which}-{k}"));
    let exe = std::env::current_exe().ok().filter(|p| p.exists()).unwrap_or_else(|| config::root().join(r"bin\mindoo.exe"));
    // recodoo.md's layout: Summary / Personal Setup / GitHub Content when it files issues, else the classic one
    let layouts = std::fs::read_to_string(config::prompts().join("recodoo-structure.md")).map_err(|e| format!("no prompt: {e}"))?;
    let layouts = format!("\n{}", layouts.replace("\r\n", "\n"));
    let key = if github::files_issues(&s.info) { "github" } else { "classic" };
    let raw_part = |k: &str| {
        layouts.split("\n=== ").skip(1).find_map(|sec| {
            let (head, body) = sec.split_once('\n')?;
            (head.trim() == k).then(|| body.trim_matches('\n').trim_end().to_string())
        })
    };
    let shots = if s.info["screenshots"].as_bool().unwrap_or(false) { "screenshots-on" } else { "screenshots-off" };
    let structure = raw_part(key)
        .ok_or_else(|| format!("recodoo-structure.md has no {key}"))?
        .replace("{{SCREENSHOTS}}", raw_part(shots).unwrap_or_default().trim());
    Ok(tpl
        .replace("{{STRUCTURE}}", &structure)
        .replace("{{TARGETS}}", &targets::ai1_text(&targets::of(&s.info), truthy(&s.info["suggestions"])))
        .replace("{{ROLE}}", &part("role")?)
        .replace("{{FINISH}}", &part("finish")?)
        .replace("{{TRIGGERS}}", &triggers_text(&triggers()))
        .replace("{{GITHUB}}", &github::ai1_text(&s.info, &s.dir))
        .replace("{{OTHERS}}", &targets::ai1_others(&targets::of(&s.info), truthy(&s.info["suggestions"]), github::files_issues(&s.info)))
        .replace("{{MINDOO}}", &exe.display().to_string())
        .replace("{{RAW}}", &s.dir.display().to_string())
        .replace("{{OUT}}", &out.display().to_string())
        .replace("{{SESSION}}", &s.id())
        .replace("{{CLOCK}}", &s.clock().to_string())
        .replace("{{START}}", s.info["start_local"].as_str().unwrap_or(""))
        .replace("{{DURATION}}", &s.info["duration_s"].as_f64().map(|d| d.to_string()).unwrap_or_default())
        .replace("{{PROJECT_LIST}}", projects_text().trim_end_matches('\n'))
        .replace("{{PROJECTS}}", &projects().join(", ")))
}

/// Dual Stage off: AI1 as a visible chat (scripts\ai1.ps1 in a new Terminal tab, as AI2's) that writes the recodoo,
/// files it (`mindoo process --file`) and carries it out. Ok(where it runs).
fn start_single(s: &Session, acct: &str) -> Result<String, String> {
    let out = s.dir.join("recodoo");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let prompt = ai1_prompt(s, &out, true)?;
    let prompt_file = s.dir.join("ai1-prompt.md");
    std::fs::write(&prompt_file, &prompt).map_err(|e| e.to_string())?;
    let (model, effort) = (ai1_choice(&s.info, "ai1_model"), ai1_choice(&s.info, "ai1_effort"));
    let chosen = s.info["name"].as_str().unwrap_or("").trim().to_string();
    let t = util::local();
    let name = if chosen.is_empty() { format!("recodoo {:04}-{:02}-{:02} {:02}-{:02}", t.y, t.mo, t.d, t.h, t.mi) } else { slug(&chosen) };
    let cwd = config::setting_folder("recodoo/default-folder");
    // What scripts\ai1.ps1 starts it with. chat_words: the user's words for the end of the prompt (e.g. a hook's word).
    let chat = json!({
        "account": acct, "model": model, "effort": effort, "name": name, "prompt_file": prompt_file.display().to_string(),
        "cwd": cwd, "out_dir": config::setting_folder("recodoo/folder"), "chat_words": config::setting("recodoo/chat-words"),
    });
    let mut info = files::session(&s.dir).unwrap_or_else(|| s.info.clone());
    info["chat"] = chat;
    files::set_session(&s.dir, &info).map_err(|e| e.to_string())?;
    s.log(&format!("AI1 (single stage): {model} {effort} on account {acct}, a visible chat \"{name}\""));
    let log = |w: &str| s.log(w);
    let where_ = ai2::open_tab("AI1 (single stage)", &config::ai1_ps1(), &[&s.dir.display().to_string()], &[], &cwd, &log, true, false);
    if where_.is_empty() { Err("its Windows Terminal tab did not open".into()) } else { Ok(where_) }
}

/// mindoo process --file <raw session folder>: the single-stage AI1 has written raw\<id>\recodoo\recodoo.md and
/// .json; the recodoo folder is made as after a hidden AI1 (step 8). Prints the folder, the recodoo file and the
/// folder to work in.
fn file_single(raw: &Path) -> i32 {
    use std::io::Write;
    let s = Session::new(raw);
    let say = |t: &str| {
        let _ = writeln!(std::io::stdout(), "{t}");
        let _ = std::io::stdout().flush();
    };
    if !raw.join(r"recodoo\recodoo.md").exists() {
        say(&format!("error: no recodoo.md in {}", raw.join("recodoo").display()));
        return 1;
    }
    let chat = s.info["chat"].clone();
    let acct = chat["account"].as_str().unwrap_or("").to_string();
    // The recodoo goes where the processing meant it to (its out_dir, a test's too: this runs from the chat's shell,
    // without the processing's environment).
    if let Some(out) = chat["out_dir"].as_str().filter(|o| !o.is_empty()) {
        // SAFETY: one thread so far (nothing else reads the environment meanwhile).
        unsafe { std::env::set_var("MINDOO_SET_RECODOO_FOLDER", out) };
    }
    match build_folder(&s, &acct) {
        Ok(folder) => {
            // GitHub: the branch, and the issues filed (or drafted for the user to read first)
            let log = |w: &str| s.log(w);
            let (gh_lines, gh_summary) = github::after_folder(&s.info, raw, &folder, &files::recodoo(&raw.join("recodoo")).unwrap_or_else(|| json!({})), &log);
            let meta = files::recodoo(&folder).unwrap_or_else(|| json!({}));
            let md = folder.join(meta["file"].as_str().unwrap_or(""));
            let cwd = meta["cwd"].as_str().unwrap_or("").to_string();
            let mut info = s.info.clone();
            info["status"] = "processed".into();
            info["recodoo"] = folder.display().to_string().into();
            let _ = files::set_session(raw, &info);
            s.log(&format!("recodoo (single stage, filed by AI1): {}", folder.display()));
            let num = meta["recodoo"].as_u64().unwrap_or(0);
            let gh_note = if gh_summary.is_empty() { String::new() } else { format!(" · {gh_summary}") };
            notify(
                &format!("Recodoo filed: {}", win::file_name(&folder)),
                &format!("recodoo-{num:05}: {}{gh_note} — AI1 carries it out now", cut(meta["title"].as_str().unwrap_or(""), 120)),
                Some(&folder),
            );
            say(&format!("folder: {}", folder.display()));
            say(&format!("recodoo: {}", md.display()));
            say(&format!("cwd: {cwd}"));
            for l in &gh_lines {
                say(l);
            }
            let skipped = crate::after::skipped(&meta);
            if !skipped.is_empty() {
                say(&format!("skipped: {} (not selected, so their requests were left out)", skipped.join(", ")));
            }
            for c in meta["commands"].as_array().map(|a| a.to_vec()).unwrap_or_default() {
                if let Some(c) = c.as_str() {
                    say(&format!("command: {c}"));
                }
            }
            0
        }
        Err(why) => {
            s.log(&format!("the recodoo folder failed: {why}"));
            say(&format!("error: {why}"));
            1
        }
    }
}

/// What kept AI1 from writing.
enum NoAi1 {
    /// No account can take it now.
    Waits(Wait),
    Failed(String),
}

/// AI1, on the account with the most usage left. One that runs out meanwhile hands over to the other. Ok(the account).
fn run_ai1(s: &Session, who: &mut Accounts) -> Result<String, NoAi1> {
    let log = |w: &str| s.log(w);
    loop {
        let acct = who.best().map_err(NoAi1::Waits)?;
        let Err(why) = run_ai1_on(s, &acct) else { return Ok(acct) };
        if !who.failed(&acct, &ai1_choice(&s.info, "ai1_model"), &why, &log) {
            return Err(NoAi1::Failed(why));
        }
    }
}

/// Ok once it wrote recodoo.md, else Err(why).
fn run_ai1_on(s: &Session, acct: &str) -> Result<(), String> {
    let out = s.dir.join("recodoo");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let prompt = ai1_prompt(s, &out, false)?;
    let (model, effort) = (ai1_choice(&s.info, "ai1_model"), ai1_choice(&s.info, "ai1_effort"));
    let mut c = Command::new(config::claude_exe());
    c.args(["-p", "--model", &model, "--effort", &effort, "--settings"])
        .arg(config::root().join("ai1-settings.json"))
        .args(["--strict-mcp-config", "--permission-mode", "acceptEdits", "--no-session-persistence"])
        .args(["--allowedTools", "Read", "Glob", "Grep"]) // writing: only in its working folder (acceptEdits)
        .args(["--disallowedTools", "Bash", "PowerShell", "WebFetch", "WebSearch", "Agent", "Task", "NotebookEdit"])
        .args(["--output-format", "json", "--max-turns", "80"])
        .current_dir(&out);
    accounts::clean_env(&mut c, acct);
    c.env("CLAUDE_CODE_SKIP_PROMPT_HISTORY", "1").env("CLAUDE_CODE_DISABLE_TERMINAL_TITLE", "1");
    s.log(&format!("AI1: {model} {effort} on account {acct}"));
    let t0 = Instant::now();
    let limit = config::setting_num("recodoo/ai1-timeout-minutes").max(1.0) * 60.0;
    let (code, stdout, stderr) = util::run_input(c, Some(prompt.into_bytes()), Duration::from_secs_f64(limit)).ok_or("AI1 did not start")?;
    if t0.elapsed().as_secs_f64() >= limit - 1.0 {
        return Err("AI1 took too long".into());
    }
    let _ = std::fs::write(s.dir.join("ai1.json"), &stdout);
    if !stderr.is_empty() {
        let _ = std::fs::write(s.dir.join("ai1.err"), &stderr);
    }
    let res: Value = serde_json::from_slice(&stdout).unwrap_or_else(|_| json!({}));
    s.log(&format!(
        "AI1 done in {:.0} s, exit {code}, error {}, turns {}, cost {}",
        t0.elapsed().as_secs_f64(),
        show(&res["is_error"]),
        show(&res["num_turns"]),
        show(&res["total_cost_usd"])
    ));
    // (Cut off in between, it may have written the task without its file.)
    let cut_off = res["is_error"] == true && accounts::says_limit(res["result"].as_str().unwrap_or("")) && !out.join(files::RECODOO).exists();
    if cut_off || !out.join("recodoo.md").exists() {
        let why = res["result"].as_str().map(String::from).unwrap_or_else(|| util::tail(&String::from_utf8_lossy(&stderr), 300));
        return Err(format!("AI1 wrote no recodoo.md ({})", cut(&why, 300)));
    }
    Ok(())
}

/// lower-case words joined by hyphens (8 words, 60 characters at most).
pub fn slug(text: &str) -> String {
    let ascii: String = nfd_ascii(text).to_lowercase();
    let mut t = String::new();
    let mut dash = false;
    for c in ascii.chars() {
        if c.is_ascii_alphanumeric() {
            t.push(c);
            dash = false;
        } else if !dash {
            t.push('-');
            dash = true;
        }
    }
    let t = t.trim_matches('-').to_string();
    let t: String = t.split('-').take(8).collect::<Vec<_>>().join("-");
    let t = cut(&t, 60).trim_matches('-').to_string();
    if t.is_empty() { "untitled-task".into() } else { t }
}

/// Python's unicodedata.normalize('NFKD', text).encode('ascii', 'ignore'): accents dropped.
fn nfd_ascii(s: &str) -> String {
    use windows_sys::Win32::Globalization::{NormalizationKD, NormalizeString};
    let src: Vec<u16> = s.encode_utf16().collect();
    let mut dst = vec![0u16; src.len() * 4 + 8];
    let n = unsafe { NormalizeString(NormalizationKD, src.as_ptr(), src.len() as i32, dst.as_mut_ptr(), dst.len() as i32) };
    let d = if n <= 0 { s.to_string() } else { String::from_utf16_lossy(&dst[..n as usize]) };
    d.chars().filter(|c| c.is_ascii()).collect()
}

/// One more than the highest recodoo number ever given, across all the project folders: the highest
/// recodoo-#####.md under base, or the one kept in base\.last-recodoo-number (so deleting the newest recodoo never
/// brings its number back).
fn next_number(base: &Path) -> u32 {
    let mut top = 0u32;
    if let Ok(rd) = std::fs::read_dir(base) {
        for d in rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
            let Ok(files) = std::fs::read_dir(&d) else { continue };
            for p in files.flatten().map(|e| win::file_name(&e.path())) {
                for pre in ["recodoo-", "mindoo-"] {
                    if let Some(num) = p.strip_prefix(pre).and_then(|r| r.strip_suffix(".md")) {
                        if num.len() == 5 && num.chars().all(|c| c.is_ascii_digit()) {
                            top = top.max(num.parse().unwrap_or(0));
                        }
                    }
                }
            }
        }
    }
    for counter in [".last-recodoo-number", ".last-mindoo-number"] {
        if let Ok(t) = std::fs::read_to_string(base.join(counter)) {
            top = top.max(t.trim().parse().unwrap_or(0));
        }
    }
    let n = top + 1;
    let _ = std::fs::write(base.join(".last-recodoo-number"), format!("{n}\n"));
    n
}

/// A Windows shortcut (.lnk) to a folder.
fn shortcut(lnk: &Path, target: &Path) -> bool {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        (|| -> windows::core::Result<()> {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            l.SetPath(&HSTRING::from(target.as_os_str()))?;
            l.cast::<IPersistFile>()?.Save(&HSTRING::from(lnk.as_os_str()), true)
        })()
        .is_ok()
    }
}

/// start-ai2.cmd: `mindoo ai2 <the folder>` (ai2.rs: the Windows Terminal window with the most tabs, in front, once
/// the .cmd's own console window is gone). Not `wt -w 0 nt` itself: that crashed Windows Terminal (the .cmd's own
/// console window was the one used last, closing). Without mindoo.exe: a new Terminal window, which has no such race.
/// cwd: the folder to work in; the chat starts in `config::chat_start_dir` of it.
pub fn start_ai2_cmd(n: u32, project: &str, name: &str, cwd: &str) -> String {
    let cwd = config::chat_start_dir(cwd);
    let exe = config::root().join(r"bin\mindoo.exe");
    let ps1 = config::ai2_ps1();
    format!(
        "@echo off\r\n\
         rem Recodoo {n:05} ({project}): opens it in a new Claude Code chat (AI2) named \"{name}\", in a new tab of\r\n\
         rem the Windows Terminal window with the most tabs, started in {cwd}, on the account with the most usage left.\r\n\
         rem See {} (mindoo ai2) and {}\r\n\
         if exist \"{}\" (\r\n  start \"\" \"{}\" ai2 \"%~dp0.\"\r\n) else (\r\n  \
         start \"\" wt.exe -w new nt -p \"PowerShell 7\" -d \"{cwd}\" pwsh.exe -NoExit -ExecutionPolicy Bypass -File \"{}\" \"%~dp0.\" \"{cwd}\"\r\n)\r\n",
        exe.display(),
        ps1.display(),
        exe.display(),
        exe.display(),
        ps1.display()
    )
}

/// What a recodoo's folder is made of.
pub struct Written<'a> {
    /// What the menu chose for it: a session's `_.recodoo`, or what was kept of one for its skipped projects (after.rs).
    pub info: &'a Value,
    /// Where AI1 wrote recodoo.md and _.recodoo.
    pub src: &'a Path,
    /// Where its `frames/` are.
    pub pictures: &'a Path,
    /// The recording.
    pub raw: &'a Path,
    pub id: String,
    pub end: f64,
    pub account: &'a str,
}

fn build_folder(s: &Session, acct: &str) -> Result<PathBuf, String> {
    make_folder(&Written { info: &s.info, src: &s.dir.join("recodoo"), pictures: &s.dir, raw: &s.dir, id: s.id(), end: s.ended(), account: acct })
}

pub fn make_folder(w: &Written) -> Result<PathBuf, String> {
    let src = w.src;
    let meta = files::recodoo(src).unwrap_or_else(|| json!({}));
    let suggestions = truthy(&w.info["suggestions"]);
    let ps = projects();
    // The projects and the name chosen in Mindoo's menu win over AI1's, whose projects fill the AUTO pairs; spelt as
    // the user does in their settings (e.g. UMOD-Core), whatever the case AI1 wrote them in.
    // (Or, when the chosen ones are only suggestions, AI1's projects count, with the chosen ones first.)
    let chosen = targets::of(w.info);
    let which = if suggestions { targets::suggested } else { targets::resolve };
    let pairs = which(&chosen, &targets::ai1_projects(&meta), &ps);
    let projects = targets::projects(&pairs);
    let project = targets::prefix(&projects);
    let chosen_n = w.info["name"].as_str().unwrap_or("").trim().to_string();
    let name_src = if !chosen_n.is_empty() {
        chosen_n
    } else {
        meta["name"].as_str().filter(|x| !x.is_empty()).or(meta["title"].as_str()).unwrap_or("untitled-task").to_string()
    };
    let name = slug(&name_src);
    let base = PathBuf::from(config::setting_folder("recodoo/folder"));
    let mut folder = base.join(format!("{project}__{name}"));
    let mut k = 2;
    while folder.exists() {
        folder = base.join(format!("{project}__{name}-{k}"));
        k += 1;
    }
    let name = win::file_name(&folder).split_once("__").map(|x| x.1.to_string()).unwrap_or(name);
    std::fs::create_dir_all(&folder).map_err(|e| format!("no folder {}: {e}", folder.display()))?;
    let n = next_number(&base);
    let md_name = format!("recodoo-{n:05}.md");
    let text = std::fs::read_to_string(src.join("recodoo.md")).map_err(|e| e.to_string())?;
    // the frames it shows: copied next to it, links rewritten
    let shots = folder.join("screenshots");
    let mut used: Vec<String> = Vec::new();
    let text = relink_images(&text, |rel| {
        let rel = rel.replace('\\', "/");
        let rel = rel.trim_start_matches("../").to_string();
        let mut rel2 = rel.as_str();
        while let Some(r) = rel2.strip_prefix("../") {
            rel2 = r;
        }
        if rel2.starts_with("frames/") {
            let p = w.pictures.join(rel2.replace('/', "\\"));
            if p.exists() {
                let _ = std::fs::create_dir_all(&shots);
                let fname = win::file_name(&p);
                let _ = std::fs::copy(&p, shots.join(&fname));
                used.push(fname.clone());
                return Some(format!("screenshots/{fname}"));
            }
        }
        None
    });
    let skipped = crate::after::keep_skipped(w, &folder, &projects, &ps);
    let mut tail = format!(
        "\n\n---\n\nRaw stream (screen recording, voice, input, windows, URLs, Explorer, clipboard; timeline.md first): `{}`\n",
        w.raw.display()
    );
    let may = targets::said(&projects, &skipped, suggestions);
    if !may.is_empty() {
        tail += &format!("\n{may}\n");
    }
    std::fs::write(folder.join(&md_name), format!("{}{tail}", text.trim_end())).map_err(|e| e.to_string())?;
    let mut extra = Vec::new();
    if let Ok(rd) = std::fs::read_dir(src) {
        for p in rd.flatten().map(|e| e.path()) {
            let fname = win::file_name(&p);
            if fname == "recodoo.md" || fname == files::RECODOO || fname == crate::after::SKIPPED || p == w.pictures.join("frames") {
                continue;
            }
            let dst = folder.join(&fname);
            let _ = if p.is_dir() { copy_dir(&p, &dst) } else { std::fs::copy(&p, &dst).map(|_| ()) };
            extra.push(fname);
        }
    }
    let default_cwd = config::setting_folder("recodoo/default-folder");
    let mut cwd = meta["cwd"].as_str().filter(|c| !c.is_empty()).map(String::from).unwrap_or_else(|| default_cwd.clone());
    if !Path::new(&cwd).is_dir() {
        cwd = default_cwd;
    }
    let pick = |k: &str| ai1_choice(w.info, k);
    let info = json!({
        // project: the folder's first part; targets: the menu's pairs, their AUTO projects filled in
        "recodoo": n, "start": w.info["start"], "end": w.end, "file": md_name, "project": project, "projects": projects, "targets": targets::to_json(&pairs), "name": name, "title": meta["title"].as_str().unwrap_or(""),
        "summary": meta["summary"].as_str().unwrap_or(""), "cwd": cwd, "created": util::now_s(), "session": w.id,
        "raw": w.raw.display().to_string(), "screenshots": used, "files": extra,
        "ai1": {"account": w.account, "model": pick("ai1_model"), "effort": pick("ai1_effort")},
        // Dual Stage off: AI1 carried the recodoo out itself (in a visible chat)
        // (File only: nobody did, and AI2 still can)
        "dual_stage": dual_stage(w.info) || file_only(w.info),
        // AI2's model and effort: the menu's, else those of the settings
        "ai2_model": pick("ai2_model"), "ai2_effort": pick("ai2_effort"),
        "chosen": {"targets": targets::to_json(&chosen), "name": w.info["name"]},
    });
    let mut info = info;
    if !skipped.is_empty() {
        info["skipped"] = json!({"projects": skipped});
    }
    if file_only(w.info) {
        info["file_only"] = true.into();
    }
    // The user's trigger words AI1 heard, their commands (AI2's prompt starts with the first), and the user's words for
    // the end of the chat's prompt.
    let fired = fired(&meta, &triggers());
    info["triggers"] = fired.iter().map(|t| t.key.clone()).collect::<Vec<_>>().into();
    info["commands"] = fired.iter().filter(|t| !t.command.is_empty()).map(|t| t.command.clone()).collect::<Vec<_>>().into();
    info["chat_words"] = config::setting("recodoo/chat-words").into();
    let _ = files::set_recodoo(&folder, &info);
    let _ = std::fs::write(folder.join("start-ai2.cmd"), start_ai2_cmd(n, &project, &name, &cwd));
    if !shortcut(&folder.join("raw stream.lnk"), w.raw) {
        let _ = std::fs::write(folder.join("raw stream.txt"), format!("{}\n", w.raw.display()));
    }
    Ok(folder)
}

/// ![alt](path) links: `f` gives the new path (None: the link stays).
pub fn relink_images(text: &str, mut f: impl FnMut(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("![") {
        out.push_str(&rest[..i]);
        let after = &rest[i..];
        let parsed = (|| {
            let close = after.find(']')?;
            if after[..close].contains('\n') || !after[close + 1..].starts_with('(') {
                return None;
            }
            let pstart = close + 2;
            let pend = pstart + after[pstart..].find(')')?;
            let path = &after[pstart..pend];
            if path.is_empty() || path.chars().any(|c| c.is_whitespace()) {
                return None;
            }
            Some((close, pstart, pend, path.to_string()))
        })();
        match parsed {
            Some((close, _pstart, pend, path)) => {
                match f(&path) {
                    Some(new) => out.push_str(&format!("{}({new})", &after[..close + 1])),
                    None => out.push_str(&after[..pend + 1]),
                }
                rest = &after[pend + 1..];
            }
            None => {
                out.push_str("![");
                rest = &after[2..];
            }
        }
    }
    out.push_str(rest);
    out
}

pub fn notify(title: &str, text: &str, open: Option<&Path>) {
    let _ = util::write_json(
        &config::state().join(format!("notify-{}.json", util::now_ms())),
        &json!({"title": title, "text": text, "open": open.map(|p| p.display().to_string())}),
    );
}

/// mindoo process --start-ai2 <recodoo folder>...: start-ai2.cmd written again from _.recodoo (after a move of
/// Mindoo's files; 2026-12-02: the old ones called the Python launcher).
fn write_start_ai2(folders: &[String]) -> i32 {
    let mut bad = 0;
    for f in folders {
        let folder = PathBuf::from(f);
        let Some(j) = files::recodoo(&folder) else {
            bad += 1;
            continue;
        };
        let cmd = start_ai2_cmd(
            j["recodoo"].as_u64().unwrap_or(0) as u32,
            j["project"].as_str().unwrap_or("UNKW"),
            j["name"].as_str().unwrap_or(""),
            j["cwd"].as_str().filter(|c| !c.is_empty()).unwrap_or(&config::setting_folder("recodoo/default-folder")),
        );
        if std::fs::write(folder.join("start-ai2.cmd"), cmd).is_err() {
            bad += 1;
        }
    }
    bad
}

pub fn main(args: &[String]) -> i32 {
    if args.first().is_some_and(|a| a == "--start-ai2") {
        return write_start_ai2(&args[1..]);
    }
    if args.first().is_some_and(|a| a == "--file") {
        let Some(raw) = args.get(1) else { return 2 };
        win::dpi_aware();
        return file_single(&std::path::absolute(raw).unwrap_or_else(|_| PathBuf::from(raw)));
    }
    let Some(src) = args.first().map(PathBuf::from) else { return 2 };
    let no_ai1 = args.iter().any(|a| a == "--no-ai1");
    let again = args.iter().any(|a| a == "--again");
    let queued = args.iter().any(|a| a == "--queued");
    if queued && !crate::queue::waits_for_ai1(&src) {
        return 0; // somebody had it written in the meantime
    }
    win::dpi_aware();
    let mut s = Session::new(&src);
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> i32 {
        s.log(&format!("processing (rust, pid {})", std::process::id()));
        if again || !files::track(&src, "words").exists() {
            s.run_words();
        }
        if again || !src.join("timeline.md").exists() {
            s.timeline();
        }
        s.add_voice(); // after the frames; once (a screen.mkv with sound is left alone)
        let dst = move_to_raw(&src);
        let s = Session::new(&dst);
        let mut info = files::session(&dst).unwrap_or_else(|| json!({}));
        // An AI that isn't there now is waited for (queue.rs).
        let wait = |wait: Wait| {
            let why = crate::queue::add_ai1(&dst, wait);
            s.log(&format!("AI1 waits: {why}"));
            if !queued {
                notify("recodoo: AI1 waits", &format!("{} — {why}", win::file_name(&dst)), Some(&dst));
            }
            0
        };
        let log = |w: &str| s.log(w);
        let mut who = if no_ai1 { None } else { Some(Accounts::new(&log)) };
        if let Some(Err(w)) = who.as_ref().map(Accounts::best) {
            return wait(w);
        }
        info["status"] = if no_ai1 { "processed-no-ai1" } else { "ai1" }.into();
        if let Some(m) = info.as_object_mut() {
            m.remove("starts_at");
        }
        let _ = files::set_session(&dst, &info);
        let Some(who) = who.as_mut() else {
            notify("recodoo: session captured", &format!("{} (no AI1)", win::file_name(&dst)), Some(&dst));
            return 0;
        };
        if !dual_stage(&info) && !file_only(&info) {
            // Single stage: AI1 in a visible chat files the recodoo and carries it out (no AI2).
            match who.best().map_err(|_| "no account".to_string()).and_then(|a| start_single(&s, &a)) {
                Ok(where_) => {
                    info = files::session(&dst).unwrap_or(info);
                    info["status"] = "ai1-single".into();
                    let _ = files::set_session(&dst, &info);
                    notify(
                        "recodoo: AI1 is on it (single stage)",
                        &format!("{} — AI1 writes and files the recodoo, then carries it out, in {where_}", win::file_name(&dst)),
                        Some(&dst),
                    );
                    return 0;
                }
                Err(why) => {
                    info["status"] = "ai1-failed".into();
                    info["error"] = why.clone().into();
                    let _ = files::set_session(&dst, &info);
                    s.log(&format!("AI1 (single stage) failed: {why}"));
                    notify("recodoo: AI1 failed", &format!("{} — the raw session is kept", cut(&why, 200)), Some(&dst));
                    return 1;
                }
            }
        }
        let acct = match run_ai1(&s, who) {
            Ok(a) => a,
            Err(NoAi1::Waits(w)) => return wait(w),
            Err(NoAi1::Failed(why)) => {
                info["status"] = "ai1-failed".into();
                info["error"] = why.clone().into();
                let _ = files::set_session(&dst, &info);
                s.log(&format!("AI1 failed: {why}"));
                notify("recodoo: AI1 failed", &format!("{} — the raw session is kept", cut(&why, 200)), Some(&dst));
                return 1;
            }
        };
        let folder = match build_folder(&s, &acct) {
            Ok(f) => f,
            Err(why) => {
                s.log(&format!("the recodoo folder failed: {why}"));
                notify("recodoo: no folder", &cut(&why, 200), Some(&dst));
                return 1;
            }
        };
        info["status"] = "processed".into();
        info["recodoo"] = folder.display().to_string().into();
        let _ = files::set_session(&dst, &info);
        s.log(&format!("recodoo: {}", folder.display()));
        // GitHub: the branch, and the issues filed (or drafted for the user to read first)
        let log = |w: &str| s.log(w);
        let (_, gh_summary) = github::after_folder(&s.info, &dst, &folder, &files::recodoo(&dst.join("recodoo")).unwrap_or_else(|| json!({})), &log);
        let meta = files::recodoo(&folder).unwrap_or_else(|| json!({}));
        let num = meta["recodoo"].as_u64().unwrap_or(0);
        let title = cut(meta["title"].as_str().unwrap_or(""), 120);
        let title = if gh_summary.is_empty() { title } else { format!("{title} · {gh_summary}") };
        let skipped = crate::after::skipped(&meta);
        let title = if skipped.is_empty() { title } else { format!("{title} · skipped, as not selected: {}", skipped.join(", ")) };
        let fname = win::file_name(&folder);
        let only_files = file_only(&info);
        if github::waits_for_review(&meta) {
            // The user reads the issues first. What comes after that is noted for `mindoo file` (after.rs).
            crate::after::wait_for_review(&folder, if only_files { crate::after::NOTHING } else if truthy(&info["auto_ai2"]) { crate::after::AI2 } else { "" });
            notify(&format!("Recodoo ready, its issues wait for your review: {fname}"), &format!("recodoo-{num:05}: {title} — in Mindoo, right-click it: File its issues"), Some(&folder));
            return 0;
        }
        if only_files {
            handover::mark(&folder, handover::LATER);
            notify(&format!("Recodoo filed, for later: {fname}"), &format!("recodoo-{num:05}: {title}"), Some(&folder));
            return 0;
        }
        if truthy(&info["auto_ai2"]) {
            // AI2 by itself, in a tab of the busiest Windows Terminal window
            let log = |w: &str| s.log(w);
            let (how, then) = match ai2::start(&folder, &log, false) {
                ai2::Began::At(at) => ("Recodoo ready, AI2 started", format!("AI2 runs in {at}")),
                ai2::Began::Waits(why) => ("Recodoo ready, AI2 waits", why),
                ai2::Began::No => ("Recodoo ready, AI2 did not start", "start AI2 from Mindoo's menu or with start-ai2.cmd".into()),
            };
            notify(&format!("{how}: {fname}"), &format!("recodoo-{num:05}: {title} — {then}"), Some(&folder));
            return 0;
        }
        // It waits for AI2: any chat that gets this name, or a new one from the menu's list or start-ai2.cmd.
        handover::mark(&folder, handover::WAITS);
        let paste = handover::name(&folder);
        let copied = win::set_clipboard(&paste);
        s.log(&format!("it waits for AI2; {paste} {}", if copied { "is on the clipboard" } else { "could not be copied" }));
        notify(
            &format!("Recodoo ready{}: {fname}", if copied { ", copied" } else { "" }),
            &format!("recodoo-{num:05}: {title} — {} or start AI2 from Mindoo's menu", if copied { "paste it into any chat," } else { "copy its name" }),
            Some(&folder),
        );
        0
    }));
    match res {
        Ok(code) => code,
        Err(p) => {
            let msg = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            s.log(&format!("processing failed: {msg}"));
            notify("recodoo: processing failed", &format!("see process.log in {}", s.dir.display()), Some(&s.dir));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ai1_prompts_for_one_and_two_stages() {
        let s = Session { dir: PathBuf::from(r"O:\raw\x"), info: json!({"id": "x", "start_local": "now", "duration_s": 9.5}), cap: json!({}), epoch0: 0.0, words: None, mouse: None };
        let out = PathBuf::from(r"O:\raw\x\recodoo");
        let dual = ai1_prompt(&s, &out, false).unwrap();
        let single = ai1_prompt(&s, &out, true).unwrap();
        for p in [&dual, &single] {
            assert!(!p.contains("{{"), "a placeholder is left: {}", &p[p.find("{{").unwrap()..][..40]);
            assert!(p.contains(r"in the folder O:\raw\x\recodoo (and nowhere else)"));
        }
        assert!(dual.contains("Do not carry out the task yourself") && dual.trim_end().ends_with("the title, and the project."));
        assert!(single.contains("there is no AI2") && single.contains(r#"process --file "O:\raw\x""#) && !single.contains("Do not carry out"));
        assert!(!single.contains("=== "));
    }

    #[test]
    fn trigger_words() {
        let ts = vec![
            Trigger { key: "research-task".into(), said: vec!["research task".into(), "research-task".into()], means: "deep research.".into(), command: "/research-task".into() },
            Trigger { key: "other".into(), said: vec!["other".into()], means: String::new(), command: String::new() },
        ];
        let t = triggers_text(&ts);
        assert!(t.contains(r#"- `research-task` - said as "research task", "research-task". It means: deep research. Command: `/research-task`."#), "{t}");
        assert!(t.contains(r#""mindoo:triggers": ["<key>"]"#));
        assert_eq!(triggers_text(&[]), "");
        let f = fired(&json!({"triggers": ["Research-Task", "unknown", "research-task"]}), &ts);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].command, "/research-task");
        assert!(fired(&json!({}), &ts).is_empty());
    }

    #[test]
    fn frames_reach_the_end_of_a_long_session() {
        let fr = |t: f64, pri: u8| Frame { t, t0: t, pri, xy: None, items: Vec::new(), why: String::new() };
        // 48 minutes: a click every 5 s (576), a sentence between each two
        let long: Vec<Frame> = (0..1152).map(|i| fr(i as f64 * 2500.0, if i % 2 == 0 { 0 } else { 3 })).collect();
        let end = 1152.0 * 2500.0;
        let limit = frame_limit(end);
        assert_eq!(limit, 960);
        let v = thin(long, limit);
        assert_eq!(v.len(), 960);
        assert_eq!(v.iter().filter(|m| m.pri == 0).count(), 576, "every click is kept");
        assert!(end - v.last().unwrap().t <= 5000.0, "the last frame is at {}", v.last().unwrap().t);
        assert!(v.windows(2).all(|w| w[0].t < w[1].t && w[1].t - w[0].t <= 5000.0), "in order, no hole");
        // more clicks than fit: the burst gets thinner, the lone ones and the last one stay
        let mut many: Vec<Frame> = (0..500).map(|i| fr(i as f64 * 400.0, 0)).collect();
        many.extend((1..=20).map(|i| fr(200_000.0 + i as f64 * 20_000.0, 0)));
        let v = thin(many, 200);
        assert_eq!(v.len(), 200);
        assert_eq!(v.iter().filter(|m| m.t > 200_000.0).count(), 20);
        assert_eq!(v.last().unwrap().t, 600_000.0);
        // a short one keeps all of its frames
        assert_eq!(thin((0..200).map(|i| fr(i as f64 * 400.0, 3)).collect(), frame_limit(80_000.0)).len(), 200);
    }

    /// A video whose frames get brighter one by one, every seventh with the time of the one before it: each picture has to be the one of
    /// its own time, up to the end.
    #[test]
    fn pictures_keep_to_their_times() {
        if !Path::new(config::FFMPEG).exists() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("mindoo-frames-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("frames")).unwrap();
        let video = dir.join("screen.mkv");
        let mut c = Command::new(config::FFMPEG);
        c.args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=black:s=64x48:r=10:d=6"]);
        c.args(["-vf", "format=yuv420p,geq=lum='16+3*N':cb=128:cr=128,setpts='N-floor(N/7)'", "-fps_mode", "passthrough", "-c:v", "ffv1"]).arg(&video);
        let (code, _, err) = util::run(c, Duration::from_secs(60)).unwrap();
        assert_eq!(code, 0, "{}", String::from_utf8_lossy(&err));
        let s = Session { dir: dir.clone(), info: json!({"id": "x"}), cap: json!({}), epoch0: 0.0, words: None, mouse: None };
        // The numbers of the frames that have a time of their own, or are the first with it.
        let first: Vec<usize> = (0..60).filter(|n| n % 7 != 0 || *n == 0).collect();
        let want: Vec<Frame> = (0..first.len()).map(|i| Frame { t: i as f64 * 100.0 - 20.0, t0: 0.0, pri: 0, xy: None, items: Vec::new(), why: String::new() }).collect();
        let got = s.grab(&video, 0.0, &want).unwrap();
        assert_eq!(got.len(), want.len());
        for (g, n) in got.iter().zip(&first) {
            let data = skia_safe::Data::new_copy(&std::fs::read(dir.join(g["file"].as_str().unwrap())).unwrap());
            let picture = skia_safe::Image::from_encoded(data).unwrap();
            let light = picture.peek_pixels().map(|p| p.get_color((32, 24)).r()).unwrap_or_else(|| {
                let mut on = skia_safe::surfaces::raster_n32_premul((64, 48)).unwrap();
                on.canvas().draw_image(&picture, (0, 0), None);
                on.peek_pixels().unwrap().get_color((32, 24)).r()
            });
            assert_eq!((light as f64 * 219.0 / 255.0 / 3.0).round() as usize, *n, "the picture at {}", g["t"]);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn text_helpers() {
        assert_eq!(sentences("Hello there. How are you?  Fine… ok"), vec!["Hello there.", "How are you?", "Fine…", "ok"]);
        assert_eq!(slug("Fix the AdHoc marker numbering, now!"), "fix-the-adhoc-marker-numbering-now");
        assert_eq!(slug("Café olé"), "cafe-ole");
        let t = relink_images("a ![x](frames/f0001.jpg) b ![y](other.png) ![z](../frames/f0002-crop.jpg)", |p| {
            p.trim_start_matches("../").starts_with("frames/").then(|| format!("screenshots/{}", base_name(p)))
        });
        assert_eq!(t, "a ![x](screenshots/f0001.jpg) b ![y](other.png) ![z](screenshots/f0002-crop.jpg)");
        assert_eq!(nfc("e\u{301}"), "é");
    }
}
