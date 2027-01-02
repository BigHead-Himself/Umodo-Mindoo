//! The area Recodoo: a recording is played back beside the task that an AI made of it, and each finds the other.

use crate::daemon;
use crate::store::{Reco, Session, State};
use serde_json::{Value, json};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Instant, SystemTime};
use umodo_formats::md;
use umodo_formats::words::{duration, pretty, watch};
use umodo_sdk::color::theme;
use umodo_sdk::node::Group;
use umodo_sdk::parts::kit::{Lane, LaneDid, Lanes, Span};
use umodo_sdk::parts::play::{Film, Link, Player, Reader, film, reader};
use umodo_sdk::parts::{Btn, Field, ends, nest, scroll_y, show, split};
use umodo_sdk::run::View;
use umodo_sdk::ui::Ui;
use umodo_sdk::{Cx, How};

const SECOND: f64 = 1e6;
/// A sentence stays lit for a while after it was said, not until the next one that the task has.
const LIT: f64 = 12.0;

pub struct Open {
    pub r: Reco,
    s: Option<Rc<Session>>,
    reading: Option<Receiver<Session>>,
    task: String,
    /// The moment that each sentence of the task comes from, and each picture in it.
    links: Vec<Link>,
    /// The task while it is changed by hand, and when it was typed in last.
    typed: Option<(String, Option<Instant>)>,
    read: Vec<Option<SystemTime>>,
    looked: Option<Instant>,
    pub play: Player,
    film: Film,
    view: (f64, f64),
    lanes: Vec<Lane>,
    /// Which moment a piece in the lanes is, by its number, in seconds.
    moments: Vec<f64>,
    /// The lanes were made with sentences instead of words.
    far: Option<bool>,
    /// What the app is to do with it: the action's name, and its folder.
    pub wish: Option<(&'static str, String)>,
}

fn stamp(p: Option<PathBuf>) -> Option<SystemTime> {
    std::fs::metadata(p?).ok()?.modified().ok()
}

/// Microseconds as seconds.
fn s(at: i64) -> f64 {
    at as f64 / SECOND
}

/// The sentences of a text: where they are in it.
fn sentences(t: &str) -> Vec<Range<usize>> {
    let b = t.as_bytes();
    let (mut l, mut from) = (vec![], 0);
    for i in 0..b.len() {
        if matches!(b[i], b'.' | b'!' | b'?') && b.get(i + 1).is_none_or(|n| *n == b' ') {
            l.push(from..i + 1);
            from = (i + 2).min(b.len());
        }
    }
    if from < b.len() {
        l.push(from..b.len());
    }
    l
}

impl Open {
    pub fn new(state: &Value) -> Option<Open> {
        let r = Reco::read(state["path"].as_str()?.as_ref())?;
        let mut play = Player::new(s(r.length().max(1_000_000)));
        play.go(state["at"].as_f64().map_or(0.0, |at| at / SECOND));
        let mut o = Open {
            s: None,
            reading: None,
            task: String::new(),
            links: vec![],
            typed: None,
            read: vec![],
            looked: None,
            film: Film::default(),
            view: (0.0, r.length().max(1_000_000) as f64),
            lanes: vec![],
            moments: vec![],
            far: None,
            play,
            wish: None,
            r,
        };
        o.take();
        Some(o)
    }

    pub fn state(&self) -> Value {
        json!({"path": self.r.folder.to_string_lossy(), "at": (self.play.at() * SECOND) as i64})
    }

    fn take(&mut self) {
        self.task = self.r.task().and_then(|p| umodo_formats::disk::read(&p).ok()).unwrap_or_default();
        self.read = vec![stamp(self.r.task()), stamp(Some(self.r.folder.join(crate::store::FILE)))];
        self.find();
    }

