//! Recodoos as they lie in their folders (`formats/recodoo.md`, and `formats/kinds.md` for the tracks of a recording).

use crate::daemon;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use umodo_formats::time::{read_utc, utc_text};

pub const FILE: &str = "_.recodoo";

/// How far one is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    Recording,
    /// No AI has usage left: it starts by itself when one has some again.
    Queued,
    /// No AI can be reached: it starts by itself when one can.
    NoAccess,
    /// The first AI turns the recording into a task.
    Writing,
    Failed,
    /// Somebody reads its issues before they are filed.
    Review,
    /// Its issues are filed, and nobody is to work on them yet.
    Filed,
    /// For the second AI.
    #[default]
    Waits,
    AtWork,
    Done,
}

impl State {
    pub fn text(self) -> &'static str {
        match self {
            State::Recording => "Recording",
            State::Queued => "Queued",
            State::NoAccess => "Waiting AI access",
            State::Writing => "Being written",
            State::Failed => "Went wrong",
            State::Review => "Waits for your review",
            State::Filed => "Filed for later",
            State::Waits => "Waits for AI2",
            State::AtWork => "At work",
            State::Done => "Done",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            State::Recording => "circle-dot",
            State::Queued => "hourglass",
            State::NoAccess => "unplug",
            State::Writing => "pencil-line",
            State::Failed => "triangle-alert",
            State::Review => "scan-eye",
            State::Filed => "archive",
            State::Waits => "clock",
            State::AtWork => "hammer",
            State::Done => "check",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Reco {
    pub folder: PathBuf,
    pub number: u64,
    /// The name of its folder, without the project.
    pub name: String,
    /// The projects that were chosen in the menu, "Auto" among them.
    pub selected: String,
    /// Those that the AI works on.
    pub worked: String,
    /// Those that something was asked for too, though they weren't selected. Nobody works on them.
    pub skipped: String,
    pub title: String,
    pub summary: String,
    pub state: State,
    /// When it was recorded: from, to.
    pub from: i64,
    pub to: i64,
    /// Where the recording is.
    pub raw: Option<PathBuf>,
    /// The whole file.
    pub v: Value,
}

pub fn read_file(p: &Path) -> Option<Value> {
    umodo_formats::json::read(&umodo_formats::disk::read(p).ok()?).ok().map(|r| r.0)
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

fn at(v: &Value) -> i64 {
    v.as_str().and_then(read_utc).unwrap_or(0)
}

fn projects(v: &Value) -> String {
    let mut l: Vec<&str> = v["places"].as_array().into_iter().flatten().filter_map(|p| p["title"].as_str()).collect();
    // One project can have several branches.
    let mut seen = vec![];
    l.retain(|p| !seen.contains(p) && { seen.push(p); true });
    l.join(", ")
}

/// What was chosen: a place without a title is one that the AI chooses, and so is none at all.
fn selected(v: &Value) -> String {
    let l: Vec<Value> = v["places"].as_array().cloned().unwrap_or_default();
    let l: Vec<Value> = l.into_iter().map(|p| if p["title"].as_str().is_none_or(str::is_empty) { json!({"title": "Auto"}) } else { p }).collect();
    if l.is_empty() { "Auto".into() } else { projects(&json!({"places": l})) }
}

/// The issues of some of its repositories wait to be read, or couldn't be filed.
fn to_file(v: &Value) -> bool {
    v["mindoo:github"]["repos"].as_array().into_iter().flatten().any(|g| g["status"] == "review" || g["status"] == "failed")
}

impl Reco {
    /// The one in this folder: a finished one, or a recording that isn't one yet.
    pub fn read(folder: &Path) -> Option<Reco> {
        let v = read_file(&folder.join(FILE))?;
        let own = folder.file_name()?.to_string_lossy().to_string();
        let (project, name) = own.split_once("__").map_or(("", own.as_str()), |x| x);
        let session = v.get("task").is_none();
        let state = if session {
            match v["mindoo:status"].as_str().unwrap_or("") {
                "recording" => State::Recording,
                "ai1-failed" => State::Failed,
                "queued" => State::Queued,
                "no-access" => State::NoAccess,
                _ => State::Writing,
            }
        } else if v["done"].as_array().is_some_and(|l| !l.is_empty()) {
            State::Done
        } else {
            match v["mindoo:ai2"].as_str() {
                Some("waits") => State::Waits,
                Some("queued") => State::Queued,
                Some("no-access") => State::NoAccess,
                Some("review") => State::Review,
                Some("later") => State::Filed,
                Some(_) => State::AtWork,
                // One AI did it all, and was done when it was filed.
                None => State::Done,
            }
        };
        let raw = if session {
            Some(folder.to_path_buf())
        } else {
            let said = v["mindoo:raw"].as_str().map(PathBuf::from).filter(|p| p.is_dir());
            said.or_else(|| Some(folder.parent()?.join("raw").join(v["mindoo:session"].as_str()?))).filter(|p| p.is_dir())
        };
        let of = projects(&v);
        let title = text(&v["title"]);
        Some(Reco {
            number: v["id"].as_str().and_then(|s| s.strip_prefix("recodoo-")?.parse().ok()).unwrap_or(0),
            name: if session { title.clone() } else { name.to_string() },
            selected: selected(if session { &v } else { &v["mindoo:chosen"] }),
            // A recording is for nobody yet.
            worked: if session { String::new() } else if of.is_empty() { project.replace('_', ", ") } else { of },
            skipped: v["mindoo:skipped"]["projects"].as_array().into_iter().flatten().filter_map(|p| p.as_str()).collect::<Vec<_>>().join(", "),
            title: if title.is_empty() { name.replace('-', " ") } else if session { title.replace('-', " ") } else { title },
            summary: text(&v["summary"]),
            state,
            from: at(&v["from"]),
            to: at(&v["to"]),
            raw,
            folder: folder.to_path_buf(),
            v,
        })
    }

    pub fn length(&self) -> i64 {
        (self.to - self.from).max(0)
    }

    pub fn task(&self) -> Option<PathBuf> {
        Some(self.folder.join(self.v["task"].as_str()?))
    }

    /// What is pasted into a chat, which then takes it over.
    pub fn word(&self) -> String {
        format!("recodoo-{}", self.folder.file_name().unwrap_or_default().to_string_lossy())
    }

    pub fn dual(&self) -> bool {
        self.v["ai"].as_array().is_some_and(|l| l.len() > 1)
    }

    /// The first AI has written it, and the second one is next.
    pub fn is_written(&self) -> bool {
        self.v.get("task").is_some()
    }

    /// Nobody works on it yet, so the task can still be changed.
    pub fn is_open(&self) -> bool {
        self.is_written() && matches!(self.state, State::Waits | State::Queued | State::NoAccess | State::Review | State::Filed)
    }

    /// Its issues, or some of them, can be filed by hand.
    pub fn has_to_file(&self) -> bool {
        to_file(&self.v)
    }

    /// It waits for an AI, and starts by itself.
    pub fn is_queued(&self) -> bool {
        matches!(self.state, State::Queued | State::NoAccess)
    }

    /// The recodoo that was made of its skipped projects.
    pub fn split(&self) -> Option<PathBuf> {
        Some(self.folder.with_file_name(self.v["mindoo:split"].as_str()?)).filter(|p| p.is_dir())
    }

    /// What there is to know about its state, for a tooltip. Nothing if its name says it all.
    pub fn about_state(&self) -> String {
        match self.state {
            State::NoAccess => "No AI is currently available, so this recodoo is waiting for AI access.".into(),
            State::Queued => {
                let at = self.v["mindoo:starts-at"].as_str().and_then(read_utc).map(|t| format!(" at {}", clock(t))).unwrap_or_default();
                format!("No usage is left on any account. This recodoo starts by itself when there is some again{at}.")
            }
            State::Review => "Read its issues, then choose \"File its issues\". Until then, nothing goes to GitHub.".into(),
            State::Filed => "Its issues are filed, and nobody works on them until you start AI2.".into(),
            _ => String::new(),
        }
    }

    pub fn issues(&self) -> Vec<String> {
        self.v["issues"].as_array().into_iter().flatten().map(text).collect()
    }

    /// Its stages as a line: what is behind it, and what comes.
    pub fn stages(&self) -> String {
        let n = match self.state {
            State::Recording => 0,
            State::Queued | State::NoAccess if !self.is_written() => 1,
            State::Writing | State::Failed => 1,
            State::Waits | State::AtWork | State::Queued | State::NoAccess | State::Review | State::Filed => 2,
            State::Done => 3,
        };
        let all: &[&str] = if self.dual() { &["Recorded", "Task", "Done"] } else { &["Recorded", "Done"] };
        all.iter().enumerate().map(|(i, s)| format!("{} {s}", if i < n || self.state == State::Done { "●" } else { "○" })).collect::<Vec<_>>().join("  ")
    }

    /// Writes a change into its file. What else is in it stays.
    pub fn change(&mut self, f: impl FnOnce(&mut Value)) -> Result<(), String> {
        let p = self.folder.join(FILE);
        let mut v = read_file(&p).ok_or("Its file can't be read")?;
        f(&mut v);
        umodo_formats::disk::write(&p, &umodo_formats::json::print(&v))?;
        if let Some(r) = Reco::read(&self.folder) {
            *self = r;
        }
        // The program that records says how many wait for AI2.
        daemon::ask(daemon::cmd::LOOK);
        Ok(())
    }

    /// Somebody says that it is done, or that it isn't.
    pub fn set_done(&mut self, on: bool, about: &str) -> Result<(), String> {
        let about = about.to_string();
        self.change(|v| {
            if on {
                v["done"] = json!([{ "about": about }]);
            } else if let Some(m) = v.as_object_mut() {
                m.remove("done");
            }
        })
    }

    pub fn mark(&mut self, ai2: &str, now: i64) -> Result<(), String> {
        let ai2 = ai2.to_string();
        self.change(|v| {
            v["mindoo:ai2"] = json!(ai2);
            v["mindoo:ai2-since"] = json!(utc_text(now));
            if let Some(m) = v.as_object_mut() {
                m.remove("mindoo:starts-at");
            }
        })
    }
}

/// All in these folders, the newest first.
pub fn all_of(folders: &[PathBuf]) -> Vec<Reco> {
    let mut l: Vec<Reco> = folders.iter().flat_map(|f| all(f)).collect();
    l.sort_by_key(|r| std::cmp::Reverse(r.from));
    l
}

/// "14:30", or "2027-01-05 14:30" when that isn't today.
fn clock(at: i64) -> String {
    let now = umodo_formats::time::Now::here();
    let (today, t) = (now.local().date(), umodo_formats::time::Now { at, ..now }.local());
    let c = format!("{:02}:{:02}", t.hour(), t.minute());
    if t.date() == today { c } else { format!("{} {c}", t.date()) }
}

/// All in a folder: the finished ones, and the recordings that aren't recodoos yet.
pub fn all(folder: &Path) -> Vec<Reco> {
    let dirs = |p: &Path| std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect::<Vec<_>>();
    let mut l: Vec<Reco> = dirs(folder).iter().filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().contains("__"))).filter_map(|p| Reco::read(p)).collect();
    let filed: Vec<String> = l.iter().map(|r| text(&r.v["mindoo:session"])).collect();
    // A recording is only read if it has no recodoo, and only the newest ones: the others were thrown away.
    let mut raw: Vec<PathBuf> = dirs(&folder.join("raw")).into_iter().filter(|p| p.file_name().is_some_and(|n| !filed.contains(&n.to_string_lossy().to_string()))).collect();
    raw.sort();
    l.extend(raw.iter().rev().take(12).filter_map(|p| Reco::read(p)).filter(|r| !matches!(r.v["mindoo:status"].as_str(), Some("processed" | "processed-no-ai1" | "ai1-single"))));
    l
}

/// Something that happened while it was recorded, in microseconds from its beginning.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moment {
    pub at: i64,
    pub long: i64,
    pub text: String,
    pub about: String,
}

