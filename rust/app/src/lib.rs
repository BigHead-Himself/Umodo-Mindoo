//! Mindoo: what is said and shown becomes text, or a task that an AI carries out.

pub mod daemon;
pub mod menu;
pub mod reco;
pub mod store;
pub mod voice;

use crate::daemon::{MODES, Phase, RECODOO, cmd};
use crate::menu::{Menu, Wish};
use crate::reco::Open;
use crate::store::{Reco, State};
use egui::Ui;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;
use umodo_explore::{Action, Did, Explorer, Explores, InfoKind, Item, Kind, Listed, Saved, Shared, Shown};
use umodo_formats::time::utc_text;
use umodo_formats::types::info::ViewKind;
use umodo_sdk::{App, Area, AreaKind, Command, Context, Cx, Division, Edge, How, Manifest, Panel, Run, Say, Section, SetBy, Setting, View};

const STATES: &[(&str, &str, &str, f32)] = &[
    ("recording", "Recording", "circle-dot", 5.0),
    ("queued", "Queued", "hourglass", 45.0),
    ("access", "Waiting AI access", "unplug", 20.0),
    ("writing", "Being written", "pencil-line", 45.0),
    ("failed", "Went wrong", "triangle-alert", 5.0),
    ("review", "Your review", "scan-eye", 320.0),
    ("filed", "Filed for later", "archive", 265.0),
    ("waits", "Waits", "clock", 45.0),
    ("work", "At work", "hammer", 210.0),
    ("done", "Done", "check", 140.0),
];

fn word(s: State) -> &'static str {
    match s {
        State::Recording => "recording",
        State::Queued => "queued",
        State::NoAccess => "access",
        State::Writing => "writing",
        State::Failed => "failed",
        State::Review => "review",
        State::Filed => "filed",
        State::Waits => "waits",
        State::AtWork => "work",
        State::Done => "done",
    }
}

pub struct Mindoo {
    ex: Explores,
    list: Shared,
    /// Reading the folders, in the background.
    reading: Option<Receiver<Vec<Reco>>>,
    read: Option<Instant>,
    /// What is known of all of them, the newest first.
    all: Vec<Reco>,
    pub open: BTreeMap<Area, Open>,
    /// The one that was used last.
    last: Option<Area>,
    /// The areas that only have the section Mindoo.
    menus: Vec<Area>,
    /// The window that asks whether the selected projects are to be suggestions, and that it is on its way.
    sure: Option<Area>,
    asking: bool,
    pub menu: Menu,
    /// Where recodoos are: at home, and where the program that records puts them.
    folder: PathBuf,
}

fn list() -> Listed {
    Listed::new(
        vec![Kind::new("recodoo", "Recodoos", "bot", "Tasks that were spoken and shown")],
        vec![
            InfoKind::choice("status", "Status", "circle-dot", STATES).edit().filter().wide(165.0),
            InfoKind::text("project", "Selected Projects", "book-marked").filter().wide(130.0).about("What was selected in the menu. Auto: the AI was to find out which project it is"),
            InfoKind::text("worked", "Worked Projects", "hammer").filter().wide(130.0).about("The projects that the AI works on"),
            InfoKind::text("skipped", "Skipped Projects", "circle-slash").filter().wide(130.0).about("Something was asked for in these too, but they weren't selected. A right-click starts a recodoo for them"),
            InfoKind::new("date", "Date", "calendar", Shown::Time),
            InfoKind::new("long", "Length", "timer", Shown::Duration),
            InfoKind::text("stages", "Stages", "list-checks").wide(210.0),
            InfoKind::text("about", "What it is about", "align-left").wide(320.0),
            InfoKind::text("ai", "AIs", "cpu").wide(160.0).unseen(),
            InfoKind::new("issues", "Issues", "circle-dot", Shown::Number(String::new())).unseen(),
        ],
        &[],
    )
}

