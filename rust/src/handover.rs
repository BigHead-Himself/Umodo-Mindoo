//! A finished recodoo on its way to the chat that carries it out (AI2).
//!
//! `mindoo:ai2` in its `_.recodoo` says how far that is: "waits" (AI1 is done, and the menu's "AI2 at once" button was
//! off), "review" (the user reads its issues before they are filed), "later" (its issues are filed, and nobody is to work on
//! them yet), "queued" (no account has usage left: it starts when there is some again, `mindoo:starts-at`), "no-access" (no
//! account can be reached: it starts when one can), "started" (Mindoo opened AI2's chat on it: by itself, by start-ai2.cmd or from
//! the menu) or "taken" (another chat took it over); `mindoo:ai2-since`: since when. Without them it never waited: one AI did both, or it is from before.
//!
//! No chat has to be started for it: any chat can be AI2. `recodoo-<the folder's name>` goes to the clipboard, and a chat
//! that gets it (or is told in plain words which recodoo to do) runs `mindoo recodoo <which>` (the skill in
//! skills\recodoo), which prints what scripts\ai2.ps1 tells a new chat, and marks the recodoo as taken.
//!
//! mindoo recodoo                 the recodoos that wait for AI2
//! mindoo recodoo <which>         takes one over: recodoo-<PROJECT>__<name>, its folder, its number, "last", or words of
//!                                its name or title (exit 1: none is like that; 3: several are, none is taken)

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::{config, files, util, win};

pub const WAITS: &str = "waits";
pub const REVIEW: &str = "review";
pub const LATER: &str = "later";
pub const QUEUED: &str = "queued";
pub const NO_ACCESS: &str = "no-access";
pub const STARTED: &str = "started";
pub const TAKEN: &str = "taken";

/// What to paste into a chat for the recodoo in this folder: recodoo-UMOD-Core__tiling-demo.
pub fn name(folder: &Path) -> String {
    format!("recodoo-{}", win::file_name(folder))
}

pub fn mark(folder: &Path, state: &str) -> bool {
    let Some(mut m) = files::recodoo(folder) else { return false };
    m["ai2"] = state.into();
    m["ai2_since"] = files::now();
    if let Some(m) = m.as_object_mut() {
        m.remove("starts_at");
    }
    let ok = files::set_recodoo(folder, &m).is_ok();
    if ok && !cfg!(test) {
        // The daemon, which is mostly another process, looks at them again.
        let class = if win::file_name(&config::state()) == "state-test" { "S2T_Daemon_Test" } else { "S2T_Daemon" };
        win::post(win::find_window(class), crate::controller::WM_CMD, LOOK, 0);
    }
    ok
}

/// The command on the daemon's window that reads again which recodoos wait.
pub const LOOK: usize = 38;

// --- the ones that wait -----------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Waiting {
    pub folder: PathBuf,
    pub number: u64,
    pub project: String,
    pub name: String,
    pub title: String,
    pub summary: String,
    /// Seconds since 1970.
    pub created: f64,
}

fn base() -> PathBuf {
    PathBuf::from(config::setting_folder("recodoo/folder"))
}

/// The recodoo folders, `<PROJECT>__<name>`.
fn folders(base: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(base) else { return vec![] };
    rd.flatten().map(|e| e.path()).filter(|p| win::file_name(p).contains("__") && p.is_dir()).collect()
}

/// Those that wait for AI2, the newest first.
pub fn scan(base: &Path) -> Vec<Waiting> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let mut all: Vec<Waiting> = folders(base)
        .into_iter()
        .filter_map(|folder| {
            // Somebody can also have said by hand, in Umodo, that it is done.
            let m = files::recodoo(&folder).filter(|m| m["ai2"] == WAITS && m["=done"].as_array().is_none_or(|l| l.is_empty()))?;
            let own = win::file_name(&folder);
            let (project, name) = own.split_once("__")?;
            Some(Waiting {
                number: m["recodoo"].as_u64().unwrap_or(0),
                project: project.into(),
                name: name.into(),
                title: text(&m["title"]),
                summary: text(&m["summary"]),
                created: m["created"].as_f64().unwrap_or(0.0),
                folder,
            })
        })
        .collect();
    all.sort_by_key(|w| std::cmp::Reverse(w.number));
    all
}

