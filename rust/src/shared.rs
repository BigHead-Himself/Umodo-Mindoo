//! What the UI thread and the controller thread share: actions from the UI to the controller, and the state the
//! controller shows (read by the UI at each refresh).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::menu::Phase;
use crate::modes::{Choice, Mode};

/// From the UI thread (AutoHotkey's commands and the menu's buttons) to the controller.
#[derive(Clone, Debug)]
pub enum Action {
    /// An AutoHotkey command (message 0x8531): the command and AutoHotkey's window.
    Cmd(u32, isize),
    /// Start a mode (a start key or the menu's Start). `by_key`: a start key: the selection is copied once
    /// AutoHotkey says the keys are let go (command 18).
    Start { mode: Mode, by_key: bool, fg: isize },
    /// Start a tidydoo whose text goes to Umodo's app.
    Dictate,
    /// Send what runs.
    Send,
    Cancel,
    /// Pause, or continue when paused.
    PauseContinue,
    /// The menu's choices changed (model, effort, projects and branches, name).
    Choices,
    Quit,
}

/// What runs, for the menu and the widget.
#[derive(Clone, Debug, Default)]
pub struct RunView {
    pub mode: Option<Mode>,
    pub phase: Phase,
    /// When recording first started, the time spent paused so far, and since when it is paused now.
    pub rec_start: Option<Instant>,
    pub paused_total: Duration,
    pub paused_since: Option<Instant>,
    pub obsidian: bool,
    /// Started by a start key (the reduced widget showed up for it).
    pub by_key: bool,
    /// Grows by one each time a run ends (the menu goes back to Start).
    pub ended: u64,
}

impl RunView {
    /// Recording time so far.
    pub fn elapsed(&self) -> Duration {
        let Some(t0) = self.rec_start else { return Duration::ZERO };
        let mut paused = self.paused_total;
        if let Some(p) = self.paused_since {
            paused += p.elapsed();
        }
        t0.elapsed().saturating_sub(paused)
    }
}

/// What the controller asks the UI to do with the menu.
#[derive(Clone, Debug)]
pub enum MenuCmd {
    /// A start key: the reduced widget (unless the full menu is open), with this mode chosen.
    Reduced(Mode),
    /// The run ended (sent or cancelled).
    Ended,
    /// recodoo's "AI2 at once" button on or off (CapsLock & Insert).
    Ai2(bool),
}

#[derive(Default)]
pub struct Shared {
    pub run: RunView,
    /// The menu's choices per mode (tidydoo, markodoo, recodoo), kept by the UI.
    pub choices: [Choice; 3],
    pub flashes: VecDeque<(String, f32)>,
    pub balloons: VecDeque<(String, String, Option<String>)>,
    /// The bottom right corner's line (recodoo's processing).
    pub corner: Option<String>,
    pub menu: VecDeque<MenuCmd>,
}

pub type SharedRef = Arc<Mutex<Shared>>;

impl Shared {
    pub fn flash(&mut self, text: impl Into<String>, secs: f32) {
        self.flashes.push_back((text.into(), secs));
    }
}
