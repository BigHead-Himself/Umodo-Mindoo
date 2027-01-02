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
//!
//! Umodo's windows of Mindoo (the flying one, and what is opened from it) are Umodo's to put in or out of recordings: it is
//! told the setting (umodo.rs); one that has no link with this recorder gets it from the app Mindoo (../app), which asks for
//! it (31). For a snip, they are asked directly (`tell_umodo`).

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
    let kept = files::settings(&file()).ok().and_then(|s| s.get("widgets")?.as_bool());
    // How it was written down until 2026-12-26.
    let old = || umodo_formats::json::read(&umodo_formats::disk::read(&file()).ok()?).ok()?.0["mindoo"].as_bool();
    let on = kept.or_else(old).unwrap_or_else(config::test);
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
    // At once; as the usual thing, Umodo is told through the link, or by the app Mindoo.
    tell_umodo(if on { 1 } else { 2 });
}

/// Drawdoo's snip: the widgets in (1) or out of (2) the screen copy for a moment, or as set again (0).
pub fn force(mode: u8) {
    FORCE.store(mode.min(2), Ordering::SeqCst);
    apply();
    tell_umodo(mode.min(2));
}

/// Umodo's windows that go with Mindoo, the same way. Umodo listens for this message (crates/umodo-desktop/src/sys.rs in
/// Umodo-Core); an older one doesn't, and its windows stay as they are.
fn tell_umodo(mode: u8) {
    if config::test() {
        return;
    }
    let msg = unsafe { W::RegisterWindowMessageW(win::wide("Umodo.in-recordings.mindoo").as_ptr()) };
    let mut after = std::ptr::null_mut();
    // One message for each program is enough, but a second one does no harm.
    loop {
        after = unsafe { W::FindWindowExW(std::ptr::null_mut(), after, win::wide("Umodo").as_ptr(), std::ptr::null()) };
        if after.is_null() || msg == 0 {
            return;
        }
        win::post(after as isize, msg, mode as usize, 0);
    }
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