pub struct Stream {
    pub name: &'static str,
    pub icon: &'static str,
    pub hue: f32,
    pub l: Vec<Moment>,
}

/// A recording, with everything there is to show.
#[derive(Default)]
pub struct Session {
    pub long: i64,
    pub streams: Vec<Stream>,
    pub said: Vec<Moment>,
    pub words: Vec<Moment>,
    /// Pictures of the screen: when, which file, why.
    pub frames: Vec<(i64, PathBuf, String)>,
    pub mouse: Vec<(i64, f32, f32)>,
    /// The part of the screen that the pictures show: left, top, width, height.
    pub area: [f32; 4],
    /// While nothing was recorded: from, to.
    pub pauses: Vec<(i64, i64)>,
    /// The film and the sound: the file, and when it begins.
    pub video: Option<(PathBuf, i64)>,
    pub voice: Option<(PathBuf, i64)>,
}

fn records(p: &Path, from: i64) -> Vec<(i64, i64, Value)> {
    let Ok(t) = umodo_formats::disk::read(p) else { return vec![] };
    t.lines()
        .skip(1)
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|mut r| Some((r["t"].as_i64()? - from, r["d"].as_i64().unwrap_or(0), r["v"].take())))
        .collect()
}

/// A state lasts until the next one.
fn until_next(mut l: Vec<Moment>, end: i64) -> Vec<Moment> {
    for n in 0..l.len() {
        l[n].long = l.get(n + 1).map_or(end, |x| x.at) - l[n].at;
    }
    l
}

