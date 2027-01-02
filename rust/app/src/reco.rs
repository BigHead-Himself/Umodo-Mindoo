//! The area Recodoo: a recording is played back beside the task that an AI made of it, and each finds the other.

use crate::daemon;
use crate::store::{Reco, Session, State};
use crate::voice::Voice;
use egui::text::{LayoutJob, LayoutSection};
use egui::{Color32, Rect, Sense, Stroke, Ui, pos2, vec2};
use metalcore::lanes::{Lane, LaneDid, Lanes, Span, duration};
use metalcore::time::clock;
use metalcore::{Btn, Drop, Field, Slide, Tips, flow, icons, md, nest, show, th};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Instant, SystemTime};
use umodo_explore::pictures::Pictures;
use umodo_sdk::{Cx, View};

const SECOND: i64 = 1_000_000;

/// A line of the task: what it says, which picture it shows, and which moment each of its sentences comes from.
pub struct Part {
    md: String,
    picture: Option<PathBuf>,
    pub says: Vec<(Range<usize>, Option<i64>)>,
}

pub struct Open {
    pub r: Reco,
    s: Option<Rc<Session>>,
    reading: Option<Receiver<Session>>,
    task: String,
    pub parts: Vec<Part>,
    /// The task while it is changed by hand, and when it was typed in last.
    typed: Option<(String, Option<Instant>)>,
    read: Vec<Option<SystemTime>>,
    looked: Option<Instant>,
    pub at: i64,
    pub playing: Option<Instant>,
    rate: f64,
    voice: Option<Voice>,
    loud: bool,
    view: (f64, f64),
    lanes: Vec<Lane>,
    /// Which moment a piece in the lanes is, by its number.
    moments: Vec<i64>,
    /// For what the lanes were made: with words or sentences, dark or light.
    made: Option<(bool, bool)>,
    shares: Vec<f32>,
    /// What the app is to do with it: the action's name, and its folder.
    pub wish: Option<(&'static str, String)>,
}

fn stamp(p: Option<PathBuf>) -> Option<SystemTime> {
    std::fs::metadata(p?).ok()?.modified().ok()
}

/// Its sentences: where they are in it.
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

/// Puts a color behind some of a text.
fn light(job: &mut LayoutJob, r: Range<usize>, c: Color32) {
    let mut out: Vec<LayoutSection> = vec![];
    for s in job.sections.drain(..) {
        let (a, z) = (usize::from(s.byte_range.start), usize::from(s.byte_range.end));
        for (from, to, lit) in [(a, z.min(r.start), false), (a.max(r.start), z.min(r.end), true), (a.max(r.end), z, false)] {
            if from < to {
                let mut x = s.clone();
                x.byte_range = from.into()..to.into();
                if from > a {
                    x.leading_space = 0.0;
                }
                if lit {
                    x.format.background = c;
                }
                out.push(x);
            }
        }
    }
    job.sections = out;
}

impl Open {
    pub fn new(state: &Value) -> Option<Open> {
        let r = Reco::read(state["path"].as_str()?.as_ref())?;
        let mut o = Open {
            s: None,
            reading: None,
            task: String::new(),
            parts: vec![],
            typed: None,
            read: vec![],
            looked: None,
            at: state["at"].as_i64().unwrap_or(0),
            playing: None,
            rate: 1.0,
            voice: None,
            loud: true,
            view: (0.0, r.length().max(SECOND) as f64),
            lanes: vec![],
            moments: vec![],
            made: None,
            shares: vec![1.0, 1.0],
            wish: None,
            r,
        };
        o.take();
        Some(o)
    }

    pub fn state(&self) -> Value {
        json!({"path": self.r.folder.to_string_lossy(), "at": self.at})
    }

    fn take(&mut self) {
        self.task = self.r.task().and_then(|p| umodo_formats::disk::read(&p).ok()).unwrap_or_default();
        self.read = vec![stamp(self.r.task()), stamp(Some(self.r.folder.join(crate::store::FILE)))];
        self.find();
    }

    fn long(&self) -> i64 {
        self.s.as_ref().map_or(self.r.length(), |s| s.long).max(SECOND)
    }

