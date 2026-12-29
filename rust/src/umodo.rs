//! What the app Mindoo in Umodo (app\) sees of this program and changes in it, so that its section Mindoo has the same
//! choices as the menu, and shows the same recording.
//!
//! On the daemon's window (message 0x8531, wParam), answered at once by ui.rs:
//! - 34: how it is now. Bit 0: it is there; bits 1-2: what runs (0 nothing, 1 tidydoo, 2 markodoo, 3 recodoo); bits 3-4:
//!   0 idle, 1 starting, 2 recording, 3 paused; bit 5: the menu is open; bits 8-15: how loud it is; bits 16-23: how many
//!   recodoos wait for AI2; from bit 24 on: the seconds recorded.
//! - 35: `wanted.json` in the state folder holds choices to take over. 36: write `choices.json` again.
//! - 41, 42, 43: start a tidydoo, a markodoo, a recodoo (as the menu's Start does, without a key held down).
//!
//! Both files are settings (`mindoo/choices`): `choices.json` says what is chosen and what there is to choose from, and
//! `wanted.json` has only what is to be different.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use serde_json::Value;

use crate::menu::Phase;
use crate::shared::SharedRef;
use crate::{config, files, handover, util};

static SHARED: OnceLock<SharedRef> = OnceLock::new();
static LEVEL: AtomicUsize = AtomicUsize::new(0);
static OPEN: AtomicBool = AtomicBool::new(false);
static ASKED: AtomicU64 = AtomicU64::new(0);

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

pub fn state() -> isize {
    ASKED.store(util::now_ms() as u64, Ordering::Relaxed);
    let Some(s) = SHARED.get() else { return 1 };
    let (mode, phase, secs) = {
        let s = s.lock().unwrap();
        (s.run.mode.map_or(0, |m| m.index() + 1), s.run.phase, s.run.elapsed().as_secs() as usize)
    };
    let phase = match phase {
        Phase::Idle => 0,
        Phase::Starting => 1,
        Phase::Recording => 2,
        Phase::Paused => 3,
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