impl Session {
    pub fn read(dir: &Path, from: i64, to: i64) -> Session {
        let of = |n: &str| records(&dir.join(format!("{n}.tcore")), from);
        let long = (to - from).max(1);
        let one = |at: i64, long: i64, text: String, about: String| Moment { at, long, text, about };
        let s = |v: &Value| text(v);
        let words: Vec<Moment> = of("words").into_iter().map(|(t, d, v)| one(t, d, s(&v["word"]), String::new())).collect();
        let said: Vec<Moment> = of("transcript").into_iter().map(|(t, d, v)| one(t, d, s(&v["text"]), String::new())).collect();
        let short = |s: String| if s.chars().count() > 60 { s.chars().take(58).collect::<String>() + "…" } else { s };
        let (mut keys, mut clicks) = (vec![], vec![]);
        for (t, _, v) in of("input") {
            match v["event"].as_str().unwrap_or("") {
                "key-down" if v["again"] != json!(true) => {
                    let with: Vec<String> = v["with"].as_array().into_iter().flatten().map(s).collect();
                    let k = s(&v["key"]);
                    if !k.is_empty() && !matches!(k.as_str(), "Ctrl" | "Shift" | "Alt" | "Win" | "LCtrl" | "RCtrl" | "LShift" | "RShift" | "LAlt" | "RAlt" | "LWin" | "RWin") {
                        keys.push(one(t, 0, with.into_iter().chain([k]).collect::<Vec<_>>().join("+"), s(&v["typed"])));
                    }
                }
                "button-down" => clicks.push(one(t, 0, format!("{} click", s(&v["button"])), s(&v["title"]))),
                "element" => {
                    let what = format!("{} {}", s(&v["element"]["type"]), s(&v["element"]["name"]));
                    if let Some(c) = clicks.iter_mut().rev().find(|c: &&mut Moment| c.at == t) {
                        c.text = what.trim().to_string();
                    }
                }
                _ => {}
            }
        }
        let windows = of("windows").into_iter().filter(|r| r.2.get("event").is_none()).map(|(t, _, v)| one(t, 0, s(&v["title"]), s(&v["app"]))).collect();
        let browser = of("browser").into_iter().map(|(t, _, v)| one(t, 0, s(&v["title"]), s(&v["url"]))).collect();
        let folders = of("explorer").into_iter().map(|(t, _, v)| one(t, 0, s(&v["folder"]), v["selected"].as_array().into_iter().flatten().map(s).collect::<Vec<_>>().join("\n"))).collect();
        let clip = of("clipboard").into_iter().map(|(t, _, v)| one(t, 0, short(if v["text"].is_string() { s(&v["text"]) } else if v["files"].is_array() { "Files".into() } else { "A picture".into() }), s(&v["app"]))).collect();
        let steps = of("drawdoo-steps").into_iter().map(|(t, _, v)| one(t, 0, s(&v["action"]).replace('-', " "), s(&v["of"]))).collect();
        let frames: Vec<(i64, PathBuf, String)> = of("frames").into_iter().map(|(t, _, v)| {
            let f = s(&v["file"]);
            let p = dir.join(&f);
            (t, if p.exists() { p } else { dir.join("frames").join(f) }, s(&v["why"]))
        }).collect();
        let mouse = of("mouse").into_iter().filter_map(|(t, _, v)| Some((t, v[0].as_f64()? as f32, v[1].as_f64()? as f32))).collect();
        let c = read_file(&dir.join("capture.recodoo")).unwrap_or_default();
        let media = |what: &str| {
            let m = c["media"].as_array()?.iter().find(|m| m["shows"] == what)?;
            let p = dir.join(m["file"].as_str()?);
            p.exists().then(|| (p, (at(&m["from"]) - from).max(0)))
        };
        let all = c["mindoo:monitors"].as_array().into_iter().flatten().filter_map(|m| {
            let n: Vec<f32> = m["area"].as_array()?.iter().filter_map(|x| x.as_f64().map(|x| x as f32)).collect();
            (n.len() == 4).then(|| [n[0], n[1], n[0] + n[2], n[1] + n[3]])
        });
        let r = all.reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]).unwrap_or_default();
        let shots = frames.iter().map(|f| one(f.0, 0, f.2.clone(), f.1.to_string_lossy().into_owned())).collect();
        let streams: Vec<Stream> = [
            ("Windows", "app-window", 210.0, until_next(windows, long)),
            ("Browser", "globe", 190.0, until_next(browser, long)),
            ("Folders", "folder", 45.0, until_next(folders, long)),
            ("Mouse", "mouse", 150.0, clicks),
            ("Keys", "keyboard", 280.0, keys),
            ("Clipboard", "clipboard", 30.0, clip),
            ("Drawdoos", "pencil", 265.0, steps),
            ("Screenshots", "image", 330.0, shots),
        ]
        .into_iter()
        .map(|(name, icon, hue, l)| Stream { name, icon, hue, l })
        .filter(|s| !s.l.is_empty())
        .collect();
        let pauses = c["pauses"].as_array().into_iter().flatten().map(|p| (at(&p[0]) - from, at(&p[1]) - from)).filter(|p| p.0 < p.1).collect();
        Session { long, streams, said, words, frames, mouse, pauses, area: [r[0], r[1], r[2] - r[0], r[3] - r[1]], video: media("screen"), voice: media("voice") }
    }

    /// How much of a stretch of time wasn't recorded.
    pub fn paused(&self, from: i64, to: i64) -> i64 {
        self.pauses.iter().map(|p| (p.1.min(to) - p.0.max(from)).max(0)).sum()
    }

    /// The picture of a moment: the last one before it.
    pub fn frame(&self, at: i64) -> Option<&(i64, PathBuf, String)> {
        let n = self.frames.partition_point(|f| f.0 <= at);
        self.frames.get(n.saturating_sub(1))
    }

    pub fn pointer(&self, at: i64) -> Option<(f32, f32)> {
        let n = self.mouse.partition_point(|m| m.0 <= at);
        self.mouse.get(n.saturating_sub(1)).map(|m| (m.1, m.2))
    }

    /// What was said at a moment, by its number.
    pub fn says(&self, at: i64) -> Option<usize> {
        self.said.iter().position(|s| (s.at..=s.at + s.long).contains(&at))
    }

    /// The moment that a part of the task comes from: one that it names, that of a picture in it, or where most of its words
    /// were said.
    pub fn moment_of(&self, part: &str) -> Option<i64> {
        if let Some(f) = self.frames.iter().find(|f| f.1.file_stem().is_some_and(|n| part.contains(&*n.to_string_lossy()))) {
            return Some(f.0);
        }
        for w in part.split(|c: char| !c.is_ascii_digit() && c != ':') {
            if let Some((m, s)) = w.split_once(':')
                && s.len() == 2
                && let (Ok(m), Ok(s)) = (m.parse::<i64>(), s.parse::<i64>())
                && (m * 60 + s) * 1_000_000 <= self.long
            {
                return Some((m * 60 + s) * 1_000_000);
            }
        }
        let of = |t: &str| t.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 3).map(str::to_lowercase).collect::<Vec<_>>();
        let mine = of(part);
        let best = self.said.iter().map(|s| {
            let l = of(&s.text);
            let same = l.iter().filter(|w| mine.contains(w)).count();
            (same as f64 / (l.len().max(3) as f64).sqrt(), same, s.at)
        });
        best.filter(|b| b.1 >= 2).max_by(|a, b| a.0.total_cmp(&b.0)).map(|b| b.2)
    }
}