fn seeks() -> Vec<Saved> {
    vec![
        Saved::new("Recodoos", "table", ViewKind::Table, "", "status;project;worked;skipped;date;long;stages;about").sort("-date").about("All of them, the newest first"),
        Saved::new("Waiting", "clock", ViewKind::Table, "status:waits", "worked;skipped;date;long;about").sort("date").about("Those that wait for AI2, the oldest first"),
        Saved::new("By Status", "square-kanban", ViewKind::Board, "", "worked;date;long").group("status").sort("-date").about("How far each of them is"),
        Saved::new("By Project", "book-marked", ViewKind::Table, "", "status;date;long;about").group("worked").sort("-date").about("What is said about what"),
    ]
}

/// What can be done with one shows in its kind, so that the right-click menu only has what makes sense for it.
fn kind(r: &Reco) -> String {
    let more = if r.is_queued() && r.is_written() { "-queued" } else if r.has_to_file() { "-files" } else { "" };
    format!("recodoo{more}{}", if r.skipped.is_empty() { "" } else { "-skips" })
}

const WARNING: &str = "AI could end up working on projects that you didn't intend it to. You must trust the AI's judgement.";

fn item(r: &Reco) -> Item {
    let ai = r.v["ai"].as_array().into_iter().flatten().filter_map(|a| Some(format!("{} {}", metalcore::theme::pretty(a["model"].as_str()?), a["effort"].as_str().unwrap_or("")))).collect::<Vec<_>>().join(", ");
    let mut i = Item::new(&kind(r), r.folder.to_string_lossy(), &r.title, r.state.icon())
        .info("status", word(r.state))
        .info("project", json!(r.selected))
        .info("worked", json!(r.worked))
        .info("skipped", json!(r.skipped))
        .info("date", json!(utc_text(r.from)))
        .info("long", json!(r.length() as f64 / 1e6))
        .info("stages", json!(r.stages()))
        .info("about", json!(r.summary))
        .info("ai", json!(ai))
        .dim(r.state == State::Done);
    if !r.issues().is_empty() {
        i = i.info("issues", json!(r.issues().len()));
    }
    i.hue = STATES.iter().find(|s| s.0 == word(r.state)).map(|s| s.3);
    i
}

pub fn app() -> Box<dyn App> {
    let l: Shared = Rc::new(RefCell::new(list()));
    let shared = l.clone();
    Box::new(Mindoo {
        ex: Explores::new(&["explore"], move |_, shelf, pics| {
            let mut e = Explorer::new(Box::new(shared.clone()), shelf, pics);
            e.nothing = ("Nothing recorded yet".into(), "Say and show what you want, and it becomes a task that an AI carries out.".into());
            e.actions = vec![
                Action::new("start-ai2", "play", "Start AI2", "Ctrl+Enter"),
                Action::new("unqueue", "pause", "Don't start it by itself", "").only(&["recodoo-queued", "recodoo-queued-skips"]),
                Action::new("file-issues", "circle-dot", "File its issues", "").only(&["recodoo-files", "recodoo-files-skips"]),
                Action::new("split", "git-fork", "Work on skipped projects.", "").only(&["recodoo-skips", "recodoo-files-skips", "recodoo-queued-skips"]),
                Action::new("copy-name", "copy", "Copy its name for a chat", ""),
                Action::new("done", "check", "Done", ""),
                Action::new("show", "folder-search", "Show on disk", "").line(),
            ];
            e
        }),
        list: l,
        reading: None,
        read: None,
        all: vec![],
        open: BTreeMap::new(),
        last: None,
        menus: vec![],
        sure: None,
        asking: false,
        menu: Menu::default(),
        folder: PathBuf::new(),
    })
}

