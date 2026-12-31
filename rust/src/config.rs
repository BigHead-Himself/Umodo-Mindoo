//! Paths and settings.
//!
//! The settings are a file in Umodo's format for them (`settings/1`), outside Mindoo's folder so that sharing Mindoo
//! never shares them: `%APPDATA%\Mindoo\settings.json`. It holds what somebody wants otherwise than it comes, and what
//! is only theirs: their projects, trigger words and repositories. How everything comes is in `settings.json` beside this
//! file, and SETTINGS.md says what each setting is for.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

use serde_json::{Map, Value};
use umodo_formats::address::Address;

use crate::{files, util};

/// Where Mindoo is installed (prompts, the chats' mod and settings, state\): `MINDOO_ROOT`, else the folder above the
/// exe's `bin\` when it holds the prompts (the installed exe), else `%LOCALAPPDATA%\Umodo\Mindoo` (a build in the
/// repository's target\ uses the installed files).
pub fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        if let Some(r) = std::env::var_os("MINDOO_ROOT").filter(|r| !r.is_empty()) {
            return PathBuf::from(r);
        }
        if cfg!(test) {
            // The prompts of the repository, not the installed ones.
            return Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap_or(Path::new("")).into();
        }
        let installed = std::env::current_exe().ok().and_then(|exe| {
            let bin = exe.parent()?;
            let root = bin.parent()?;
            (bin.file_name()?.eq_ignore_ascii_case("bin") && root.join(r"prompts\recodoo-ai1.md").is_file()).then(|| root.to_path_buf())
        });
        installed.unwrap_or_else(default_root)
    })
}

/// `%LOCALAPPDATA%\Umodo\Mindoo`: where install.ps1 puts Mindoo.
pub fn default_root() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(r"AppData\Local"))
        .join(r"Umodo\Mindoo")
}

/// Where Mindoo keeps what it writes itself (state\, out\), and where its hidden chats work: where it is installed. One that
/// came with Umodo's app is in the folder of a package, which the next version replaces, so it keeps them in
/// `%LOCALAPPDATA%\Umodo\Mindoo`: they are there in every version, together with those of a Mindoo that is installed on its own.
pub fn keeps() -> PathBuf {
    if is_packed(root()) { default_root() } else { root().to_path_buf() }
}

/// Whether this folder of Mindoo is beside Umodo's app, in its package.
fn is_packed(root: &Path) -> bool {
    root.parent().is_some_and(|p| p.join("umodo-mindoo.exe").is_file())
}

static TEST: OnceLock<bool> = OnceLock::new();

/// `--test`: a second instance beside the real one (its own window class, mutex and state folder).
pub fn set_test(on: bool) {
    let _ = TEST.set(on);
}

pub fn test() -> bool {
    *TEST.get().unwrap_or(&false)
}

/// The chats' state files and the logs (`state-test` in a test instance).
pub fn state() -> PathBuf {
    if let Some(s) = std::env::var_os("S2T_STATE") {
        return PathBuf::from(s);
    }
    if cfg!(test) {
        return std::env::temp_dir().join(format!("mindoo-state-{}", std::process::id()));
    }
    keeps().join(if test() { "state-test" } else { "state" })
}

/// Results of the chats, picked up by the delivery.
pub fn out() -> PathBuf {
    keeps().join(if test() { "out-test" } else { "out" })
}

/// The chats' `--settings`: how they come, with the folder where the mod is now. A package is laid out in one folder and then
/// copied into others, so what was written into the file at first may lead nowhere.
pub fn chat_settings() -> PathBuf {
    let comes = root().join("settings.json");
    let Some(mut v) = util::read_json(&comes) else { return comes };
    v["env"]["CLAUDE_CODE_PLUGIN_DIRS"] = root().join("mod").to_string_lossy().into();
    let to = state().join("chat-settings.json");
    match std::fs::write(&to, v.to_string()) {
        Ok(()) => to,
        Err(_) => comes,
    }
}

pub fn prompts() -> PathBuf {
    root().join("prompts")
}

pub fn python_dir() -> PathBuf {
    root().join("python")
}

/// The PowerShell script AI2's tab runs (the chat: account, model, effort, name, prompt).
pub fn ai2_ps1() -> PathBuf {
    root().join(r"scripts\ai2.ps1")
}

