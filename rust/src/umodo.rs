//! What the app Mindoo in Umodo (app\) sees of this program and changes in it, so that its section Mindoo has the same
//! choices as the menu, and shows the same recording.
//!
//! On the daemon's window (message 0x8531, wParam), answered at once by ui.rs:
//! - 34: how it is now. Bit 0: it is there; bits 1-2: what runs (0 nothing, 1 tidydoo, 2 markodoo, 3 recodoo); bits 3-4:
//!   0 idle, 1 starting, 2 recording, 3 paused; bit 5: the menu is open; bits 8-15: how loud it is; bits 16-23: how many
//!   recodoos wait for AI2; from bit 24 on: the seconds recorded.
//!   With lParam 1, Umodo shows the menu, the small widget and the tooltips for as long as somebody goes on asking: none of them
//!   is a window here then. What would have been shown goes to the app (`tell`).
//! - 35: `wanted.json` in the state folder holds choices to take over. 36: write `choices.json` again.
//! - 41, 42, 43: start a tidydoo, a markodoo, a recodoo (as the menu's Start does, without a key held down).
//! - 44: start a tidydoo whose text goes to the app, for a field there, and not to the clipboard.
//!
//! Both files are settings (`mindoo/choices`): `choices.json` says what is chosen and what there is to choose from, and
//! `wanted.json` has only what is to be different.
//!
//! What is told to the app lies in the folder `told` in the state folder, one file for each, in the order of their names, and
//! the app takes them away. An event of the system (`BELL`) says that there is something new. Each has a `kind`:
//! `flash` (`text`, `seconds`: a tooltip by the mouse; no text: the last one goes), `corner` (`text`: the line about recodoos that are worked on; no
//! text: nothing is any more), `note` (`title`, `text`, `open`: for the system's notifications), `menu` (shown, or put away),
//! `dictated` (`text`), and `dropped` (the dictation for the app has come to nothing).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use serde_json::{Value, json};
use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent};

use crate::menu::Phase;
use crate::shared::SharedRef;
use crate::{config, files, handover, util};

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

pub fn share(s: SharedRef) {
    let _ = SHARED.set(s);
}

/// From the menu, at each of its ticks.
pub fn shows(level: f32, open: bool) {
    LEVEL.store((level.clamp(0.0, 1.0) * 255.0) as usize, Ordering::Relaxed);
    OPEN.store(open, Ordering::Relaxed);
}

/// The app asks how loud it is, so the meter runs without the menu too.
pub fn watched() -> bool {
    util::now_ms() as u64 <= ASKED.load(Ordering::Relaxed) + 1000
}

/// Umodo shows the menu, the widget and the tooltips, and this program none.
pub fn there() -> bool {
    util::now_ms() as u64 <= THERE.load(Ordering::Relaxed)
}

fn told() -> std::path::PathBuf {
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
    let now = {
        let s = s.lock().unwrap();
        1 | s.run.mode.map_or(0, |m| m.index() + 1) << 1 | phase(s.run.phase) << 3
    };
    if LAST.swap(now, Ordering::Relaxed) != now {
        ring();
    }
}

/// The app is to show something, or to take it over.
pub fn tell(what: Value) {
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

fn phase(p: Phase) -> usize {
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
        (s.run.mode.map_or(0, |m| m.index() + 1), phase(s.run.phase), s.run.elapsed().as_secs() as usize)
    };
    handover::refresh(std::time::Duration::from_secs(5));
    let waits = handover::waiting().len().min(255);
    (1 | mode << 1 | phase << 3 | (OPEN.load(Ordering::Relaxed) as usize) << 5 | LEVEL.load(Ordering::Relaxed) << 8 | waits << 16 | secs << 24) as isize
}

pub fn write(v: &Value) {
    let _ = files::set_settings(&config::state().join("choices.json"), "mindoo/choices", v);
}

/// What the app wants to be different. It is gone once it was read.
pub fn wanted() -> Value {
    let p = config::state().join("wanted.json");
    let v = files::settings(&p).unwrap_or_default();
    let _ = std::fs::remove_file(&p);
    v.into()
}