impl Mindoo {
    /// Looks at the folders again, now and then.
    fn look(&mut self, cx: &Cx) {
        if let Some(l) = self.reading.as_ref().and_then(|r| r.try_recv().ok()) {
            self.reading = None;
            if self.all.iter().map(|r| (&r.folder, &r.v)).ne(l.iter().map(|r| (&r.folder, &r.v))) {
                self.list.borrow_mut().set(l.iter().map(item).collect());
                self.all = l;
            }
        }
        if self.reading.is_none() && self.read.is_none_or(|t| t.elapsed().as_secs_f32() > 2.0) {
            self.read = Some(Instant::now());
            let (say, done) = channel();
            let mut folders = vec![self.folder.clone()];
            let own = PathBuf::from(&self.menu.c.folder);
            if own.is_dir() && own != self.folder {
                folders.push(own);
            }
            let w = cx.waker.clone();
            std::thread::spawn(move || {
                let mut l: Vec<Reco> = folders.iter().flat_map(|f| store::all(f)).collect();
                l.sort_by_key(|r| std::cmp::Reverse(r.from));
                let _ = say.send(l);
                w.wake();
            });
            self.reading = Some(done);
        }
    }

    fn is_on(cx: &Cx) -> bool {
        cx.call("setting", json!({"name": "suggestions"})).is_ok_and(|v| v == true)
    }

    fn turn(cx: &mut Cx, on: bool) {
        if let Err(e) = cx.call("set", json!({"name": "suggestions", "value": on})) {
            cx.toast("triangle-alert", e);
        }
    }

    /// "Selected projects are suggestions." only counts once somebody has read the warning. Umodo's settings can't ask, so it is
    /// off again until that was answered here.
    fn suggestions(&mut self, cx: &mut Cx) {
        let (on, sure) = (Self::is_on(cx), cx.own().join("suggestions-confirmed"));
        if on && !sure.exists() {
            Self::turn(cx, false);
            if !self.asking {
                self.asking = true;
                cx.open("suggestions", How::PopUp, None, json!({"at": "mouse"}));
            }
        } else if !on && sure.exists() {
            let _ = std::fs::remove_file(&sure);
        }
        self.menu.suggest(on && sure.exists());
    }

    /// The warning, and the answer to it.
    fn ask(&mut self, ui: &mut Ui, cx: &mut Cx, a: Area) {
        let t = metalcore::th(ui);
        metalcore::show::entry(ui, "triangle-alert", "Selected projects are suggestions.", t.strong(), t.c.text_strong);
        ui.add_space(4.0);
        ui.add(egui::Label::new(egui::RichText::new(format!("Warning: {WARNING}")).font(t.font()).color(t.c.text)).wrap().selectable(false));
        ui.add_space(8.0);
        let (no, yes) = metalcore::flow::ends(ui, |ui| ui.add(metalcore::Btn::new("Leave it off")).clicked(), |ui| ui.add(metalcore::Btn::new("Turn it on").icon("check").main()).clicked());
        if yes {
            let _ = std::fs::create_dir_all(cx.own());
            match std::fs::write(cx.own().join("suggestions-confirmed"), "") {
                Ok(()) => Self::turn(cx, true),
                Err(e) => cx.toast("triangle-alert", e.to_string()),
            }
        }
        if yes || no {
            cx.say(Say::Close(a));
        }
    }

    /// Has the program that records do something with one.
    fn have(&mut self, cx: &mut Cx, args: &[&str], id: &str, icon: &str, says: &str) {
        let Some(p) = daemon::program() else {
            return cx.toast("triangle-alert", "That is only there on Windows so far, with the program that records");
        };
        let all: Vec<&str> = args[..1].iter().copied().chain([id]).chain(args[1..].iter().copied()).collect();
        match daemon::quiet(&p, &all).spawn() {
            Ok(_) => cx.toast(icon, says),
            Err(e) => cx.toast("triangle-alert", e.to_string()),
        }
        self.read = None;
    }

