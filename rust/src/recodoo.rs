//! Recodoo sessions, the daemon's side (as python\recodoo\session.py).
//!
//! On: a session folder in the staging dir on C: (yyyy-mm-dd__hh-mm-ss-mmm), the capture process (screen +
//! microphone, input, windows, URLs, Explorer, clipboard) and the voice: a ready dictation chat with role=recodoo
//! holds Space and its mod logs what is said into voice\<chat>.jsonl. A chat records one chunk: every
//! voice_chunk_minutes, at a pause, the next chat starts and the previous one stops a second later.
//! Pause: the voice chunk ends and the capture is told to pause (<session>\pause); Continue: a new chunk, the file
//! goes. Pauses are listed in session.json.
//! Off: the voice stops, then the capture; once the last chat has handed in its transcript the processing (Whisper,
//! timeline, frames, the move to O:, AI1, the recodoo folder) runs as a process of its own.
//! The menu's choices (project/branch pairs, name, Dual Stage, AI1's and AI2's models and efforts) and the selection at the start go into session.json
//! and selection.*.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use crate::chats::{self, Pool};
use crate::menu::Phase;
use crate::modes::{self, Choice, Mode};
use crate::selection::{self, Context};
use crate::targets::{self, Target};
use crate::{config, files, util, win};

const OVERLAP_S: f64 = 1.0;
const QUIET_S: f64 = 1.5;

struct Voice {
    chat: String,
    helper: Option<Child>,
    t0: Instant,
    chunk: u32,
    stop_t: Option<Instant>,
    cancel: bool,
    released: bool,
    /// The chunk before, still recording for OVERLAP_S.
    prev: Option<Box<Voice>>,
    has_next: bool,
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum SPhase {
    Recording,
    Paused,
    Stopping,
}

struct Session {
    id: String,
    dir: PathBuf,
    cap: Child,
    t0: Instant,
    start: f64,
    end: f64,
    phase: SPhase,
    voice: Option<Voice>,
    ending: Vec<Voice>,
    chunk: u32,
    chats: Vec<String>,
    stop_t: Instant,
    auto_ai2: bool,
    cancel: bool,
    discard: bool,
    paused_total: Duration,
    paused_since: Option<Instant>,
}

pub struct RecoView {
    pub phase: Phase,
    pub rec_start: Option<Instant>,
    pub paused_total: Duration,
    pub paused_since: Option<Instant>,
    pub auto_ai2: bool,
}

pub struct Recodoo {
    s: Option<Session>,
    processing: Vec<Child>,
    note: Option<(String, Instant)>,
}

fn update_json(s: &Session, f: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>)) {
    let mut info = files::session(&s.dir).and_then(|v| v.as_object().cloned()).unwrap_or_default();
    f(&mut info);
    let _ = files::set_session(&s.dir, &serde_json::Value::Object(info));
}

/// The capture and the processing: `mindoo capture` / `mindoo process`. The old Python scripts only when
/// `[recodoo] capture` / `process` = python and they are back in python\ (they went to .old on 2026-12-02).
fn helper_command(what: &str, dir: &std::path::Path) -> Command {
    let pyw = config::python_dir().join(format!("recodoo_{what}.pyw"));
    let mut c = if config::setting("recodoo", what) != "python" || !pyw.exists() {
        let mut c = Command::new(std::env::current_exe().unwrap_or_else(|_| "mindoo.exe".into()));
        c.arg(what).arg(dir);
        c
    } else {
        let mut c = Command::new(config::PYTHONW);
        c.args(["-X", "utf8"]).arg(pyw).arg(dir).current_dir(config::python_dir());
        c
    };
    // the balloons (notify-*.json) and logs go to this instance's state folder (state-test in a test instance)
    c.env("S2T_STATE", config::state());
    // the capture ends when this daemon does (capture.rs)
    c.env("MINDOO_OWNER", std::process::id().to_string());
    c
}

impl Recodoo {
    pub fn new() -> Recodoo {
        Recodoo { s: None, processing: Vec::new(), note: None }
    }

    /// A session records (or is paused).
    pub fn active(&self) -> bool {
        self.s.as_ref().is_some_and(|s| s.phase != SPhase::Stopping)
    }

    /// A session exists, perhaps still finishing (no new one yet).
    pub fn busy(&self) -> bool {
        self.s.is_some()
    }

    pub fn paused(&self) -> bool {
        self.s.as_ref().is_some_and(|s| s.phase == SPhase::Paused)
    }

    pub fn extra_chats(&self) -> usize {
        usize::from(self.s.is_some())
    }

