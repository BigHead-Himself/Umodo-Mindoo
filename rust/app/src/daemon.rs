//! The program that records (`mindoo.exe`, Windows only so far): what it does now, what is chosen in it, and commands for it.
//! It runs on its own, so that a recording never depends on a window. `../src/umodo.rs` is its side.
//!
//! Umodo starts it (`words`), and both are linked from then on: it says by itself when something is different, and takes the
//! commands that work from everywhere without this app. Without that, if Umodo or the program is an older one, it is asked again
//! and again how it is.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use umodo_sdk::Services;

/// Tests leave a program that runs alone.
pub static OFF: AtomicBool = AtomicBool::new(false);

/// What tests have the program answer when it is asked how it is.
pub static SAYS: Mutex<Option<usize>> = Mutex::new(None);

/// Umodo shows the menu, the small widget and the tooltips. Then the program that records shows none, and tells them here, for
/// as long as it is asked how it is.
pub static SHOWS: AtomicBool = AtomicBool::new(false);

pub mod cmd {
    pub const HELLO: usize = 0;
    pub const CANCEL: usize = 2;
    pub const QUIT: usize = 9;
    pub const SEND: usize = 16;
    pub const MENU: usize = 17;
    pub const PAUSE: usize = 19;
    /// Whether recordings of the screen show Mindoo's windows: it answers with 1, and 2 more if they do.
    pub const RECORDED: usize = 31;
    pub const STATE: usize = 34;
    pub const TAKE: usize = 35;
    pub const SAY: usize = 36;
    /// Something about a recodoo is different: it looks again which ones wait for AI2.
    pub const LOOK: usize = 38;
    /// And 42 for a markodoo, 43 for a recodoo.
    pub const START: usize = 41;
    /// A tidydoo whose text comes here (`told`), and doesn't go to the clipboard.
    pub const DICTATE: usize = 44;
}

pub const MODES: [(&str, &str, &str); 3] = [("tidydoo", "Tidydoo", "brush-cleaning"), ("markodoo", "Markodoo", "hash"), ("recodoo", "Recodoo", "bot")];
pub const RECODOO: usize = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    Starting,
    Recording,
    Paused,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Now {
    /// It runs.
    pub there: bool,
    /// It runs, but it is older than this app, and can't say more.
    pub old: bool,
    /// Its place in `MODES`.
    pub mode: Option<usize>,
    pub phase: Phase,
    pub menu: bool,
    pub level: f32,
    pub waits: usize,
    pub seconds: usize,
    /// Another Umodo shows the small widget.
    pub elsewhere: bool,
}

impl Now {
    pub fn read(n: usize) -> Now {
        let phase = [Phase::Idle, Phase::Starting, Phase::Recording, Phase::Paused][n >> 3 & 3];
        Now { there: true, old: n & 1 == 0, mode: (n >> 1 & 3).checked_sub(1), phase, menu: n >> 5 & 1 == 1, level: (n >> 8 & 255) as f32 / 255.0, waits: n >> 16 & 255, seconds: n >> 24, elsewhere: false }
    }

    /// As it says it by itself.
    pub fn told(v: &Value) -> Now {
        let n = |k: &str| v[k].as_u64().unwrap_or(0) as usize;
        let phase = match v["phase"].as_str() {
            Some("starting") => Phase::Starting,
            Some("recording") => Phase::Recording,
            Some("paused") => Phase::Paused,
            _ => Phase::Idle,
        };
        Now { there: true, mode: MODES.iter().position(|m| v["mode"] == m.0), phase, level: v["level"].as_f64().unwrap_or(0.0) as f32, waits: n("waits"), seconds: n("seconds"), elsewhere: v["shows"] == false, ..Default::default() }
    }
}

fn off() -> bool {
    OFF.load(Ordering::Relaxed) || std::env::var_os("UMODO_NO_MINDOO").is_some()
}

/// Talks to a second one that was started with `--test`, beside the one that somebody uses.
fn test() -> bool {
    std::env::var_os("MINDOO_TEST").is_some()
}

/// Whether this system can record.
pub fn can() -> bool {
    cfg!(windows) && !off()
}