    fn wish(&mut self, cx: &mut Cx, n: &str, id: &str) {
        match n {
            "file-issues" => self.have(cx, &["file"], id, "circle-dot", "Its issues are being filed"),
            "unqueue" => self.have(cx, &["ai2", "--unqueue"], id, "pause", "It waits until you start it"),
            // Nobody does the same twice: what was made of them already opens.
            _ => match self.all.iter().find(|r| r.folder.to_string_lossy() == id).and_then(Reco::split) {
                Some(p) => {
                    cx.open("recodoo", How::Tab, None, json!({"path": p.to_string_lossy()}));
                    cx.toast("git-fork", "The recodoo of its skipped projects is there already");
                }
                None => self.have(cx, &["split"], id, "git-fork", "Its skipped projects become a recodoo of their own, and AI2 starts on it"),
            },
        }
    }

    fn waits(&self) -> Vec<Reco> {
        self.all.iter().rev().filter(|r| r.state == State::Waits).cloned().collect()
    }

    fn section(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let waits = self.waits();
        match self.menu.show(ui, cx, &waits) {
            Some(Wish::Copy(w)) => {
                cx.copy(w);
                cx.toast("copy", "Paste it into a chat, and it takes the task over");
            }
            Some(Wish::Start(p)) => self.begin(cx, &p),
            None => {}
        }
    }

    fn begin(&mut self, cx: &mut Cx, p: &Path) {
        if let Some(r) = self.all.iter().find(|r| r.folder == p) {
            reco::start(cx, r);
            self.read = None;
        }
    }

    /// Changes one, wherever it is shown.
    fn change(&mut self, cx: &mut Cx, id: &str, f: impl FnOnce(&mut Reco, i64) -> Result<(), String>) {
        let now = cx.now().at;
        if let Some(r) = self.all.iter_mut().find(|r| r.folder.to_string_lossy() == id) {
            if let Err(e) = f(r, now) {
                cx.toast("triangle-alert", e);
            }
            self.list.borrow_mut().set(self.all.iter().map(item).collect());
        }
    }

    fn act(&mut self, cx: &mut Cx, n: &str, l: &[Item]) {
        match n {
            "start-ai2" => l.iter().for_each(|i| self.begin(cx, i.id.as_ref())),
            "copy-name" => {
                let l: Vec<String> = l.iter().filter_map(|i| Some(self.all.iter().find(|r| r.folder.to_string_lossy() == i.id)?.word())).collect();
                cx.copy(l.join("\n"));
                cx.toast("copy", "Paste it into a chat, and it takes the task over");
            }
            "done" => l.iter().for_each(|i| self.change(cx, &i.id, |r, _| r.set_done(r.state != State::Done, "Said by hand"))),
            "file-issues" | "unqueue" | "split" => l.iter().for_each(|i| self.wish(cx, n, &i.id)),
            "show" => l.iter().for_each(|i| reco::open(cx, &i.id)),
            "delete" => {
                for i in l {
                    if let Err(e) = cx.call("trash", json!({"path": i.id})) {
                        cx.toast("triangle-alert", e);
                    }
                }
                self.read = None;
            }
            _ => {}
        }
    }
}