    pub fn run_view(&self) -> Option<RecoView> {
        let s = self.s.as_ref().filter(|s| s.phase != SPhase::Stopping)?;
        Some(RecoView {
            phase: match s.phase {
                SPhase::Paused => Phase::Paused,
                _ if s.voice.is_none() && s.chunk == 0 => Phase::Starting,
                _ => Phase::Recording,
            },
            rec_start: Some(s.t0),
            paused_total: s.paused_total,
            paused_since: s.paused_since,
            auto_ai2: s.auto_ai2,
        })
    }

    /// The bottom right corner's line: stopping, processing, or a note for a few seconds.
    pub fn indicator(&mut self) -> Option<String> {
        if let Some(s) = &self.s {
            if s.phase == SPhase::Stopping {
                return Some("🧠 recodoo: stopping…".into());
            }
            return None;
        }
        self.processing.retain_mut(|p| p.try_wait().ok().flatten().is_none());
        if !self.processing.is_empty() {
            return Some("🧠 recodoo: Whisper, then AI1…".into());
        }
        match &self.note {
            Some((t, until)) if Instant::now() < *until => Some(t.clone()),
            _ => None,
        }
    }

    pub fn set_auto_ai2(&mut self, on: bool) {
        if let Some(s) = &mut self.s {
            s.auto_ai2 = on;
            let id = s.id.clone();
            update_json(s, |j| {
                j.insert("auto_ai2".into(), on.into());
            });
            util::log(&format!("recodoo {id}: AI2 by itself {}", if on { "on" } else { "off" }));
        }
    }

    /// CapsLock & Insert: whether AI2 starts by itself once AI1 is done.
    pub fn toggle_ai2(&mut self) -> String {
        let on = !self.s.as_ref().is_some_and(|s| s.auto_ai2);
        self.set_auto_ai2(on);
        if on {
            "🧠⚡ recodoo: AI2 will start by itself once AI1 is done".into()
        } else {
            "🧠 recodoo: AI2 won't start by itself (start-ai2.cmd in the recodoo's folder)".into()
        }
    }

    /// The menu's choices: the project/branch pairs (AUTO = AI1 chooses), name ("" = AI1 chooses), Dual Stage (off: AI1 carries the
    /// recodoo out itself, in a visible chat), AI1's and AI2's models and efforts.
    pub fn set_choice(&mut self, c: &Choice) {
        let Some(s) = &self.s else { return };
        let or = |v: &str, d: String| if v.is_empty() { d } else { v.to_string() };
        let model = or(&c.model, Mode::Reco.default_model());
        let effort = or(&c.effort, Mode::Reco.default_effort());
        let ai1_model = or(&c.ai1_model, modes::ai1_default_model());
        let ai1_effort = or(&c.ai1_effort, modes::ai1_default_effort());
        let targets = if c.targets.is_empty() { vec![Target::default()] } else { c.targets.clone() };
        update_json(s, |j| {
            j.insert("targets".into(), targets::to_json(&targets));
            j.insert("name".into(), c.name.trim().into());
            j.insert("ai2_model".into(), model.into());
            j.insert("ai2_effort".into(), effort.into());
            j.insert("ai1_model".into(), ai1_model.into());
            j.insert("ai1_effort".into(), ai1_effort.into());
            j.insert("dual_stage".into(), c.dual.into());
            // GitHub (github.rs): the Issues and Screenshots buttons
            j.insert("issues".into(), c.issues.into());
            j.insert("screenshots".into(), c.screenshots.into());
        });
    }

