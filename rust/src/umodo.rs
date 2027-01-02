//! What the app Mindoo in Umodo (app\) sees of this program and changes in it, so that its section Mindoo has the same
//! choices as the menu, and shows the same recording.
//!
//! Umodo starts this program with `--umodo <file>`, as a helper of its app (`helpers.rs` in Umodo-Core says how the two
//! talk). The file names the door to come to (`join`). From then on this program says by itself what is different (`watch`),
//! nobody asks at intervals, and the app only has to run while somebody looks at it, or while something is recorded:
//! - its contexts: `recording/<mode>`, `paused`, `waiting/<how many recodoos wait for AI2>`;
//! - the event `now`, with `mode`, `phase`, `seconds`, `level` (0 to 1), `waits`, `recorded` (recordings of the screen show
//!   Mindoo) and `shows` (the widget is to be there). It comes again and again while something is recorded;
//! - `chosen`: what `choices.json` says, each time that it is written;
//! - `told`, with `[{"kind": "dictated", "text": "…"}]` or `[{"kind": "dropped"}]`: what has come of a dictation for the app;
//! - tooltips, the line in the corner and notifications go to Umodo itself, and the command `menu` to the app.
//!
//! In return it takes the commands of the app that can't wait for it (`TAKES`). Of several Umodos that run at once, all know how
//! it is here, and the one that was used last shows what there is to be seen.
//!
//! An Umodo from before that asks, on the daemon's window (message 0x8531, wParam), and is answered at once by ui.rs:
//! - 34: how it is now. Bit 0: it is there; bits 1-2: what runs (0 nothing, 1 tidydoo, 2 markodoo, 3 recodoo); bits 3-4:
//!   0 idle, 1 starting, 2 recording, 3 paused; bit 5: the menu is open; bits 8-15: how loud it is; bits 16-23: how many
//!   recodoos wait for AI2; from bit 24 on: the seconds recorded.
//!   With lParam 1, Umodo shows the menu, the small widget and the tooltips for as long as somebody goes on asking: none of them
//!   is a window here then. What would have been shown goes to the app (`tell`).
//! - 35: `wanted.json` in the state folder holds choices to take over. 36: write `choices.json` again.
//! - 41, 42, 43: start a tidydoo, a markodoo, a recodoo (as the menu's Start does, without a key held down).
//! - 44: start a tidydoo whose text goes to the app, for a field there, and not to the clipboard.
//!
//! These work in both cases, and so does 38: look again which recodoos wait for AI2.
//!
//! Both files are settings (`mindoo/choices`): `choices.json` says what is chosen and what there is to choose from, and
//! `wanted.json` has only what is to be different.
//!
//! What is told to an app that asks lies in the folder `told` in the state folder, one file for each, in the order of their
//! names, and the app takes them away. An event of the system (`BELL`) says that there is something new. Each has a `kind`:
//! `flash` (`text`, `seconds`: a tooltip by the mouse; no text: the last one goes), `corner` (`text`: the line about recodoos that are worked on; no
//! text: nothing is any more), `note` (`title`, `text`, `open`: for the system's notifications), `menu` (shown, or put away),
//! `dictated` (`text`), and `dropped` (the dictation for the app has come to nothing).

use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent};

use crate::menu::Phase;
use crate::modes::Mode;
use crate::shared::SharedRef;
use crate::{config, files, handover, recorded, util};

static SHARED: OnceLock<SharedRef> = OnceLock::new();
static LEVEL: AtomicUsize = AtomicUsize::new(0);
static OPEN: AtomicBool = AtomicBool::new(false);
static ASKED: AtomicU64 = AtomicU64::new(0);
/// Until when Umodo shows what this program would show.
static THERE: AtomicU64 = AtomicU64::new(0);
/// The app asks every two seconds at least. One that doesn't for this long is gone.
const GONE_MS: u64 = 7000;
/// The event that rings when something was told to the app.
const BELL: &str = "Local\\Mindoo.Told";

