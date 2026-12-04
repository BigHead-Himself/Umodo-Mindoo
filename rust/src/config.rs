//! Paths and settings (config.ini, read at each use), as `python\s2t\common.py` had them.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Where Mindoo is installed (config.ini, prompts, the chats' mod and settings, state\): `MINDOO_ROOT`, else the
/// folder above the exe's `bin\` when it holds config.ini (the installed exe), else `%LOCALAPPDATA%\Umodo\Mindoo`
/// (a build in the repository's target\ uses the installed files). Since 2026-12-03 the code is in the Umodo-Mindoo
/// repository and install.ps1 puts the app there; until then everything was C:\Users\Anon\speech2text-claude.
pub fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        if let Some(r) = std::env::var_os("MINDOO_ROOT").filter(|r| !r.is_empty()) {
            return PathBuf::from(r);
        }
        let installed = std::env::current_exe().ok().and_then(|exe| {
            let bin = exe.parent()?;
            let root = bin.parent()?;
            (bin.file_name()?.eq_ignore_ascii_case("bin") && root.join("config.ini").is_file()).then(|| root.to_path_buf())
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
    root().join(if test() { "state-test" } else { "state" })
}

/// Results of the chats, picked up by the delivery.
pub fn out() -> PathBuf {
    root().join(if test() { "out-test" } else { "out" })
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

pub const PYTHONW: &str = r"C:\Anaconda\envs\py312\pythonw.exe";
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

/// Defaults for keys that config.ini leaves out or empty.
fn default(section: &str, key: &str) -> &'static str {
    match (section, key) {
        ("speech2text-claude", "max_minutes") => "10",
        ("speech2text-claude", "ready_chats") => "1",
        ("speech2text-claude", "chat_max_age_minutes") => "30",
        ("tidydoo", "model") => "haiku",
        ("tidydoo", "effort") => "low",
        ("tidydoo", "chat_model") => "haiku",
        ("tidydoo", "chat_effort") => "low",
        ("markodoo", "model") => "sonnet",
        ("markodoo", "effort") => "medium",
        ("recodoo", "raw_dir") => r"O:\Mindoos\raw",
        ("recodoo", "out_dir") => r"O:\Mindoos",
        ("recodoo", "staging_dir") => r"C:\Users\Anon\AppData\Local\Mindoo\raw",
        ("recodoo", "max_minutes") => "60",
        ("recodoo", "voice_chunk_minutes") => "4",
        ("recodoo", "fps") => "10",
        ("recodoo", "audio") => "default",
        ("recodoo", "no_keys_in") => {
            "KeePass.exe, KeePassXC.exe, 1Password.exe, Bitwarden.exe, CredentialUIBroker.exe, consent.exe, LogonUI.exe"
        }
        ("recodoo", "whisper_model") => "small",
        ("recodoo", "whisper_language") => "en",
        ("recodoo", "whisper_device") => "auto",
        ("recodoo", "whisper_align") => "off",
        ("recodoo", "whisper_timeout_minutes") => "20",
        ("recodoo", "ai1_model") => "opus",
        ("recodoo", "ai1_effort") => "xhigh",
        ("recodoo", "ai1_timeout_minutes") => "45",
        ("recodoo", "ai2_default_cwd") => r"C:\Users\Anon",
        ("recodoo", "chat_start") => "project",
        ("recodoo", "projects") => "UNKW",
        ("github", "issues") => "off",
        ("github", "label") => "from-recodoo",
        ("github", "parent_min") => "3",
        ("github", "fetch_minutes") => "10",
        ("github", "pause_s") => "1",
        ("menu", "models") => "haiku, sonnet, opus, fable",
        ("menu", "efforts") => "low, medium, high, xhigh, max",
        ("menu", "keep_after_hotkey") => "no",
        ("selection", "copy") => "on",
        ("selection", "skip") => "blender.exe",
        ("selection", "line_copy") => "code.exe, cursor.exe, obsidian.exe, windsurf.exe",
        ("selection", "terminals") => "WindowsTerminal.exe, conhost.exe, OpenConsole.exe, wezterm-gui.exe, alacritty.exe",
        ("selection", "wait_ms") => "450",
        ("selection", "max_chars") => "20000",
        _ => "",
    }
}

/// Where the chat that carries a recodoo out (AI2) starts, for `work`, the folder AI1 named (recodoo.json's cwd):
/// there with `[recodoo] chat_start=project`, or in ai2_default_cwd with `chat_start=default_cwd`, so that every
/// recodoo chat is in /resume from that one folder (its prompt then names the folder to work in, scripts\ai2.ps1).
pub fn chat_start_dir(work: &str) -> String {
    if setting("recodoo", "chat_start").trim().eq_ignore_ascii_case("default_cwd") {
        let d = setting("recodoo", "ai2_default_cwd");
        if Path::new(&d).is_dir() {
            return d;
        }
    }
    work.to_string()
}

/// The user's own settings, kept outside Mindoo's folder so that sharing Mindoo never shares them:
/// `%APPDATA%\Mindoo\user.ini` (`MINDOO_USER_INI` overrides the path). Same format as config.ini; any key there wins
/// over config.ini's, and it holds what is only the user's (their trigger words, words added to recodoo prompts).
pub fn user_ini() -> PathBuf {
    if let Some(p) = std::env::var_os("MINDOO_USER_INI") {
        return PathBuf::from(p);
    }
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| home().join(r"AppData\Roaming")).join(r"Mindoo\user.ini")
}

