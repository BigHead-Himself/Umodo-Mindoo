//! Drawdoo, as recodoo sees it (C:\WORKSPACE\UMOD\crates\drawdoo, built 2026-11-29; as python\recodoo\drawdoo.py).
//!
//! Drawdoo draws points, lines, arrows, rectangles, ellipses and free-hand lines over the screen (CapsLock & d on and
//! off, CapsLock & f hide / show, CapsLock & g a new file). While a recodoo session records, its drawing window is in
//! the screen recording (the editing marks are not), its keys never reach the capture's raw input (its hooks swallow
//! them), and clicks while it is on are drawing gestures, not clicks on programs.
//!
//! - state(recording): its state bits now (1 on, 2 shown, 4 peeking, 8 has objects, 16 glitch pixels, 32 names,
//!   64 scribbles, 128 plain strokes shown for a recording); None when it isn't running. recording=true (the capture,
//!   five times a second) also tells it a recodoo records: for 2.5 s after each, everyone sees plain strokes, so the
//!   video never shows its artistic looks (F5 glitch pixels, F6 scribbles); the looks come back after.
//! - recording_ended(): the looks back at once (the capture, once the screen recorder has stopped or paused)
//! - info(): its state.json

use std::path::PathBuf;
use std::time::{Duration, Instant};

use windows_sys::Win32::UI::WindowsAndMessaging as W;

use crate::{util, win};

pub const ACTIVE: u32 = 1;
pub const VISIBLE: u32 = 2;
pub const PEEK: u32 = 4;
pub const OBJECTS: u32 = 8;
pub const PLAIN: u32 = 128;

const MSG_CMD: u32 = 0x8541;

fn send(cmd: usize) -> Option<u32> {
    let h = win::find_window("Drawdoo");
    if h == 0 {
        return None;
    }
    let mut res: usize = 0;
    let ok = unsafe { W::SendMessageTimeoutW(win::h(h), MSG_CMD, cmd, 0, W::SMTO_ABORTIFHUNG, 100, &mut res) };
    if ok == 0 { None } else { Some(res as u32) }
}

/// Drawdoo's state bits, None when it isn't running (or busy). `recording`: a recodoo records (command 20, plain
/// strokes for the next 2.5 s); else only asks (command 10).
pub fn state(recording: bool) -> Option<u32> {
    send(if recording { 20 } else { 10 })
}

/// The recording is over or paused (command 21): Drawdoo's artistic look, if one is on, comes back at once.
pub fn recording_ended() {
    send(21);
}

/// Before the screen recorder starts: tells Drawdoo a recodoo records and waits until it shows plain strokes
/// (bit 128). True at once when it isn't running.
pub fn wait_plain(timeout: Duration) -> bool {
    let end = Instant::now() + timeout;
    loop {
        match state(true) {
            None => return true,
            Some(b) if b & PLAIN != 0 => return true,
            _ => {}
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

pub fn app_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\Anon\AppData\Local"))
        .join("Umodo")
        .join("Drawdoo")
}

/// Its state.json ({} when there is none).
pub fn info() -> serde_json::Value {
    util::read_json(&app_dir().join("state.json")).unwrap_or_else(|| serde_json::json!({}))
}
