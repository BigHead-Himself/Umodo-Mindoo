//! The section Mindoo: what to make of the next recording, who does it, and the recording while it runs.

use crate::daemon::{self, Choices, MODES, Now, PRIORITIES, Pair, Phase, RECODOO, Where, cmd};
use crate::store::{Reco, State};
use egui::{Rect, Sense, Ui, pos2, vec2};
use metalcore::widgets::draw;
use metalcore::{Btn, Choice, Drop, Field, Setv, Slide, flow, nest, pop, show, th, toggle};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime};
use umodo_sdk::Cx;

pub struct Menu {
    pub now: Now,
    asked: Option<Instant>,
    levels: VecDeque<f32>,
    pub c: Choices,
    read: Option<SystemTime>,
    looked: Option<Instant>,
    /// Cancel was clicked once.
    sure: Option<Instant>,
    /// The name is being typed: it is handed over when that is done.
    naming: bool,
    /// When the program was told last that "Selected projects are suggestions." has changed.
    told: Option<(bool, Instant)>,
    /// Umodo knows whether recordings of the screen show Mindoo's windows, as it is to be.
    recorded: Option<bool>,
    wrong: (Sender<String>, Receiver<String>),
}

impl Default for Menu {
    fn default() -> Self {
        Menu { now: Now::default(), asked: None, levels: VecDeque::new(), c: Choices::default(), read: None, looked: None, sure: None, naming: false, told: None, recorded: None, wrong: channel() }
    }
}

/// What is to happen outside of this section.
pub enum Wish {
    Copy(String),
    Start(std::path::PathBuf),
}

impl Menu {
    /// What the program does. While it records, often enough for the level of the microphone.
    pub fn look(&mut self, cx: &mut Cx) {
        while let Ok(e) = self.wrong.1.try_recv() {
            cx.toast("triangle-alert", e);
        }
        let often = if self.now.phase == Phase::Recording { 0.07 } else { 0.6 };
        if self.asked.is_some_and(|t| t.elapsed().as_secs_f32() < often) {
            return;
        }
        self.asked = Some(Instant::now());
        self.now = daemon::now();
        if let Some(on) = daemon::recorded().filter(|r| self.recorded != Some(*r)) {
            // An Umodo that is older than this shows them always.
            let _ = cx.call("in-recordings", json!({"on": on}));
            self.recorded = Some(on);
        }
        if self.now.phase == Phase::Idle {
            self.levels.clear();
        } else {
            self.levels.push_back(self.now.level);
            if self.levels.len() > 120 {
                self.levels.pop_front();
            }
        }
        if let Some(m) = self.now.mode {
            self.c.mode = m;
        }
        // What was chosen in its own menu.
        if !self.naming && self.looked.is_none_or(|t| t.elapsed().as_secs_f32() > 0.5) {
            self.looked = Some(Instant::now());
            let at = daemon::changed();
            if self.now.there && !self.now.old && at.is_none() && self.read.is_none() {
                daemon::ask(cmd::SAY);
            }
            if at.is_some() && at != self.read && let Some((at, c)) = daemon::chosen() {
                (self.read, self.c) = (Some(at), c);
            }
        }
    }