/// The commands of the app that this program does itself, and their numbers on its window.
const TAKES: [(&str, usize); 7] = [("tidydoo", 51), ("markodoo", 52), ("recodoo", 53), ("send", 16), ("cancel", 2), ("pause", 19), ("ai2", 54)];
/// While something is recorded, it says this often how loud it is.
const LEVELS: Duration = Duration::from_millis(60);
/// Whoever changes something about a recodoo says so (`handover::mark`). This is for what somebody does by hand, or from
/// another computer.
const LOOK: Duration = Duration::from_secs(300);

pub fn share(s: SharedRef) {
    let _ = SHARED.set(s);
}

/// An Umodo that this program has come to.
struct Link {
    id: u64,
    /// The file that names its door.
    file: PathBuf,
    /// Where it keeps recodoos itself.
    home: Option<PathBuf>,
    /// Another thread writes, so that nothing here waits for Umodo.
    say: Sender<Value>,
    writes: JoinHandle<()>,
    /// How it was here when it was told last, and when that was.
    told: Option<(Is, Instant)>,
}

impl Link {
    fn say(&self, v: Value) {
        let _ = self.say.send(v);
    }

    /// What `tell` is for, with Umodo's own means.
    fn tell(&self, v: Value) {
        let text = |k: &str| v[k].as_str().unwrap_or("");
        self.say(match text("kind") {
            "flash" => json!({"call": "note", "with": {"icon": "mic", "text": text("text"), "seconds": v["seconds"]}}),
            "corner" => json!({"call": "note", "with": {"name": "corner", "icon": "bot", "text": text("text"), "corner": true}}),
            "note" => json!({"call": "remind", "with": {"icon": "mic", "title": text("title"), "text": text("text"), "open": text("open")}}),
            "menu" => json!({"run": "menu", "with": {}}),
            // Whoever dictates runs already.
            _ => json!({"event": "told", "with": [v], "wakes": false}),
        });
    }
}

/// The one that was used last is the last, and it alone shows what there is to be seen.
static LINKS: Mutex<Vec<Link>> = Mutex::new(Vec::new());
/// So many there have been.
static MADE: AtomicU64 = AtomicU64::new(0);

fn linked() -> bool {
    !LINKS.lock().unwrap().is_empty()
}

/// The number of the one that shows what there is to be seen. When it is another one, that has to be told again.
pub fn shown_by() -> u64 {
    LINKS.lock().unwrap().last().map_or(0, |l| l.id)
}

/// This one shows it from now on.
fn to_the_end(links: &mut Vec<Link>, l: Link) {
    if let Some(was) = links.last() {
        was.tell(json!({"kind": "corner"}));
    }
    links.push(l);
}

/// Comes to the door of an Umodo. `file` says where that is, and the word that opens it.
pub fn join(file: &Path) {
    if LINKS.lock().unwrap().iter().any(|l| l.file == file) {
        return;
    }
    let file = file.to_path_buf();
    std::thread::spawn(move || {
        if let Err(e) = meet(&file) {
            util::log(&format!("Umodo can't be reached with {}: {e}", file.display()));
        }
    });
}

fn meet(file: &Path) -> std::io::Result<()> {
    let door: Value = serde_json::from_str(&std::fs::read_to_string(file)?)?;
    let port = door["port"].as_u64().and_then(|p| u16::try_from(p).ok()).ok_or_else(|| std::io::Error::other("it names no port"))?;
    let s = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_secs(2))?;
    s.set_nodelay(true)?;
    s.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut w = s.try_clone()?;
    writeln!(w, "{}", json!({"word": door["word"], "helper": "mindoo", "takes": TAKES.map(|t| t.0)}))?;
    let (say, lines) = channel::<Value>();
    let _ = say.send(json!({"id": HOME, "call": "folder", "with": {"of": "recodoos"}}));
    let writes = std::thread::spawn(move || {
        for l in lines {
            if writeln!(w, "{l}").is_err() {
                break;
            }
        }
        let _ = w.shutdown(Shutdown::Both);
    });
    let id = MADE.fetch_add(1, Ordering::Relaxed) + 1;
    to_the_end(&mut LINKS.lock().unwrap(), Link { id, file: file.into(), home: None, say, writes, told: None });
    util::log(&format!("linked with Umodo ({id})"));
    for l in BufReader::new(s).lines().map_while(Result::ok) {
        hear(id, &l);
    }
    LINKS.lock().unwrap().retain(|l| l.id != id);
    util::log(&format!("no longer linked with Umodo ({id})"));
    Ok(())
}