    pub fn start(&mut self, pool: &mut Pool, ctx: Option<Context>, choice: &Choice, auto_ai2: bool) -> Result<String, String> {
        if self.s.is_some() {
            return Err("the last session is still finishing, try again in a moment".into());
        }
        let t = util::local();
        let sid = format!("{:04}-{:02}-{:02}__{:02}-{:02}-{:02}-{:03}", t.y, t.mo, t.d, t.h, t.mi, t.s, t.ms);
        let staging = PathBuf::from(config::setting("recodoo", "staging_dir")).join(&sid);
        let raw = PathBuf::from(config::setting("recodoo", "raw_dir")).join(&sid);
        std::fs::create_dir_all(staging.join("voice")).map_err(|e| format!("no session folder ({e})"))?;
        let fg = win::foreground();
        let start = util::now_s();
        let mut info = serde_json::json!({
            "id": sid, "status": "recording", "start": start, "start_local": t.stamp(),
            "staging": staging.display().to_string(), "raw": raw.display().to_string(), "monitors": win::monitors(),
            "foreground_at_start": {"title": win::title(fg), "exe": win::window_exe(fg)},
            "auto_ai2": auto_ai2, "pauses": [], "daemon": "rust",
        });
        if let Some(c) = ctx.filter(|c| !c.is_empty()) {
            let img = c.dib.as_ref().and_then(|d| {
                let p = staging.join("selection.png");
                selection::save_dib_png(d, &p).then(|| "selection.png".to_string())
            });
            let _ = std::fs::write(staging.join("selection.txt"), c.describe(img.as_deref()));
            info["selection"] = serde_json::json!({
                "from": c.exe, "title": c.title, "how": c.how, "chars": c.text.chars().count(), "files": c.files,
                "picture": img, "text_file": "selection.txt",
            });
        }
        let _ = files::set_session(&staging, &info);
        // The branch each of the user's repositories is on now (git.tcore, for AI1 and the recodoo's GitHub section).
        let snap_dir = staging.clone();
        std::thread::spawn(move || crate::github::write_snapshot(&snap_dir));
        let mut cmd = helper_command("capture", &staging);
        let cap = win::spawn(&mut cmd, false).map_err(|e| format!("the capture did not start ({e})"))?;
        util::log(&format!("recodoo {sid}: on (capture {}){}", cap.id(), if auto_ai2 { ", AI2 by itself afterwards" } else { "" }));
        self.s = Some(Session {
            id: sid,
            dir: staging,
            cap,
            t0: Instant::now(),
            start,
            end: 0.0,
            phase: SPhase::Recording,
            voice: None,
            ending: Vec::new(),
            chunk: 0,
            chats: Vec::new(),
            stop_t: Instant::now(),
            auto_ai2,
            cancel: false,
            discard: false,
            paused_total: Duration::ZERO,
            paused_since: None,
        });
        self.set_choice(choice);
        self.voice_start(pool);
        Ok(format!(
            "{} recodoo on: voice, screen, input, windows…{}\nEsc+Space: stop · CapsLock+Delete: cancel",
            if auto_ai2 && choice.dual { "🧠⚡" } else { "🧠" },
            if !choice.dual {
                " (single stage: SOLO AI carries it out)"
            } else if auto_ai2 {
                " then AI2 by itself"
            } else {
                ""
            },
        ) + if choice.issues {
            if choice.screenshots { "\nIssues on: requests worth tracking go to GitHub, with their screenshots" } else { "\nIssues on: requests worth tracking go to GitHub (without screenshots)" }
        } else {
            ""
        })
    }

    /// Stops the session (`cancel`: nothing kept). The message for a tooltip.
    pub fn stop(&mut self, cancel: bool) -> String {
        let Some(s) = &mut self.s else { return String::new() };
        if s.phase == SPhase::Stopping {
            return String::new();
        }
        if let Some(p) = s.paused_since.take() {
            s.paused_total += p.elapsed();
            let now = util::now_s();
            update_json(s, |j| close_pause(j, now));
        }
        s.cancel = cancel;
        s.phase = SPhase::Stopping;
        s.stop_t = Instant::now();
        s.end = util::now_s();
        if let Some(v) = s.voice.take() {
            voice_stop(s, v, cancel);
        }
        let _ = std::fs::write(s.dir.join("stop"), "stop");
        let _ = std::fs::remove_file(s.dir.join("pause"));
        util::log(&format!("recodoo {}: {} after {:.0} s", s.id, if cancel { "cancelled" } else { "off" }, s.end - s.start));
        if cancel {
            s.discard = true;
            "🧠 recodoo cancelled: nothing kept".into()
        } else if s.end - s.start - s.paused_total.as_secs_f64() < 3.0 {
            s.discard = true;
            "🧠 recodoo: under 3 s, discarded".into()
        } else {
            "🧠 recodoo off: finishing the recording…".into()
        }
    }

    pub fn pause(&mut self) -> String {
        let Some(s) = &mut self.s else { return String::new() };
        if s.phase != SPhase::Recording {
            return String::new();
        }
        s.phase = SPhase::Paused;
        s.paused_since = Some(Instant::now());
        if let Some(v) = s.voice.take() {
            voice_stop(s, v, false);
        }
        let _ = std::fs::write(s.dir.join("pause"), "pause");
        let now = util::now_s();
        update_json(s, |j| {
            let p = j.entry("pauses").or_insert_with(|| serde_json::json!([]));
            if let Some(a) = p.as_array_mut() {
                a.push(serde_json::json!({"start": now}));
            }
        });
        util::log(&format!("recodoo {}: paused", s.id));
        "🧠 recodoo paused: no voice, screen or input recorded".into()
    }

