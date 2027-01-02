//! Mindoo: what is said and shown becomes text, or a task that an AI carries out.

pub mod daemon;
pub mod dictate;
pub mod menu;
pub mod reco;
pub mod store;
pub mod widget;

use crate::daemon::{MODES, Phase, RECODOO, cmd};
use crate::menu::{Menu, Wish};
use crate::reco::Open;
use crate::store::{Reco, State};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;
use umodo_formats::time::utc_text;
use umodo_formats::types::info::ViewKind;
use umodo_formats::words::pretty;
use umodo_sdk::explore::{Action, Bring, Did, Explorer, Explores, InfoKind, Item, ItemType, Saved, Shown};
use umodo_sdk::parts::{Btn, ends, scroll_y, show};
use umodo_sdk::parts::play::Played;
use umodo_sdk::run::{App, View};
use umodo_sdk::ui::Ui;
use umodo_sdk::{Area, AreaKind, Command, Context, Cx, Division, Edge, How, Manifest, Meanwhile, Note, Panel, Run, Say, Section, SetBy, Setting, While};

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
    /// Reading the folders, in the background.
    reading: Option<Receiver<Vec<Reco>>>,
    read: Option<Instant>,
    /// What is known of all of them, the newest first. None: not yet.
    all: Option<Vec<Reco>>,
    /// Goes up whenever something in them is different.
    version: u64,
    pub open: BTreeMap<Area, Open>,
    /// The one that was used last.
    last: Option<Area>,
    /// The areas that only have the section Mindoo.
    menus: Vec<Area>,
    /// The window that asks whether the selected projects are to be suggestions, and that it is on its way.
    sure: Option<Area>,
    asking: bool,
    /// They are suggestions, and somebody has read what that can lead to.
    suggest: bool,
    pub menu: Menu,
    pub widget: widget::Widget,
    /// What is dictated into a field.
    dictation: Option<dictate::Dictation>,
    /// Where recodoos are at home.
    folder: PathBuf,
    /// The program that records starts with Umodo.
    ready: bool,
    /// The hotkeys of this Umodo work in all programs. Of several that run at once, it is the one that the program belongs to.
    first: bool,
}

/// The type of things that Mindoo has. Umodo's index knows them by it: `@recodoo` finds them everywhere.
fn recodoos() -> ItemType {
    let infos = vec![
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
        InfoKind::new("to-file", "Issues to file", "scan-eye", Shown::Flag).unseen().about("Its issues, or some of them, aren't filed yet"),
        InfoKind::new("starts", "Starts by itself", "hourglass", Shown::Flag).unseen().about("AI2 starts as soon as an AI can be used again"),
        // The Explorer says it where the mouse is.
        InfoKind::text("tip", "What it waits for", "hourglass").unseen(),
    ];
    ItemType::new("recodoo", "Recodoos", "bot", "Umodo", infos)
        .about("Tasks that were spoken and shown, for an AI to carry out")
        .hue(330.0)
        .at("date", "long")
        .files()
        .actions(vec![
            Action::new("start-ai2", "play", "Start AI2", "Ctrl+Enter"),
            Action::new("unqueue", "pause", "Don't start it by itself", "").only(&["starts:*"]),
            Action::new("file-issues", "circle-dot", "File its issues", "").only(&["to-file:*"]),
            Action::new("split", "git-fork", "Work on skipped projects.", "").only(&["skipped:*"]),
            Action::new("copy-name", "copy", "Copy its name for a chat", ""),
            Action::new("done", "check", "Done", ""),
            Action::new("show", "folder-search", "Show on disk", "").line(),
        ])
        .lacks(&["rename", "duplicate", "cut", "copy", "paste"])
}

fn seeks() -> Vec<Saved> {
    vec![
        Saved::new("Recodoos", "table", ViewKind::Table, "@recodoo", "status;project;worked;skipped;date;long;stages;about").sort("-date").about("All of them, the newest first"),
        Saved::new("Waiting", "clock", ViewKind::Table, "@recodoo status:waits", "worked;skipped;date;long;about").sort("date").about("Those that wait for AI2, the oldest first"),
        Saved::new("By Status", "square-kanban", ViewKind::Board, "@recodoo", "worked;date;long").group("status").sort("-date").about("How far each of them is"),
        Saved::new("By Project", "book-marked", ViewKind::Table, "@recodoo", "status;date;long;about").group("worked").sort("-date").about("What is said about what"),
    ]
}