/// The answer to this says where that Umodo keeps recodoos itself.
const HOME: &str = "home";

fn hear(id: u64, line: &str) {
    let Ok(v) = serde_json::from_str::<Value>(line) else { return };
    if v["id"] == HOME && let Some(f) = v["gives"].as_str().map(PathBuf::from) {
        handover::also(&f);
        LINKS.lock().unwrap().iter_mut().filter(|l| l.id == id).for_each(|l| l.home = Some(f.clone()));
    }
    if let Some(c) = v["run"].as_str().and_then(|c| TAKES.iter().find(|t| t.0 == c)) {
        let mut links = LINKS.lock().unwrap();
        if let Some(n) = links.iter().position(|l| l.id == id).filter(|n| n + 1 < links.len()) {
            let l = links.remove(n);
            to_the_end(&mut links, l);
        }
        drop(links);
        command(c.1);
    }
}

/// This program ends because somebody wants it to. Umodo would start one again that is just gone.
pub fn part() {
    for l in std::mem::take(&mut *LINKS.lock().unwrap()) {
        l.say(json!({"ends": true}));
        drop(l.say);
        let _ = l.writes.join();
    }
}

/// As if it came from outside.
#[cfg(not(test))]
fn command(c: usize) {
    use crate::{controller, ui, win};
    win::post(win::find_window(ui::class()), controller::WM_CMD, c, 0);
}

#[cfg(test)]
fn command(c: usize) {
    tests::GOT.lock().unwrap().push(c);
}

/// What an Umodo sees of this program.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Is {
    mode: Option<Mode>,
    phase: Phase,
    waits: usize,
    recorded: bool,
    /// It is the one that shows it all.
    shows: bool,
}

impl Is {
    fn contexts(&self) -> Value {
        let mut l = vec![];
        if let Some(m) = self.mode {
            l.push(format!("recording/{}", m.name()));
        }
        if self.phase == Phase::Paused {
            l.push("paused".into());
        }
        if self.waits > 0 {
            l.push(format!("waiting/{}", self.waits));
        }
        json!({"contexts": l})
    }
}

/// Says to those that are linked what is different.
fn say_now(mode: Option<Mode>, phase: Phase, seconds: u64) {
    let mut links = LINKS.lock().unwrap();
    let n = links.len();
    if n > 0 {
        handover::refresh(LOOK);
    }
    for (k, l) in links.iter_mut().enumerate() {
        let is = Is { mode: mode.filter(|_| phase != Phase::Idle), phase, waits: handover::count(l.home.as_deref()), recorded: recorded::recorded(), shows: k + 1 == n };
        let was = l.told.map(|t| t.0);
        let other = was != Some(is);
        if !other && (phase != Phase::Recording || l.told.is_some_and(|t| t.1.elapsed() < LEVELS)) {
            continue;
        }
        if was.is_none_or(|w| w.contexts() != is.contexts()) {
            l.say(is.contexts());
        }
        if was.is_none_or(|w| w.recorded != is.recorded) {
            l.say(json!({"call": "in-recordings", "with": {"on": is.recorded}}));
        }
        let level = if phase == Phase::Recording { LEVEL.load(Ordering::Relaxed) * 100 / 255 } else { 0 };
        let now = json!({"mode": is.mode.map(Mode::name), "phase": WORDS[number(phase)], "seconds": seconds, "level": level as f64 / 100.0, "waits": is.waits, "recorded": is.recorded, "shows": is.shows});
        // The app is started to show what is recorded. How loud it is only matters while it runs.
        l.say(json!({"event": "now", "with": now, "wakes": other && is.shows && phase != Phase::Idle}));
        l.told = Some((is, Instant::now()));
    }
}