impl App for Mindoo {
    fn manifest(&self) -> Manifest {
        let mut sections = umodo_explore::sections();
        let mut mindoo = Section::new("mindoo", "Mindoo", "mic", "Records what you say and show, and says who makes something of it");
        // There is only one microphone.
        mindoo.single = true;
        sections.extend([
            mindoo,
            Section::new("strip", "Playing", "play", "The recording, from its start to its end").bare(),
            Section::new("stages", "Stages", "list-checks", "How far it is, and who does what"),
        ]);
        let c = |name: &str, title: &str, icon: &str, keys: &[&str]| Command::new(name, title, icon, keys).group("Mindoo");
        let mut commands = vec![
            c("menu", "Show or hide the menu", "mic", &["CapsLock+Space"]).everywhere().about("The section Mindoo in a small window, wherever you are"),
            c("tidydoo", "Tidydoo: start or stop", MODES[0].2, &["CapsLock+LCtrl"]).everywhere().about("What you say, with its mistakes corrected"),
            c("markodoo", "Markodoo: start or stop", MODES[1].2, &["CapsLock+LWin"]).everywhere().about("What you say, as a text with headings and lists"),
            c("recodoo", "Recodoo: start or stop", MODES[2].2, &["CapsLock+LAlt"]).everywhere().about("What you say and show, as a task that an AI carries out"),
            c("send", "Send", "send", &["Esc+Space"]).everywhere().when("mindoo:recording").about("It is done: the AI takes over"),
            c("cancel", "Cancel", "x", &["CapsLock+Delete"]).everywhere().when("mindoo:recording").about("Throws the recording away"),
            c("ai2", "AI2 at once: on or off", "fast-forward", &["CapsLock+Insert"]).everywhere().about("Without waiting for a look at the task"),
            c("pause", "Pause or go on", "pause", &[]).everywhere().when("mindoo:recording"),
            c("play", "Play or pause", "play", &["Space", "K"]).area("recodoo"),
            c("back", "5 seconds back", "rewind", &["Left", "J"]).area("recodoo"),
            c("on", "5 seconds on", "fast-forward", &["Right", "L"]).area("recodoo"),
            c("start", "To the start", "skip-back", &["Home"]).area("recodoo"),
            c("end", "To the end", "skip-forward", &["End"]).area("recodoo"),
            c("before", "To the sentence before", "arrow-up", &["Up"]).area("recodoo"),
            c("next", "To the next sentence", "arrow-down", &["Down"]).area("recodoo"),
            c("edit", "Change the task", "pencil", &["E"]).area("recodoo").about("As long as AI2 hasn't started"),
            c("start-ai2", "Start AI2", "play", &["Ctrl+Enter"]).area("recodoo"),
            c("copy-name", "Copy its name for a chat", "copy", &["Ctrl+Shift+C"]).area("recodoo"),
        ];
        let not = ["item-new", "item-rename", "item-duplicate", "item-tags", "item-toggle", "item-copy", "item-cut", "item-paste"];
        commands.extend(umodo_explore::commands(&["explore"]).into_iter().filter(|c| !not.contains(&c.name.as_str()) && !c.name.starts_with("rate-")));
        let mut contexts = umodo_explore::contexts();
        contexts.extend([
            Context::new("mindoo:recording", "Something is being recorded, or paused", "Its value is the mode, such as recodoo"),
            Context::new("mindoo:paused", "The recording is paused", ""),
            Context::new("mindoo:menu", "The menu is in sight", ""),
            Context::new("mindoo:waiting", "Recodoos wait for AI2", "Its value is how many"),
            Context::new("mindoo:playing", "A recodoo is played back", ""),
        ]);
        Manifest {
            areas: vec![
                umodo_explore::area("explore", "Explore", "mic", "Everything that was recorded, and how far it is", &[], &["mindoo"]),
                AreaKind::new("recodoo", "Recodoo", "bot", "What one holds, and how far it is")
                    .hidden()
                    .panel(Panel::at(Edge::Right).with(Division::new(270.0, &["stages"])))
                    .panel(Panel::at(Edge::Bottom).with(Division::bar("strip"))),
                AreaKind::new("menu", "Mindoo", "mic", "The menu, in a window of its own").hidden().sized(360.0, 560.0),
                AreaKind::new("suggestions", "Selected projects are suggestions.", "triangle-alert", "What that can lead to").hidden().sized(380.0, 190.0),
            ],
            sections,
            commands,
            contexts,
            settings: vec![
                Setting::new("Recording", "ready", "Ready at once", "The program that records starts with Umodo, so that its hotkeys don't have to wait for it", SetBy::Switch, true),
                Setting::new("Recodoos", "suggestions", "Selected projects are suggestions.", "Allow AI to work on projects other than the selected ones, if you mention them in the recodoo.", SetBy::Switch, false),
            ],
            awake: true,
            tips: vec![
                "A click on a sentence of a task goes to the moment where it was said.".into(),
                "A recodoo's name in any chat makes it take the task over.".into(),
                "As long as AI2 hasn't started, the task can be changed.".into(),
            ],
            ..Manifest::new("mindoo", "Mindoo", "mic", 330.0, "What is said and shown becomes text, or a task that an AI carries out")
        }
    }