const WARNING: &str = "AI could end up working on projects that you didn't intend it to. You must trust the AI's judgement.";

fn item(r: &Reco) -> Item {
    let ai = r.v["ai"].as_array().into_iter().flatten().filter_map(|a| Some(format!("{} {}", pretty(a["model"].as_str()?), a["effort"].as_str().unwrap_or("")))).collect::<Vec<_>>().join(", ");
    let mut i = Item::new("recodoo", r.folder.to_string_lossy(), &r.title, r.state.icon())
        .info("status", word(r.state))
        .info("project", json!(r.selected))
        .info("worked", json!(r.worked))
        .info("skipped", json!(r.skipped))
        .info("date", json!(utc_text(r.from)))
        .info("long", json!(r.length() as f64 / 1e6))
        .info("stages", json!(r.stages()))
        .info("about", json!(r.summary))
        .info("ai", json!(ai))
        .info("tip", r.about_state())
        .dim(r.state == State::Done);
    if !r.issues().is_empty() {
        i = i.info("issues", json!(r.issues().len()));
    }
    if r.has_to_file() {
        i = i.info("to-file", true);
    }
    if r.is_queued() && r.is_written() {
        i = i.info("starts", true);
    }
    i.hue = STATES.iter().find(|s| s.0 == word(r.state)).map(|s| s.3);
    i
}

pub fn app() -> Box<dyn App> {
    Box::new(Mindoo {
        ex: Explores::new(&["explore"], seeks(), |_| Explorer::of(&["recodoo"]).nothing("Nothing recorded yet", "Say and show what you want, and it becomes a task that an AI carries out.")),
        reading: None,
        read: None,
        all: None,
        version: 0,
        open: BTreeMap::new(),
        last: None,
        menus: vec![],
        sure: None,
        asking: false,
        suggest: false,
        menu: Menu::default(),
        widget: Default::default(),
        dictation: None,
        folder: PathBuf::new(),
        ready: false,
        first: false,
    })
}

impl Mindoo {
    /// Looks at the folders again, now and then.
    fn look(&mut self, cx: &Cx) {
        if let Some(l) = self.reading.as_ref().and_then(|r| r.try_recv().ok()) {
            self.reading = None;
            let same = self.all.as_ref().is_some_and(|all| all.iter().map(|r| (&r.folder, &r.v)).eq(l.iter().map(|r| (&r.folder, &r.v))));
            if !same {
                (self.all, self.version) = (Some(l), self.version + 1);
            }
        }
        if self.reading.is_none() && self.read.is_none_or(|t| t.elapsed().as_secs_f32() > 2.0) {
            self.read = Some(Instant::now());
            let (say, done) = channel();
            let (folders, w) = (self.folders(), cx.waker.clone());
            std::thread::spawn(move || {
                let _ = say.send(store::all_of(&folders));
                w.wake();
            });
            self.reading = Some(done);
        }
    }

    /// Where recodoos are: at home, and where the program that records puts them.
    fn folders(&self) -> Vec<PathBuf> {
        let own = Some(PathBuf::from(&self.menu.c.folder)).filter(|o| *o != self.folder && o.is_dir());
        [self.folder.clone()].into_iter().chain(own).collect()
    }

    fn all(&self) -> &[Reco] {
        self.all.as_deref().unwrap_or_default()
    }

    fn turn(cx: &mut Cx, on: bool) {
        if let Err(e) = cx.call("set", json!({"name": "suggestions", "value": on})) {
            cx.toast("triangle-alert", e);
        }
    }

    /// "Selected projects are suggestions." only counts once somebody has read the warning. Umodo's settings can't ask, so it is
    /// off again until that was answered here.
    fn suggestions(&mut self, cx: &mut Cx) {
        let on = cx.call("setting", json!({"name": "suggestions"})).is_ok_and(|v| v == true);
        let sure = cx.own().join("suggestions-confirmed");
        if on && !sure.exists() {
            Self::turn(cx, false);
            if !self.asking {
                self.asking = true;
                cx.open("suggestions", How::PopUp, None, json!({"at": "mouse"}));
            }
        } else if !on && sure.exists() {
            let _ = std::fs::remove_file(&sure);
        }
        if std::mem::replace(&mut self.suggest, on && sure.exists()) != self.suggest {
            cx.beat();
        }
    }