    /// Looks where each part of the task comes from.
    fn find(&mut self) {
        let s = self.s.clone();
        let folder = self.r.folder.clone();
        let mut code = false;
        self.parts = self.task.lines().map(|l| {
            if l.trim_start().starts_with("```") {
                code = !code;
            }
            let picture = l.trim().strip_prefix("![").and_then(|x| x.split_once("](")).and_then(|x| x.1.strip_suffix(')')).map(|p| folder.join(p));
            let text = if code { l.to_string() } else { md::plain(l) };
            let says = match (&s, &picture) {
                (Some(s), Some(p)) => vec![(0..1, p.file_stem().and_then(|n| s.moment_of(&n.to_string_lossy())))],
                (Some(s), None) if !l.starts_with('#') => sentences(&text).into_iter().map(|r| (r.clone(), s.moment_of(&text[r]))).collect(),
                _ => vec![],
            };
            Part { md: l.to_string(), picture, says }
        }).collect();
    }

    /// Reads the recording in the background, and what an AI has changed in the meantime.
    fn look(&mut self, ui: &Ui, cx: &Cx) {
        if let Some(s) = self.reading.as_ref().and_then(|r| r.try_recv().ok()) {
            self.reading = None;
            self.voice = s.voice.as_ref().and_then(|v| Voice::open(&v.0));
            self.view = (0.0, s.long as f64);
            self.s = Some(Rc::new(s));
            self.made = None;
            self.find();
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

    fn sound(&self) {
        let Some(v) = &self.voice else { return };
        let Some(s) = &self.s else { return };
        if self.playing.is_some() && self.loud {
            let from = s.voice.as_ref().map_or(0, |v| v.1);
            v.play(self.at - from - s.paused(from, self.at), self.rate);
        } else {
            v.stop();
        }
    }

    pub fn play(&mut self) {
        if self.playing.take().is_none() {
            if self.at >= self.long() - SECOND / 10 {
                self.at = 0;
            }
            self.playing = Some(Instant::now());
        }
        self.sound();
    }

    pub fn go(&mut self, at: i64) {
        self.at = at.clamp(0, self.long());
        let (a, b) = self.view;
        if !(a..=b).contains(&(self.at as f64)) {
            let half = (b - a) / 2.0;
            let from = (self.at as f64 - half).clamp(0.0, (self.long() as f64 - 2.0 * half).max(0.0));
            self.view = (from, from + 2.0 * half);
        }
        self.sound();
    }

    /// To the next sentence that was said, or the one before.
    pub fn step(&mut self, on: bool) {
        let Some(s) = self.s.clone() else { return };
        let to = if on { s.said.iter().map(|m| m.at).find(|a| *a > self.at) } else { s.said.iter().rev().map(|m| m.at).find(|a| *a < self.at - SECOND) };
        self.go(to.unwrap_or(if on { self.long() } else { 0 }));
    }

    fn on(&mut self, ui: &Ui) {
        let Some(t) = &mut self.playing else { return };
        self.at += (t.elapsed().as_micros() as f64 * self.rate) as i64;
        *t = Instant::now();
        if let Some(s) = &self.s && let Some(p) = s.pauses.iter().find(|p| (p.0..p.1).contains(&self.at)) {
            self.at = p.1;
        }
        if self.at >= self.long() {
            self.at = self.long();
            self.playing = None;
            self.sound();
        }
        let (a, b) = self.view;
        if self.at as f64 > b - (b - a) * 0.05 && b < self.long() as f64 {
            let to = (self.at as f64 + (b - a) * 0.8).min(self.long() as f64);
            self.view = (to - (b - a), to);
        }
        ui.ctx().request_repaint();
    }

    /// The sentence of the task that belongs to this moment: its line, and its place in it.
    pub fn lit(&self) -> Option<(usize, usize)> {
        let l = self.parts.iter().enumerate().flat_map(|(n, p)| p.says.iter().enumerate().filter_map(move |(k, s)| Some((s.1?, n, k))));
        l.filter(|x| x.0 <= self.at && p_near(self.at - x.0)).max_by_key(|x| (x.0, std::cmp::Reverse(x.1))).map(|x| (x.1, x.2))
    }

    // ---- What is seen.

    pub fn main(&mut self, ui: &mut Ui, cx: &mut Cx, pics: &Rc<RefCell<Pictures>>) {
        self.look(ui, cx);
        self.on(ui);
        self.keep(false);
        let all = ui.available_rect_before_wrap();
        let t = th(ui);
        self.lanes(ui);
        let below = (self.lanes.iter().map(|l| l.high.max(22.0)).sum::<f32>() + 26.0).min(all.height() * 0.45);
        let (top, low) = all.split_top_bottom_at_y(all.max.y - if self.lanes.is_empty() { 0.0 } else { below + 6.0 });
        let mut shares = std::mem::take(&mut self.shares);
        let mut to = None;
        flow::within(ui, top, "top", |ui| {
            let high = ui.available_height();
            let mut f = |ui: &mut Ui, n: usize| if n == 0 { self.text(ui, &mut to, pics) } else { self.picture(ui, pics) };
            if ui.available_width() > 560.0 {
                flow::split(ui, "task and picture", &mut shares, 220.0, f);
            } else {
                // The picture goes above the task where it is tight.
                let r = ui.available_rect_before_wrap();
                let (a, b) = r.split_top_bottom_at_y(r.min.y + (r.width() * 0.6).min(high * 0.45));
                flow::within(ui, a, "picture", |ui| f(ui, 1));
                flow::within(ui, b.with_min_y(b.min.y + 6.0), "task", |ui| f(ui, 0));
            }
        });
        self.shares = shares;
        if let Some(to) = to {
            self.go(to);
        }
        if !self.lanes.is_empty() {
            let mut view = self.view;
            let did = flow::within(ui, low.with_min_y(low.min.y + 6.0), "lanes", |ui| {
                let chosen = self.s.as_ref().and_then(|s| s.says(self.at)).map(|n| n as u64);
                Lanes::new("recodoo", &self.lanes, &mut view, (0.0, self.long() as f64)).head(self.at as f64).chosen(chosen).left(if low.width() > 520.0 { 118.0 } else { 30.0 }).within().played().show(ui).did
            });
            self.view = view;
            match did {
                Some(LaneDid::Clicked { id, .. } | LaneDid::Double { id, .. }) => if let Some(at) = self.moments.get(id as usize).copied() { self.go(at) },
                Some(LaneDid::Empty { at, .. } | LaneDid::Ruler(at)) => self.go(at as i64),
                _ => {}
            }
        } else if self.r.raw.is_none() {
            flow::within(ui, low, "none", |ui| show::entry(ui, "info", "Its recording was thrown away", t.small(), t.c.muted));
        }
    }

    /// The lanes of what happened. Far away, whole sentences stand for their words.
    fn lanes(&mut self, ui: &Ui) {
        let Some(s) = &self.s else { return };
        let t = th(ui);
        let far = (self.view.1 - self.view.0) / ui.available_width().max(1.0) as f64 > 13_000.0 || s.words.is_empty();
        let want = (far, t.dark);
        if self.made == Some(want) {
            return;
        }
        self.made = Some(want);
        let (mut moments, mut lanes) = (vec![], vec![]);
        // The numbers of the sentences come first, so that one can be found by its own.
        moments.extend(s.said.iter().map(|m| m.at));
        let c = t.hue(265.0);
        let mut voice = vec![];
        for (n, m) in s.said.iter().enumerate().filter(|_| far) {
            voice.push(Span { id: n as u64, from: m.at as f64, to: (m.at + m.long) as f64, text: m.text.clone(), color: c, about: String::new(), ..Default::default() });
        }
        for m in s.words.iter().filter(|_| !far) {
            voice.push(Span { id: moments.len() as u64, from: m.at as f64, to: (m.at + m.long) as f64, text: m.text.clone(), color: c, ..Default::default() });
            moments.push(m.at);
        }
        let back: Vec<_> = s.pauses.iter().map(|p| (p.0 as f64, p.1 as f64, t.c.text.gamma_multiply(0.08))).collect();
        if !voice.is_empty() {
            lanes.push(Lane { title: "Voice".into(), icon: "mic".into(), color: Some(c), spans: voice, high: 26.0, back: back.clone(), fixed: true, ..Default::default() });
        }
        for x in &s.streams {
            let c = t.hue(x.hue);
            let spans = x.l.iter().map(|m| {
                moments.push(m.at);
                Span { id: moments.len() as u64 - 1, from: m.at as f64, to: (m.at + m.long) as f64, text: m.text.clone(), icon: if m.long == 0 { x.icon.into() } else { String::new() }, color: c, about: m.about.clone(), ..Default::default() }
            }).collect();
            lanes.push(Lane { title: x.name.into(), icon: x.icon.into(), color: Some(c), spans, high: 22.0, back: back.clone(), fixed: true, ..Default::default() });
        }
        (self.moments, self.lanes) = (moments, lanes);
    }

    fn text(&mut self, ui: &mut Ui, to: &mut Option<i64>, pics: &Rc<RefCell<Pictures>>) {
        let t = th(ui);
        ui.horizontal(|ui| {
            show::entry(ui, "file-text", if self.r.title.is_empty() { "The task" } else { &self.r.title }, t.strong(), t.c.text_strong);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let on = self.typed.is_some();
                let tip = if self.is_open() { "Change the task, before AI2 starts" } else { "It can only be changed before AI2 starts" };
                if ui.add_enabled(self.is_open() || on, Btn::new("").icon(if on { "check" } else { "pencil" }).on(on).tip(tip)).clicked() {
                    self.keep(true);
                    self.edit();
                }
            });
        });
        if let Some((s, at)) = &mut self.typed {
            let lines = ((ui.available_height() - 12.0) / t.row()) as usize;
            flow::scroll_y(ui, "typing", |ui| {
                if Field::new(s).lines(lines.max(4)).font(t.mono()).show(ui).response.changed() {
                    *at = Some(Instant::now());
                }
            });
            return;
        }
        if self.parts.is_empty() {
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
        let lit = self.lit();
        flow::scroll_y(ui, "task", |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let w = ui.available_width() - 6.0;
            let mut code = false;
            for (n, p) in self.parts.iter().enumerate() {
                if let Some(f) = &p.picture {
                    let path = f.to_string_lossy().to_string();
                    let Some(tex) = pics.borrow_mut().get(ui.ctx(), &path, 800.0) else { continue };
                    let size = tex.size_vec2();
                    let size = size * (w.min(420.0) / size.x).min(220.0 / size.y);
                    ui.add_space(4.0);
                    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                    ui.painter().image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    let is = lit.is_some_and(|l| l.0 == n);
                    ui.painter().rect_stroke(r, 2.0, Stroke::new(if is { 2.0 } else { 1.0 }, if is { t.c.accent } else { t.c.border }), egui::StrokeKind::Inside);
                    let at = p.says.first().and_then(|s| s.1);
                    if resp.clicked() && at.is_some() {
                        *to = at;
                    }
                    if let Some(at) = at {
                        resp.tip(format!("Goes to its moment, {}", clock(at / 1000, false)));
                    }
                    ui.add_space(4.0);
                    continue;
                }
                if p.md.trim_start().starts_with("```") {
                    code = !code;
                    continue;
                }
                if p.md.trim().is_empty() {
                    ui.add_space(6.0);
                    continue;
                }
                let mut job = if code { md::job(&t, &format!("```\n{}", p.md), t.font(), t.c.text) } else { md::job(&t, &p.md, t.font(), t.c.text) };
                if let Some(l) = lit.filter(|l| l.0 == n) {
                    light(&mut job, p.says[l.1].0.clone(), t.c.accent.gamma_multiply(0.28));
                }
                job.wrap.max_width = w;
                if p.md.starts_with('#') {
                    ui.add_space(4.0);
                }
                let g = ui.fonts_mut(|f| f.layout_job(job));
                let (r, resp) = ui.allocate_exact_size(vec2(w, g.size().y), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Label, true, g.text()));
                let at = |q: egui::Pos2| {
                    let c = g.cursor_from_pos(q - r.min).index;
                    let b = g.text().char_indices().nth(usize::from(c)).map_or(g.text().len(), |x| x.0);
                    p.says.iter().find(|s| s.0.contains(&b)).and_then(|s| s.1)
                };
                let over = resp.hover_pos().and_then(at);
                ui.painter().galley(r.min, g.clone(), t.c.text);
                if let Some(at) = over {
                    if resp.clicked() {
                        *to = Some(at);
                    }
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    resp.tip(format!("Goes to where it was said, {}", clock(at / 1000, false)));
                }
            }
            ui.add_space(20.0);
        });
    }