    fn start(&mut self, cx: &mut Cx) {
        let on = |with: Value| cx.call("setting", with).is_ok_and(|v| v == true);
        if daemon::can() && on(json!({"name": "ready"})) && on(json!({"app": "umodo", "name": "hotkeys-on"})) {
            daemon::send(cmd::HELLO, |e| eprintln!("the program that records: {e}"));
        }
        let of = |n: &str| cx.call("folder", json!({"of": n})).ok().and_then(|v| v.as_str().map(PathBuf::from));
        self.folder = of("recodoos").unwrap_or_else(|| cx.own().join("recodoos"));
        self.ex.shelve(of("stuff").map(|s| s.join("assets/seeks/mindoo")).as_deref(), seeks());
    }

    fn open(&mut self, cx: &mut Cx, a: Area, kind: &str, state: &Value) {
        match kind {
            "menu" => self.menus.push(a),
            "suggestions" => self.sure = Some(a),
            "recodoo" => match Open::new(state) {
                Some(o) => {
                    cx.title(a, o.r.title.clone(), "bot");
                    self.open.insert(a, o);
                }
                None => cx.toast("triangle-alert", "This recodoo is gone"),
            },
            _ => {
                self.ex.open(a, kind, state);
                if let Some(s) = state["seek"].as_str()
                    && let (Some(e), Some(s)) = (self.ex.get(a), seeks().into_iter().find(|x| x.name == s))
                {
                    e.take(&s);
                }
            }
        }
    }

    fn close(&mut self, _: &mut Cx, a: Area) {
        if let Some(mut o) = self.open.remove(&a) {
            o.keep(true);
            if o.playing.is_some() {
                o.play();
            }
        }
        self.menus.retain(|m| *m != a);
        if self.sure == Some(a) {
            (self.sure, self.asking) = (None, false);
        }
        self.ex.close(a);
    }

    fn save(&self, a: Area) -> Value {
        self.open.get(&a).map_or_else(|| self.ex.save(a), Open::state)
    }

    /// The contexts hold everywhere, whether somebody looks at Mindoo or not.
    fn beat(&mut self, cx: &mut Cx) -> Option<f64> {
        self.menu.look(cx);
        self.look(cx);
        self.suggestions(cx);
        let n = self.menu.now;
        if let Some(m) = n.mode.filter(|_| n.phase != Phase::Idle) {
            cx.context(&format!("recording/{}", MODES[m].0));
        }
        if n.phase == Phase::Paused {
            cx.context("paused");
        }
        if n.menu || !self.menus.is_empty() {
            cx.context("menu");
        }
        let w = self.all.iter().filter(|r| r.state == State::Waits).count();
        if w > 0 {
            cx.context(&format!("waiting/{w}"));
        }
        Some(if n.phase == Phase::Idle { 2.0 } else { 0.5 })
    }

    fn tick(&mut self, cx: &mut Cx) {
        if self.open.values().any(|o| o.playing.is_some()) {
            cx.context("playing");
        }
    }

