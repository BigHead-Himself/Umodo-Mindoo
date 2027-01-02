//! The section Mindoo: what to make of the next recording, who does it, and the recording while it runs.

use crate::daemon::{self, Choices, MODES, Now, PRIORITIES, Pair, Phase, RECODOO, Starts, Where, cmd};
use crate::store::{Reco, State};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime};
use umodo_formats::words::{pretty, watch};
use umodo_sdk::Cx;
use umodo_sdk::color::theme;
use umodo_sdk::emath::{Rect, pos2, vec2};
use umodo_sdk::node::Group;
use umodo_sdk::parts::{Btn, Choice, Drop, Field, Setv, ends, pop, seg, show, toggle};
use umodo_sdk::ui::{Sense, Ui};

pub struct Menu {
    pub now: Now,
    /// The program says by itself when something is different, and nobody has to ask it.
    pub linked: bool,
    /// It has said how it is.
    heard: bool,
    /// Umodo's services, if it can start the program and be linked with it.
    pub umodo: Starts,
    asked: Option<Instant>,
    levels: VecDeque<f32>,
    pub c: Choices,
    read: Option<SystemTime>,
    looked: Option<Instant>,
    /// What the program has said that is chosen, until it is taken over.
    said: Option<Choices>,
    /// It has said so at least once, or written it down. Before that, nothing here is what somebody has chosen.
    known: bool,
    /// When something was chosen here. What the program said just then doesn't know it yet.
    handed: Option<Instant>,
    /// Cancel was clicked once.
    sure: Option<Instant>,
    /// The name is being typed: it is handed over when that is done.
    naming: bool,
    /// When the program was told last that "Selected projects are suggestions." has changed.
    told: Option<(bool, Instant)>,
    /// Umodo knows whether recordings of the screen show Mindoo's windows, as it is to be.
    recorded: Option<bool>,
    wrong: (Sender<String>, Receiver<String>),
    /// Somebody dictates into a field, and sees there how loud it is.
    pub quick: bool,
}

impl Default for Menu {
    fn default() -> Self {
        Menu { now: Now::default(), linked: false, heard: false, umodo: None, asked: None, levels: VecDeque::new(), c: Choices::default(), read: None, looked: None, said: None, known: false, handed: None, sure: None, naming: false, told: None, recorded: None, wrong: channel(), quick: false }
    }
}

/// What is to happen outside of this section.
pub enum Wish {
    Copy(String),
    Start(std::path::PathBuf),
}

/// So long what was chosen here counts more than what the program says.
const OURS: Duration = Duration::from_millis(400);

impl Menu {
    /// What the program does. One that is linked is asked once, and says everything else by itself. Another one is asked again and
    /// again: while it records, often enough for the level of the microphone.
    pub fn look(&mut self, cx: &mut Cx) {
        while let Ok(e) = self.wrong.1.try_recv() {
            cx.toast("triangle-alert", e);
        }
        if !self.naming && self.handed.is_none_or(|t| t.elapsed() > OURS) && let Some(c) = self.said.take() {
            (self.c, self.known) = (c, true);
        }
        let often = if self.now.phase == Phase::Recording || self.quick { 0.07 } else { 0.6 };
        if self.asked.is_some_and(|t| self.linked || t.elapsed().as_secs_f32() < often) {
            return;
        }
        self.asked = Some(Instant::now());
        if !self.heard {
            self.is(daemon::now());
        }
        if let Some(on) = daemon::recorded().filter(|r| self.recorded != Some(*r)) {
            // An Umodo that is older than this shows them always.
            let _ = cx.call("in-recordings", json!({"on": on}));
            self.recorded = Some(on);
        }
        // What was chosen in its own menu.
        if !self.naming && self.looked.is_none_or(|t| t.elapsed().as_secs_f32() > 0.5) {
            self.looked = Some(Instant::now());
            let at = daemon::changed();
            if self.now.there && !self.now.old && at.is_none() && self.read.is_none() {
                daemon::ask(cmd::SAY);
            }
            if at.is_some() && at != self.read && let Some((at, c)) = daemon::chosen() {
                (self.read, self.c, self.known) = (Some(at), c, true);
            }
        }
    }