    /// Looks where each part of the task comes from.
    fn find(&mut self) {
        self.links.clear();
        let Some(of) = self.s.clone() else { return };
        let mut code = false;
        for (line, l) in self.task.lines().enumerate() {
            if l.trim_start().starts_with("```") {
                code = !code;
                continue;
            }
            let picture = l.trim().strip_prefix("![").and_then(|x| x.split_once("](")).and_then(|x| x.1.strip_suffix(')'));
            let mut link = |r: Range<usize>, at: Option<i64>, says: &str| {
                if let Some(at) = at {
                    self.links.push(Link { line, from: r.start, to: r.end, at: Some(s(at)), tip: format!("{says}, {}", watch(at / 1_000_000)) });
                }
            };
            if let Some(p) = picture.filter(|_| !code) {
                let name = PathBuf::from(p).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                link(0..1, of.moment_of(&name), "Goes to its moment");
            } else if !l.starts_with('#') {
                let text = if code { l.to_string() } else { md::plain(l) };
                for r in sentences(&text) {
                    link(r.clone(), of.moment_of(&text[r]), "Goes to where it was said");
                }
            }
        }
    }

    /// Reads the recording in the background, and what an AI has changed in the meantime.
    fn look(&mut self, ui: &Ui, cx: &Cx) {
        if let Some(l) = self.reading.as_ref().and_then(|r| r.try_recv().ok()) {
            self.reading = None;
            self.view = (0.0, l.long as f64);
            self.play.set(s(l.long), l.pauses.iter().map(|p| (s(p.0), s(p.1))).collect());
            let [x, y, w, h] = l.area;
            self.film = Film {
                pictures: l.frames.iter().map(|f| (s(f.0), f.1.to_string_lossy().into_owned())).collect(),
                points: if w > 0.0 && h > 0.0 { l.mouse.iter().map(|m| (s(m.0), (m.1 - x) / w, (m.2 - y) / h)).collect() } else { vec![] },
                says: l.said.iter().map(|m| (s(m.at), s(m.at + m.long), m.text.clone())).collect(),
                icon: "image-off".into(),
                text: "No pictures were kept".into(),
            };
            self.s = Some(Rc::new(l));
            self.far = None;
            self.find();
        }
        if self.s.is_none() {
            let (icon, text) = if self.r.raw.is_some() { ("loader", "Reading the recording") } else { ("image-off", "There is no recording") };
            self.film = Film { icon: icon.into(), text: text.into(), ..Default::default() };
        }
        if self.s.is_none() && self.reading.is_none() && let Some(raw) = self.r.raw.clone() {
            let (say, done) = channel();
            let (from, to, w) = (self.r.from, self.r.to, cx.waker.clone());
            std::thread::spawn(move || {
                let _ = say.send(Session::read(&raw, from, to));
                w.wake();
            });
            self.reading = Some(done);
        }
        if self.looked.is_none_or(|t| t.elapsed().as_secs_f32() > 1.0) {
            self.looked = Some(Instant::now());
            if self.read != [stamp(self.r.task()), stamp(Some(self.r.folder.join(crate::store::FILE)))] {
                if let Some(r) = Reco::read(&self.r.folder) {
                    if r.raw != self.r.raw {
                        self.s = None;
                    }
                    self.r = r;
                }
                if self.typed.is_none() {
                    self.take();
                }
            }
        }
        ui.ctx().request_repaint_after_secs(1.1);
    }

    /// While nobody has begun with it, the task can be changed.
    pub fn is_open(&self) -> bool {
        self.r.is_open()
    }

    pub fn edit(&mut self) {
        match self.typed.take() {
            Some(_) => self.take(),
            None if self.is_open() => self.typed = Some((self.task.clone(), None)),
            None => {}
        }
    }

    /// Writes down what was typed.
    pub fn keep(&mut self, now: bool) {
        let due = |t: &Instant| now || t.elapsed().as_secs_f32() > 0.6;
        if let Some((s, at)) = &mut self.typed && at.as_ref().is_some_and(due) {
            *at = None;
            if let Some(p) = self.r.task() && umodo_formats::disk::write(&p, s).is_ok() {
                self.task = s.clone();
                self.read[0] = stamp(Some(p));
                self.find();
            }
        }
    }

    // ---- Playing.

    pub fn toggle(&mut self) {
        self.play.play(!self.play.is_on());
    }

    /// So many seconds on, or back.
    pub fn by(&mut self, seconds: f64) {
        self.play.go(self.play.at() + seconds);
    }