    fn view(&mut self, ui: &mut Ui, cx: &mut Cx, v: &View) {
        let a = v.area;
        self.look(cx);
        ui.ctx().request_repaint_after_secs(2.1);
        if self.menus.contains(&a) || v.section() == "mindoo" {
            if v.is_main() {
                return metalcore::flow::scroll_y(ui, "mindoo", |ui| self.section(ui, cx));
            }
            return self.section(ui, cx);
        }
        if v.kind == "suggestions" {
            return self.ask(ui, cx, a);
        }
        if v.kind == "recodoo" {
            let Some(o) = self.open.get_mut(&a) else {
                return metalcore::show::nothing(ui, "triangle-alert", "It can't be opened", "Its folder is gone, or it holds no recodoo.");
            };
            if v.focus {
                self.last = Some(a);
            }
            reco::view(o, ui, cx, v, &self.ex.pictures);
            if let Some((n, id)) = o.wish.take() {
                self.wish(cx, n, &id);
            }
            return;
        }
        self.ex.view(ui, cx, v);
        // Why one waits, where the mouse is.
        if v.is_main()
            && let Some(at) = ui.ctx().pointer_hover_pos().filter(|p| ui.max_rect().contains(*p))
            && let Some(i) = self.ex.get(a).and_then(|e| e.over.clone())
            && let Some(r) = self.all.iter().find(|r| r.folder.to_string_lossy() == i.id)
            && !r.about_state().is_empty()
        {
            metalcore::pop::tip_at(ui, egui::Rect::from_center_size(at, egui::vec2(8.0, 8.0)), ("state of", &i.id), &r.about_state());
        }
        for (area, d) in self.ex.did(cx) {
            match d {
                Did::Open(i, how) => cx.open("recodoo", how, Some(area), json!({"path": i.id})),
                Did::Act(n, l) => self.act(cx, &n, &l),
                Did::Set(ids, info, to) if info == "status" => {
                    for id in ids {
                        self.change(cx, &id, |r, now| match to.as_str() {
                            Some("done") => r.set_done(true, "Said by hand"),
                            Some(s @ ("waits" | "work")) => {
                                if r.state == State::Done {
                                    r.set_done(false, "")?;
                                }
                                r.mark(if s == "waits" { "waits" } else { "taken" }, now)
                            }
                            _ => Err("Only Mindoo itself can say that".into()),
                        });
                    }
                }
                _ => {}
            }
        }
    }

    fn run(&mut self, cx: &mut Cx, r: &Run) -> bool {
        match r.command.as_str() {
            "menu" => match self.menus.first() {
                Some(a) => cx.say(Say::Close(*a)),
                // Beside the mouse, in front of whatever is used.
                None => cx.open("menu", How::PopUp, None, json!({"at": "mouse"})),
            },
            n if MODES.iter().any(|m| m.0 == n) => self.menu.start(MODES.iter().position(|m| m.0 == n).unwrap_or(RECODOO)),
            "send" => self.menu.send(cmd::SEND),
            "cancel" => self.menu.cancel(),
            "pause" => self.menu.send(cmd::PAUSE),
            "ai2" => {
                if self.menu.c.only_files() {
                    cx.toast("archive", "File only is on: the issues are filed, and nobody works on them yet");
                    return true;
                }
                self.menu.c.ai2 = !self.menu.c.ai2;
                self.menu.hand_over();
                cx.toast("fast-forward", if self.menu.c.ai2 { "AI2 starts at once" } else { "AI2 waits until you start it" });
            }
            n => {
                let at = r.area.filter(|a| self.open.contains_key(a)).or(self.last.filter(|a| self.open.contains_key(a)));
                let Some(o) = at.and_then(|a| self.open.get_mut(&a)) else { return self.ex.run(cx, r) };
                match n {
                    "play" => o.play(),
                    "back" => o.go(o.at - 5_000_000),
                    "on" => o.go(o.at + 5_000_000),
                    "start" => o.go(0),
                    "end" => o.go(i64::MAX / 4),
                    "before" => o.step(false),
                    "next" => o.step(true),
                    "edit" => {
                        o.keep(true);
                        o.edit();
                    }
                    "start-ai2" => reco::start(cx, &o.r),
                    "copy-name" => {
                        cx.copy(o.r.word());
                        cx.toast("copy", "Paste it into a chat, and it takes the task over");
                    }
                    _ => return self.ex.run(cx, r),
                }
            }
        }
        true
    }
}