static LIST: Mutex<(Option<Instant>, Vec<Waiting>)> = Mutex::new((None, Vec::new()));
static BUSY: AtomicBool = AtomicBool::new(false);
/// Started from the menu just now: their files say so only once AI2's tab is open.
static LAUNCHED: Mutex<Vec<(PathBuf, Instant)>> = Mutex::new(Vec::new());
/// Longer than AI2's launcher waits for the keyboard to rest (ai2.rs): one that didn't start is in the list again after it.
const LAUNCH: Duration = Duration::from_secs(150);

/// Folders with recodoos besides the one of the settings: those of the Umodos that this program is linked with.
static ALSO: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Recodoos can lie there too.
pub fn also(folder: &Path) {
    let mut l = ALSO.lock().unwrap();
    if folder != base() && !l.iter().any(|f| f == folder) {
        l.push(folder.into());
        drop(l);
        refresh(Duration::ZERO);
    }
}

/// Reads the list again in the background, when it is older than this.
pub fn refresh(older: Duration) {
    /// Something is different since it was begun to be read.
    static MORE: AtomicBool = AtomicBool::new(false);
    // Tests leave alone what there really is.
    if cfg!(test) || LIST.lock().unwrap().0.is_some_and(|t| t.elapsed() < older) {
        return;
    }
    if older.is_zero() {
        MORE.store(true, Ordering::SeqCst);
    }
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        MORE.store(false, Ordering::SeqCst);
        let mut list = scan(&base());
        let also = ALSO.lock().unwrap().clone();
        if !also.is_empty() {
            list.extend(also.iter().flat_map(|f| scan(f)));
            list.sort_by_key(|w| std::cmp::Reverse(w.number));
        }
        *LIST.lock().unwrap() = (Some(Instant::now()), list);
        BUSY.store(false, Ordering::SeqCst);
        if MORE.swap(false, Ordering::SeqCst) {
            refresh(Duration::ZERO);
        }
    });
}

fn those<T>(f: impl FnOnce(&mut dyn Iterator<Item = &Waiting>) -> T) -> T {
    let mut launched = LAUNCHED.lock().unwrap();
    launched.retain(|l| l.1.elapsed() < LAUNCH);
    f(&mut LIST.lock().unwrap().1.iter().filter(|w| launched.iter().all(|l| l.0 != w.folder)))
}

/// The list as it was read last.
pub fn waiting() -> Vec<Waiting> {
    those(|l| l.cloned().collect())
}

/// How many there are in it for somebody who keeps some there: not those of others.
pub fn count(home: Option<&Path>) -> usize {
    let others: Vec<PathBuf> = ALSO.lock().unwrap().iter().filter(|f| Some(&***f) != home).cloned().collect();
    those(|l| l.filter(|w| !others.iter().any(|o| w.folder.starts_with(o))).count())
}

/// AI2 on one of them, as start-ai2.cmd does it.
pub fn run(folder: &Path) -> bool {
    let mut c = Command::new(std::env::current_exe().unwrap_or_else(|_| "mindoo.exe".into()));
    c.arg("ai2").arg(folder).arg("--menu").env("S2T_STATE", config::state());
    let ok = win::spawn(&mut c, false).is_ok();
    if ok {
        LAUNCHED.lock().unwrap().push((folder.into(), Instant::now()));
    }
    ok
}

// --- another chat takes one over --------------------------------------------------------------------------------------

/// The task's file. A recodoo from before Umodo's file formats has only that.
fn task(folder: &Path, meta: &Value) -> Option<PathBuf> {
    if let Some(f) = meta["file"].as_str() {
        return Some(folder.join(f));
    }
    let mut all: Vec<PathBuf> = std::fs::read_dir(folder).ok()?.flatten().map(|e| e.path()).filter(|p| number(&win::file_name(p)).is_some()).collect();
    all.sort();
    all.pop()
}

/// 12 for recodoo-00012.md.
fn number(file: &str) -> Option<u64> {
    file.strip_prefix("recodoo-")?.strip_suffix(".md")?.parse().ok()
}