    /// The screen at this moment.
    fn picture(&mut self, ui: &mut Ui, pics: &Rc<RefCell<Pictures>>) {
        let t = th(ui);
        let room = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(room, Sense::click());
        ui.painter().rect_filled(room, t.round_small(), t.c.inset);
        let say = |icon: &str, s: &str| {
            icons::beside(ui.painter(), room.center(), egui::Align2::CENTER_CENTER, icon, s, t.size.text, t.c.muted);
        };
        let Some(s) = &self.s else { return say("loader", if self.r.raw.is_some() { "Reading the recording" } else { "There is no recording" }) };
        let Some(f) = s.frame(self.at) else { return say("image-off", "No pictures were kept") };
        let path = f.1.to_string_lossy().to_string();
        let mut p = pics.borrow_mut();
        let Some(tex) = p.get(ui.ctx(), &path, 1600.0) else {
            if p.is_none(&path) {
                say("image-off", "This picture is gone");
            }
            return;
        };
        // The next one is there when it is needed.
        if let Some(n) = s.frames.get(s.frames.partition_point(|x| x.0 <= self.at)) {
            let _ = p.get(ui.ctx(), &n.1.to_string_lossy(), 1600.0);
        }
        let size = tex.size_vec2();
        let k = (room.width() / size.x).min(room.height() / size.y);
        let r = Rect::from_center_size(room.center(), size * k);
        ui.painter().image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        if let (Some((x, y)), [l, o, w, h]) = (s.pointer(self.at), s.area) && w > 0.0 && h > 0.0 {
            let at = pos2(r.min.x + (x - l) / w * r.width(), r.min.y + (y - o) / h * r.height());
            if r.contains(at) {
                icons::paint(ui.painter(), at + vec2(6.5, 8.5), "mouse-pointer-2", 19.0, Color32::BLACK);
                icons::paint(ui.painter(), at + vec2(6.0, 8.0), "mouse-pointer-2", 16.0, Color32::WHITE);
            }
        }
        // What is being said, as below a film.
        if let Some(m) = s.says(self.at).and_then(|n| s.said.get(n)) {
            let g = ui.painter().layout(m.text.clone(), t.font(), Color32::WHITE, (r.width() - 40.0).max(80.0));
            let b = Rect::from_center_size(pos2(r.center().x, r.max.y - g.size().y / 2.0 - 12.0), g.size() + vec2(16.0, 8.0));
            ui.painter().rect_filled(b, 4.0, Color32::from_black_alpha(190));
            ui.painter().galley(b.min + vec2(8.0, 4.0), g, Color32::WHITE);
        }
        if self.playing.is_none() && resp.hovered() {
            ui.painter().circle_filled(r.center(), 26.0, Color32::from_black_alpha(150));
            icons::paint(ui.painter(), r.center(), "play", 26.0, Color32::WHITE);
        }
        let clicked = resp.clicked();
        resp.tip("Play or pause (Space)");
        drop(p);
        if clicked {
            self.play();
        }
    }