/// An ini file as (section, key, value) lines, in order (`;` / `#` comments, also after a value; empty values kept).
fn ini_entries(path: &Path) -> Vec<(String, String, String)> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut out = Vec::new();
    let mut sec = String::new();
    for line in text.lines() {
        let l = line.trim().trim_start_matches('\u{feff}');
        if l.starts_with(';') || l.starts_with('#') || l.is_empty() {
            continue;
        }
        if l.starts_with('[') && l.ends_with(']') {
            sec = l[1..l.len() - 1].trim().to_string();
            continue;
        }
        if let Some((k, v)) = l.split_once('=') {
            let v = v.split(" ;").next().unwrap_or("").split("\t;").next().unwrap_or("").trim();
            out.push((sec.clone(), k.trim().to_string(), v.to_string()));
        }
    }
    out
}

/// A setting: the environment variable MINDOO_SET_<SECTION>_<KEY> (tests: a --test daemon with another setting),
/// else the user's user.ini, else config.ini (`[section]`, `key=value`, `;` comments), else the built-in default;
/// read at each call. An empty value counts as not set.
pub fn setting(section: &str, key: &str) -> String {
    if let Ok(v) = std::env::var(format!("MINDOO_SET_{}_{}", section.to_uppercase(), key.to_uppercase())) {
        return v;
    }
    for file in [user_ini(), root().join("config.ini")] {
        if let Some((_, _, v)) = ini_entries(&file).into_iter().find(|(s, k, v)| s == section && k == key && !v.is_empty()) {
            return v;
        }
    }
    default(section, key).to_string()
}

/// The sections whose name starts with `prefix` (e.g. "trigger "), user.ini's first, then config.ini's not already
/// there: (the rest of the name, its keys and values).
pub fn sections(prefix: &str) -> Vec<(String, Vec<(String, String)>)> {
    let mut out: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for (i, file) in [user_ini(), root().join("config.ini")].iter().enumerate() {
        let mut mine: Vec<(String, Vec<(String, String)>)> = Vec::new();
        for (s, k, v) in ini_entries(file) {
            let Some(name) = s.strip_prefix(prefix).map(|n| n.trim().to_string()).filter(|n| !n.is_empty()) else { continue };
            if i > 0 && out.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)) {
                continue;
            }
            match mine.iter_mut().find(|(n, _)| *n == name) {
                Some((_, kv)) => kv.push((k, v)),
                None => mine.push((name, vec![(k, v)])),
            }
        }
        out.extend(mine);
    }
    out
}

pub fn setting_num(section: &str, key: &str) -> f64 {
    setting(section, key)
        .parse()
        .unwrap_or_else(|_| default(section, key).parse().unwrap_or(0.0))
}

/// A comma-separated setting as a list (empty items dropped).
pub fn setting_list(section: &str, key: &str) -> Vec<String> {
    setting(section, key).split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

pub fn setting_on(section: &str, key: &str) -> bool {
    matches!(setting(section, key).to_ascii_lowercase().as_str(), "on" | "yes" | "true" | "1")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_start_dir_follows_the_setting() {
        let home = std::env::temp_dir().display().to_string();
        let work = r"C:\nowhere\project";
        // SAFETY: only this test reads these two settings.
        unsafe {
            std::env::set_var("MINDOO_SET_RECODOO_AI2_DEFAULT_CWD", &home);
            std::env::set_var("MINDOO_SET_RECODOO_CHAT_START", "project");
        }
        assert_eq!(chat_start_dir(work), work);
        unsafe { std::env::set_var("MINDOO_SET_RECODOO_CHAT_START", "default_cwd") };
        assert_eq!(chat_start_dir(work), home);
        // a default folder that isn't there: the work folder
        unsafe { std::env::set_var("MINDOO_SET_RECODOO_AI2_DEFAULT_CWD", r"C:\nowhere\home") };
        assert_eq!(chat_start_dir(work), work);
        unsafe {
            std::env::remove_var("MINDOO_SET_RECODOO_CHAT_START");
            std::env::remove_var("MINDOO_SET_RECODOO_AI2_DEFAULT_CWD");
        }
    }
}