    fn is(&mut self, now: Now) {
        self.now = now;
        if now.phase == Phase::Idle {
            self.levels.clear();
        } else {
            self.levels.push_back(now.level);
            if self.levels.len() > 120 {
                self.levels.pop_front();
            }
        }
        if let Some(m) = now.mode {
            self.c.mode = m;
        }
    }

    /// The program and Umodo are linked, or aren't any more.
    pub fn link(&mut self, on: bool) {
        (self.linked, self.heard, self.asked, self.looked) = (on, false, None, None);
    }

    /// The program says how it is.
    pub fn told(&mut self, with: &Value) {
        self.heard = true;
        self.is(Now::told(with));
        self.recorded = with["recorded"].as_bool().or(self.recorded);
    }

    /// The program says what is chosen.
    pub fn chosen(&mut self, with: &Value) {
        self.said = Some(Choices::read(with));
    }

    /// It has said something that isn't taken over yet.
    pub fn has_news(&self) -> bool {
        self.said.is_some()
    }

    /// Recordings of the screen leave Mindoo's windows out.
    pub fn is_hidden(&self) -> bool {
        self.recorded == Some(false)
    }

    /// It is asked again at the next look.
    pub fn again(&mut self) {
        self.asked = None;
    }

    pub fn send(&self, what: usize) {
        let w = self.wrong.0.clone();
        daemon::send(what, self.starts(), move |e| drop(w.send(e)));
    }

    /// Umodo, if it is still to be linked with the program.
    pub fn starts(&self) -> Starts {
        self.umodo.clone().filter(|_| !self.linked)
    }

    /// Starts one, or ends the one that runs.
    pub fn start(&mut self, mode: usize) {
        self.asked = None;
        if self.now.mode.is_some() {
            return self.send(cmd::SEND);
        }
        self.c.mode = mode;
        self.hand_over();
        self.send(cmd::START + mode);
    }

    pub fn cancel(&mut self) {
        self.asked = None;
        self.send(cmd::CANCEL);
    }

    pub fn hand_over(&mut self) {
        if daemon::can() && let Ok(()) = daemon::choose(&self.c) {
            // What it writes in return is what counts.
            (self.looked, self.handed) = (Some(Instant::now()), Some(Instant::now()));
        }
    }

