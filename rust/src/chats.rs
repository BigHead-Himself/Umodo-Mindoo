//! The chats: ghost Claude Code chats, each in a headless console of its own, used for one recording each
//! (as the Python version did).
//!
//! A chat is `conhost.exe --headless claude ...` (no window anywhere, so starting one never shows or activates
//! anything): tidydoo/chat-model, tidydoo/chat-effort (Haiku, low) on the account with the most usage left, the
//! session settings in ..\settings.json, with the mod's folder filled in (voice hold-to-talk with autoSubmit, notifications off, only the mod in
//! ..\mod), CLAUDE_CODE_SKIP_PROMPT_HISTORY (no transcript), no MCP servers. Its mod reports in state\<id>.txt and
//! does what state\<id>.role says with the transcript.
//!
//! Files in state\ per chat id: .tab (ours: the conhost pid, start time, account), .txt (the mod's status: ready /
//! released / cancelled / submitted / done / nothing, and the claude pid), .role (ours, before recording), .stop
//! (the holder's stop file), .release (ours, once the holder let go), .target (an Obsidian marker), .submit (a
//! test: text the mod takes as if dictated).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::Instant;

use crate::{accounts, config, util, win};

#[derive(Clone, Debug, Default)]
pub struct Chat {
    pub id: String,
    pub status: String,
    pub pid: u32,
    pub time: i64,
    pub account: String,
    pub tab: u32,
    pub tab_time: i64,
    pub alive: bool,
    pub tab_alive: bool,
}

fn state_file(id: &str, ext: &str) -> PathBuf {
    config::state().join(format!("{id}.{ext}"))
}

/// The chats from state\: <id>.txt is the mod's, <id>.tab ours.
pub fn chats() -> BTreeMap<String, Chat> {
    let mut out: BTreeMap<String, Chat> = BTreeMap::new();
    let Ok(rd) = std::fs::read_dir(config::state()) else { return out };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some((cid, ext)) = name.rsplit_once('.') else { continue };
        if (ext != "txt" && ext != "tab") || cid.is_empty() || cid.contains('.') || !cid.chars().next().unwrap().is_ascii_alphanumeric() {
            continue;
        }
        if !cid.chars().all(|c| c.is_ascii_digit()) {
            continue; // the logs (daemon.log ...) are not chats
        }
        let c = out.entry(cid.to_string()).or_insert_with(|| Chat { id: cid.to_string(), ..Default::default() });
        let r = util::read_fields(&e.path());
        let get = |k: &str| r.get(k).cloned().unwrap_or_default();
        if ext == "txt" {
            c.status = get("status");
            c.pid = get("pid").parse().unwrap_or(0);
            c.time = get("time").parse().unwrap_or(0);
            if let Some(a) = r.get("account") {
                c.account = a.clone();
            }
        } else {
            c.tab = r.get("conhost").or(r.get("pwsh")).and_then(|v| v.parse().ok()).unwrap_or(0);
            c.tab_time = get("time").parse().unwrap_or(0);
            if c.account.is_empty() {
                c.account = get("account");
            }
        }
    }
    for c in out.values_mut() {
        c.alive = win::alive(c.pid);
        c.tab_alive = win::alive(c.tab);
    }
    out
}

/// A new chat in a headless console; its id ("" when it couldn't start).
pub fn launch(reason: &str) -> String {
    let cid = util::new_id();
    let acct = accounts::best_account();
    let conhost = PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())).join(r"System32\conhost.exe");
    let mut cmd = Command::new(conhost);
    cmd.arg("--headless")
        .arg(config::claude_exe())
        .args(["--model", &config::setting("tidydoo/chat-model")])
        .args(["--effort", &config::setting("tidydoo/chat-effort")])
        .arg("--settings")
        .arg(config::chat_settings())
        .args(["--permission-mode", "acceptEdits", "--strict-mcp-config"])
        .current_dir(config::keeps());
    accounts::clean_env(&mut cmd, &acct);
    cmd.env("CLAUDE_CODE_SKIP_PROMPT_HISTORY", "1")
        .env("CLAUDE_CODE_DISABLE_TERMINAL_TITLE", "1")
        .env("S2T_ID", &cid)
        .env("S2T_ACCOUNT", &acct)
        .env("MINDOO_ROOT", config::root())
        .env("S2T_STATE", config::state())
        .env("S2T_OUT", config::out());
    match win::spawn(&mut cmd, false) {
        Ok(p) => {
            let _ = util::write_fields(
                &state_file(&cid, "tab"),
                &[("conhost", p.id().to_string()), ("time", util::now_ms().to_string()), ("account", acct.clone())],
            );
            util::log(&format!("new chat {cid} (account {acct}, conhost {}){}", p.id(), if reason.is_empty() { String::new() } else { format!(": {reason}") }));
            cid
        }
        Err(e) => {
            util::log(&format!("new chat {cid}: could not start ({e})"));
            String::new()
        }
    }
}

pub fn end(c: &Chat, why: &str) {
    util::log(&format!("ending chat {}: {why}", c.id));
    if c.tab != 0 && c.tab_alive && win::exe_name(c.tab).eq_ignore_ascii_case("conhost.exe") {
        win::kill_tree(c.tab);
    } else if c.pid != 0 {
        win::kill_tree(c.pid);
    }
}

