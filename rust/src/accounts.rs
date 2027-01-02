//! The two Claude Code accounts (c and b) and which one has the most usage left.
//!
//! AI1 and AI2 are only started on an account that answers: each is asked first (`Accounts`), with a tiny question, because what
//! the status line wrote down may be hours old. When none can take a recodoo, it waits in the queue (queue.rs).

use std::process::Command;
use std::time::Duration;

use serde_json::Value;

use crate::{config, util};

const ALL: [&str; 2] = ["c", "b"];

/// What an account said.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// It answers; so much of its usage is left (%).
    Left(f64),
    /// Its usage is used up until then (seconds since 1970), if it said so.
    UsedUp(Option<f64>),
    /// It didn't answer: no internet, nobody logged in, no Claude Code. Why.
    Nothing(String),
}

/// Why nothing can be started now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wait {
    /// All usage is used up. From then on there is some again (seconds since 1970).
    Usage(f64),
    /// No account can be reached, so nobody knows.
    Access,
}

/// Claude Code says in its answer that a limit is reached ("You've hit your session limit · resets 3pm").
pub fn says_limit(text: &str) -> bool {
    let t = text.to_lowercase();
    t.contains("limit") && ["hit your", "reached", "usage limit", "resets"].iter().any(|x| t.contains(x)) || t.contains("out of extra usage")
}

/// What `claude -p --output-format stream-json --verbose` printed.
fn understand(out: &str) -> Said {
    let (mut info, mut result) = (Value::Null, Value::Null);
    for v in out.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        match v["type"].as_str() {
            Some("rate_limit_event") => info = v["rate_limit_info"].clone(),
            Some("result") => result = v,
            _ => {}
        }
    }
    let windows: Vec<&Value> = info["unifiedWindows"].as_object().map(|m| m.values().collect()).unwrap_or_default();
    let text = result["result"].as_str().unwrap_or("");
    if info["status"] == "rejected" || result["is_error"] == true && says_limit(text) {
        // Every window that is full has to end first.
        let full = windows.iter().filter(|w| w["status"] == "rejected" || w["utilization"].as_f64().is_some_and(|u| u >= 0.995));
        let end = full.filter_map(|w| w["resetsAt"].as_f64()).reduce(f64::max);
        return Said::UsedUp(end.or(info["resetsAt"].as_f64().filter(|_| info["status"] == "rejected")));
    }
    if result["is_error"] == false {
        let used = windows.iter().filter_map(|w| w["utilization"].as_f64()).fold(0.0, f64::max);
        return Said::Left(100.0 * (1.0 - used).max(0.0));
    }
    Said::Nothing(if text.is_empty() { "no answer".into() } else { util::cut(text, 200) })
}

/// Asks an account a tiny question. `model`: a small one, or the one that has just failed (it can have a limit of its own).
pub fn ask(account: &str, model: &str) -> Said {
    let mut c = Command::new(config::claude_exe());
    c.args(["-p", "--model", model, "--output-format", "stream-json", "--verbose", "--no-session-persistence"])
        .args(["--setting-sources", "project", "--strict-mcp-config"])
        .current_dir(config::state());
    clean_env(&mut c, account);
    c.env("CLAUDE_CODE_SKIP_PROMPT_HISTORY", "1").env("CLAUDE_CODE_DISABLE_TERMINAL_TITLE", "1");
    match util::run_input(c, Some(b"Say only: ok".to_vec()), Duration::from_secs(90)) {
        Some((_, out, _)) => understand(&String::from_utf8_lossy(&out)),
        None => Said::Nothing("Claude Code did not start".into()),
    }
}

/// When the usage of an account comes back, as the status line wrote it down: its fullest window. Else in an hour.
fn comes_back(account: &str) -> f64 {
    let now = util::now_s();
    let j = util::read_json(&config::account_dir(account).join(r"usage\latest.json")).unwrap_or_default();
    let of = |w: &str| Some((j[w]["used_percentage"].as_f64()?, j[w]["resets_at"].as_f64().filter(|t| *t > now)?));
    ["five_hour", "seven_day"].into_iter().filter_map(of).filter(|w| w.0 >= 95.0).map(|w| w.1).reduce(f64::max).unwrap_or(now + 3600.0)
}

/// The accounts that can take a recodoo, the one with the most usage left first.
pub struct Accounts {
    left: Vec<(String, f64)>,
    /// When each of the used up ones comes back.
    used: Vec<f64>,
}

impl Accounts {
    /// Asks all of them, at once.
    pub fn new(log: &dyn Fn(&str)) -> Accounts {
        let there: Vec<&str> = ALL.into_iter().filter(|a| config::account_dir(a).is_dir()).collect();
        let said: Vec<(String, Said)> = std::thread::scope(|s| {
            let asked: Vec<_> = there.iter().map(|a| (a, s.spawn(move || ask(a, "haiku")))).collect();
            asked.into_iter().map(|(a, t)| (a.to_string(), t.join().unwrap_or(Said::Nothing("the question failed".into())))).collect()
        });
        log(&format!("accounts: {}", if said.is_empty() { "none".into() } else { said.iter().map(|(a, s)| format!("{a} {s:?}")).collect::<Vec<_>>().join(", ") }));
        Accounts::of(said)
    }