#[cfg(windows)]
mod sys {
    use std::path::PathBuf;
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, WaitForSingleObject};
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId, SMTO_ABORTIFHUNG, SendMessageTimeoutW};

    fn window() -> Option<HWND> {
        let class: Vec<u16> = if super::test() { "S2T_Daemon_Test\0" } else { "S2T_Daemon\0" }.encode_utf16().collect();
        let w = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
        (!w.is_null()).then_some(w)
    }

    /// Another number for each time that the program was started. 0: it doesn't run.
    pub fn number() -> isize {
        window().map_or(0, |w| w as isize)
    }

    pub fn ask(what: usize, with: isize) -> Option<usize> {
        let mut answer = 0;
        (unsafe { SendMessageTimeoutW(window()?, 0x8531, what, with, SMTO_ABORTIFHUNG, 150, &mut answer) } != 0).then_some(answer)
    }

    /// Rings each time that the program has told something, for as long as this app runs.
    pub fn listen(ring: impl Fn() + Send + 'static) {
        let name: Vec<u16> = if super::test() { "Local\\Mindoo.Told.Test\0" } else { "Local\\Mindoo.Told\0" }.encode_utf16().collect();
        let e = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) } as isize;
        if e == 0 {
            return;
        }
        std::thread::spawn(move || {
            while unsafe { WaitForSingleObject(e as _, INFINITE) } == WAIT_OBJECT_0 {
                ring();
            }
        });
    }

    /// Where the program is that runs.
    pub fn exe() -> Option<PathBuf> {
        let mut id = 0;
        let mut name = [0u16; 1024];
        let mut n = name.len() as u32;
        unsafe {
            GetWindowThreadProcessId(window()?, &mut id);
            let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
            if p.is_null() {
                return None;
            }
            let ok = QueryFullProcessImageNameW(p, 0, name.as_mut_ptr(), &mut n);
            CloseHandle(p);
            (ok != 0).then(|| PathBuf::from(String::from_utf16_lossy(&name[..n as usize])))
        }
    }
}

#[cfg(not(windows))]
mod sys {
    pub fn ask(_: usize, _: isize) -> Option<usize> {
        None
    }
    pub fn listen(_: impl Fn() + Send + 'static) {}
    pub fn number() -> isize {
        0
    }
    pub fn exe() -> Option<std::path::PathBuf> {
        None
    }
}

pub fn ask(what: usize) -> Option<usize> {
    if off() { None } else { sys::ask(what, 0) }
}

pub fn now() -> Now {
    if let Some(n) = *SAYS.lock().unwrap() {
        return Now::read(n);
    }
    if off() {
        return Now::default();
    }
    sys::ask(cmd::STATE, SHOWS.load(Ordering::Relaxed) as isize).map_or(Now::default(), Now::read)
}

/// Rings each time that the program has told something (`told`).
pub fn listen(ring: impl Fn() + Send + 'static) {
    if can() {
        sys::listen(ring);
    }
}

/// What the program has told since the last time, the oldest first: what is to be shown, and what was dictated. `../src/umodo.rs`
/// says what there is.
pub fn told() -> Vec<Value> {
    let Some(dir) = state().map(|s| s.join("told")) else { return vec![] };
    let mut l: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    l.sort();
    l.iter().filter_map(|p| {
        let v = std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok());
        // What can't be taken away would come again and again.
        std::fs::remove_file(p).ok().and(v)
    }).collect()
}

/// Whether recordings of the screen show Mindoo's windows: "Record Mindoo", which the program keeps. None: nobody says so.
pub fn recorded() -> Option<bool> {
    if !can() {
        return None;
    }
    let kept = || {
        let v = crate::store::read_file(&state()?.join("recording.json"))?;
        // The second is how it was written down until 2026-12-26.
        v["set"]["widgets"].as_bool().or(v["mindoo"].as_bool())
    };
    ask(cmd::RECORDED).filter(|a| a & 1 != 0).map(|a| a & 2 != 0).or_else(kept)
}

/// The one that came with this app.
fn beside() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("mindoo/bin/mindoo.exe"))).filter(|p| p.is_file())
}

/// The program: the one that runs, the one that came with this app, or an installed one.
pub fn program() -> Option<PathBuf> {
    if !can() {
        return None;
    }
    let installed = std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("Umodo/Mindoo/bin/mindoo.exe"));
    sys::exe().into_iter().chain(beside()).chain(installed).find(|p| p.is_file())
}

/// What Umodo starts it with, so that both are linked. One that runs already is told where Umodo is, and the new one ends. Nothing:
/// there is no such program.
pub fn words() -> Vec<String> {
    let Some(p) = Some(()).filter(|_| can()).and_then(|_| beside().or_else(program)) else { return vec![] };
    let p = p.to_string_lossy().into_owned();
    [Some(p.as_str()), test().then_some("--test"), Some("--umodo"), Some("{door}")].into_iter().flatten().map(str::to_string).collect()
}

