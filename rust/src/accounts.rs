//! The two Claude Code accounts (c and b) and which one has the most usage left.

use std::process::Command;

use crate::{config, util};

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