/// From the menu, at each of its ticks.
pub fn shows(level: f32, open: bool) {
    LEVEL.store((level.clamp(0.0, 1.0) * 255.0) as usize, Ordering::Relaxed);
    OPEN.store(open, Ordering::Relaxed);
}

/// Somebody wants to know how loud it is, so the meter runs without the menu too.
pub fn watched() -> bool {
    linked() || util::now_ms() as u64 <= ASKED.load(Ordering::Relaxed) + 1000
}

/// Umodo shows the menu, the widget and the tooltips, and this program none.
pub fn there() -> bool {
    linked() || util::now_ms() as u64 <= THERE.load(Ordering::Relaxed)
}

fn told() -> PathBuf {
    config::state().join("told")
}

/// The app looks at once how it is here, and what it was told.
fn ring() {
    static RINGS: OnceLock<isize> = OnceLock::new();
    let name = if config::test() { format!("{BELL}.Test") } else { BELL.into() };
    let bell = *RINGS.get_or_init(|| unsafe { CreateEventW(std::ptr::null(), 0, 0, crate::win::wide(&name).as_ptr()) } as isize);
    unsafe { SetEvent(bell as _) };
}

/// At each tick while Umodo shows it all: when something begins, pauses or ends, that is seen there without a delay.
pub fn watch() {
    static LAST: AtomicUsize = AtomicUsize::new(0);
    let Some(s) = SHARED.get() else { return };
    let (mode, phase, seconds) = {
        let s = s.lock().unwrap();
        (s.run.mode, s.run.phase, s.run.elapsed().as_secs())
    };
    let now = 1 | mode.map_or(0, |m| m.index() + 1) << 1 | number(phase) << 3;
    if LAST.swap(now, Ordering::Relaxed) != now {
        ring();
    }
    say_now(mode, phase, seconds);
}

/// The app is to show something, or to take it over.
pub fn tell(what: Value) {
    let links = LINKS.lock().unwrap();
    if let Some(last) = links.last() {
        // For which of them somebody dictates, only the app there knows.
        let all = matches!(what["kind"].as_str(), Some("dictated" | "dropped"));
        return links.iter().filter(|l| all || l.id == last.id).for_each(|l| l.tell(what.clone()));
    }
    drop(links);
    static N: AtomicU64 = AtomicU64::new(0);
    let (dir, n) = (told(), N.fetch_add(1, Ordering::Relaxed) % 10000);
    let to = dir.join(format!("{:013}-{n:04}.json", util::now_ms()));
    // The app sees it whole, or not at all.
    let part = to.with_extension("part");
    let done = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&part, what.to_string())).and_then(|_| std::fs::rename(&part, &to));
    if let Err(e) = done {
        return util::log(&format!("Umodo can't be told: {e}"));
    }
    ring();
}

/// A tooltip by the mouse.
pub fn flash(text: &str, seconds: f32) {
    tell(json!({"kind": "flash", "text": text, "seconds": seconds}));
}