/// Its folder for what it only keeps for itself.
fn state() -> Option<PathBuf> {
    let root = program()?.parent()?.parent()?.to_path_buf();
    // One that came with this app keeps it outside of the package, as `config::keeps` says there.
    let packed = root.parent().is_some_and(|p| p.join("umodo-mindoo.exe").is_file());
    let keeps = if packed { PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Umodo/Mindoo") } else { root };
    Some(keeps.join(if test() { "state-test" } else { "state" }))
}

/// An Umodo that can start the program, and isn't linked with it yet.
pub type Starts = Option<Arc<dyn Services>>;

/// Starts it if it doesn't run, and waits until it answers. One that runs is linked with Umodo if it can be.
fn up(umodo: Starts) -> Result<(), String> {
    /// The one that was told last where Umodo is. An older one can't make anything of it.
    static KNOWS: AtomicIsize = AtomicIsize::new(0);
    if !can() {
        return Err("Recording is only there on Windows so far".into());
    }
    let start = |u: &Arc<dyn Services>| u.call("helper", json!({"starts": words()}));
    if ask(cmd::HELLO).is_some() {
        let n = sys::number();
        if let Some(u) = umodo.filter(|_| KNOWS.swap(n, Ordering::Relaxed) != n) {
            let _ = start(&u);
        }
        return Ok(());
    }
    let p = program().ok_or("The program that records isn't installed")?;
    match &umodo {
        Some(u) => drop(start(u)?),
        None => drop(quiet(&p, if test() { &["--test"] } else { &[] }).spawn().map_err(|e| format!("The program that records can't be started: {e}"))?),
    }
    for _ in 0..60 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        if ask(cmd::HELLO).is_some() {
            return Ok(());
        }
    }
    Err("The program that records doesn't answer".into())
}

/// Without a console window of its own, and without this app's input and output: those are its link to Umodo, where nobody
/// else may write, and which has to end when the app ends.
pub fn quiet(p: &Path, args: &[&str]) -> std::process::Command {
    use std::process::Stdio;
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
        for h in [std::io::stdin().as_raw_handle(), std::io::stdout().as_raw_handle(), std::io::stderr().as_raw_handle()] {
            unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0) };
        }
    }
    let mut c = std::process::Command::new(p);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
    c
}