    /// What Umodo's settings say goes to the program too. One that is older than this setting doesn't know it, and is only told
    /// now and then.
    pub fn suggest(&mut self, on: bool) {
        if self.c.suggestions != on && self.known && self.now.there && self.told.is_none_or(|(was, t)| was != on || t.elapsed().as_secs() > 20) {
            self.told = Some((on, Instant::now()));
            self.c.suggestions = on;
            self.hand_over();
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, waits: &[Reco]) -> Option<Wish> {
        self.look(cx);
        let before = self.c.clone();
        let running = self.now.phase != Phase::Idle;
        if !self.linked {
            ui.ctx().request_repaint_after_secs(if self.now.phase == Phase::Recording { 0.08 } else { 0.7 });
        } else if self.said.is_some() && !self.naming {
            ui.ctx().request_repaint_after(OURS);
        }
        ui.gap(6.0, 6.0);
        let room = ui.available_width();
        ui.only_if(!running, |ui| {
            let name = |n: usize| if room > 250.0 { MODES[n].1 } else { "" };
            toggle::segments(ui, &mut self.c.mode, &[
                (0, MODES[0].2, name(0), "Corrects what you say, and types it (CapsLock+Left Ctrl)"),
                (1, MODES[1].2, name(1), "Turns what you say into a text with headings and lists (CapsLock+Left Win)"),
                (2, MODES[2].2, name(2), "Turns what you say and show into a task, and has it done (CapsLock+Left Alt)"),
            ]);
        });
        let reco = self.c.mode == RECODOO;
        if reco {
            let short = room < 420.0;
            ui.horizontal_wrapped(|ui| {
                let b = |ui: &mut Ui, on: &mut bool, can: bool, icon: &str, name: &str, tip: &str| {
                    let name = if short && name == "Issues" { "" } else { name };
                    if ui.add_enabled(can, Btn::new(name).icon(icon).tip(tip).on(*on && can)).clicked() {
                        *on = !*on;
                    }
                };
                let filed = self.c.only_files();
                // With "File only", what was chosen here comes back once that is off.
                b(ui, &mut self.c.dual, !filed, "bot", "Dual stage", if filed { "Not with File only: nobody carries the task out right after its issues are filed" } else { "AI1 turns the recording into a task, and AI2 carries it out" });
                let two = self.c.dual && !filed;
                b(ui, &mut self.c.ai2, two, "fast-forward", "AI2 at once", if two { "Without waiting for a look at the task (CapsLock+Insert)" } else { "There is only one AI without Dual stage" });
                b(ui, &mut self.c.issues, self.c.filing, "circle-dot", "Issues", if self.c.filing { "The task is filed as GitHub issues. Their settings are below" } else { "Issues: only for a project with a repository" });
                if ui.add(Btn::new("").icon("disc").tip("What of Drawdoo and Mindoo shows in the recording")).clicked() {
                    cx.run("drawdoo", "recordings", Value::Null);
                }
            });
        }
        if self.c.files() {
            self.issues(ui);
        }
        self.minds(ui, room, reco);
        if reco {
            self.places(ui);
            let f = Field::new(&mut self.c.name).icon("case-sensitive").faint("Name, or let AI choose").tip("The recodoo's name").show(ui);
            self.naming = f.response.has_focus();
            if self.naming {
                self.c.name = tidy(&self.c.name);
            }
        }
        let wish = if waits.is_empty() { None } else { waiting(ui, waits, cx.now().at) };
        if running {
            self.level(ui);
        }
        self.buttons(ui, running);
        if !daemon::can() {
            ui.faint("Recording is only there on Windows so far. Recodoos can be read, changed and played back here.");
        } else if self.now.old {
            ui.faint("The program that records is older than this window: it can be started and stopped from here, and the rest is chosen in its own menu.");
        }
        if self.c != before && !self.naming {
            self.hand_over();
        } else if self.c.name != before.name {
            ui.ctx().request_repaint_after(Duration::from_millis(300));
        }
        wish
    }

    /// What becomes of the issues of the next recodoo.
    fn issues(&mut self, ui: &mut Ui) {
        let c = &mut self.c;
        seg().raised().tint(140.0).badge("circle-dot", "GitHub issues").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut b = |on: &mut bool, icon: &str, name: &str, tip: &str| {
                    if ui.add(Btn::new(name).icon(icon).tip(tip).on(*on)).clicked() {
                        *on = !*on;
                    }
                };
                b(&mut c.screenshots, "image", "Screenshots", "The issues include screenshots from the recording");
                b(&mut c.file_only, "archive", "File only", "The issues are filed, but not worked on immediately, only later");
                let tip = if c.review { "On: the issues are filed once you have read them and choose \"File its issues\" for that recodoo" } else { "Off: AI1 files the issues immediately after the recording stops" };
                b(&mut c.review, "scan-eye", "Manual review", tip);
            });
            let (usual, mut k) = (c.usual_priority, Some(c.priority));
            let mut back = false;
            let mut reset = || back = true;
            let tips = ["Before all else", "The next one", "Soon", "When there is time"];
            Setv::new("flag", "Priority").tip("How important the issues of this recodoo are. AI1 gives one of them another priority when what you said calls for it").share(0.3).resets(true).show(
                ui,
                (c.priority != usual).then_some(&mut reset as &mut dyn FnMut()),
                |ui, w| Drop::new(PRIORITIES.iter().zip(tips).map(|(p, t)| Choice::new("", *p).tip(t)).collect::<Vec<_>>()).wide(w).show(ui, &mut k).changed(),
            );
            c.priority = if back { usual } else { k.unwrap_or(usual) };
        });
    }

    /// Which AI does it, and how hard it thinks: for a recodoo mostly one that writes the task, and one that carries it out. If the issues
    /// are only filed, there is nothing to carry out yet.
    fn minds(&mut self, ui: &mut Ui, room: f32, reco: bool) {
        let only = self.c.only_files();
        let two = reco && self.c.dual && !only;
        let (usual, c) = (Choices::default(), &mut self.c);
        let m = c.mode.min(2);
        let pretty = |l: &[String]| l.iter().map(|n| pretty(n)).collect::<Vec<_>>();
        let (models, efforts) = (pretty(&c.models), pretty(&c.efforts));
        let ai = |ui: &mut Ui, hue: f32, icon: &str, name: &str, model: &mut usize, effort: &mut usize, was: [usize; 2]| {
            seg().raised().tint(hue).badge(icon, name).show(ui, |ui| {
                Setv::new("cpu", "Model").tip("Larger ones understand more, and are slower").share(0.3).steps(ui, model, &models, was[0]);
                Setv::new("gauge", "Effort").tip("How long it may think").share(0.3).steps(ui, effort, &efforts, was[1]);
            });
        };
        let was = [usual.model[m], usual.effort[m]];
        if only {
            let [a, b] = &mut c.ai1;
            return ai(ui, 270.0, "funnel", "AI1: Filter", a, b, usual.ai1);
        }
        if !two {
            return ai(ui, 160.0, "bot", "Solo AI", &mut c.model[m], &mut c.effort[m], was);
        }
        let [a, b] = &mut c.ai1;
        let mut one = |ui: &mut Ui| ai(ui, 270.0, "funnel", "AI1: Filter", a, b, usual.ai1);
        let mut other = |ui: &mut Ui| ai(ui, 160.0, "hammer", "AI2: Task", &mut c.model[m], &mut c.effort[m], was);
        if room > 440.0 {
            let half = (room - 6.0) / 2.0;
            ui.horizontal(|ui| {
                ui.group(Group::default().how("col").wide(half), &mut one);
                ui.group(Group::default().how("col").wide(half), &mut other);
            });
        } else {
            one(ui);
            other(ui);
        }
    }

    /// Which projects it is for, and which branches.
    fn places(&mut self, ui: &mut Ui) {
        let mut names = vec![Choice::new("bot", "Auto").tip("AI1 finds out which project it is")];
        names.extend(self.c.projects.iter().map(|p| Choice::new(p.1.icon(), p.0.clone())));
        let (mut gone, many) = (None, self.c.pairs.len() > 1);
        let all = ui.available_width() - if many { 32.0 } else { 0.0 };
        for (n, p) in self.c.pairs.iter_mut().enumerate() {
            ui.push_id(("pair", n), |ui| {
                ui.horizontal(|ui| {
                    let repo = p.is == Where::Repo;
                    let w = if repo { (all - 6.0) / 2.0 } else { all };
                    let was = if p.project.is_empty() { Some(0) } else { self.c.projects.iter().position(|x| x.0 == p.project).map(|n| n + 1) };
                    let mut k = was;
                    Drop::new(names.clone()).icon(p.is.icon()).tip("Project").wide(w).show(ui, &mut k);
                    if k != was && let Some(k) = k {
                        let (name, is) = if k == 0 { (String::new(), Where::Auto) } else { self.c.projects[k - 1].clone() };
                        *p = Pair { project: name, is, ..Default::default() };
                    }
                    if repo {
                        let was = p.branches.iter().position(|b| b.is == p.branch).or(Some(0).filter(|_| p.branch.is_empty()));
                        let mut k = was;
                        let l: Vec<Choice> = if p.branches.is_empty() { vec![Choice::new("git-branch", "Auto")] } else { p.branches.iter().map(|b| Choice::new(if b.is == "+new" { "plus" } else { "git-branch" }, b.name.clone()).tip(b.note.clone())).collect() };
                        Drop::new(l).icon("git-branch").tip("Branch").wide(w).show(ui, &mut k);
                        if k != was && let Some(b) = k.and_then(|k| p.branches.get(k)) {
                            p.branch = b.is.clone();
                        }
                    }
                    if many && ui.add(Btn::new("").icon("x").flat().tip("Without this project")).clicked() {
                        gone = Some(n);
                    }
                });
            });
        }
        if let Some(n) = gone {
            self.c.pairs.remove(n);
        }
        if self.c.pairs.len() < self.c.most && ui.add(Btn::new("Another project").icon("plus").flat().small().tip("It works on several at once")).clicked() {
            self.c.pairs.push(Pair::default());
        }
    }

    /// How long it runs, and how loud it is.
    fn level(&mut self, ui: &mut Ui) {
        let t = theme();
        seg().hole().show(ui, |ui| {
            ui.horizontal(|ui| {
                let (icon, c) = match self.now.phase {
                    Phase::Recording => ("circle-dot", t.c.danger),
                    Phase::Paused => ("pause", t.hue(45.0)),
                    _ => ("loader", t.hue(45.0)),
                };
                show::entry(ui, icon, &watch(self.now.seconds as i64), t.strong(), c);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                let (step, p) = (4.0, ui.painter());
                let n = (r.width() / step) as usize;
                for (k, l) in self.levels.iter().rev().take(n).enumerate() {
                    let x = r.max.x - k as f32 * step - 2.0;
                    let h = (l * r.height() * 0.9).max(2.0);
                    p.rect_filled(Rect::from_center_size(pos2(x, r.center().y), vec2(2.5, h)), 1.0, c.gamma_multiply(1.0 - k as f32 / n as f32 * 0.7));
                }
            });
        });
    }

    fn buttons(&mut self, ui: &mut Ui, running: bool) {
        let can = daemon::can();
        if self.sure.is_some_and(|t| t.elapsed().as_secs_f32() > 3.0) {
            self.sure = None;
        }
        if self.sure.is_some() {
            ui.ctx().request_repaint_after_secs(1.0);
        }
        let (sure, phase) = (self.sure.is_some(), self.now.phase);
        let (cancel, (go, send)) = ends(
            ui,
            |ui| {
                let b = Btn::new(if sure { "Throw it away?" } else { "Cancel" }).icon("x").tip("Two clicks: the recording is thrown away (CapsLock+Delete)");
                running && ui.add(if sure { b.danger() } else { b }).clicked()
            },
            |ui| {
                let (name, icon, tip) = match phase {
                    Phase::Idle => ("Start", "circle-dot", "Records from now on"),
                    Phase::Paused => ("Continue", "circle-dot", "Goes on recording"),
                    _ => ("Pause", "pause", "Nothing is recorded until you go on"),
                };
                let go = ui.add_enabled(can && phase != Phase::Starting, if running { Btn::new(name) } else { Btn::new(name).main() }.icon(icon).tip(tip)).clicked();
                (go, ui.add_enabled(running && can, Btn::new("Send").icon("send").on(running).tip("It is done: the AI takes over").hot("Esc+Space")).clicked())
            },
        );
        if cancel {
            if self.sure.take().is_some() { self.cancel() } else { self.sure = Some(Instant::now()) }
        }
        if send || (go && running) {
            self.asked = None;
            self.send(if send { cmd::SEND } else { cmd::PAUSE });
        } else if go {
            self.start(self.c.mode);
        }
    }
}