/// The PowerShell script the single-stage AI1's tab runs (Dual Stage off: AI1 files the recodoo, then carries it out).
pub fn ai1_ps1() -> PathBuf {
    root().join(r"scripts\ai1.ps1")
}

pub const PYTHON: &str = r"C:\Anaconda\envs\py312\python.exe";
pub const FFMPEG: &str = r"F:\SOFTWARE\FFMPEG\bin\ffmpeg.exe";
pub const FFPROBE: &str = r"F:\SOFTWARE\FFMPEG\bin\ffprobe.exe";

pub fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Users\Anon"))
}

/// The two Claude Code accounts: c (~\.claude-c) and b (~\.claude-b).
pub fn account_dir(account: &str) -> PathBuf {
    home().join(format!(".claude-{account}"))
}

pub fn memory_dir() -> PathBuf {
    home().join(r".claude-c\projects\C--Users-Anon\memory")
}

pub fn misspellings() -> PathBuf {
    memory_dir().join("voice-transcription-misspellings.md")
}

pub fn adhoc() -> PathBuf {
    PathBuf::from(r"C:\WORKSPACE\N-ALL\.obsidian\plugins\adhoc")
}

pub fn claude_exe() -> PathBuf {
    if let Some(p) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&p) {
            let c = dir.join("claude.exe");
            if c.is_file() {
                return c;
            }
        }
    }
    home().join(r".local\bin\claude.exe")
}

type Keys = Map<String, Value>;

/// Every setting, as it comes.
fn defaults() -> &'static Keys {
    static ALL: OnceLock<Keys> = OnceLock::new();
    ALL.get_or_init(|| match serde_json::from_str::<Value>(include_str!("settings.json")).map(|mut v| v["set"].take()) {
        Ok(Value::Object(m)) => m,
        _ => unreachable!("settings.json is built in"),
    })
}

/// The user's own settings (`MINDOO_SETTINGS`: another file).
pub fn settings_file() -> PathBuf {
    if let Some(p) = std::env::var_os("MINDOO_SETTINGS") {
        return PathBuf::from(p);
    }
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| home().join(r"AppData\Roaming")).join(r"Mindoo\settings.json")
}

/// What they say about one setting. The file is read again once it has changed; while it can't be read, what it said
/// before still holds.
fn own(name: &str) -> Option<Value> {
    static LAST: Mutex<Option<(PathBuf, Option<SystemTime>, Keys)>> = Mutex::new(None);
    let path = settings_file();
    let changed = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.as_ref().is_none_or(|(p, t, _)| *p != path || *t != changed) {
        let before = last.take().filter(|l| l.0 == path).map(|l| l.2).unwrap_or_default();
        let now = match changed.map(|_| files::settings(&path)) {
            None => Keys::new(),
            Some(Ok(now)) => now,
            Some(Err(why)) => {
                util::log(&format!("{} can't be read, the settings stay as they were: {why}", path.display()));
                before
            }
        };
        *last = Some((path, changed, now));
    }
    last.as_ref()?.2.get(name).filter(|v| !v.is_null()).cloned()
}

/// A setting: the environment variable MINDOO_SET_<ITS NAME> (for tests: MINDOO_SET_RECODOO_CHAT_START), else what the
/// user's file says, else how it comes.
fn value(name: &str) -> Value {
    if let Ok(v) = std::env::var(format!("MINDOO_SET_{}", name.to_uppercase().replace(['/', '-'], "_"))) {
        return v.into();
    }
    own(name).unwrap_or_else(|| defaults().get(name).cloned().unwrap_or_default())
}

/// A setting as text ("" if there is nothing).
pub fn setting(name: &str) -> String {
    match value(name) {
        Value::String(s) => s.trim().to_string(),
        Value::Null => String::new(),
        v => v.to_string(),
    }
}

pub fn setting_num(name: &str) -> f64 {
    let num = |v: &Value| v.as_f64().or_else(|| v.as_str()?.trim().parse().ok());
    num(&value(name)).or_else(|| num(defaults().get(name)?)).unwrap_or(0.0)
}

pub fn setting_on(name: &str) -> bool {
    match value(name) {
        Value::Bool(b) => b,
        Value::String(s) => matches!(s.trim().to_ascii_lowercase().as_str(), "on" | "yes" | "true" | "1"),
        _ => false,
    }
}

/// A setting that is a list of texts, or a text with commas.
pub fn setting_list(name: &str) -> Vec<String> {
    texts(&value(name))
}