    pub fn strip(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let long = self.long();
        ui.horizontal(|ui| {
            let t = th(ui);
            if ui.add(Btn::new("").icon("skip-back").flat().tip("To the start").hot("Home")).clicked() {
                self.go(0);
            }
            if ui.add(Btn::new("").icon("rewind").flat().tip("5 seconds back").hot("Left")).clicked() {
                self.go(self.at - 5 * SECOND);
            }
            let on = self.playing.is_some();
            if ui.add(Btn::new("").icon(if on { "pause" } else { "play" }).on(on).tip(if on { "Pause" } else { "Play" }).hot("Space")).clicked() {
                self.play();
            }
            if ui.add(Btn::new("").icon("fast-forward").flat().tip("5 seconds on").hot("Right")).clicked() {
                self.go(self.at + 5 * SECOND);
            }
            show::entry(ui, "", &format!("{} of {}", clock(self.at / 1000, false), clock(long / 1000, false)), t.font(), t.c.text);
            let film = self.s.as_ref().and_then(|s| s.video.clone());
            let rest = 74.0 + 32.0 * (self.voice.is_some() as u8 + film.is_some() as u8) as f32;
            let w = (ui.available_width() - rest).max(40.0);
            let mut at = self.at;
            if ui.add(Slide::new(&mut at, 0.0, long as f64).step(100_000.0).long(w).name("Moment")).changed() {
                self.go(at);
            }
            let mut n = [1.0, 1.5, 2.0, 3.0].iter().position(|r| *r == self.rate);
            let was = n;
            Drop::new(["1x", "1.5x", "2x", "3x"]).tip("Speed").wide(60.0).show(ui, &mut n);
            if n != was {
                self.rate = [1.0, 1.5, 2.0, 3.0][n.unwrap_or(0)];
                self.sound();
            }
            if self.voice.is_some() && ui.add(Btn::new("").icon(if self.loud { "volume-2" } else { "volume-off" }).flat().tip("The voice: on or off")).clicked() {
                self.loud = !self.loud;
                self.sound();
            }
            if let Some(f) = film && ui.add(Btn::new("").icon("film").flat().tip("Open the film in another program")).clicked() {
                open(cx, &f.0.to_string_lossy());
            }
        });
    }

