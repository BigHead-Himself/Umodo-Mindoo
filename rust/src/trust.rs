//! AI2's folder trusted in both accounts beforehand, so its chat starts without Claude Code's "Accessing workspace
//! ... Is this a project you created or one you trust?" dialog (2026-12-01: AI2 in C:\WORKSPACE\UMOD stopped there
//! under claude-c, which had never opened that folder; claude-b trusts all of C:\WORKSPACE). As python\recodoo\
//! trust.py.
//!
//! Claude Code keeps the trust in <config dir>\.claude.json, projects["C:/path/with/slashes"].hasTrustDialogAccepted,
//! and a folder counts as trusted when it or any folder above it is. A folder not trusted yet gets the same entry the
//! dialog's "Yes, I trust this folder" writes. Running chats rewrite .claude.json too, so: an atomic replace, and the
//! entry checked again after a moment (written again if a chat's own save dropped it).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Map, Value, json};

const ACCOUNTS: [&str; 2] = ["c", "b"];

fn new_entry() -> Value {
    json!({
        "allowedTools": [], "mcpContextUris": [], "mcpServers": {}, "enabledMcpjsonServers": [],
        "disabledMcpjsonServers": [], "hasTrustDialogAccepted": true,
        "hasClaudeMdExternalIncludesApproved": false, "hasClaudeMdExternalIncludesWarningShown": false,
    })
}

/// The .claude.json key of a folder: forward slashes, the drive letter upper case, "C:/" for a drive root.
pub fn key_of(folder: &str) -> String {
    let abs = std::path::absolute(folder).map(|p| p.display().to_string()).unwrap_or_else(|_| folder.to_string());
    let mut p = abs.replace('\\', "/").trim_end_matches('/').to_string();
    if p.len() >= 2 && p.as_bytes()[1] == b':' {
        p = p[..1].to_uppercase() + &p[1..];
    }
    if p.len() > 2 { p } else { p + "/" }
}

/// The folder and every folder above it, as .claude.json keys.
fn chain(key: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut k = key.to_string();
    loop {
        out.push(k.clone());
        let trimmed = k.trim_end_matches('/').to_string();
        let up = trimmed.rsplit_once('/').map(|x| x.0.to_string()).unwrap_or_default();
        if up.is_empty() || up == trimmed {
            break;
        }
        k = if up.len() == 2 && up.as_bytes()[1] == b':' { up + "/" } else { up };
        if out.contains(&k) {
            break;
        }
    }
    out
}

fn trusted(projects: &Value, key: &str) -> bool {
    let Some(p) = projects.as_object() else { return false };
    let lower: Vec<(String, &Value)> = p.iter().map(|(k, v)| (k.to_lowercase(), v)).collect();
    chain(key).iter().any(|k| {
        let k = k.to_lowercase();
        lower.iter().any(|(lk, v)| *lk == k && v.is_object() && crate::util::truthy(&v["hasTrustDialogAccepted"]))
    })
}

fn read(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

fn write(path: &Path, data: &Value) -> Result<(), String> {
    let tmp = path.with_file_name(format!("{}.mindoo-{}.tmp", crate::win::file_name(path), std::process::id()));
    let text = serde_json::to_string_pretty(data).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    for _ in 0..20 {
        if std::fs::rename(&tmp, path).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100)); // a chat has it open right now
    }
    let _ = std::fs::remove_file(&tmp);
    Err(format!("{} stayed locked", path.display()))
}