    /// To the next sentence that was said, or the one before.
    pub fn step(&mut self, on: bool) {
        let Some(of) = self.s.clone() else { return };
        let (at, mut all) = (self.play.at(), of.said.iter().map(|m| s(m.at)));
        let to = if on { all.find(|a| *a > at + 1e-3) } else { all.rfind(|a| *a < at - 1.0) };
        self.play.go(to.unwrap_or(if on { self.play.long() } else { 0.0 }));
    }

    // ---- What is seen.

    pub fn main(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.look(ui, cx);
        self.keep(false);
        if let Some(s) = self.play.left() {
            // It is known then that it doesn't play any more.
            ui.ctx().request_repaint_after_secs(s as f32 + 0.05);
        }
        let (wide, high) = (ui.available_width(), ui.available_height());
        self.lanes(wide);
        let below = if !self.lanes.is_empty() {
            (self.lanes.iter().map(|l| l.high.max(22.0)).sum::<f32>() + 26.0).min(high * 0.45)
        } else if self.r.raw.is_none() {
            20.0
        } else {
            0.0
        };
        let top = (high - below - 8.0).max(60.0);
        self.play.clone().show(ui, |ui| {
            if let Some(v) = self.s.as_ref().and_then(|s| s.voice.clone()) {
                self.play.sound(ui, v.0.to_string_lossy(), s(v.1));
            }
            ui.gap(6.0, 6.0);
            if wide > 560.0 {
                ui.group(Group::default().how("col").high(top), |ui| split(ui, "task and picture", &[1.0, 1.0], 220.0, |ui, n| if n == 0 { self.text(ui) } else { self.picture(ui) }));
            } else {
                // The picture goes above the task where it is tight.
                let of = (wide * 0.6).min(top * 0.45);
                ui.group(Group::default().how("col").high(of), |ui| self.picture(ui));
                ui.group(Group::default().how("col").high(top - of - 6.0), |ui| self.text(ui));
            }
            if self.lanes.is_empty() {
                if self.r.raw.is_none() {
                    show::entry(ui, "info", "Its recording was thrown away", theme().small(), theme().c.muted);
                }
                return;
            }
            let did = Lanes::new("recodoo", &self.lanes, &mut self.view, (0.0, self.play.long() * SECOND)).plays().left(if wide > 520.0 { 118.0 } else { 30.0 }).within().played().show(ui).did;
            match did {
                Some(LaneDid::Clicked { id, .. } | LaneDid::Double { id, .. }) => if let Some(at) = self.moments.get(id as usize).copied() { self.play.go(at) },
                Some(LaneDid::Empty { at, .. } | LaneDid::Ruler(at)) => self.play.go(at / SECOND),
                _ => {}
            }
        });
    }

    /// The lanes of what happened. Far away, whole sentences stand for their words.
    fn lanes(&mut self, wide: f32) {
        let Some(of) = self.s.clone() else { return };
        let far = (self.view.1 - self.view.0) / wide.max(1.0) as f64 > 13_000.0 || of.words.is_empty();
        if self.far.replace(far) == Some(far) {
            return;
        }
        let t = theme();
        let (mut moments, mut lanes) = (vec![], vec![]);
        let c = t.hue(265.0);
        let said = if far { &of.said } else { &of.words };
        let mut spans = |l: &[crate::store::Moment], icon: &str, color| {
            let one = |m: &crate::store::Moment| {
                moments.push(s(m.at));
                Span { id: moments.len() as u64 - 1, from: m.at as f64, to: (m.at + m.long) as f64, text: m.text.clone(), icon: if m.long == 0 { icon.into() } else { String::new() }, color, about: m.about.clone(), ..Default::default() }
            };
            l.iter().map(one).collect::<Vec<Span>>()
        };
        let back: Vec<_> = of.pauses.iter().map(|p| (p.0 as f64, p.1 as f64, t.c.text.gamma_multiply(0.08))).collect();
        if !said.is_empty() {
            lanes.push(Lane { title: "Voice".into(), icon: "mic".into(), color: Some(c), spans: spans(said, "", c), high: 26.0, back: back.clone(), fixed: true, ..Default::default() });
        }
        for x in &of.streams {
            let c = t.hue(x.hue);
            lanes.push(Lane { title: x.name.into(), icon: x.icon.into(), color: Some(c), spans: spans(&x.l, x.icon, c), high: 22.0, back: back.clone(), fixed: true, ..Default::default() });
        }
        (self.moments, self.lanes) = (moments, lanes);
    }

