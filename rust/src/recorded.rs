//! Whether Mindoo's widgets (the menu, the reduced widget, the tooltips, the recodoo line in the corner) are in
//! screen recordings: "Record Mindoo", in the recodoo menu's recording options and in Drawdoo's F6 menu
//! (2026-12-04). Every recorder (Mindoo's own ffmpeg, OBS, Windows' own) copies the screen as Windows composes
//! it, so a window is in all of them or in none (`SetWindowDisplayAffinity`): a switch takes effect from the next
//! frame on, also in the middle of a recording, and what was recorded stays as it was. Off (out of recordings) is
//! how Mindoo always was; a test instance's windows are in (its screenshots check the menu).
//!
//! Drawdoo's commands on Mindoo's window (message 0x8531, answered at once by ui.rs): 30 recorded on (lParam 1) or
//! off (0); 31 the answer is 1 (running) | 2 (recorded); 33, for a snip: the widgets in the screen copy (1), out of
//! it (2), as set (0).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use windows_sys::Win32::UI::WindowsAndMessaging as W;

use crate::{config, files, util, win};

const WDA_NONE: u32 = 0;
const WDA_EXCLUDEFROMCAPTURE: u32 = 0x11;

static WINDOWS: Mutex<Vec<isize>> = Mutex::new(Vec::new());
static RECORDED: AtomicBool = AtomicBool::new(false);
static LOADED: AtomicBool = AtomicBool::new(false);
/// For a moment (Drawdoo's snip): 0 as set, 1 in the screen copy, 2 out of it.
static FORCE: AtomicU8 = AtomicU8::new(0);

fn file() -> std::path::PathBuf {
    config::state().join("recording.json")
}

fn load() {
    if LOADED.swap(true, Ordering::SeqCst) {
        return;
    }
    let on = files::settings(&file()).ok().and_then(|s| s.get("widgets")?.as_bool()).unwrap_or_else(config::test);
    RECORDED.store(on, Ordering::SeqCst);
}

/// A widget window of Mindoo's: in or out of recordings as set.
pub fn register(hwnd: isize) {
    load();
    WINDOWS.lock().unwrap().push(hwnd);
    apply_one(hwnd);
}

pub fn recorded() -> bool {
    load();
    RECORDED.load(Ordering::SeqCst)
}

pub fn set_recorded(on: bool) {
    load();
    if RECORDED.swap(on, Ordering::SeqCst) != on {
        let _ = files::set_settings(&file(), "mindoo/recording", &serde_json::json!({"widgets": on}));
        util::log(&format!("Mindoo's widgets {} screen recordings", if on { "in" } else { "out of" }));
    }
    apply();
}

/// Drawdoo's snip: the widgets in (1) or out of (2) the screen copy for a moment, or as set again (0).
pub fn force(mode: u8) {
    FORCE.store(mode.min(2), Ordering::SeqCst);
    apply();
}

fn included() -> bool {
    match FORCE.load(Ordering::SeqCst) {
        1 => true,
        2 => false,
        _ => RECORDED.load(Ordering::SeqCst),
    }
}

fn apply_one(hwnd: isize) {
    unsafe { W::SetWindowDisplayAffinity(win::h(hwnd), if included() { WDA_NONE } else { WDA_EXCLUDEFROMCAPTURE }) };
}

fn apply() {
    let mut list = WINDOWS.lock().unwrap();
    list.retain(|h| win::is_window(*h));
    for h in list.iter() {
        apply_one(*h);
    }
}