pub fn remove_files(cid: &str) {
    let Ok(rd) = std::fs::read_dir(config::state()) else { return };
    let prefix = format!("{cid}.");
    for e in rd.flatten() {
        if e.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// state\<id>.role: what the mod does with the transcript (role=tidydoo / markodoo / recodoo and its details).
pub fn set_role(cid: &str, fields: &[(&str, String)]) {
    let mut all: Vec<(&str, String)> = fields.to_vec();
    all.push(("time", util::now_ms().to_string()));
    let _ = util::write_fields(&state_file(cid, "role"), &all);
}

/// Space into the chat's console every 30 ms until state\<id>.stop: voice mode records (`mindoo hold`). `max_s`: the longest that
/// goes on, 0 for as long as somebody records.
pub fn start_holder(c: &Chat, max_s: f64) -> Option<Child> {
    let stop = state_file(&c.id, "stop");
    let _ = std::fs::remove_file(&stop);
    let exe = std::env::current_exe().ok()?;
    let mut cmd = Command::new(exe);
    cmd.arg("hold").arg(c.pid.to_string()).arg(&stop).arg((max_s as u64).to_string());
    match win::spawn(&mut cmd, false) {
        Ok(p) => Some(p),
        Err(e) => {
            util::log(&format!("holder for {} did not start: {e}", c.id));
            None
        }
    }
}

pub fn stop_holder(cid: &str, cancel: bool) {
    let _ = std::fs::write(state_file(cid, "stop"), if cancel { "cancel" } else { "send" });
}

pub fn write_release(cid: &str, why: &str, cancel: bool, mode: &str) {
    let _ = util::write_fields(
        &state_file(cid, "release"),
        &[("why", why.into()), ("cancel", (if cancel { "1" } else { "0" }).into()), ("mode", mode.into()), ("time", util::now_ms().to_string())],
    );
}

/// Keeps chats ready, ends stuck ones, clears finished ones' files.
pub struct Pool {
    pub used: HashSet<String>,
    pub launched: HashMap<String, Instant>,
    tries: u32,
    last_launch: Option<Instant>,
    /// Ready chats wanted (a recodoo session or a paused dictation asks for one more).
    pub want: usize,
}

impl Pool {
    pub fn new() -> Pool {
        Pool { used: HashSet::new(), launched: HashMap::new(), tries: 0, last_launch: None, want: 1 }
    }

    /// The newest chat that is up and unused, up for at least `min_age_ms`.
    pub fn virgin(&self, cs: &BTreeMap<String, Chat>, min_age_ms: i64) -> Option<Chat> {
        let now = util::now_ms();
        cs.values()
            .filter(|c| c.status == "ready" && c.alive && !self.used.contains(&c.id) && now - c.time >= min_age_ms)
            .max_by(|a, b| a.id.cmp(&b.id))
            .cloned()
    }

    /// Chats launched in the last 60 s that aren't up yet (one that is up, taken, or already gone is not).
    pub fn starting(&mut self, cs: &BTreeMap<String, Chat>) -> Vec<String> {
        let mut out = Vec::new();
        let used = &self.used;
        self.launched.retain(|cid, t| {
            let age = t.elapsed().as_secs_f64();
            let c = cs.get(cid);
            let gone = age > 60.0 || used.contains(cid) || c.is_some_and(|c| !c.status.is_empty()) || (c.is_none() && age > 5.0);
            if !gone {
                out.push(cid.clone());
            }
            !gone
        });
        out
    }

    pub fn take(&mut self, c: &Chat) {
        self.used.insert(c.id.clone());
    }

    pub fn launch(&mut self, reason: &str) {
        let cid = launch(reason);
        if !cid.is_empty() {
            self.launched.insert(cid, Instant::now());
        }
    }

    pub fn upkeep(&mut self) {
        let cs = chats();
        let now = util::now_ms();
        let max_age = (config::setting_num("chats/max-age-minutes") * 60_000.0) as i64;
        for c in cs.values() {
            let age = now - c.time;
            if c.status == "nothing" && state_file(&c.id, "target").exists() {
                crate::obsidian::replace(&c.id, ""); // nothing dictated: the marker comes out of the note
            }
            let role = util::read_fields(&state_file(&c.id, "role")).get("role").cloned().unwrap_or_default();
            let long_wait = if role == "recodoo" { 600_000 } else { 180_000 };
            if c.alive
                && ((matches!(c.status.as_str(), "done" | "nothing") && age > 10_000)
                    || (matches!(c.status.as_str(), "released" | "submitted" | "cancelled") && age > long_wait))
            {
                end(c, &format!("{} for {} s", c.status, age / 1000));
            } else if c.alive && c.status == "ready" && !self.used.contains(&c.id) && age > max_age {
                end(c, &format!("ready but {} min old: a fresh one instead", age / 60_000));
            } else if !c.alive && !c.tab_alive && (!c.status.is_empty() || now - c.tab_time > 120_000) {
                remove_files(&c.id);
                self.used.remove(&c.id);
            } else if c.status.is_empty() && c.tab_alive && now - c.tab_time > 120_000 {
                end(c, "never came up in 2 min");
            }
        }
        let ready = cs.values().filter(|c| c.status == "ready" && c.alive && !self.used.contains(&c.id) && now - c.time <= max_age).count();
        if ready > 0 {
            self.tries = 0;
        }
        let starting = self.starting(&cs).len();
        if ready + starting < self.want {
            if self.tries >= 3 && self.last_launch.is_some_and(|t| t.elapsed().as_secs() < 120) {
                return; // three launches in a row brought none up: wait two minutes before the next
            }
            self.tries += 1;
            self.last_launch = Some(Instant::now());
            self.launch(&format!("{ready} ready, {} wanted", self.want));
        }
    }
}