    pub fn send(&self, what: usize) {
        let w = self.wrong.0.clone();
        daemon::send(what, move |e| drop(w.send(e)));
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
            self.looked = Some(Instant::now());
        }
    }

    /// What Umodo's settings say goes to the program too. One that is older than this setting doesn't know it, and is only told
    /// now and then.
    pub fn suggest(&mut self, on: bool) {
        if self.c.suggestions != on && self.read.is_some() && self.now.there && self.told.is_none_or(|(was, t)| was != on || t.elapsed().as_secs() > 20) {
            self.told = Some((on, Instant::now()));
            self.c.suggestions = on;
            self.hand_over();
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, waits: &[Reco]) -> Option<Wish> {
        self.look(cx);
        let mut wish = None;
        let t = th(ui);
        let before = self.c.clone();
        let running = self.now.phase != Phase::Idle;
        ui.ctx().request_repaint_after_secs(if self.now.phase == Phase::Recording { 0.08 } else { 0.7 });
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.add_enabled_ui(!running, |ui| {
            let wide = ui.available_width() > 250.0;
            let l: Vec<(usize, &str, &str, &str)> = [("Corrects what you say, and types it (CapsLock+Left Ctrl)", 0), ("Turns what you say into a text with headings and lists (CapsLock+Left Win)", 1), ("Turns what you say and show into a task, and has it done (CapsLock+Left Alt)", 2)]
                .iter()
                .map(|(tip, n)| (*n, MODES[*n].2, if wide { MODES[*n].1 } else { "" }, *tip))
                .collect();
            toggle::segments(ui, &mut self.c.mode, &l);
        });
        let reco = self.c.mode == RECODOO;
        if reco {
            let short = ui.available_width() < 420.0;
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
            nest::seg().raised().tint(140.0).badge("circle-dot", "GitHub issues").show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    let mut b = |on: &mut bool, icon: &str, name: &str, tip: &str| {
                        if ui.add(Btn::new(name).icon(icon).tip(tip).on(*on)).clicked() {
                            *on = !*on;
                        }
                    };
                    b(&mut self.c.screenshots, "image", "Screenshots", "The issues include screenshots from the recording");
                    b(&mut self.c.file_only, "archive", "File only", "The issues are filed, but not worked on immediately, only later");
                    let on = self.c.review;
                    b(&mut self.c.review, "scan-eye", "Manual review", if on { "On: the issues are filed once you have read them and choose \"File its issues\" for that recodoo" } else { "Off: AI1 files the issues immediately after the recording stops" });
                });
                let (usual, mut k) = (self.c.usual_priority, Some(self.c.priority));
                let mut back = false;
                let mut reset = || back = true;
                let tips = ["Before all else", "The next one", "Soon", "When there is time"];
                Setv::new("flag", "Priority").tip("How important the issues of this recodoo are. AI1 gives one of them another priority when what you said calls for it").share(0.3).resets(true).show(
                    ui,
                    (self.c.priority != usual).then_some(&mut reset as &mut dyn FnMut()),
                    |ui, w| Drop::new(PRIORITIES.iter().zip(tips).map(|(p, t)| Choice::new("", *p).tip(t))).wide(w).show(ui, &mut k).changed(),
                );
                self.c.priority = if back { usual } else { k.unwrap_or(usual) };
            });
        }
        let usual = Choices::default();
        let only = self.c.only_files();
        let two = reco && self.c.dual && !only;
        let beside = two && ui.available_width() > 440.0;
        let mut both = |ui: &mut Ui| {
            let c = &mut self.c;
            let ai = |ui: &mut Ui, hue: f32, icon: &str, name: &str, model: &mut usize, effort: &mut usize, was: (usize, usize)| {
                nest::seg().raised().tint(hue).badge(icon, name).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    steps(ui, "cpu", "Model", "Larger ones understand more, and are slower", model, &c.models, was.0);
                    steps(ui, "gauge", "Effort", "How long it may think", effort, &c.efforts, was.1);
                });
            };
            let m = c.mode.min(2);
            if only {
                let [a, b] = &mut c.ai1;
                ai(ui, 270.0, "funnel", "AI1: Filter", a, b, (usual.ai1[0], usual.ai1[1]));
            } else if two {
                let [a, b] = &mut c.ai1;
                let mut one = |ui: &mut Ui| ai(ui, 270.0, "funnel", "AI1: Filter", a, b, (usual.ai1[0], usual.ai1[1]));
                let mut two = |ui: &mut Ui| ai(ui, 160.0, "hammer", "AI2: Task", &mut c.model[m], &mut c.effort[m], (usual.model[m], usual.effort[m]));
                if beside {
                    ui.columns(2, |ui| {
                        one(&mut ui[0]);
                        two(&mut ui[1]);
                    });
                } else {
                    one(ui);
                    two(ui);
                }
            } else {
                ai(ui, 160.0, "bot", "Solo AI", &mut c.model[m], &mut c.effort[m], (usual.model[m], usual.effort[m]));
            }
        };
        both(ui);
        if reco {
            self.places(ui);
            let f = Field::new(&mut self.c.name).icon("case-sensitive").faint("Name, or let AI choose").tip("The recodoo's name").show(ui);
            self.naming = f.response.has_focus();
            if self.naming {
                self.c.name = tidy(&self.c.name);
            }
        }
        if !waits.is_empty() {
            wish = waiting(ui, waits, cx.now().at);
        }
        if running {
            self.level(ui);
        }
        self.buttons(ui, running);
        let say = |ui: &mut Ui, icon: &str, s: &str| {
            ui.horizontal_top(|ui| {
                show::entry(ui, icon, "", t.small(), t.c.text_2);
                ui.add(egui::Label::new(egui::RichText::new(s).font(t.small()).color(t.c.text_2)).wrap().selectable(false));
            });
        };
        if !daemon::can() {
            say(ui, "info", "Recording is only there on Windows so far. Recodoos can be read, changed and played back here.");
        } else if self.now.old {
            say(ui, "info", "The program that records is older than this window: it can be started and stopped from here, and the rest is chosen in its own menu.");
        }
        if self.c != before && !self.naming {
            self.hand_over();
        } else if self.c.name != before.name {
            ui.ctx().request_repaint_after(Duration::from_millis(300));
        }
        wish
    }

    /// Which projects it is for, and which branches.
    fn places(&mut self, ui: &mut Ui) {
        let mut names = vec![Choice::new("bot", "Auto").tip("AI1 finds out which project it is")];
        names.extend(self.c.projects.iter().map(|p| Choice::new(p.1.icon(), p.0.clone())));
        let (mut gone, many) = (None, self.c.pairs.len() > 1);
        for (n, p) in self.c.pairs.iter_mut().enumerate() {
            ui.push_id(("pair", n), |ui| {
                ui.horizontal(|ui| {
                    let room = ui.available_width() - if many { th(ui).row() + 8.0 } else { 0.0 };
                    let repo = p.is == Where::Repo;
                    let w = if repo { (room - 6.0) / 2.0 } else { room };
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
        let t = th(ui);
        nest::seg().hole().show(ui, |ui| {
            ui.horizontal(|ui| {
                let s = self.now.seconds;
                let (icon, c) = match self.now.phase {
                    Phase::Recording => ("circle-dot", t.c.danger),
                    Phase::Paused => ("pause", t.hue(45.0)),
                    _ => ("loader", t.hue(45.0)),
                };
                show::entry(ui, icon, &format!("{}:{:02}", s / 60, s % 60), t.strong(), c);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), t.row()), Sense::hover());
                let step = 4.0;
                let n = (r.width() / step) as usize;
                for (k, l) in self.levels.iter().rev().take(n).enumerate() {
                    let x = r.max.x - k as f32 * step - 2.0;
                    let h = (l * r.height() * 0.9).max(2.0);
                    ui.painter().rect_filled(Rect::from_center_size(pos2(x, r.center().y), vec2(2.5, h)), 1.0, c.gamma_multiply(1.0 - k as f32 / n as f32 * 0.7));
                }
            });
        });
    }

    fn buttons(&mut self, ui: &mut Ui, running: bool) {
        let can = daemon::can();
        if self.sure.is_some_and(|t| t.elapsed().as_secs_f32() > 3.0) {
            self.sure = None;
        }
        let (sure, phase) = (self.sure.is_some(), self.now.phase);
        let (cancel, (send, go)) = flow::ends(
            ui,
            |ui| {
                let b = Btn::new(if sure { "Throw it away?" } else { "Cancel" }).icon("x").tip("Two clicks: the recording is thrown away (CapsLock+Delete)");
                running && ui.add(if sure { b.danger() } else { b }).clicked()
            },
            |ui| {
                // From the right to the left.
                let send = ui.add_enabled(running && can, Btn::new("Send").icon("send").on(running).tip("It is done: the AI takes over").hot("Esc+Space")).clicked();
                let (name, icon, tip) = match phase {
                    Phase::Idle => ("Start", "circle-dot", "Records from now on"),
                    Phase::Paused => ("Continue", "circle-dot", "Goes on recording"),
                    _ => ("Pause", "pause", "Nothing is recorded until you go on"),
                };
                (send, ui.add_enabled(can && phase != Phase::Starting, if running { Btn::new(name) } else { Btn::new(name).main() }.icon(icon).tip(tip)).clicked())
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

/// A slider over names. Its place says how much of something there is. Its length only depends on the room that the row has:
/// not on the name at its right, nor on whether there is something to bring back. Returns where the slider and the name are.
fn steps(ui: &mut Ui, icon: &str, title: &str, tip: &str, n: &mut usize, all: &[String], usual: usize) -> [Rect; 2] {
    let mut places = [Rect::NOTHING; 2];
    if all.is_empty() {
        return places;
    }
    let (was, last) = (*n, all.len() - 1);
    let mut back = false;
    let mut reset = || back = true;
    Setv::new(icon, title).tip(tip).share(0.3).resets(true).show(ui, (was != usual).then_some(&mut reset as &mut dyn FnMut()), |ui, w| {
        let name = 58.0f32.min(w * 0.45);
        let r = ui.add_sized(vec2(w - name - 6.0, th(ui).row()), Slide::new(n, 0.0, last.max(1) as f64).marks((0..=last).map(|x| x as f64)).name(title));
        let t = th(ui);
        let at = ui.allocate_exact_size(vec2(name, t.row()), Sense::hover()).0;
        draw::put(ui.painter(), at, draw::line(ui, &metalcore::theme::pretty(&all[(*n).min(last)]), t.font(), t.c.text_strong, name), t.c.text_strong);
        places = [r.rect, at];
        r.changed()
    });
    if back {
        *n = usual;
    }
    *n = (*n).min(last);
    places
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
        ui.set_width(330.0);
        let t = th(ui);
        for r in waits {
            ui.push_id(&r.folder, |ui| {
                flow::ends(
                    ui,
                    |ui| {
                        let w = ui.available_width() - 120.0;
                        ui.allocate_ui(vec2(w, t.row()), |ui| show::entry(ui, "book-marked", &r.title, t.font(), t.c.text).on_hover_text(&r.worked));
                    },
                    |ui| {
                        if ui.add(Btn::new("").icon("play").flat().tip("Start AI2")).clicked() {
                            wish = Some(Wish::Start(r.folder.clone()));
                        }
                        if ui.add(Btn::new("").icon("copy").flat().tip("Copy its name, to hand it to a chat")).clicked() {
                            wish = Some(Wish::Copy(r.word()));
                        }
                        show::entry(ui, "", &ago(r.to, now), t.small(), t.c.muted);
                    },
                );
            });
        }
    });
    wish
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::PointerButton;
    use metalcore::render::Stage;

    #[test]
    fn a_slider_that_is_dragged_stays_as_long_as_it_is() {
        let all: Vec<String> = ["low", "medium", "high", "xhigh", "max"].map(String::from).to_vec();
        for wide in [150.0, 200.0, 260.0, 340.0, 520.0] {
            let mut s = Stage::new(wide, 60.0);
            let (mut n, mut at) = (0, [Rect::NOTHING; 2]);
            let mut frame = |s: &mut Stage, n: &mut usize| {
                s.run(0.02, |ui| at = steps(ui, "gauge", "Effort", "How long it thinks", n, &all, 2));
                at
            };
            let first = frame(&mut s, &mut n);
            let [track, name] = first;
            assert!(track.width() > 20.0 && track.max.x <= name.min.x && name.max.x <= wide, "{first:?} in {wide}");
            s.mouse(track.min.x + 8.0, track.center().y);
            frame(&mut s, &mut n);
            s.button(track.min.x + 8.0, track.center().y, PointerButton::Primary, true);
            let mut seen = vec![];
            for i in 0..=40 {
                s.mouse(track.min.x + track.width() * i as f32 / 40.0, track.center().y);
                assert_eq!(frame(&mut s, &mut n), first, "at {} in {wide}", all[n]);
                seen.push(n);
            }
            seen.dedup();
            assert_eq!(seen, [0, 1, 2, 3, 4]);
        }
    }
}