/// The recodoos that `which` can mean: one, none, or several that are like it.
fn find(base: &Path, which: &str) -> Vec<PathBuf> {
    let which = which.trim().trim_matches(['"', '\'', '`']).trim_end_matches(['\\', '/']);
    let path = Path::new(which);
    if path.is_absolute() {
        return if path.is_dir() { vec![path.into()] } else { vec![] };
    }
    let w = which.to_lowercase();
    let w = w.strip_prefix("recodoo").map(|r| r.trim_start_matches(['-', ' ', '#'])).unwrap_or(&w);
    let all = folders(base);
    let named = |f: fn(&str) -> &str| all.iter().filter(|p| f(&win::file_name(p).to_lowercase()) == w).cloned().collect::<Vec<_>>();
    for exact in [named(|n| n), named(|n| n.split_once("__").map_or(n, |x| x.1))] {
        if exact.len() == 1 {
            return exact;
        }
    }
    let known: Vec<(PathBuf, Value, Option<u64>)> = all
        .into_iter()
        .map(|p| {
            let m = files::recodoo(&p).unwrap_or_default();
            let n = task(&p, &m).and_then(|t| number(&win::file_name(&t)));
            (p, m, n)
        })
        .collect();
    if w == "last" || w == "latest" {
        return known.into_iter().max_by_key(|k| k.2).map(|k| k.0).into_iter().collect();
    }
    if let Ok(n) = w.trim_start_matches('#').trim_end_matches(".md").parse::<u64>() {
        return known.into_iter().filter(|k| k.2 == Some(n)).map(|k| k.0).collect();
    }
    let words: Vec<&str> = w.split(|c: char| !c.is_alphanumeric()).filter(|x| !x.is_empty()).collect();
    let like = |k: &&(PathBuf, Value, Option<u64>)| {
        let of = format!("{} {}", win::file_name(&k.0), k.1["title"].as_str().unwrap_or_default()).to_lowercase();
        !words.is_empty() && words.iter().all(|x| of.contains(x))
    };
    let found: Vec<_> = known.iter().filter(like).collect();
    // Several, but only one of them waits: that one is meant.
    let wait: Vec<_> = found.iter().filter(|k| k.1["ai2"] == WAITS).collect();
    if wait.len() == 1 { vec![wait[0].0.clone()] } else { found.into_iter().map(|k| k.0.clone()).collect() }
}

/// What the chat that carries it out has to know beside the task itself (as scripts\ai2.ps1 tells a new chat).
fn told(folder: &Path) -> Option<String> {
    let m = files::recodoo(folder).unwrap_or_default();
    let mut out = String::new();
    let mut say = |k: &str, v: &str| {
        if !v.is_empty() {
            out.push_str(&format!("{k}: {v}\n"));
        }
    };
    let text = |k: &str| m[k].as_str().unwrap_or_default();
    say("task", &task(folder, &m)?.display().to_string());
    say("title", text("title"));
    let shots = folder.join("screenshots");
    if shots.is_dir() {
        say("screenshots", &shots.display().to_string());
    }
    say("raw", text("raw"));
    let projects = config::texts(&m["projects"]);
    if projects.len() > 1 {
        say("projects", &projects.join(", "));
    }
    say("work-folder", text("cwd"));
    for c in config::texts(&m["commands"]) {
        say("command", &c);
    }
    say("last-words", text("chat_words"));
    if [STARTED, TAKEN].contains(&text("ai2")) {
        say("already", &format!("{} {}", text("ai2"), text("ai2_since")));
    }
    Some(out)
}