/// Does something in it, and says what went wrong if it can't. It doesn't keep whoever calls it waiting.
pub fn send(what: usize, umodo: Starts, wrong: impl FnOnce(String) + Send + 'static) {
    std::thread::spawn(move || match up(umodo) {
        Ok(()) => drop(ask(what)),
        Err(e) => wrong(e),
    });
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Where {
    /// The first AI finds out which project it is.
    #[default]
    Auto,
    Repo,
    Folder,
}

impl Where {
    fn read(v: &Value) -> Where {
        match v.as_str() {
            Some("repo") => Where::Repo,
            Some("folder") => Where::Folder,
            _ => Where::Auto,
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            Where::Auto => "bot",
            Where::Repo => "book-marked",
            Where::Folder => "folder",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Branch {
    pub name: String,
    /// How it is written down: nothing for "Auto", "+new", or its name.
    pub is: String,
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pair {
    pub project: String,
    pub is: Where,
    pub branch: String,
    pub branches: Vec<Branch>,
}

/// How important issues are, as GitHub has it.
pub const PRIORITIES: [&str; 4] = ["Urgent", "High", "Medium", "Low"];

/// What is chosen for the next recording, and what there is to choose from.
#[derive(Clone, Debug, PartialEq)]
pub struct Choices {
    pub mode: usize,
    pub dual: bool,
    pub ai2: bool,
    pub issues: bool,
    /// One of the projects can have issues.
    pub filing: bool,
    pub screenshots: bool,
    /// The issues are filed, and nobody works on them yet.
    pub file_only: bool,
    /// They are filed once somebody has read them and says so.
    pub review: bool,
    /// How important they are (its place in `PRIORITIES`). It is the next recodoo's only: the one after that starts with the usual one.
    pub priority: usize,
    pub usual_priority: usize,
    /// "Selected projects are suggestions.", which Umodo's settings say.
    pub suggestions: bool,
    pub name: String,
    pub models: Vec<String>,
    pub efforts: Vec<String>,
    /// The writer's, or the second AI's, for each mode.
    pub model: [usize; 3],
    pub effort: [usize; 3],
    pub ai1: [usize; 2],
    pub projects: Vec<(String, Where)>,
    pub pairs: Vec<Pair>,
    pub most: usize,
    /// Where recodoos go.
    pub folder: String,
}

impl Default for Choices {
    fn default() -> Self {
        let l = |all: &[&str]| all.iter().map(|s| s.to_string()).collect();
        Choices {
            mode: RECODOO,
            dual: true,
            ai2: false,
            issues: false,
            filing: false,
            screenshots: true,
            file_only: false,
            review: false,
            priority: 3,
            usual_priority: 3,
            suggestions: false,
            name: String::new(),
            models: l(&["haiku", "sonnet", "opus"]),
            efforts: l(&["low", "medium", "high", "xhigh", "max"]),
            model: [1, 1, 2],
            effort: [0, 1, 2],
            ai1: [2, 1],
            projects: vec![],
            pairs: vec![Pair::default()],
            most: 6,
            folder: String::new(),
        }
    }
}

impl Choices {
    pub fn read(v: &Value) -> Choices {
        let d = Choices::default();
        let on = |k: &str, was: bool| v[k].as_bool().unwrap_or(was);
        let rank = |k: &str| PRIORITIES.iter().position(|p| v[k].as_str().is_some_and(|s| s.eq_ignore_ascii_case(p)));
        let s = |v: &Value| v.as_str().unwrap_or("").to_string();
        let all = |k: &str, was: Vec<String>| v[k].as_array().map_or(was, |l| l.iter().map(s).collect());
        let (models, efforts) = (all("models", d.models), all("efforts", d.efforts));
        let place = |l: &[String], v: &Value, was: usize| l.iter().position(|x| Some(x.as_str()) == v.as_str()).unwrap_or(was).min(l.len().saturating_sub(1));
        let mut c = Choices {
            mode: MODES.iter().position(|m| v["mode"] == m.0).unwrap_or(d.mode),
            dual: on("dual", d.dual),
            ai2: on("ai2", d.ai2),
            issues: on("issues", d.issues),
            filing: on("issues-possible", d.filing),
            screenshots: on("screenshots", d.screenshots),
            file_only: on("file-only", d.file_only),
            review: on("manual-review", d.review),
            priority: rank("priority").unwrap_or(d.priority),
            usual_priority: rank("usual-priority").unwrap_or(d.usual_priority),
            suggestions: on("suggestions", d.suggestions),
            name: s(&v["name"]),
            model: [0, 1, 2].map(|n| place(&models, &v["model"][MODES[n].0], d.model[n])),
            effort: [0, 1, 2].map(|n| place(&efforts, &v["effort"][MODES[n].0], d.effort[n])),
            ai1: [place(&models, &v["ai1-model"], d.ai1[0]), place(&efforts, &v["ai1-effort"], d.ai1[1])],
            projects: v["projects"].as_array().into_iter().flatten().map(|p| (s(&p["name"]), Where::read(&p["kind"]))).collect(),
            pairs: v["pairs"].as_array().into_iter().flatten().map(|p| Pair {
                project: s(&p["project"]),
                is: Where::read(&p["kind"]),
                branch: s(&p["branch"]),
                branches: p["branches"].as_array().into_iter().flatten().map(|b| Branch { name: s(&b["name"]), is: s(&b["is"]), note: s(&b["note"]) }).collect(),
            }).collect(),
            most: v["most"].as_u64().unwrap_or(d.most as u64) as usize,
            folder: s(&v["folder"]),
            models,
            efforts,
        };
        if c.pairs.is_empty() {
            c.pairs.push(Pair::default());
        }
        c
    }

    /// There will be issues, so their settings show and count.
    pub fn files(&self) -> bool {
        self.mode == RECODOO && self.filing && self.issues
    }

    /// They are filed, and nobody works on them yet: there is no second stage then, whatever was chosen.
    pub fn only_files(&self) -> bool {
        self.files() && self.file_only
    }

    /// What the program takes over.
    pub fn write(&self) -> Value {
        let per = |n: &[usize; 3], l: &[String]| (0..3).filter_map(|i| Some((MODES[i].0.to_string(), json!(l.get(n[i])?)))).collect::<serde_json::Map<_, _>>();
        json!({
            "mode": MODES[self.mode.min(2)].0, "dual": self.dual, "ai2": self.ai2, "issues": self.issues, "screenshots": self.screenshots, "name": self.name,
            "file-only": self.file_only, "manual-review": self.review, "priority": PRIORITIES[self.priority.min(3)].to_lowercase(), "suggestions": self.suggestions,
            "model": per(&self.model, &self.models), "effort": per(&self.effort, &self.efforts),
            "ai1-model": self.models.get(self.ai1[0]), "ai1-effort": self.efforts.get(self.ai1[1]),
            "pairs": self.pairs.iter().map(|p| json!({"project": p.project, "branch": p.branch})).collect::<Vec<_>>(),
        })
    }
}

/// When what is chosen in it was written down last, and what it is.
pub fn chosen() -> Option<(std::time::SystemTime, Choices)> {
    let p = state()?.join("choices.json");
    let at = std::fs::metadata(&p).ok()?.modified().ok()?;
    Some((at, Choices::read(&crate::store::read_file(&p)?["set"])))
}

pub fn changed() -> Option<std::time::SystemTime> {
    std::fs::metadata(state()?.join("choices.json")).ok()?.modified().ok()
}

/// Hands choices over. A program that doesn't run gets them when it is started.
pub fn choose(c: &Choices) -> Result<(), String> {
    let p = state().ok_or("The program that records isn't there")?.join("wanted.json");
    umodo_formats::disk::write(&p, &umodo_formats::json::print(&json!({"umodo": "settings/1", "of": "mindoo/choices", "set": c.write()})))?;
    ask(cmd::TAKE);
    Ok(())
}