    pub fn resume(&mut self, pool: &mut Pool) -> String {
        let Some(s) = &mut self.s else { return String::new() };
        if s.phase != SPhase::Paused {
            return String::new();
        }
        s.phase = SPhase::Recording;
        if let Some(p) = s.paused_since.take() {
            s.paused_total += p.elapsed();
        }
        let _ = std::fs::remove_file(s.dir.join("pause"));
        let now = util::now_s();
        update_json(s, |j| close_pause(j, now));
        util::log(&format!("recodoo {}: continued", s.id));
        self.voice_start(pool);
        "🧠 recodoo: recording again".into()
    }

    // --- voice ------------------------------------------------------------------------------------------------

    fn voice_start(&mut self, pool: &mut Pool) -> bool {
        let Some(s) = &mut self.s else { return false };
        let cs = chats::chats();
        let Some(c) = pool.virgin(&cs, 1500) else { return false };
        pool.take(&c);
        s.chunk += 1;
        chats::set_role(&c.id, &[("role", "recodoo".into()), ("session", s.dir.display().to_string()), ("chunk", s.chunk.to_string())]);
        let helper = chats::start_holder(&c, config::setting_num("recodoo", "max_minutes") * 60.0 + 900.0);
        if helper.is_none() {
            return false;
        }
        voice_index(s, util::now_s(), serde_json::json!({"chunk": s.chunk, "chat": c.id, "account": c.account}), "began");
        util::log(&format!("recodoo {}: voice chunk {} in {} (account {})", s.id, s.chunk, c.id, c.account));
        s.chats.push(c.id.clone());
        let prev = s.voice.take().map(Box::new);
        s.voice = Some(Voice { chat: c.id, helper, t0: Instant::now(), chunk: s.chunk, stop_t: None, cancel: false, released: false, prev, has_next: false });
        true
    }

    /// Every 50 ms; returns tooltips to show.
    pub fn tick(&mut self, pool: &mut Pool) -> Vec<(String, f32)> {
        let mut notes = Vec::new();
        let Some(s) = &mut self.s else { return notes };
        for v in s.ending.iter_mut() {
            if !v.released {
                let stopped = v.helper.as_mut().is_none_or(|h| h.try_wait().ok().flatten().is_some());
                if stopped || v.stop_t.is_some_and(|t| t.elapsed().as_secs_f64() > 1.0) {
                    chats::write_release(&v.chat, "recodoo chunk end", v.cancel, "recodoo");
                    v.released = true;
                }
            }
        }
        if s.phase != SPhase::Stopping {
            let rec_s = s.t0.elapsed().as_secs_f64() - s.paused_total.as_secs_f64() - s.paused_since.map(|p| p.elapsed().as_secs_f64()).unwrap_or(0.0);
            let why = if s.cap.try_wait().ok().flatten().is_some() {
                Some("the capture process ended by itself")
            } else if rec_s > config::setting_num("recodoo", "max_minutes") * 60.0 {
                Some("max_minutes reached")
            } else {
                None
            };
            if let Some(why) = why {
                util::log(&format!("recodoo {}: {why}", s.id));
                notes.push((self.stop(false), 2.0));
                return notes;
            }
            if s.phase == SPhase::Paused {
                return notes;
            }
            let chunk_s = config::setting_num("recodoo", "voice_chunk_minutes") * 60.0;
            // 1: a chunk now (none, or its holder stopped), 2: the next chunk (this one is long enough and quiet),
            // 3: the chunk before has overlapped long enough.
            let mut what = 0;
            match &mut s.voice {
                None => what = 1,
                Some(v) => {
                    if let Some(code) = v.helper.as_mut().and_then(|h| h.try_wait().ok().flatten()) {
                        util::log(&format!("recodoo {}: voice holder of {} stopped ({:?}); next chunk", s.id, v.chat, code.code()));
                        what = 1;
                        let v = s.voice.take().unwrap();
                        voice_stop(s, v, false);
                    } else {
                        let age = v.t0.elapsed().as_secs_f64();
                        if age > chunk_s && (quiet(&s.dir, &v.chat) || age > chunk_s * 1.5) {
                            what = 2;
                        } else if v.prev.is_some() && age >= OVERLAP_S {
                            what = 3;
                        }
                    }
                }
            }
            match what {
                1 | 2 => {
                    self.voice_start(pool);
                }
                3 => {
                    let s = self.s.as_mut().unwrap();
                    if let Some(p) = s.voice.as_mut().and_then(|v| v.prev.take()) {
                        voice_stop(s, *p, false);
                    }
                }
                _ => {}
            }
            return notes;
        }
        // Stopping: the capture ended and every chat of the session done (or 45 s).
        if s.cap.try_wait().ok().flatten().is_none() && s.stop_t.elapsed() > Duration::from_secs(25) {
            win::kill_tree(s.cap.id());
        }
        let cs = chats::chats();
        let waiting: Vec<String> =
            s.chats.iter().filter(|c| cs.get(*c).is_some_and(|c| c.alive && c.status != "done" && c.status != "nothing")).cloned().collect();
        let cap_running = s.cap.try_wait().ok().flatten().is_none();
        if (cap_running || !waiting.is_empty()) && s.stop_t.elapsed() < Duration::from_secs(45) {
            return notes;
        }
        if !waiting.is_empty() {
            util::log(&format!("recodoo {}: no transcript from {} after 45 s", s.id, waiting.join(", ")));
        }
        let s = self.s.take().unwrap();
        if s.discard {
            let _ = std::fs::remove_dir_all(&s.dir);
            return notes;
        }
        let (end, chats_, start) = (s.end, s.chats.clone(), s.start);
        update_json(&s, |j| {
            j.insert("status".into(), "captured".into());
            j.insert("end".into(), end.into());
            j.insert("chats".into(), serde_json::json!(chats_));
            j.insert("duration_s".into(), (((end - start) * 10.0).round() / 10.0).into());
            j.insert("paused_s".into(), ((s.paused_total.as_secs_f64() * 10.0).round() / 10.0).into());
        });
        let mut cmd = helper_command("process", &s.dir);
        if config::test() {
            cmd.arg("--no-ai1"); // a test instance stops before AI1 (no recodoo, no usage)
        }
        match win::spawn(&mut cmd, false) {
            Ok(p) => {
                util::log(&format!("recodoo {}: processing (pid {})", s.id, p.id()));
                self.processing.push(p);
            }
            Err(e) => {
                util::log(&format!("recodoo {}: processing did not start: {e}", s.id));
                notes.push((format!("Recodoo: processing did not start ({e})"), 5.0));
            }
        }
        notes
    }