    fn text(&mut self, ui: &mut Ui) {
        let on = self.typed.is_some();
        let title = if self.r.title.is_empty() { "The task".to_string() } else { self.r.title.clone() };
        let tip = if self.is_open() { "Change the task, before AI2 starts" } else { "It can only be changed before AI2 starts" };
        let edit = ends(ui, |ui| ui.strong_ent("file-text", &title), |ui| ui.add_enabled(self.is_open() || on, Btn::new("").icon(if on { "check" } else { "pencil" }).on(on).tip(tip)).clicked()).1;
        if edit {
            self.keep(true);
            self.edit();
        }
        if let Some((s, at)) = &mut self.typed {
            let high = (ui.available_height() - 8.0).max(80.0);
            if Field::new(s).lines(4).high(high).font(theme().mono()).show(ui).response.changed() {
                *at = Some(Instant::now());
                ui.ctx().request_repaint_after_secs(0.7);
            }
            return;
        }
        if self.task.is_empty() {
            let (title, about) = match self.r.state {
                State::Recording => ("It is being recorded", "The task comes once it was sent."),
                State::NoAccess => ("Waiting AI access", "No AI is currently available, so this recodoo is waiting for AI access."),
                State::Queued => ("Queued", "No usage is left on any account. The first AI starts by itself when there is some again."),
                State::Writing => ("The first AI is writing the task", "It is there in a few minutes."),
                State::Failed => ("The first AI couldn't write it", "It can be run again, in the section Stages."),
                _ => ("It has no task", ""),
            };
            return show::nothing(ui, self.r.state.icon(), title, about);
        }
        let r = Reader { text: self.task.clone(), folder: self.r.folder.to_string_lossy().into_owned(), links: self.links.clone(), stays: LIT };
        if let Some(at) = scroll_y(ui, "task", |ui| reader(ui, r)).and_then(|n| self.links.get(n)).and_then(|l| l.at) {
            self.play.go(at);
        }
    }

    /// The screen at this moment.
    fn picture(&mut self, ui: &mut Ui) {
        if film(ui, self.film.clone()).tip("Play or pause (Space)").clicked() {
            self.toggle();
        }
    }

    pub fn strip(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let film = self.s.as_ref().and_then(|s| s.video.clone());
        let mut open_it = false;
        let more = if film.is_some() { 32.0 } else { 0.0 };
        self.play.strip(ui, self.s.is_some(), more, |ui| {
            open_it = film.is_some() && ui.add(Btn::new("").icon("film").flat().tip("Open the film in another program")).clicked();
        });
        if let Some(f) = film.filter(|_| open_it) {
            open(cx, &f.0.to_string_lossy());
        }
    }