    /// The warning, and the answer to it.
    fn ask(&mut self, ui: &mut Ui, cx: &mut Cx, a: Area) {
        ui.strong_ent("triangle-alert", "Selected projects are suggestions.");
        ui.label(format!("Warning: {WARNING}"));
        ui.add_space(8.0);
        let (no, yes) = ends(ui, |ui| ui.add(Btn::new("Leave it off")).clicked(), |ui| ui.add(Btn::new("Turn it on").icon("check").main()).clicked());
        if yes {
            let _ = std::fs::create_dir_all(cx.own());
            match std::fs::write(cx.own().join("suggestions-confirmed"), "") {
                Ok(()) => {
                    Self::turn(cx, true);
                    self.suggestions(cx);
                }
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
            _ => match self.all().iter().find(|r| r.folder.to_string_lossy() == id).and_then(Reco::split) {
                Some(p) => {
                    cx.open("recodoo", How::Tab, None, json!({"path": p.to_string_lossy()}));
                    cx.toast("git-fork", "The recodoo of its skipped projects is there already");
                }
                None => self.have(cx, &["split"], id, "git-fork", "Its skipped projects become a recodoo of their own, and AI2 starts on it"),
            },
        }
    }

    fn waits(&self) -> Vec<Reco> {
        self.all().iter().rev().filter(|r| r.state == State::Waits).cloned().collect()
    }

    fn settings(&mut self, cx: &mut Cx) {
        self.suggestions(cx);
        let on = |with: Value| cx.call("setting", with).is_ok_and(|v| v == true);
        (self.ready, self.first) = (on(json!({"name": "ready"})), on(json!({"app": "umodo", "name": "hotkeys-on"})));
    }

    /// The program that records is there from now on if it is to be, and linked with this Umodo if it can be.
    fn meet(&self) {
        if self.first && daemon::can() && (self.ready || daemon::ask(cmd::HELLO).is_some()) {
            daemon::send(cmd::HELLO, self.menu.starts(), |e| eprintln!("the program that records: {e}"));
        }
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

    /// Shows the menu beside the mouse, in front of whatever is used, or puts it away.
    fn toggle(&mut self, cx: &mut Cx) {
        match self.menus.first() {
            Some(a) => cx.say(Say::Close(*a)),
            None => cx.open("menu", How::PopUp, None, json!({"at": "mouse"})),
        }
    }

    /// What the program that records would show, and what was dictated.
    fn told(&mut self, cx: &mut Cx, all: Vec<Value>) {
        for v in all {
            let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
            match v["kind"].as_str().unwrap_or("") {
                "flash" => cx.say(Say::Note(Note { icon: "mic".into(), text: text("text"), seconds: v["seconds"].as_f64().map(|s| s as f32), ..Default::default() })),
                "corner" => cx.say(Say::Note(Note { name: "corner".into(), icon: "bot".into(), text: text("text"), corner: true, ..Default::default() })),
                "note" => {
                    let what = json!({"icon": "mic", "title": text("title"), "text": text("text"), "open": v["open"]});
                    if cx.call("remind", what).is_err() {
                        cx.toast("mic", format!("{}, {}", text("title"), text("text")));
                    }
                }
                "menu" => self.toggle(cx),
                k => {
                    if let Some(d) = &mut self.dictation {
                        d.heard(k, &text("text"));
                        cx.beat();
                    }
                }
            }
        }
    }

    /// The context for those that wait for AI2.
    fn waiting(&self) -> Option<String> {
        let n = self.all().iter().filter(|r| r.state == State::Waits).count();
        (n > 0).then(|| format!("waiting/{n}"))
    }

    fn begin(&mut self, cx: &mut Cx, p: &Path) {
        if let Some(r) = self.all().iter().find(|r| r.folder == p) {
            reco::start(cx, r);
            self.read = None;
        }
    }

    /// Changes one, wherever it is shown.
    fn change(&mut self, cx: &mut Cx, id: &str, f: impl FnOnce(&mut Reco, i64) -> Result<(), String>) {
        let now = cx.now().at;
        if let Some(r) = self.all.iter_mut().flatten().find(|r| r.folder.to_string_lossy() == id) {
            if let Err(e) = f(r, now) {
                cx.toast("triangle-alert", e);
            }
            self.version += 1;
        }
    }

    fn act(&mut self, cx: &mut Cx, n: &str, l: &[Item]) {
        match n {
            "start-ai2" => l.iter().for_each(|i| self.begin(cx, i.id.as_ref())),
            "copy-name" => {
                let l: Vec<String> = l.iter().filter_map(|i| Some(self.all().iter().find(|r| r.folder.to_string_lossy() == i.id)?.word())).collect();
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
                daemon::ask(cmd::LOOK);
            }
            _ => {}
        }
    }

    /// Somebody did something with recodoos, here or wherever else they were found.
    fn done(&mut self, cx: &mut Cx, area: Option<Area>, d: Did) {
        match d {
            Did::Open(i, how) => cx.open("recodoo", how, area, json!({"path": i.id})),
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

impl App for Mindoo {
    fn manifest(&self) -> Manifest {
        let mut mindoo = Section::new("mindoo", "Mindoo", "mic", "Records what you say and show, and says who makes something of it");
        // There is only one microphone.
        mindoo.single = true;
        let sections = vec![
            mindoo,
            Section::new("strip", "Playing", "play", "The recording, from its start to its end").bare(),
            Section::new("stages", "Stages", "list-checks", "How far it is, and who does what"),
        ];
        let c = |name: &str, title: &str, icon: &str, keys: &[&str]| Command::new(name, title, icon, keys).group("Mindoo");
        let commands = vec![
            c("menu", "Show or hide the menu", "mic", &["CapsLock+Space"]).everywhere().about("The section Mindoo in a small window, wherever you are"),
            c("tidydoo", "Tidydoo: start or stop", MODES[0].2, &["CapsLock+LCtrl"]).everywhere().about("What you say, with its mistakes corrected"),
            c("markodoo", "Markodoo: start or stop", MODES[1].2, &["CapsLock+LWin"]).everywhere().about("What you say, as a text with headings and lists"),
            c("recodoo", "Recodoo: start or stop", MODES[2].2, &["CapsLock+LAlt"]).everywhere().about("What you say and show, as a task that an AI carries out"),
            c("send", "Send", "send", &["Esc+Space"]).everywhere().when("mindoo:recording").about("It is done: the AI takes over"),
            c("cancel", "Cancel", "x", &["CapsLock+Delete"]).everywhere().when("mindoo:recording").about("Throws the recording away"),
            c("ai2", "AI2 at once: on or off", "fast-forward", &["CapsLock+Insert"]).everywhere().about("Without waiting for a look at the task"),
            c("pause", "Pause or go on", "pause", &[]).everywhere().when("mindoo:recording"),
            c("dictate", "Dictate into a field", "mic", &[]).quiet().about("For other apps: what is said goes to the field that asks for it"),
            c("play", "Play or pause", "play", &["Space", "K"]).area("recodoo"),
            c("back", "5 seconds back", "rewind", &["Left", "J"]).area("recodoo"),
            c("on", "5 seconds on", "fast-forward", &["Right", "L"]).area("recodoo"),
            c("start", "To the start", "skip-back", &["Home"]).area("recodoo"),
            c("end", "To the end", "skip-forward", &["End"]).area("recodoo"),
            c("again", "Over and over", "repeat", &["Ctrl+L"]).area("recodoo"),
            c("before", "To the sentence before", "arrow-up", &["Up"]).area("recodoo"),
            c("next", "To the next sentence", "arrow-down", &["Down"]).area("recodoo"),
            c("edit", "Change the task", "pencil", &["E"]).area("recodoo").about("As long as AI2 hasn't started"),
            c("start-ai2", "Start AI2", "play", &["Ctrl+Enter"]).area("recodoo"),
            c("copy-name", "Copy its name for a chat", "copy", &["Ctrl+Shift+C"]).area("recodoo"),
        ];
        let contexts = vec![
            Context::new("mindoo:recording", "Something is being recorded, or paused", "Its value is the mode, such as recodoo"),
            Context::new("mindoo:paused", "The recording is paused", ""),
            Context::new("mindoo:menu", "The menu is in sight", ""),
            Context::new("mindoo:waiting", "Recodoos wait for AI2", "Its value is how many"),
            Context::new("mindoo:playing", "A recodoo is played back", ""),
        ];
        Manifest {
            areas: vec![
                umodo_sdk::explore::area("explore", "Explore", "mic", "Everything that was recorded, and how far it is", &[], &["mindoo"])
                    .lacks(&["item-new", "item-rename", "item-duplicate", "item-tags", "item-toggle", "item-copy", "item-cut", "item-paste", "rate-"]),
                AreaKind::new("recodoo", "Recodoo", "bot", "What one holds, and how far it is")
                    .hidden()
                    .panel(Panel::at(Edge::Right).with(Division::new(270.0, &["stages"])))
                    .panel(Panel::at(Edge::Bottom).with(Division::bar("strip"))),
                AreaKind::new("menu", "Mindoo", "mic", "The menu, in a window of its own").hidden().sized(360.0, 560.0),
                AreaKind::new("widget", "Mindoo", "mic", "What is recorded now, above all windows").hidden(),
                AreaKind::new("suggestions", "Selected projects are suggestions.", "triangle-alert", "What that can lead to").hidden().sized(380.0, 190.0),
            ],
            sections,
            commands,
            contexts,
            types: vec![recodoos()],
            settings: vec![
                Setting::new("Recording", "ready", "Ready at once", "The program that records starts with Umodo, so that its hotkeys don't have to wait for it", SetBy::Switch, true),
                Setting::new("Recodoos", "suggestions", "Selected projects are suggestions.", "Allow AI to work on projects other than the selected ones, if you mention them in the recodoo.", SetBy::Switch, false),
            ],
            tips: vec![
                "A click on a sentence of a task goes to the moment where it was said.".into(),
                "A recodoo's name in any chat makes it take the task over.".into(),
                "As long as AI2 hasn't started, the task can be changed.".into(),
            ],
            ..Manifest::new("mindoo", "Mindoo", "mic", 330.0, "What is said and shown becomes text, or a task that an AI carries out")
        }
    }

    fn start(&mut self, cx: &mut Cx) {
        // An Umodo from before doesn't know that an app can have such a program.
        if let Ok(v) = cx.call("helper", Value::Null) {
            self.menu.umodo = Some(cx.services.clone());
            self.menu.link(v["there"] == true);
        }
        self.settings(cx);
        self.meet();
        let of = |n: &str| cx.call("folder", json!({"of": n})).ok().and_then(|v| v.as_str().map(PathBuf::from));
        self.folder = of("recodoos").unwrap_or_else(|| cx.own().join("recodoos"));
        self.widget.start(cx);
        daemon::SHOWS.store(self.widget.can(), std::sync::atomic::Ordering::Relaxed);
        let t = cx.teller.clone();
        daemon::listen(move || t.tell("told", Value::Null));
    }

    fn event(&mut self, cx: &mut Cx, name: &str, with: &Value) {
        match name {
            // Without anything in it, an older program has written down what there is, or something in it is different.
            "told" => {
                let l = with.as_array().cloned().unwrap_or_else(daemon::told);
                self.told(cx, l);
                self.menu.again();
            }
            // The program has come, or is gone.
            "helper" => self.menu.link(with["there"] == true),
            "now" => self.menu.told(with),
            "chosen" => {
                self.menu.chosen(with);
                cx.beat();
            }
            "settings" => {
                let was = self.ready;
                self.settings(cx);
                if self.ready && !was {
                    self.meet();
                }
            }
            "over-moved" => self.widget.moved(with),
            _ => {}
        }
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
            _ => drop(self.ex.open(cx, a, kind)),
        }
    }

    fn close(&mut self, _: &mut Cx, a: Area) {
        if let Some(mut o) = self.open.remove(&a) {
            o.keep(true);
        }
        self.menus.retain(|m| *m != a);
        if self.sure == Some(a) {
            (self.sure, self.asking) = (None, false);
        }
        self.ex.close(a);
    }

    fn save(&self, a: Area) -> Value {
        self.open.get(&a).map_or(Value::Null, Open::state)
    }

    /// The contexts hold everywhere, whether somebody looks at Mindoo or not. Most of them the program that records says itself,
    /// if it is linked with Umodo, and then there is nothing to be asked at intervals.
    fn beat(&mut self, cx: &mut Cx) -> Option<f64> {
        self.menu.quick = self.dictation.is_some();
        self.menu.look(cx);
        self.menu.suggest(self.suggest);
        let n = self.menu.now;
        if let Some(d) = &mut self.dictation
            && !d.goes_on(cx, &n)
        {
            self.dictation = None;
        }
        // Whoever dictates into a field sees it there.
        let on = n.phase != Phase::Idle && !n.elsewhere && self.menus.is_empty() && self.dictation.is_none();
        self.widget.show(cx, on, self.menu.is_hidden());
        if n.menu || !self.menus.is_empty() {
            cx.context("menu");
        }
        let wanted = cx.is_wanted("recodoo");
        if self.menu.linked {
            if wanted {
                self.look(cx);
            }
            return if self.dictation.is_some() || self.menu.has_news() { Some(0.5) } else { wanted.then_some(2.1) };
        }
        self.look(cx);
        if let Some(m) = n.mode.filter(|_| n.phase != Phase::Idle) {
            cx.context(&format!("recording/{}", MODES[m].0));
        }
        if n.phase == Phase::Paused {
            cx.context("paused");
        }
        if let Some(c) = self.waiting() {
            cx.context(&c);
        }
        Some(if self.dictation.is_some() { 0.07 } else if n.phase == Phase::Idle { 2.0 } else { 0.5 })
    }

    fn meanwhile(&mut self, _: &mut Cx) -> Option<Meanwhile> {
        let n = &self.menu.now;
        // An older program has to be asked how it is, and an older Umodo doesn't start it. Then the app stays.
        let old = !self.menu.linked && self.first && (n.there || self.ready && self.menu.umodo.is_none());
        Some(Meanwhile {
            busy: old || n.phase != Phase::Idle || self.dictation.is_some(),
            holds: self.waiting().filter(|_| !self.menu.linked).map(|c| While::new(c, 0, i64::MAX)).into_iter().collect(),
            helper: if self.ready { daemon::words() } else { vec![] },
            ..Default::default()
        })
    }

    fn tick(&mut self, cx: &mut Cx) {
        if self.open.values().any(|o| o.play.is_on()) {
            cx.context("playing");
        }
    }

    fn view(&mut self, ui: &mut Ui, cx: &mut Cx, v: &View) {
        let a = v.area;
        if v.kind == "widget" {
            self.menu.look(cx);
            if !self.menu.linked {
                ui.ctx().request_repaint_after_secs(if self.menu.now.phase == Phase::Recording { 0.08 } else { 0.5 });
            }
            match self.widget.view(ui, &self.menu.now) {
                Some(widget::Did::Pause) => {
                    self.menu.again();
                    self.menu.send(cmd::PAUSE);
                }
                Some(widget::Did::Menu) => self.toggle(cx),
                None => {}
            }
            return;
        }
        self.look(cx);
        ui.ctx().request_repaint_after_secs(2.1);
        if self.menus.contains(&a) || v.section() == "mindoo" {
            if v.is_main() {
                return scroll_y(ui, "mindoo", |ui| self.section(ui, cx));
            }
            return self.section(ui, cx);
        }
        if v.kind == "suggestions" {
            return self.ask(ui, cx, a);
        }
        if v.kind == "recodoo" {
            let Some(o) = self.open.get_mut(&a) else {
                return show::nothing(ui, "triangle-alert", "It can't be opened", "Its folder is gone, or it holds no recodoo.");
            };
            if v.focus {
                self.last = Some(a);
            }
            reco::view(o, ui, cx, v);
            if let Some((n, id)) = o.wish.take() {
                self.wish(cx, n, &id);
            }
            return;
        }
        self.ex.view(ui, v);
        for (area, d) in self.ex.did() {
            self.done(cx, Some(area), d);
        }
    }

    /// They are read again and again while somebody looks for them.
    fn bring(&mut self, _: &mut Cx, b: &mut Bring) {
        if let Some(l) = &self.all
            && b.is_new(self.version)
        {
            b.set(l.iter().map(item).collect());
        }
    }

    fn did(&mut self, cx: &mut Cx, what: Did) {
        // It may have been started for this.
        if self.all.is_none() {
            self.menu.look(cx);
            (self.all, self.version) = (Some(store::all_of(&self.folders())), self.version + 1);
        }
        self.done(cx, None, what);
    }

    fn run(&mut self, cx: &mut Cx, r: &Run) -> bool {
        match r.command.as_str() {
            "menu" => self.toggle(cx),
            "dictate" => match r.args.text("do") {
                "send" => self.menu.send(cmd::SEND),
                "cancel" => self.menu.cancel(),
                _ => {
                    self.dictation = Some(dictate::Dictation::new(r.args.get("for").clone()));
                    self.menu.again();
                    self.menu.send(cmd::DICTATE);
                }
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
                let Some(o) = at.and_then(|a| self.open.get_mut(&a)) else { return false };
                match n {
                    "play" => o.toggle(),
                    "back" => o.by(-5.0),
                    "on" => o.by(5.0),
                    "start" => o.play.go(0.0),
                    "end" => o.play.go(f64::MAX),
                    "again" => o.play.did(Played::Again(!o.play.now().again)),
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
                    _ => return false,
                }
            }
        }
        true
    }
}