    pub fn stages(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let t = th(ui);
        let now = cx.now().at;
        let v = self.r.v.clone();
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        let done = |ui: &mut Ui, s: &str| drop(show::entry(ui, "", s, t.font(), t.c.text));
        let small = |ui: &mut Ui, s: &str| drop(show::entry(ui, "", s, t.small(), t.c.text_2));
        let at = |k: &str| v[k].as_str().and_then(umodo_formats::time::read_utc);
        let st = self.r.state;
        let mark = |on: State| if st == on { "loader" } else { "check" };
        let long = |a: Option<i64>, b: Option<i64>| a.zip(b).filter(|x| x.1 > x.0).map(|x| duration((x.1 - x.0) as f64)).unwrap_or_default();

        nest(mark(State::Recording), "Recording").id("stage-rec").info(&duration(self.r.length() as f64)).show(ui, |ui| {
            if let Some(s) = &self.s {
                done(ui, &format!("{} words, {} screenshots", s.words.len(), s.frames.len()));
            }
            ui.horizontal_wrapped(|ui| {
                if let Some(raw) = self.r.raw.clone() && ui.add(Btn::new("Its files").icon("folder-open").tip("Everything that was recorded")).clicked() {
                    open(cx, &raw.to_string_lossy());
                }
                if let Some(d) = &self.r.v["mindoo:drawdoo"].as_str().or(self.r.v["drawdoos"][0].as_str()).map(str::to_string) && ui.add(Btn::new("Its drawdoo").icon("pencil").tip("What was drawn meanwhile")).clicked() {
                    cx.open_file(&self.r.folder.join(d).to_string_lossy(), umodo_sdk::How::Tab, None);
                }
            });
        });
        let ai: Vec<(String, String)> = v["ai"].as_array().into_iter().flatten().map(|a| (text(&a["model"]), text(&a["effort"]))).collect();
        let who = |n: usize| ai.get(n).map(|a| format!("{} {}", metalcore::theme::pretty(&a.0), a.1).trim().to_string()).filter(|s| !s.is_empty());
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
        nest(icon, if dual { "AI1: Filter" } else { "AI" }).id("stage-ai1").info(&long(Some(self.r.to), filed)).show(ui, |ui| {
            if let Some(w) = who(0) {
                small(ui, &w);
            }
            if has {
                done(ui, &format!("A task of {} words", self.task.split_whitespace().count()));
            } else if self.r.is_queued() {
                show::entry(ui, "", st.text(), t.font(), t.c.text).tip(self.r.about_state());
            }
            ui.horizontal_wrapped(|ui| {
                if daemon::can() && let Some(raw) = self.r.raw.clone() && (st == State::Failed || self.r.is_open()) && let Some(p) = daemon::program() {
                    if ui.add(Btn::new("Run it again").icon("rotate-cw").tip("The first AI writes another recodoo out of the same recording")).clicked() {
                        match daemon::quiet(&p, &["process", &raw.to_string_lossy(), "--again"]).spawn() {
                            Ok(_) => cx.toast("rotate-cw", "The first AI is at work. The new one is there in a few minutes"),
                            Err(e) => cx.toast("triangle-alert", e.to_string()),
                        }
                    }
                }
            });
        });
        if dual {
            let icon = match st {
                State::Done => "check",
                State::AtWork => "loader",
                _ if self.r.is_written() => st.icon(),
                _ => "clock",
            };
            let since = at("mindoo:ai2-since").filter(|_| st != State::Done).map(|t| super::menu::ago(t, now)).unwrap_or_default();
            nest(icon, "AI2: Task").id("stage-ai2").info(&since).show(ui, |ui| {
                if let Some(w) = who(1) {
                    small(ui, &w);
                }
                if has || !self.r.is_queued() {
                    show::entry(ui, "", st.text(), t.font(), t.c.text).tip(self.r.about_state());
                }
                for d in v["done"].as_array().into_iter().flatten() {
                    small(ui, &text(&d["about"]));
                }
                ui.horizontal_wrapped(|ui| {
                    if !has {
                        return;
                    }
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
            nest("circle-dot", "Issues").id("stage-issues").info(&if issues.is_empty() { String::new() } else { issues.len().to_string() }).show(ui, |ui| {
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

/// A sentence stays lit for a while after it was said, not until the next one that the task has.
fn p_near(d: i64) -> bool {
    d < 12 * SECOND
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

/// Draws a part of the area.
pub fn view(o: &mut Open, ui: &mut Ui, cx: &mut Cx, v: &View, pics: &Rc<RefCell<Pictures>>) {
    match v.section() {
        "strip" => o.strip(ui, cx),
        "stages" => o.stages(ui, cx),
        _ => o.main(ui, cx, pics),
    }
}