pub fn main(args: &[String]) -> i32 {
    use std::io::Write;
    let say = |t: &str| {
        let _ = writeln!(std::io::stdout(), "{}", t.trim_end());
    };
    let base = base();
    let line = |w: &Waiting| format!("{}\trecodoo {:05}\t{}", name(&w.folder), w.number, w.title);
    let list = || scan(&base).iter().map(line).collect::<Vec<_>>().join("\n");
    let which = args.join(" ");
    if which.trim().is_empty() {
        let l = list();
        say(if l.is_empty() { "no recodoo waits for AI2" } else { &l });
        return 0;
    }
    let found = find(&base, &which);
    match found.as_slice() {
        [one] => {
            let Some(text) = told(one) else {
                say(&format!("error: no recodoo in {}", one.display()));
                return 1;
            };
            mark(one, TAKEN);
            util::log_to("ai2.log", &format!("{} taken over by a chat", name(one)));
            say(&text);
            0
        }
        [] => {
            say(&format!("error: no recodoo like \"{which}\" in {}\nwaiting for AI2:\n{}", base.display(), list()));
            1
        }
        many => {
            say(&format!("several recodoos are like \"{which}\", none was taken:\n{}", many.iter().map(|p| name(p)).collect::<Vec<_>>().join("\n")));
            3
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_recodoo_waits_until_a_chat_has_it() {
        let base = std::env::temp_dir().join(format!("mindoo-handover-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let make = |folder: &str, n: u64, title: &str| {
            let dir = base.join(folder);
            std::fs::create_dir_all(&dir).unwrap();
            let file = format!("recodoo-{n:05}.md");
            std::fs::write(dir.join(&file), "# x").unwrap();
            let m = json!({"recodoo": n, "file": file, "title": title, "cwd": "C:\\Work", "raw": "O:\\raw\\x", "projects": ["CORE", "META"], "targets": [{"project": "CORE", "branch": ""}, {"project": "META", "branch": ""}], "commands": ["/plan"], "chat_words": "bye", "created": 1798276900.5});
            files::set_recodoo(&dir, &m).unwrap();
            dir
        };
        let (a, b, c) = (make("CORE_META__round-corners", 3, "Rounder corners"), make("CORE__round-corners-2", 4, "Corners, again"), make("META__notes", 11, "Notes"));
        // One from before Umodo's formats, and a folder that is no recodoo.
        let old = base.join("CORE__old-one");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("recodoo-00001.md"), "# old").unwrap();
        std::fs::create_dir_all(base.join("raw")).unwrap();

        assert!(scan(&base).is_empty(), "none waits before AI1 is done with it");
        assert!(mark(&a, WAITS) && mark(&c, WAITS) && !mark(&old, WAITS));
        let w = scan(&base);
        assert_eq!(w.iter().map(|w| (w.number, w.project.as_str(), w.name.as_str())).collect::<Vec<_>>(), [(11, "META", "notes"), (3, "CORE_META", "round-corners")]);
        assert_eq!((name(&a).as_str(), w[1].title.as_str(), w[1].created), ("recodoo-CORE_META__round-corners", "Rounder corners", 1798276900.5));

        for (which, is) in [
            ("recodoo-CORE_META__round-corners", vec![&a]),
            ("`recodoo-core__round-corners-2`", vec![&b]),
            ("round-corners", vec![&a]),
            ("recodoo 11", vec![&c]),
            ("recodoo-00004", vec![&b]),
            ("#3", vec![&a]),
            ("last", vec![&c]),
            ("the corners", vec![]),
            ("corners again", vec![&b]),
            ("corners", vec![&a]), // two are like that, one of them waits
            ("recodoo-CORE__old-one", vec![&old]),
            ("", vec![]),
        ] {
            assert_eq!(find(&base, which).iter().collect::<Vec<_>>(), is, "{which}");
        }
        assert_eq!(find(&base, &b.display().to_string()), [b.clone()]);

        let t = told(&a).unwrap();
        assert_eq!(t, format!("task: {}\ntitle: Rounder corners\nraw: O:\\raw\\x\nprojects: CORE, META\nwork-folder: C:\\Work\ncommand: /plan\nlast-words: bye\n", a.join("recodoo-00003.md").display()));
        assert_eq!(told(&old).unwrap(), format!("task: {}\n", old.join("recodoo-00001.md").display()));
        assert!(mark(&a, TAKEN) && told(&a).unwrap().contains("\nalready: taken 20"));
        assert_eq!(scan(&base).len(), 1);
        // Said to be done in Umodo, without an AI2.
        let text = std::fs::read_to_string(c.join("_.recodoo")).unwrap();
        std::fs::write(c.join("_.recodoo"), text.replacen('{', "{\"done\": [{\"about\": \"Said by hand\"}],", 1)).unwrap();
        assert!(files::recodoo(&c).unwrap()["ai2"] == WAITS && scan(&base).is_empty());
        mark(&c, STARTED);
        assert_eq!(find(&base, "corners").len(), 2, "none of them waits any more");
        std::fs::remove_dir_all(&base).unwrap();
    }
}
