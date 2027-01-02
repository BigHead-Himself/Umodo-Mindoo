//! The controller thread: owns what runs (a dictation or a recodoo session), the chats, the delivery, and the
//! state AutoHotkey reads; the UI thread only shows it (as the Python daemon's Controller).
//!
//! AutoHotkey's commands (message 0x8531 to the window of class S2T_Daemon, wParam = command, lParam = its
//! window): 0 hello, 9 quit, 11 tidydoo, 12 markodoo, 13 recodoo (start keys: CapsLock & LCtrl / LWin / LAlt; only
//! start, and show the reduced widget), 14 recodoo with the menu's "AI2 at once" button on, 16 send (Esc & Space), 2 cancel
//! (CapsLock & Delete), 15 that button on / off (CapsLock & Insert), 17 the menu (CapsLock & Space, handled by
//! the UI thread), 18 the start key was let go (the selection is copied then). 1 and 3 (old) mean 11 and 13.
//! State back (0x8532): bits 1 a dictation records (or is paused), 2 a recodoo session is on, 4 a mode is
//! starting.

use std::path::PathBuf;
use std::process::Child;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use crate::chats::{self, Chat, Pool};
use crate::menu::Phase;
use crate::modes::{Choice, Mode};
use crate::recodoo::Recodoo;
use crate::selection::{self, Context};
use crate::shared::{Action, MenuCmd, SharedRef};
use crate::{config, deliver, obsidian, util, win};

pub const WM_CMD: u32 = 0x8531;
pub const WM_STATE: u32 = 0x8532;
/// To the UI's window: show the shared state now.
pub const WM_REFRESH: u32 = 0x8534;