/// As the name of a folder: "Two words" becomes "two-words".
fn tidy(s: &str) -> String {
    s.chars().map(|c| if c.is_whitespace() || "/\\:*?\"<>|".contains(c) { '-' } else { c.to_ascii_lowercase() }).collect()
}

/// "2 h ago".
pub fn ago(at: i64, now: i64) -> String {
    let s = (now - at).max(0) / 1_000_000;
    match s {
        ..60 => "just now".into(),
        60..3600 => format!("{} min ago", s / 60),
        3600..86400 => format!("{} h ago", s / 3600),
        _ => format!("{} d ago", s / 86400),
    }
}

/// Those that wait for the second AI, the oldest first.
pub fn waiting(ui: &mut Ui, waits: &[Reco], now: i64) -> Option<Wish> {
    debug_assert!(waits.iter().all(|r| r.state == State::Waits));
    let mut wish = None;
    let n = waits.len();
    let b = ui.add(Btn::new(if n == 1 { "1 recodoo waits for AI2".to_string() } else { format!("{n} recodoos wait for AI2") }).icon("clock").arrow().tip("Hand them to a chat, or start them"));
    pop::panel(&b, |ui| {
        ui.group(Group::default().how("col").wide(330.0), |ui| {
            for r in waits {
                ui.push_id(&r.folder, |ui| {
                    let line = show::line(&r.title).icon("book-marked").right(ago(r.to, now)).show_with(ui, |ui| {
                        if ui.add(Btn::new("").icon("copy").flat().tip("Copy its name, to hand it to a chat")).clicked() {
                            wish = Some(Wish::Copy(r.word()));
                        }
                        if ui.add(Btn::new("").icon("play").flat().tip("Start AI2")).clicked() {
                            wish = Some(Wish::Start(r.folder.clone()));
                        }
                    });
                    line.response.tip(&r.worked);
                });
            }
        });
    });
    wish
}