pub fn texts(v: &Value) -> Vec<String> {
    let all: Vec<&str> = match v {
        Value::Array(l) => l.iter().filter_map(|x| x.as_str()).collect(),
        Value::String(s) => s.split(',').collect(),
        _ => vec![],
    };
    all.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// A setting that is a list of things: `projects`, `triggers`, `repositories`. `called`: the key that says which one it
/// is; without it, a thing is left out.
pub fn setting_things(name: &str, called: &str) -> Vec<Value> {
    let Value::Array(l) = value(name) else { return vec![] };
    l.into_iter().filter(|x| x[called].as_str().is_some_and(|s| !s.trim().is_empty())).collect()
}

/// A setting that is a folder, as Windows writes it: `O:/Mindoos`, or in the user's own folder `home:/raw`.
pub fn setting_folder(name: &str) -> String {
    folder(&setting(name))
}

pub fn folder(address: &str) -> String {
    let places = |p: &str| (p == "home").then(home);
    let at = if address.trim().is_empty() { None } else { Address::read(address).path(&home(), &places) };
    at.map(|p| p.display().to_string()).unwrap_or_default()
}

/// Where the chat that carries a recodoo out (AI2) starts, for `work`, the folder AI1 named: there, or with
/// `recodoo/chat-start` "default-folder" always in `recodoo/default-folder`, so that every recodoo chat is in /resume from
/// that one folder (its prompt then names the folder to work in, scripts\ai2.ps1).
pub fn chat_start_dir(work: &str) -> String {
    if setting("recodoo/chat-start").eq_ignore_ascii_case("default-folder") {
        let d = setting_folder("recodoo/default-folder");
        if Path::new(&d).is_dir() {
            return d;
        }
    }
    work.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In a process of its own, whose settings are `text` in a file in `dir`.
    fn alone(test: &str, dir: &Path, text: &str) {
        std::fs::create_dir_all(dir).unwrap();
        let file = dir.join("settings.json");
        std::fs::write(&file, text).unwrap();
        let mut c = std::process::Command::new(std::env::current_exe().unwrap());
        c.args([test, "--exact", "--nocapture"]).env("MINDOO_TEST_ALONE", dir).env("MINDOO_SETTINGS", &file).env("S2T_STATE", dir);
        // The test beside this one sets these while it runs.
        for name in ["MINDOO_SET_RECODOO_DEFAULT_FOLDER", "MINDOO_SET_RECODOO_CHAT_START"] {
            c.env_remove(name);
        }
        let out = c.output().unwrap();
        assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    fn chat_start_dir_follows_the_setting() {
        let work = r"C:\nowhere\project";
        let home = std::env::temp_dir().display().to_string();
        let home = home.trim_end_matches('\\');
        // SAFETY: only this test reads these two settings.
        let set = |name: &str, v: &str| unsafe { std::env::set_var(name, v) };
        set("MINDOO_SET_RECODOO_DEFAULT_FOLDER", home);
        set("MINDOO_SET_RECODOO_CHAT_START", "project");
        assert_eq!(chat_start_dir(work), work);
        set("MINDOO_SET_RECODOO_CHAT_START", "default-folder");
        assert_eq!(chat_start_dir(work), home);
        // A default folder that isn't there.
        set("MINDOO_SET_RECODOO_DEFAULT_FOLDER", "C:/nowhere/home");
        assert_eq!(chat_start_dir(work), work);
        for name in ["MINDOO_SET_RECODOO_DEFAULT_FOLDER", "MINDOO_SET_RECODOO_CHAT_START"] {
            unsafe { std::env::remove_var(name) };
        }
    }

    /// The mod is found wherever Mindoo has been copied to, and one in a package keeps its files outside of it.
    #[test]
    fn a_copied_package_finds_its_mod() {
        std::fs::create_dir_all(state()).unwrap();
        let v = util::read_json(&chat_settings()).unwrap();
        assert!(Path::new(v["env"]["CLAUDE_CODE_PLUGIN_DIRS"].as_str().unwrap()).join("hooks").is_dir(), "{v}");
        assert_eq!(v["voice"]["autoSubmit"], true);
        let package = std::env::temp_dir().join(format!("mindoo-packed-{}", std::process::id()));
        let root = package.join("mindoo");
        std::fs::create_dir_all(&root).unwrap();
        assert!(!is_packed(&root));
        std::fs::write(package.join("umodo-mindoo.exe"), "").unwrap();
        assert!(is_packed(&root));
        std::fs::remove_dir_all(package).unwrap();
    }

    #[test]
    fn a_file_of_settings() {
        let Some(dir) = std::env::var_os("MINDOO_TEST_ALONE").map(PathBuf::from) else {
            let dir = std::env::temp_dir().join(format!("mindoo-settings-{}", std::process::id()));
            // As people write: a comment, a comma too many, and what isn't written comes as it comes.
            alone(
                "config::tests::a_file_of_settings",
                &dir,
                r#"{"umodo": "settings/1", "of": "mindoo", "set": {
                    "recodoo/fps": 15, "recodoo/whisper-align": true, "github/label": "", "recodoo/folder": "home:/Recodoos", "menu/models": ["opus", "fable"],
                    "recodoo/whisper-timeout-minutes": "90", // as text
                    "projects": [{"project": "CORE", "about": "The core."}, {"about": "Without a name."}, {"project": "META"}],
                }}"#,
            );
            std::fs::remove_dir_all(&dir).unwrap();
            return;
        };
        let look = || (setting("recodoo/fps"), setting_num("recodoo/whisper-timeout-minutes"), setting_on("recodoo/whisper-align"), setting("github/label"), setting_list("menu/models"));
        let first = look();
        assert_eq!(first, ("15".into(), 90.0, true, String::new(), vec!["opus".to_string(), "fable".into()]));
        assert_eq!(setting_folder("recodoo/folder"), home().join("Recodoos").display().to_string());
        assert_eq!(setting_folder("recodoo/default-folder"), home().display().to_string());
        assert_eq!((setting("recodoo/ai1-model"), setting_num("chats/ready"), setting_list("selection/skip")), ("opus".into(), 1.0, vec!["blender.exe".to_string()]));
        let names: Vec<Value> = setting_things("projects", "project").into_iter().map(|p| p["project"].clone()).collect();
        assert_eq!(names, ["CORE", "META"]);
        // Something is wrong in it: a sign that is missing is guessed, and what can't be read at all leaves everything as it
        // was before. Then half of it is written, then the rest, and then it is gone.
        let (file, later) = (dir.join("settings.json"), |s| SystemTime::now() + std::time::Duration::from_secs(s));
        let write = |text: &str, at| {
            std::fs::write(&file, text).unwrap();
            std::fs::File::options().write(true).open(&file).unwrap().set_modified(at).unwrap();
        };
        let log = || std::fs::read_to_string(dir.join("daemon.log")).unwrap();
        write("recodoo/fps is 30", later(5));
        assert_eq!(look(), first);
        assert!(log().contains("can't be read"));
        write("{\"umodo\": \"settings/1\", \"of\": \"mindoo\", \"set\": {\"recodoo/fps\" 25}}", later(10));
        assert_eq!((setting("recodoo/fps"), setting("github/label")), ("25".into(), "from-recodoo".into()));
        assert!(log().contains("settings.json, line 1: "), "{}", log());
        write("{\"umodo\": \"settings/1\", \"of\": \"mindoo\", \"set\": {\"recodoo/fps\": 2", later(15));
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(90));
                write("{\"umodo\": \"settings/1\", \"of\": \"mindoo\", \"set\": {\"recodoo/fps\": 20}}", later(20));
            });
            assert_eq!(setting("recodoo/fps"), "20");
        });
        std::fs::remove_file(&file).unwrap();
        assert_eq!(setting("recodoo/fps"), "10");
    }

    /// The table in SETTINGS.md has every setting with how it comes, and no other.
    #[test]
    fn settings_md_has_them_all() {
        let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../SETTINGS.md")).unwrap();
        let mut left = defaults().clone();
        for row in text.lines().filter_map(|l| l.strip_prefix("| `")) {
            let cells: Vec<&str> = row.split(" | ").collect();
            let name = cells[0].trim_end_matches('`');
            let v = left.shift_remove(name).unwrap_or_else(|| panic!("SETTINGS.md: {name} isn't a setting, or is there twice"));
            assert_eq!(cells[1].trim_matches('`'), v.to_string().replace("\",\"", "\", \""), "{name}");
        }
        assert!(left.is_empty(), "not in SETTINGS.md: {:?}", left.keys().collect::<Vec<_>>());
    }
}