    fn of(said: Vec<(String, Said)>) -> Accounts {
        let mut a = Accounts { left: vec![], used: vec![] };
        for (name, s) in said {
            match s {
                Said::Left(l) => a.left.push((name, l)),
                Said::UsedUp(t) => a.used.push(t.unwrap_or_else(|| comes_back(&name))),
                Said::Nothing(_) => {}
            }
        }
        a.left.sort_by(|x, y| y.1.total_cmp(&x.1)); // a tie: c
        a
    }

    pub fn best(&self) -> Result<String, Wait> {
        match self.left.first() {
            Some(a) => Ok(a.0.clone()),
            None => Err(self.used.iter().copied().reduce(f64::min).map_or(Wait::Access, Wait::Usage)),
        }
    }

    /// An AI that was started on it has failed. Whether that was for want of usage or access: then the next account may do it.
    pub fn failed(&mut self, account: &str, model: &str, why: &str, log: &dyn Fn(&str)) -> bool {
        let said = ask(account, model);
        log(&format!("account {account}, asked with {model} after that: {said:?}"));
        let s = match said {
            Said::Left(_) if !says_limit(why) => return false,
            Said::Left(_) => Said::UsedUp(None),
            s => s,
        };
        self.left.retain(|a| a.0 != account);
        if let Said::UsedUp(t) = s {
            self.used.push(t.unwrap_or_else(|| comes_back(account)));
        }
        true
    }
}

/// 100 minus the higher of the 5-hour and 7-day figures in <config>\usage\latest.json (written by the status
/// line); a window whose reset time has passed counts as 0 %. No file: -1.
pub fn usage_left(account: &str) -> f64 {
    let Some(j) = util::read_json(&config::account_dir(account).join(r"usage\latest.json")) else { return -1.0 };
    let now = util::now_s();
    let mut used: f64 = 0.0;
    for w in ["five_hour", "seven_day"] {
        let x = &j[w];
        let pct = x["used_percentage"].as_f64();
        let resets = x["resets_at"].as_f64().unwrap_or(0.0);
        if let Some(p) = pct {
            if resets > now {
                used = used.max(p);
            }
        }
    }
    100.0 - used
}

/// The account with the most usage left (a tie: c).
pub fn best_account() -> String {
    if usage_left("b") > usage_left("c") { "b".into() } else { "c".into() }
}

/// A Claude of our own: the account's config dir, and none of the variables a Claude Code session hands its
/// children (a chat started with them keeps no transcript or mixes up its parent).
pub fn clean_env(cmd: &mut Command, account: &str) {
    for v in [
        "CLAUDECODE",
        "CLAUDE_CODE_CHILD_SESSION",
        "CLAUDE_CODE_ENTRYPOINT",
        "CLAUDE_CODE_SESSION_KIND",
        "CLAUDE_PID",
        "CLAUDE_CODE_SSE_PORT",
        "CLAUDE_CODE_SESSION_ID",
        "CLAUDE_AGENT_SDK_VERSION",
    ] {
        cmd.env_remove(v);
    }
    cmd.env("CLAUDE_CONFIG_DIR", config::account_dir(account));
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = r#"{"type":"system"}
{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","resetsAt":1799204400,"unifiedWindows":{"five_hour":{"utilization":0.03,"resetsAt":1798879200,"status":"allowed"},"seven_day":{"utilization":0.75,"resetsAt":1799204400,"status":"allowed_warning"}}}}
{"type":"result","is_error":false,"result":"ok"}"#;

    #[test]
    fn what_an_account_says() {
        assert_eq!(understand(ANSWER), Said::Left(25.0));
        // The week is used up too: the later one counts.
        let full = ANSWER.replace("allowed_warning", "rejected").replace("0.75", "1").replace("0.03", "1").replace("false", "true");
        assert_eq!(understand(&full), Said::UsedUp(Some(1799204400.0)));
        assert_eq!(understand(r#"{"type":"result","is_error":true,"result":"You've hit your session limit · resets 3pm"}"#), Said::UsedUp(None));
        assert!(matches!(understand(r#"{"type":"result","is_error":true,"result":"Login expired · Sign in again to continue"}"#), Said::Nothing(w) if w.starts_with("Login")));
        assert!(matches!(understand(""), Said::Nothing(_)));
        assert!(!says_limit("There is no limit on the size of it"));
    }

    #[test]
    fn who_can_take_it() {
        let of = |l: &[(&str, Said)]| Accounts::of(l.iter().map(|(a, s)| (a.to_string(), s.clone())).collect()).best();
        let none = || Said::Nothing("no internet".into());
        assert_eq!(of(&[("c", Said::Left(5.0)), ("b", Said::Left(50.0))]), Ok("b".into()));
        assert_eq!(of(&[("c", Said::Left(5.0)), ("b", Said::Left(5.0))]), Ok("c".into()));
        assert_eq!(of(&[("c", Said::Left(1.0)), ("b", Said::UsedUp(Some(9.0)))]), Ok("c".into()));
        // None has any: the one that comes back first says when.
        assert_eq!(of(&[("c", Said::UsedUp(Some(90.0))), ("b", Said::UsedUp(Some(50.0)))]), Err(Wait::Usage(50.0)));
        assert_eq!(of(&[("c", none()), ("b", Said::UsedUp(Some(50.0)))]), Err(Wait::Usage(50.0)));
        assert_eq!(of(&[("c", none()), ("b", none())]), Err(Wait::Access));
        assert_eq!(of(&[]), Err(Wait::Access));
    }
}