    pub fn stages(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let t = theme();
        let now = cx.now().at;
        let v = self.r.v.clone();
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        let done = |ui: &mut Ui, s: &str| drop(show::entry(ui, "", s, t.font(), t.c.text));
        let small = |ui: &mut Ui, s: &str| drop(show::entry(ui, "", s, t.small(), t.c.text_2));
        let at = |k: &str| v[k].as_str().and_then(umodo_formats::time::read_utc);
        let st = self.r.state;
        let mark = |on: State| if st == on { "loader" } else { "check" };
        let long = |a: Option<i64>, b: Option<i64>| a.zip(b).filter(|x| x.1 > x.0).map(|x| duration((x.1 - x.0) as f64)).unwrap_or_default();

        nest(mark(State::Recording), "Recording").id("stage-rec").info(duration(self.r.length() as f64)).show(ui, |ui| {
            if let Some(s) = &self.s {
                done(ui, &format!("{} words, {} screenshots", s.words.len(), s.frames.len()));
            }
            ui.horizontal_wrapped(|ui| {
                if let Some(raw) = self.r.raw.clone() && ui.add(Btn::new("Its files").icon("folder-open").tip("Everything that was recorded")).clicked() {
                    open(cx, &raw.to_string_lossy());
                }
                if let Some(d) = &self.r.v["mindoo:drawdoo"].as_str().or(self.r.v["drawdoos"][0].as_str()).map(str::to_string) && ui.add(Btn::new("Its drawdoo").icon("pencil").tip("What was drawn meanwhile")).clicked() {
                    cx.open_file(&self.r.folder.join(d).to_string_lossy(), How::Tab, None);
                }
            });
        });
        let ai: Vec<(String, String)> = v["ai"].as_array().into_iter().flatten().map(|a| (text(&a["model"]), text(&a["effort"]))).collect();
        let who = |n: usize| ai.get(n).map(|a| format!("{} {}", pretty(&a.0), a.1).trim().to_string()).filter(|s| !s.is_empty());
        let dual = self.r.dual();
        let has = !self.task.is_empty();
        let filed = at("mindoo:created");
        let icon = match st {
            State::Recording => "clock",
            State::Queued | State::NoAccess if !self.r.is_written() => st.icon(),
            State::Writing => "loader",
            State::Failed => "triangle-alert",
            _ => "check",
        };
        nest(icon, if dual { "AI1: Filter" } else { "AI" }).id("stage-ai1").info(long(Some(self.r.to), filed)).show(ui, |ui| {
            if let Some(w) = who(0) {
                small(ui, &w);
            }
            if has {
                done(ui, &format!("A task of {} words", self.task.split_whitespace().count()));
            } else if self.r.is_queued() {
                show::entry(ui, "", st.text(), t.font(), t.c.text).tip(self.r.about_state());
            }
            if daemon::can() && let Some(raw) = self.r.raw.clone() && (st == State::Failed || self.r.is_open()) && let Some(p) = daemon::program()
                && ui.add(Btn::new("Run it again").icon("rotate-cw").tip("The first AI writes another recodoo out of the same recording")).clicked()
            {
                match daemon::quiet(&p, &["process", &raw.to_string_lossy(), "--again"]).spawn() {
                    Ok(_) => cx.toast("rotate-cw", "The first AI is at work. The new one is there in a few minutes"),
                    Err(e) => cx.toast("triangle-alert", e.to_string()),
                }
            }
        });
        if dual {
            let icon = match st {
                State::Done => "check",
                State::AtWork => "loader",
                _ if self.r.is_written() => st.icon(),
                _ => "clock",
            };
            let since = at("mindoo:ai2-since").filter(|_| st != State::Done).map(|t| super::menu::ago(t, now)).unwrap_or_default();
            nest(icon, "AI2: Task").id("stage-ai2").info(since).show(ui, |ui| {
                if let Some(w) = who(1) {
                    small(ui, &w);
                }
                if has || !self.r.is_queued() {
                    show::entry(ui, "", st.text(), t.font(), t.c.text).tip(self.r.about_state());
                }
                for d in v["done"].as_array().into_iter().flatten() {
                    small(ui, &text(&d["about"]));
                }
                if !has {
                    return;
                }
                ui.horizontal_wrapped(|ui| {
                    if daemon::can() && ui.add(if self.r.is_open() { Btn::new("Start").icon("play").main() } else { Btn::new("Run it again").icon("rotate-cw") }.tip("In a new chat")).clicked() {
                        start(cx, &self.r);
                    }
                    if daemon::can() && self.r.is_queued() && ui.add(Btn::new("Don't start it by itself").icon("pause").tip("It waits until you start it")).clicked() {
                        self.wish = Some(("unqueue", self.r.folder.to_string_lossy().into()));
                    }
                    if ui.add(Btn::new("Copy its name").icon("copy").tip("A chat that gets it takes the task over")).clicked() {
                        cx.copy(self.r.word());
                        cx.toast("copy", "Paste it into a chat, and it takes the task over");
                    }
                    let is = st == State::Done;
                    if ui.add(Btn::new(if is { "Not done" } else { "Done" }).icon(if is { "undo-2" } else { "check" }).tip(if is { "There is still something to do" } else { "Nothing is left to do" })).clicked()
                        && let Err(e) = self.r.set_done(!is, "Said by hand")
                    {
                        cx.toast("triangle-alert", e);
                    }
                });
            });
        }
        let issues = self.r.issues();
        let to_file = self.r.has_to_file();
        if !issues.is_empty() || to_file {
            nest("circle-dot", "Issues").id("stage-issues").info(if issues.is_empty() { String::new() } else { issues.len().to_string() }).show(ui, |ui| {
                if to_file {
                    done(ui, if st == State::Review { st.text() } else { "Some aren't filed yet" });
                    ui.horizontal_wrapped(|ui| {
                        let drafts = self.r.folder.join("issues.md");
                        if drafts.is_file() && ui.add(Btn::new("Read them").icon("scan-eye").tip("The issues as they would be filed. Changes belong into the task: they are made from it")).clicked() {
                            open(cx, &drafts.to_string_lossy());
                        }
                        if daemon::can() && ui.add(Btn::new("File its issues").icon("check").main().tip("They go to GitHub, made from the task as it is now")).clicked() {
                            self.keep(true);
                            self.wish = Some(("file-issues", self.r.folder.to_string_lossy().into()));
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    for i in &issues {
                        let name = i.rsplit('/').next().filter(|n| n.parse::<u32>().is_ok()).map_or(i.clone(), |n| format!("#{n}"));
                        if ui.add(Btn::new(name).icon("external-link").tip(i.clone())).clicked() {
                            open(cx, i);
                        }
                    }
                });
            });
        }
        nest("book-marked", "Projects").id("stage-projects").show(ui, |ui| {
            for (what, l) in [("Selected", &self.r.selected), ("Worked", &self.r.worked), ("Skipped", &self.r.skipped)] {
                if !l.is_empty() {
                    done(ui, &format!("{what}: {l}"));
                }
            }
            if daemon::can() && !self.r.skipped.is_empty() && ui.add(Btn::new("Work on skipped projects.").icon("git-fork").tip("They become a recodoo of their own, and AI2 starts on it")).clicked() {
                self.wish = Some(("split", self.r.folder.to_string_lossy().into()));
            }
        });
        let places: Vec<&Value> = v["places"].as_array().into_iter().flatten().collect();
        if !places.is_empty() {
            nest("git-branch", "Branches").id("stage-places").show(ui, |ui| {
                for p in &places {
                    let (title, branch, web, folder) = (text(&p["title"]), text(&p["branch"]), text(&p["web"]), text(&p["folder"]));
                    ui.horizontal_wrapped(|ui| {
                        show::entry(ui, "book-marked", &title, t.font(), t.c.text);
                        if !branch.is_empty() {
                            show::chip(ui, "git-branch", &branch, Some(210.0));
                        }
                        if !web.is_empty() && ui.add(Btn::new("").icon("external-link").flat().tip(web.clone())).clicked() {
                            open(cx, &web);
                        }
                        if !folder.is_empty() && ui.add(Btn::new("").icon("folder-open").flat().tip(folder.clone())).clicked() {
                            open(cx, &folder);
                        }
                    });
                }
            });
        }
    }
}

pub fn open(cx: &mut Cx, what: &str) {
    if let Err(e) = cx.call("open", json!({"path": what})) {
        cx.toast("triangle-alert", e);
    }
}

/// Has the second AI begin, in a chat of its own.
pub fn start(cx: &mut Cx, r: &Reco) {
    let Some(p) = daemon::program() else {
        return cx.toast("triangle-alert", "That is only there on Windows so far, with the program that records");
    };
    match daemon::quiet(&p, &["ai2", &r.folder.to_string_lossy()]).spawn() {
        Ok(_) => cx.toast("play", format!("AI2 begins with \"{}\"", r.title)),
        Err(e) => cx.toast("triangle-alert", e.to_string()),
    }
}

/// Describes a part of the area.
pub fn view(o: &mut Open, ui: &mut Ui, cx: &mut Cx, v: &View) {
    match v.section() {
        "strip" => o.strip(ui, cx),
        "stages" => o.stages(ui, cx),
        _ => o.main(ui, cx),
    }
}