    /// state\notify-*.json from the processing: balloons (a click opens the folder).
    pub fn notifications(&mut self) -> Vec<(String, String, Option<String>)> {
        let mut out = Vec::new();
        let Ok(rd) = std::fs::read_dir(config::state()) else { return out };
        let mut names: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let n = win::file_name(p);
                n.starts_with("notify-") && n.ends_with(".json")
            })
            .collect();
        names.sort();
        for p in names {
            let j = util::read_json(&p).unwrap_or_default();
            let _ = std::fs::remove_file(&p);
            let title = j["title"].as_str().unwrap_or("Mindoo").to_string();
            out.push((title.clone(), j["text"].as_str().unwrap_or("").to_string(), j["open"].as_str().map(String::from)));
            self.note = Some((format!("🧠 {title}"), Instant::now() + Duration::from_secs(8)));
        }
        out
    }
}

fn close_pause(j: &mut serde_json::Map<String, serde_json::Value>, now: f64) {
    if let Some(a) = j.get_mut("pauses").and_then(|p| p.as_array_mut()) {
        if let Some(last) = a.last_mut() {
            if last.get("end").is_none() {
                last["end"] = now.into();
            }
        }
    }
}

/// Notes when a voice chat began to listen, or ended. `at`: seconds since 1970.
fn voice_index(s: &Session, at: f64, mut rec: serde_json::Value, ev: &str) {
    let (path, new) = (files::track(&s.dir.join("voice"), "chunks"), !files::track(&s.dir.join("voice"), "chunks").exists());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        rec["t"] = (at * 1000.0).into();
        rec["ev"] = ev.into();
        let _ = write!(f, "{}{}", if new { files::head("chunks") } else { String::new() }, files::line(&rec, 0));
    }
}

fn voice_stop(s: &mut Session, mut v: Voice, cancel: bool) {
    if let Some(p) = v.prev.take() {
        voice_stop(s, *p, cancel);
    }
    chats::stop_holder(&v.chat, cancel);
    v.cancel = cancel;
    v.stop_t = Some(Instant::now());
    voice_index(s, util::now_s(), serde_json::json!({"chunk": v.chunk, "chat": v.chat}), "ended");
    s.ending.push(v);
}

/// No change to what this chat heard for QUIET_S (its log is rewritten at most once a second).
fn quiet(dir: &std::path::Path, chat: &str) -> bool {
    let p = dir.join("voice").join(format!("{chat}.tcore"));
    match std::fs::metadata(&p).and_then(|m| m.modified()) {
        Ok(t) => t.elapsed().unwrap_or_default().as_secs_f64() >= QUIET_S + 1.0,
        Err(_) => true,
    }
}