fn cmd_name(cmd: u32) -> &'static str {
    match cmd {
        0 => "hello",
        2 => "cancel (CapsLock & Delete)",
        9 => "quit",
        11 => "tidydoo (CapsLock & LCtrl)",
        12 => "markodoo (CapsLock & LWin)",
        13 => "recodoo (CapsLock & LAlt)",
        14 => "recodoo + AI2",
        15 => "AI2 at once on / off (CapsLock & Insert)",
        16 => "send (Esc & Space)",
        17 => "menu (CapsLock & Space)",
        18 => "start key let go",
        19 => "pause / continue",
        1 => "old CapsLock & Space (tidydoo)",
        3 => "old CapsLock & RAlt (recodoo)",
        _ => "?",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DPhase {
    Waiting,
    Recording,
    Paused,
}

/// A mode about to start: the selection is being copied.
struct Pending {
    mode: Mode,
    by_key: bool,
    fg: isize,
    obsidian: bool,
    press: Instant,
    released: bool,
    copy: Option<Receiver<Option<Context>>>,
    /// Its text goes to Umodo's app (`umodo::tell`).
    umodo: bool,
}

/// A tidydoo or markodoo dictation: one chat records at a time; a pause hands its transcript in as a part and
/// parks the chat, Continue records into a new chat, and the last one joins the parts.
struct Dictation {
    id: String,
    mode: Mode,
    press: Instant,
    obsidian: bool,
    phase: DPhase,
    chat: Option<Chat>,
    helper: Option<Child>,
    rec_t: Option<Instant>,
    paused_total: Duration,
    paused_since: Option<Instant>,
    marked: bool,
    /// Chats that recorded a part before this one (part files 0..parts-1).
    parts: u32,
    /// The chat parked by the last pause (it waits for <id>.next).
    parked: Option<String>,
    context: Option<PathBuf>,
    notice: bool,
    wait_from: Instant,
    umodo: bool,
}

/// A chat let go: its release file is written once its holder has stopped.
struct Releasing {
    chat: String,
    helper: Option<Child>,
    stop_t: Instant,
    why: String,
    cancel: bool,
    mode: &'static str,
}

pub struct Controller {
    shared: SharedRef,
    ui: isize,
    rx: Receiver<Action>,
    pub pool: Pool,
    pending: Option<Pending>,
    dict: Option<Dictation>,
    releasing: Vec<Releasing>,
    reco: Recodoo,
    ahk: isize,
    state_bits: i32,
    next_deliver: Instant,
    next_upkeep: Instant,
    next_clean: Instant,
}

impl Controller {
    pub fn new(shared: SharedRef, ui: isize, rx: Receiver<Action>, ahk: isize) -> Controller {
        Controller {
            shared,
            ui,
            rx,
            pool: Pool::new(),
            pending: None,
            dict: None,
            releasing: Vec::new(),
            reco: Recodoo::new(),
            ahk,
            state_bits: -1,
            next_deliver: Instant::now(),
            next_upkeep: Instant::now(),
            next_clean: Instant::now() + Duration::from_secs(20),
        }
    }

    fn flash(&self, text: impl Into<String>, secs: f32) {
        self.shared.lock().unwrap().flash(text, secs);
        self.refresh();
    }

    fn refresh(&self) {
        win::post(self.ui, WM_REFRESH, 0, 0);
    }

    fn choice(&self, mode: Mode) -> Choice {
        self.shared.lock().unwrap().choices[mode.index()].clone()
    }

    pub fn run(mut self) {
        self.post_state(true);
        loop {
            match self.rx.recv_timeout(Duration::from_millis(50)) {
                Ok(Action::Quit) => {
                    util::log("quit");
                    break;
                }
                Ok(a) => self.action(a),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
            self.tick();
        }
    }

    // --- actions ----------------------------------------------------------------------------------------------

    fn action(&mut self, a: Action) {
        match a {
            Action::Cmd(cmd, ahk) => self.command(cmd, ahk),
            Action::Start { mode, by_key, fg } => self.start(mode, by_key, fg),
            Action::Dictate => {
                let free = self.running().is_none();
                self.start(Mode::Tidy, false, 0);
                match &mut self.pending {
                    Some(p) if free => p.umodo = true,
                    _ => crate::umodo::tell(serde_json::json!({"kind": "dropped"})),
                }
            }
            Action::Send => {
                if !self.send("the menu's Send") {
                    self.flash("Mindoo: nothing is running", 1.5);
                }
            }
            Action::Cancel => self.cancel("the menu's Cancel"),
            Action::PauseContinue => self.pause_continue(),
            Action::Choices => {
                if self.reco.active() {
                    let c = self.choice(Mode::Reco);
                    self.reco.set_choice(&c);
                }
            }
            Action::Quit => {}
        }
        self.view();
    }

    fn command(&mut self, cmd: u32, ahk: isize) {
        if ahk != 0 && win::is_window(ahk) {
            self.ahk = ahk;
        }
        if cmd != 0 {
            util::log(&format!("command {cmd}: {}", cmd_name(cmd)));
        }
        match cmd {
            0 => {
                self.post_state(true);
                // AutoHotkey (re)started: its hook is first now; Esc & Space's goes in front of it again.
                if self.running().is_some() {
                    crate::escspace::arm(true, true);
                }
            }
            1 | 11 => self.start(Mode::Tidy, true, win::foreground()),
            12 => self.start(Mode::Marko, true, win::foreground()),
            3 | 13 => self.start(Mode::Reco, true, win::foreground()),
            14 => {
                self.shared.lock().unwrap().menu.push_back(MenuCmd::Ai2(true));
                self.start(Mode::Reco, true, win::foreground());
            }
            16 => {
                if !self.send("Esc & Space") {
                    self.flash("Mindoo: nothing is running", 1.5);
                }
            }
            2 => self.cancel("CapsLock & Delete"),
            15 => {
                let c = self.choice(Mode::Reco);
                if self.reco.active() && c.file_only {
                    self.flash("File only is on: the issues are filed, and nobody works on them yet", 2.5);
                } else if self.reco.active() && !c.dual {
                    self.flash("Dual Stage is off: AI1 carries the recodoo out itself (no AI2)", 2.5);
                } else if self.reco.active() {
                    self.shared.lock().unwrap().menu.push_back(MenuCmd::Ai2(!c.ai2));
                    self.flash(
                        if c.ai2 {
                            "🧠 recodoo: AI2 won't start by itself: the recodoo's name goes to the clipboard, for any chat"
                        } else {
                            "🧠⚡ recodoo: AI2 will start by itself once AI1 is done"
                        },
                        2.5,
                    );
                } else {
                    self.flash("AI2 by itself: only during a recodoo session", 2.0);
                }
            }
            19 => self.pause_continue(),
            18 => {
                if let Some(p) = &mut self.pending {
                    p.released = true;
                }
            }
            _ => {}
        }
    }

    /// The mode that runs ("" when none).
    fn running(&self) -> Option<Mode> {
        if let Some(p) = &self.pending {
            return Some(p.mode);
        }
        if let Some(d) = &self.dict {
            return Some(d.mode);
        }
        if self.reco.active() {
            return Some(Mode::Reco);
        }
        None
    }

    fn start(&mut self, mode: Mode, by_key: bool, fg: isize) {
        if let Some(m) = self.running() {
            self.flash(format!("{} is running · Esc+Space: send · CapsLock+Delete: cancel", m.name()), 2.5);
            return;
        }
        if mode == Mode::Reco && self.reco.busy() {
            self.flash("🧠 recodoo: the last session is still finishing, try again in a moment", 3.0);
            return;
        }
        if by_key {
            self.shared.lock().unwrap().menu.push_back(MenuCmd::Reduced(mode));
        }
        let obsidian = win::window_exe(fg).eq_ignore_ascii_case("obsidian.exe");
        self.pending = Some(Pending { mode, by_key, fg, obsidian, press: Instant::now(), released: !by_key, copy: None, umodo: false });
        {
            let mut sh = self.shared.lock().unwrap();
            sh.run.mode = Some(mode);
            sh.run.phase = Phase::Starting;
            sh.run.by_key = by_key;
            sh.run.rec_start = None;
            sh.run.paused_total = Duration::ZERO;
            sh.run.paused_since = None;
            sh.run.obsidian = obsidian;
        }
        self.refresh();
    }

    /// Copies the selection once the start key is let go, then starts the mode.
    fn tick_pending(&mut self) {
        let Some(p) = &mut self.pending else { return };
        if p.copy.is_none() {
            if !p.released && p.press.elapsed() < Duration::from_millis(1500) {
                return;
            }
            let (tx, rx) = std::sync::mpsc::channel();
            let fg = p.fg;
            // A test instance leaves the window in front alone: no Ctrl+C into it (2026-12-03: a test run with
            // Obsidian in front typed a "c" into the open note).
            // And what is dictated for a field of Umodo isn't about what is selected there.
            let test = config::test() || p.umodo;
            std::thread::spawn(move || {
                let _ = tx.send(if test { None } else { selection::copy(fg) });
            });
            p.copy = Some(rx);
            return;
        }
        let ctx = match p.copy.as_ref().unwrap().try_recv() {
            Ok(c) => c,
            Err(TryRecvError::Empty) if p.press.elapsed() < Duration::from_secs(6) => return,
            Err(_) => None,
        };
        let p = self.pending.take().unwrap();
        match p.mode {
            Mode::Reco => {
                let choice = self.choice(Mode::Reco);
                match self.reco.start(&mut self.pool, ctx, &choice) {
                    Ok(msg) => self.flash(msg, 4.0),
                    Err(e) => {
                        self.flash(format!("Recodoo: {e}"), 4.0);
                        self.ended();
                    }
                }
            }
            mode => {
                let id = util::new_id();
                let context = ctx.filter(|c| !c.is_empty()).and_then(|c| {
                    let path = config::state().join(format!("{id}.context.txt"));
                    let img = c.dib.as_ref().and_then(|d| {
                        let ip = config::state().join(format!("{id}.context.png"));
                        selection::save_dib_png(d, &ip).then(|| ip.display().to_string())
                    });
                    let text = c.describe(img.as_deref());
                    std::fs::write(&path, text).ok().map(|_| path)
                });
                self.dict = Some(Dictation {
                    id,
                    mode,
                    press: p.press,
                    obsidian: p.obsidian,
                    phase: DPhase::Waiting,
                    chat: None,
                    helper: None,
                    rec_t: None,
                    paused_total: Duration::ZERO,
                    paused_since: None,
                    marked: false,
                    parts: 0,
                    parked: None,
                    context,
                    notice: false,
                    wait_from: Instant::now(),
                    umodo: p.umodo,
                });
                self.try_start();
            }
        }
    }

    // --- dictation --------------------------------------------------------------------------------------------

    fn role_fields(&self, d: &Dictation, park: bool) -> Vec<(&'static str, String)> {
        let c = self.choice(d.mode);
        let model = if c.model.is_empty() { d.mode.default_model() } else { c.model };
        let effort = if c.effort.is_empty() { d.mode.default_effort() } else { c.effort };
        let mut f = vec![
            ("role", d.mode.name().to_string()),
            ("engine", "complete".to_string()),
            ("model", model),
            ("effort", effort),
            ("dictation", d.id.clone()),
            ("part_index", d.parts.to_string()),
        ];
        if let Some(cx) = &d.context {
            f.push(("context", cx.display().to_string()));
        }
        if park {
            f.push(("park", "1".into()));
        }
        f
    }

    fn try_start(&mut self) {
        let Some(d) = &self.dict else { return };
        if d.phase != DPhase::Waiting {
            return;
        }
        let cs = chats::chats();
        let waited = d.wait_from.elapsed().as_secs_f64();
        let Some(c) = self.pool.virgin(&cs, 0) else {
            if self.pool.starting(&cs).is_empty() {
                self.pool.launch(&format!("{}, none ready", d.mode.name()));
            }
            let (notice, mode) = (d.notice, d.mode);
            if !notice {
                self.dict.as_mut().unwrap().notice = true;
                self.flash(format!("{}: starting a chat...", mode.name()), 30.0);
            }
            if waited > 30.0 {
                self.flash(format!("{}: the chat didn't start in 30 s", mode.name()), 3.0);
                util::log("start: no chat ready after 30 s");
                self.end_dictation(true);
            }
            return;
        };
        if util::now_ms() - c.time < 1500 {
            return; // voice mode loads a moment after the chat is up
        }
        self.pool.take(&c);
        let fields = self.role_fields(d, false);
        chats::set_role(&c.id, &fields);
        if d.umodo {
            deliver::for_umodo(&c.id);
        }
        let max_s = config::setting_num("chats/max-minutes") * 60.0;
        let helper = chats::start_holder(&c, max_s);
        let d = self.dict.as_mut().unwrap();
        if helper.is_none() {
            let mode = d.mode;
            self.flash(format!("{}: couldn't start recording", mode.name()), 3.0);
            self.end_dictation(true);
            return;
        }
        let notice = d.notice;
        d.notice = false;
        // After a pause: the parked chat has handed in its part, this one goes on.
        if let Some(old) = d.parked.take() {
            let _ = std::fs::write(config::state().join(format!("{old}.next")), "done");
        }
        util::log(&format!(
            "recording ({}) in {} (account {}), holder {}{}{}{}",
            d.mode.name(),
            c.id,
            c.account,
            helper.as_ref().map(|h| h.id()).unwrap_or(0),
            if d.obsidian { ", Obsidian" } else { "" },
            if d.parts > 0 { format!(", part {}", d.parts) } else { String::new() },
            if waited > 0.3 { format!(", {waited:.1} s after the press") } else { String::new() }
        ));
        d.chat = Some(c);
        d.helper = helper;
        d.phase = DPhase::Recording;
        if let Some(p) = d.paused_since.take() {
            d.paused_total += p.elapsed();
        }
        if d.rec_t.is_none() {
            d.rec_t = Some(Instant::now());
        }
        if notice {
            self.flash("", 0.0);
        }
    }

    /// Lets the recording chat go: its holder stops, the release file follows.
    fn let_go(&mut self, why: &str, cancel: bool) {
        let Some(d) = &mut self.dict else { return };
        let Some(c) = d.chat.take() else { return };
        chats::stop_holder(&c.id, cancel);
        self.releasing.push(Releasing { chat: c.id.clone(), helper: d.helper.take(), stop_t: Instant::now(), why: why.into(), cancel, mode: d.mode.name() });
        util::log(&format!("released {} after {:.1} s: {why}{}", c.id, d.rec_t.map(|t| t.elapsed().as_secs_f64()).unwrap_or(0.0), if cancel { " (cancelled)" } else { "" }));
    }

    fn next(&self, chat: &str, what: &str) {
        let _ = std::fs::write(config::state().join(format!("{chat}.next")), what);
    }

    fn end_dictation(&mut self, cancelled: bool) {
        if self.dict.take().is_some_and(|d| d.umodo) && cancelled {
            crate::umodo::tell(serde_json::json!({"kind": "dropped"}));
        }
        self.ended();
    }

    /// Nothing was recorded yet.
    fn dropped(&mut self, p: Pending) {
        if p.umodo {
            crate::umodo::tell(serde_json::json!({"kind": "dropped"}));
        }
        self.ended();
    }

    fn ended(&mut self) {
        {
            let mut sh = self.shared.lock().unwrap();
            sh.run.mode = None;
            sh.run.phase = Phase::Idle;
            sh.run.rec_start = None;
            sh.run.paused_since = None;
            sh.run.paused_total = Duration::ZERO;
            sh.run.ended += 1;
            sh.menu.push_back(MenuCmd::Ended);
        }
        self.refresh();
    }

    /// Esc & Space or the menu's Send: a dictation is sent, a recodoo session stops and goes on to AI1.
    fn send(&mut self, why: &str) -> bool {
        if let Some(p) = self.pending.take() {
            self.flash(format!("{}: nothing recorded yet, dropped", p.mode.name()), 1.5);
            self.dropped(p);
            return true;
        }
        if let Some(d) = &self.dict {
            let mode = d.mode;
            match d.phase {
                DPhase::Recording => {
                    let fields = self.role_fields(d, false);
                    chats::set_role(&d.chat.as_ref().unwrap().id, &fields);
                    self.let_go(why, false);
                }
                DPhase::Paused => {
                    // The parked chat holds the last part: it joins them all.
                    if let Some(old) = d.parked.clone() {
                        let mut fields = self.role_fields(d, false);
                        if let Some(f) = fields.iter_mut().find(|f| f.0 == "part_index") {
                            f.1 = (d.parts.saturating_sub(1)).to_string();
                        }
                        fields.push(("joined", "1".into()));
                        chats::set_role(&old, &fields);
                        self.next(&old, "send");
                        util::log(&format!("sent while paused: {old} joins the {} parts", d.parts));
                    }
                }
                DPhase::Waiting => {
                    if let Some(old) = d.parked.clone() {
                        let mut fields = self.role_fields(d, false);
                        if let Some(f) = fields.iter_mut().find(|f| f.0 == "part_index") {
                            f.1 = (d.parts.saturating_sub(1)).to_string();
                        }
                        fields.push(("joined", "1".into()));
                        chats::set_role(&old, &fields);
                        self.next(&old, "send");
                    } else {
                        self.flash(format!("{}: nothing recorded yet, dropped", mode.name()), 1.5);
                        self.end_dictation(true);
                        return true;
                    }
                }
            }
            self.flash(format!("{}: sent, working on it...", mode.name()), 1.5);
            self.end_dictation(false);
            return true;
        }
        if self.reco.active() {
            let c = self.choice(Mode::Reco);
            self.reco.set_choice(&c);
            let msg = self.reco.stop(false);
            self.flash(msg, 2.0);
            self.ended();
            return true;
        }
        false
    }

    fn cancel(&mut self, why: &str) {
        if let Some(p) = self.pending.take() {
            self.flash(format!("{}: cancelled", p.mode.name()), 1.5);
            self.dropped(p);
            return;
        }
        if let Some(d) = &self.dict {
            let mode = d.mode;
            let parked = d.parked.clone();
            if d.phase == DPhase::Recording {
                self.let_go(why, true);
            }
            if let Some(old) = parked {
                self.next(&old, "cancel");
            }
            self.flash(format!("{}: cancelled", mode.name()), 1.5);
            self.end_dictation(true);
            return;
        }
        if self.reco.active() {
            let msg = self.reco.stop(true);
            self.flash(msg, 2.0);
            self.ended();
        }
    }

    fn pause_continue(&mut self) {
        if self.pending.is_some() {
            return;
        }
        if let Some(d) = &self.dict {
            match d.phase {
                DPhase::Recording => {
                    let fields = self.role_fields(d, true);
                    let cid = d.chat.as_ref().unwrap().id.clone();
                    chats::set_role(&cid, &fields);
                    self.let_go("paused", false);
                    let d = self.dict.as_mut().unwrap();
                    d.parked = Some(cid);
                    d.parts += 1;
                    d.phase = DPhase::Paused;
                    d.paused_since = Some(Instant::now());
                    util::log(&format!("{}: paused (part {} handed in)", d.mode.name(), d.parts - 1));
                }
                DPhase::Paused => {
                    let d = self.dict.as_mut().unwrap();
                    d.phase = DPhase::Waiting;
                    d.wait_from = Instant::now();
                    util::log(&format!("{}: continued", d.mode.name()));
                    self.try_start();
                }
                DPhase::Waiting => {}
            }
            return;
        }
        if self.reco.active() {
            let msg = if self.reco.paused() { self.reco.resume(&mut self.pool) } else { self.reco.pause() };
            if !msg.is_empty() {
                self.flash(msg, 1.5);
            }
        }
    }

    fn mark(&mut self) {
        let Some(d) = &mut self.dict else { return };
        d.marked = true;
        // A test instance never writes into Obsidian: no marker, so its results go to the clipboard, where the tests
        // look for them (2026-12-03: dictation_test.py with Obsidian in front put its test sentence into the open note).
        if config::test() {
            return;
        }
        let (cid, kind) = (d.chat.as_ref().map(|c| c.id.clone()).unwrap_or_default(), d.mode.name());
        std::thread::spawn(move || {
            obsidian::mark(&cid, kind);
        });
    }

    // --- every 50 ms ------------------------------------------------------------------------------------------

    fn tick(&mut self) {
        self.tick_pending();
        if let Some(d) = &mut self.dict {
            match d.phase {
                DPhase::Waiting => self.try_start(),
                DPhase::Recording => {
                    let exited = d.helper.as_mut().and_then(|h| h.try_wait().ok().flatten());
                    if let Some(code) = exited {
                        let why = if code.code() == Some(4) { "chats/max-minutes".to_string() } else { format!("the holder stopped ({:?})", code.code()) };
                        let fields = self.role_fields(self.dict.as_ref().unwrap(), false);
                        if let Some(c) = &self.dict.as_ref().unwrap().chat {
                            chats::set_role(&c.id, &fields);
                        }
                        self.let_go(&why, false);
                        let mode = self.dict.as_ref().unwrap().mode;
                        self.flash(format!("{}: sent ({why})", mode.name()), 2.0);
                        self.end_dictation(false);
                    } else if d.obsidian && !d.marked && d.parts == 0 {
                        self.mark();
                    }
                }
                DPhase::Paused => {}
            }
        }
        crate::queue::tick();
        let now = Instant::now();
        let mut i = 0;
        while i < self.releasing.len() {
            let r = &mut self.releasing[i];
            let done = r.helper.as_mut().is_none_or(|h| h.try_wait().ok().flatten().is_some()) || r.stop_t.elapsed() > Duration::from_secs(1);
            if done {
                chats::write_release(&r.chat, &r.why, r.cancel, r.mode);
                self.releasing.remove(i);
            } else {
                i += 1;
            }
        }
        let reco_was = self.reco.active();
        let notes = self.reco.tick(&mut self.pool);
        for (t, s) in notes {
            self.flash(t, s);
        }
        if reco_was && !self.reco.active() && self.running().is_none() && self.shared.lock().unwrap().run.mode.is_some() {
            self.ended(); // stopped by itself (the capture ended)
        }
        if now >= self.next_deliver {
            self.next_deliver = now + Duration::from_millis(250);
            for path in deliver::pending() {
                if let Some((tip, _)) = deliver::deliver(&path).filter(|d| !d.0.is_empty()) {
                    self.flash(tip, 3.0);
                }
            }
            let balloons = self.reco.notifications();
            if !balloons.is_empty() {
                let mut sh = self.shared.lock().unwrap();
                sh.balloons.extend(balloons);
            }
        }
        if now >= self.next_upkeep {
            self.next_upkeep = now + Duration::from_secs(1);
            let paused = matches!(&self.dict, Some(d) if d.phase == DPhase::Paused) || self.reco.paused();
            self.pool.want = config::setting_num("chats/ready") as usize + self.reco.extra_chats() + usize::from(paused);
            self.pool.upkeep();
        }
        if now >= self.next_clean {
            self.next_clean = now + Duration::from_secs(600);
            clean_old_files();
        }
        self.view();
        self.post_state(false);
    }

    fn view(&mut self) {
        let corner = self.reco.indicator();
        let mut sh = self.shared.lock().unwrap();
        let was = (sh.run.mode, sh.run.phase);
        let mut other = sh.corner != corner;
        sh.corner = corner;
        if let Some(d) = &self.dict {
            sh.run.mode = Some(d.mode);
            sh.run.phase = match d.phase {
                DPhase::Waiting if d.rec_t.is_none() => Phase::Starting,
                DPhase::Waiting | DPhase::Paused => Phase::Paused,
                DPhase::Recording => Phase::Recording,
            };
            sh.run.rec_start = d.rec_t;
            sh.run.paused_total = d.paused_total;
            sh.run.paused_since = d.paused_since;
            sh.run.obsidian = d.obsidian;
        } else if let Some(v) = self.reco.run_view() {
            sh.run.mode = Some(Mode::Reco);
            sh.run.phase = v.phase;
            sh.run.rec_start = v.rec_start;
            sh.run.paused_total = v.paused_total;
            sh.run.paused_since = v.paused_since;
        }
        other |= was != (sh.run.mode, sh.run.phase);
        drop(sh);
        if other {
            self.refresh();
        }
    }

    fn post_state(&mut self, force: bool) {
        let mut bits = 0;
        if let Some(d) = &self.dict {
            bits |= if d.phase == DPhase::Waiting && d.rec_t.is_none() { 4 } else { 1 };
        }
        if self.pending.is_some() {
            bits |= 4;
        }
        if self.reco.active() {
            bits |= 2;
        }
        crate::escspace::arm(bits != 0, false);
        if (bits != self.state_bits || force) && self.ahk != 0 {
            self.state_bits = bits;
            if !win::post(self.ahk, WM_STATE, bits as usize, 0) {
                self.ahk = 0; // gone (a reload): the next hello brings the new one
            }
        }
    }
}

/// Dictation parts and contexts older than an hour (they may hold private text).
fn clean_old_files() {
    crate::umodo::clean();
    let Ok(rd) = std::fs::read_dir(config::state()) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.contains(".part-") || name.contains(".context.") || name.ends_with(".next") || name.ends_with(".umodo") {
            let old = e.metadata().and_then(|m| m.modified()).map(|t| t.elapsed().unwrap_or_default() > Duration::from_secs(3600)).unwrap_or(false);
            if old {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}