/// A chat saving .claude.json may hold <file>.lock (a directory or a file); wait for it, unless it is stale.
fn wait_lock(path: &Path, limit: Duration) {
    let lock = path.with_file_name(format!("{}.lock", crate::win::file_name(path)));
    let t0 = Instant::now();
    while lock.exists() && t0.elapsed() < limit {
        let stale = std::fs::metadata(&lock)
            .and_then(|m| m.modified())
            .map(|m| SystemTime::now().duration_since(m).unwrap_or_default() > Duration::from_secs(10))
            .unwrap_or(true);
        if stale {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Trusts folder in each account that doesn't trust it (or a folder above it) yet. Returns the accounts changed.
/// Never fails: at worst the dialog shows as before.
pub fn ensure(folder: &str, log: &dyn Fn(&str)) -> Vec<String> {
    ensure_in(folder, log, &ACCOUNTS, &crate::config::home())
}

pub fn ensure_in(folder: &str, log: &dyn Fn(&str), accounts: &[&str], home: &Path) -> Vec<String> {
    let key = key_of(folder);
    let mut changed = Vec::new();
    for acct in accounts {
        let path: PathBuf = home.join(format!(".claude-{acct}")).join(".claude.json");
        let res = (|| -> Result<(), String> {
            if !path.exists() || trusted(&read(&path)?["projects"], &key) {
                return Ok(());
            }
            for _ in 0..3 {
                wait_lock(&path, Duration::from_secs(3));
                let mut data = read(&path)?;
                if !data["projects"].is_object() {
                    data.as_object_mut().ok_or("not a JSON object")?.insert("projects".into(), Value::Object(Map::new()));
                }
                if !trusted(&data["projects"], &key) {
                    let projects = data["projects"].as_object_mut().unwrap();
                    match projects.get_mut(&key) {
                        Some(Value::Object(entry)) => {
                            entry.insert("hasTrustDialogAccepted".into(), true.into());
                        }
                        _ => {
                            projects.insert(key.clone(), new_entry());
                        }
                    }
                    write(&path, &data)?;
                }
                std::thread::sleep(Duration::from_secs(1)); // a chat saving its own copy meanwhile would drop the entry
                if trusted(&read(&path)?["projects"], &key) {
                    changed.push(acct.to_string());
                    log(&format!("AI2: {key} trusted in claude-{acct}"));
                    return Ok(());
                }
            }
            log(&format!("AI2: {key} could not be trusted in claude-{acct} (its chats kept writing over it)"));
            Ok(())
        })();
        if let Err(e) = res {
            log(&format!("AI2: trusting {key} in claude-{acct} failed: {e}"));
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_trust() {
        assert_eq!(key_of(r"c:\WORKSPACE\UMOD\"), "C:/WORKSPACE/UMOD");
        assert_eq!(key_of(r"C:\"), "C:/");
        assert_eq!(chain("C:/WORKSPACE/UMOD"), vec!["C:/WORKSPACE/UMOD", "C:/WORKSPACE", "C:/"]);
        let p = json!({"C:/WORKSPACE": {"hasTrustDialogAccepted": true}, "C:/Other": {"hasTrustDialogAccepted": false}});
        assert!(trusted(&p, "C:/WORKSPACE/UMOD"));
        assert!(trusted(&p, "c:/workspace"));
        assert!(!trusted(&p, "C:/Other/x"));

        let home = std::env::temp_dir().join(format!("mindoo-trust-test-{}", std::process::id()));
        let dir = home.join(".claude-t");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(".claude.json"), r#"{"numStartups": 3, "projects": {"C:/A": {"allowedTools": ["x"]}}}"#).unwrap();
        let changed = ensure_in(r"C:\A\B", &|_| {}, &["t"], &home);
        assert_eq!(changed, vec!["t"]);
        let v = read(&dir.join(".claude.json")).unwrap();
        assert_eq!(v["numStartups"], 3);
        assert_eq!(v["projects"]["C:/A/B"]["hasTrustDialogAccepted"], true);
        assert_eq!(v["projects"]["C:/A"]["allowedTools"][0], "x");
        assert!(ensure_in(r"C:\A\B\C", &|_| {}, &["t"], &home).is_empty()); // trusted through C:/A/B
        let _ = std::fs::remove_dir_all(&home);
    }
}