/// What the app has never fetched, because it was gone.
pub fn clean() {
    for e in std::fs::read_dir(told()).into_iter().flatten().flatten() {
        if e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d.as_secs() > 60)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

const WORDS: [&str; 4] = ["idle", "starting", "recording", "paused"];

fn number(p: Phase) -> usize {
    match p {
        Phase::Idle => 0,
        Phase::Starting => 1,
        Phase::Recording => 2,
        Phase::Paused => 3,
    }
}

pub fn state(shows: bool) -> isize {
    let now = util::now_ms() as u64;
    ASKED.store(now, Ordering::Relaxed);
    if shows {
        THERE.store(now + GONE_MS, Ordering::Relaxed);
    }
    let Some(s) = SHARED.get() else { return 1 };
    let (mode, phase, secs) = {
        let s = s.lock().unwrap();
        (s.run.mode.map_or(0, |m| m.index() + 1), number(s.run.phase), s.run.elapsed().as_secs() as usize)
    };
    handover::refresh(if linked() { LOOK } else { Duration::from_secs(5) });
    let waits = handover::count(None).min(255);
    (1 | mode << 1 | phase << 3 | (OPEN.load(Ordering::Relaxed) as usize) << 5 | LEVEL.load(Ordering::Relaxed) << 8 | waits << 16 | secs << 24) as isize
}

pub fn write(v: &Value) {
    let _ = files::set_settings(&config::state().join("choices.json"), "mindoo/choices", v);
    for l in LINKS.lock().unwrap().iter() {
        l.say(json!({"event": "chosen", "with": v, "wakes": false}));
    }
}

/// What the app wants to be different. It is gone once it was read.
pub fn wanted() -> Value {
    let p = config::state().join("wanted.json");
    let v = files::settings(&p).unwrap_or_default();
    let _ = std::fs::remove_file(&p);
    v.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::Arc;

    /// The commands that have come.
    pub static GOT: Mutex<Vec<usize>> = Mutex::new(Vec::new());

    /// The other end: an Umodo that hears what it is told.
    struct Umodo {
        s: TcpStream,
        r: BufReader<TcpStream>,
    }

    impl Umodo {
        fn new(at: &TcpListener) -> Umodo {
            let s = at.accept().unwrap().0;
            s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            Umodo { r: BufReader::new(s.try_clone().unwrap()), s }
        }
        fn hears(&mut self) -> Value {
            let mut l = String::new();
            self.r.read_line(&mut l).unwrap();
            serde_json::from_str(&l).unwrap()
        }
    }

    fn until(what: &str, f: impl Fn() -> bool) {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(10), "never: {what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// One test, since there is one list of those that are linked.
    #[test]
    fn umodo_is_told_by_itself() {
        let shared: SharedRef = Arc::new(Mutex::new(crate::shared::Shared::default()));
        share(shared.clone());
        let dir = std::env::temp_dir().join(format!("mindoo-link-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let door = |name: &str, l: &TcpListener| {
            let f = dir.join(name);
            std::fs::write(&f, json!({"port": l.local_addr().unwrap().port(), "word": "sesame"}).to_string()).unwrap();
            f
        };
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let file = door("one.json", &l);
        assert!(!there() && !watched());
        join(&file);
        let mut u = Umodo::new(&l);
        assert_eq!(u.hears(), json!({"word": "sesame", "helper": "mindoo", "takes": ["tidydoo", "markodoo", "recodoo", "send", "cancel", "pause", "ai2"]}));
        until("linked", || there() && watched());
        // Started once more, it stays at the same door.
        join(&file);

        assert_eq!(u.hears(), json!({"id": "home", "call": "folder", "with": {"of": "recodoos"}}));
        let home = dir.join("recodoos");
        writeln!(u.s, "{}", json!({"id": "home", "gives": home.to_string_lossy()})).unwrap();
        until("its own folder", || LINKS.lock().unwrap()[0].home.as_deref() == Some(&*home));

        let now = |v: Value| {
            let mut all = json!({"mode": null, "phase": "idle", "seconds": 0, "level": 0.0, "waits": 0, "recorded": false, "shows": true});
            v.as_object().unwrap().iter().for_each(|(k, x)| all[k] = x.clone());
            all
        };
        watch();
        assert_eq!(u.hears(), json!({"contexts": []}));
        assert_eq!(u.hears(), json!({"call": "in-recordings", "with": {"on": false}}));
        assert_eq!(u.hears(), json!({"event": "now", "with": now(json!({})), "wakes": false}));
        // As long as nothing is different, nothing is said.
        watch();
        std::thread::sleep(LEVELS);
        watch();
        {
            let mut s = shared.lock().unwrap();
            (s.run.mode, s.run.phase, s.run.rec_start) = (Some(Mode::Marko), Phase::Recording, Some(Instant::now() - Duration::from_millis(65_300)));
        }
        shows(0.5, false);
        watch();
        assert_eq!(u.hears(), json!({"contexts": ["recording/markodoo"]}));
        let records = |level: f64, wakes: bool| json!({"event": "now", "with": now(json!({"mode": "markodoo", "phase": "recording", "seconds": 65, "level": level})), "wakes": wakes});
        assert_eq!(u.hears(), records(0.49, true));
        // How loud it is comes again and again, but not each time.
        shows(1.0, false);
        watch();
        std::thread::sleep(LEVELS);
        watch();
        assert_eq!(u.hears(), records(1.0, false));
        {
            let mut s = shared.lock().unwrap();
            (s.run.phase, s.run.paused_since) = (Phase::Paused, Some(Instant::now()));
        }
        watch();
        assert_eq!(u.hears(), json!({"contexts": ["recording/markodoo", "paused"]}));
        let paused = |shows: bool, wakes: bool| json!({"event": "now", "with": now(json!({"mode": "markodoo", "phase": "paused", "seconds": 65, "shows": shows})), "wakes": wakes});
        assert_eq!(u.hears(), paused(true, true));

        // What there is to show goes to Umodo itself, and what was dictated for a field to the app.
        flash("It is on the clipboard", 2.0);
        assert_eq!(u.hears(), json!({"call": "note", "with": {"icon": "mic", "text": "It is on the clipboard", "seconds": 2.0}}));
        let corner = |text: &str| json!({"call": "note", "with": {"name": "corner", "icon": "bot", "text": text, "corner": true}});
        tell(json!({"kind": "corner", "text": "AI1 works on it"}));
        assert_eq!(u.hears(), corner("AI1 works on it"));
        tell(json!({"kind": "note", "title": "Recodoo ready", "text": "Rounder corners", "open": "O:/Mindoos/x"}));
        assert_eq!(u.hears(), json!({"call": "remind", "with": {"icon": "mic", "title": "Recodoo ready", "text": "Rounder corners", "open": "O:/Mindoos/x"}}));
        tell(json!({"kind": "menu"}));
        assert_eq!(u.hears(), json!({"run": "menu", "with": {}}));
        write(&json!({"mode": "recodoo"}));
        assert_eq!(u.hears(), json!({"event": "chosen", "with": {"mode": "recodoo"}, "wakes": false}));

        // Commands in return. What it doesn't take is nothing.
        for c in ["markodoo", "menu", "send", "ai2"] {
            writeln!(u.s, "{}", json!({"run": c, "with": {}})).unwrap();
        }
        until("the commands", || *GOT.lock().unwrap() == [52, 16, 54]);

        // Two at once: both know how it is here, and the one that was used last shows it.
        let k = TcpListener::bind("127.0.0.1:0").unwrap();
        let first = shown_by();
        join(&door("two.json", &k));
        let mut v = Umodo::new(&k);
        (v.hears(), v.hears());
        until("both are linked", || shown_by() != first);
        assert_eq!(u.hears(), corner(""));
        watch();
        assert_eq!(u.hears(), paused(false, false));
        assert_eq!(v.hears(), json!({"contexts": ["recording/markodoo", "paused"]}));
        v.hears();
        assert_eq!(v.hears(), paused(true, true));
        flash("for the second", 1.0);
        assert_eq!(v.hears()["with"]["text"], "for the second");
        // Only the app that dictates knows that it does.
        tell(json!({"kind": "dictated", "text": "all red pictures"}));
        let told = json!({"event": "told", "with": [{"kind": "dictated", "text": "all red pictures"}], "wakes": false});
        assert_eq!((u.hears(), v.hears()), (told.clone(), told));
        writeln!(u.s, "{}", json!({"run": "pause", "with": {}})).unwrap();
        until("the first one is used again", || shown_by() == first);
        assert_eq!(v.hears(), corner(""));
        watch();
        assert_eq!((u.hears(), v.hears()), (paused(true, true), paused(false, false)));
        // When it is gone, it is the other one's turn.
        drop(u);
        until("one is gone", || LINKS.lock().unwrap().len() == 1);
        watch();
        assert_eq!(v.hears(), paused(true, true));
        drop(v);
        until("nobody is linked", || !linked());

        // Umodo has started again, with another door in the same file. Somebody ends this program, and it says so.
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        assert_eq!(door("one.json", &l), file);
        join(&file);
        let mut u = Umodo::new(&l);
        (u.hears(), u.hears());
        until("linked again", linked);
        part();
        assert_eq!(u.hears(), json!({"ends": true}));
        assert!(!linked() && u.r.read_line(&mut String::new()).unwrap() == 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
