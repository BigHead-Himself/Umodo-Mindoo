//! Recodoos that no AI can take now: all usage of both accounts is used up, or no account can be reached. They wait here, and start
//! by themselves (`mindoo process <session> --queued`, `mindoo ai2 <recodoo> --queued`).
//!
//! `state\queue\<number>.json`: {"ai": 1 or 2, "folder": …, "next": when to try again}. The program that records looks at them
//! (`tick`), so they start while it runs, also after the PC was off. Whether one really still waits stands in the recodoo itself:
//! `mindoo:status` (AI1) or `mindoo:ai2` (AI2) is "queued", with `mindoo:starts-at`, or "no-access".

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::accounts::Wait;
use crate::handover::{NO_ACCESS, QUEUED};
use crate::{config, files, recodoo, util, win};

/// Usage can come back before it was due (a limit was reset, or more was bought), so it is asked for now and then.
const AGAIN: f64 = 30.0 * 60.0;
/// An account that can't be reached is tried more often: mostly it is the internet.
const AGAIN_ACCESS: f64 = 3.0 * 60.0;

fn folder() -> PathBuf {
    config::state().join("queue")
}

fn same(a: &Path, b: &Path) -> bool {
    let t = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    t(a) == t(b)
}

fn read(dir: &Path) -> Vec<(PathBuf, Value)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut l: Vec<(PathBuf, Value)> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).filter_map(|p| Some((p.clone(), util::read_json(&p)?))).collect();
    l.sort_by(|a, b| a.0.cmp(&b.0));
    l
}

fn put(dir: &Path, ai: u32, what: &Path, next: f64) {
    static N: AtomicU32 = AtomicU32::new(0);
    for (p, v) in read(dir) {
        if v["ai"] == ai && same(Path::new(v["folder"].as_str().unwrap_or("")), what) {
            let _ = std::fs::remove_file(p);
        }
    }
    let _ = std::fs::create_dir_all(dir);
    let p = dir.join(format!("{}-{}-{}.json", util::now_ms(), std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    if let Err(e) = util::write_json(&p, &json!({"ai": ai, "folder": what.display().to_string(), "next": next})) {
        util::log(&format!("queue: {} can't wait: {e}", what.display()));
    }
}

/// What is noted in the recodoo, when to try again, and how it is said.
fn plan(wait: Wait, who: &str, now: f64) -> (&'static str, Value, f64, String) {
    match wait {
        Wait::Usage(at) => (QUEUED, files::moment(&at.into()), (at + 30.0).min(now + AGAIN).max(now + 60.0), format!("no usage is left on any account: {who} starts by itself at {}", util::clock(at))),
        Wait::Access => (NO_ACCESS, Value::Null, now + AGAIN_ACCESS, format!("no AI is currently available: {who} starts by itself as soon as one is")),
    }
}

fn note(m: &mut Value, state: &str, at: Value, key: &str) {
    m[key] = state.into();
    if at.is_null() {
        if let Some(m) = m.as_object_mut() {
            m.remove("starts_at");
        }
    } else {
        m["starts_at"] = at;
    }
}

/// A recording waits for AI1. Why, and until when.
pub fn add_ai1(raw: &Path, wait: Wait) -> String {
    let (state, at, next, said) = plan(wait, "AI1", util::now_s());
    let mut m = files::session(raw).unwrap_or_else(|| json!({}));
    note(&mut m, state, at, "status");
    let _ = files::set_session(raw, &m);
    put(&folder(), 1, raw, next);
    said
}

/// A recodoo waits for AI2. Why, and until when.
pub fn add_ai2(recodoo: &Path, wait: Wait) -> String {
    let (state, at, next, said) = plan(wait, "AI2", util::now_s());
    if let Some(mut m) = files::recodoo(recodoo) {
        if m["ai2"] != QUEUED && m["ai2"] != NO_ACCESS {
            m["ai2_since"] = files::now();
        }
        note(&mut m, state, at, "ai2");
        let _ = files::set_recodoo(recodoo, &m);
    }
    put(&folder(), 2, recodoo, next);
    said
}

fn is_waiting(v: &Value) -> bool {
    *v == QUEUED || *v == NO_ACCESS
}

pub fn waits_for_ai1(raw: &Path) -> bool {
    files::session(raw).is_some_and(|m| is_waiting(&m["status"]))
}

/// Neither a chat has it by now, nor did somebody say that it is done.
pub fn waits_for_ai2(recodoo: &Path) -> bool {
    let done = |m: &Value| m["=done"].as_array().or(m["done"].as_array()).is_some_and(|l| !l.is_empty());
    files::recodoo(recodoo).is_some_and(|m| is_waiting(&m["ai2"]) && !done(&m))
}

/// The first one whose time has come. It is taken out; those that nobody waits for any more go too.
fn due(dir: &Path, now: f64) -> Option<(u64, PathBuf)> {
    for (p, v) in read(dir) {
        let (ai, what) = (v["ai"].as_u64().unwrap_or(0), PathBuf::from(v["folder"].as_str().unwrap_or("")));
        if v["next"].as_f64().unwrap_or(0.0) > now {
            continue;
        }
        let waits = if ai == 1 { waits_for_ai1(&what) } else { waits_for_ai2(&what) };
        // A disk that isn't there right now must not lose it.
        if !waits && !what.is_dir() && what.ancestors().last().is_some_and(|r| !r.exists()) {
            continue;
        }
        if std::fs::remove_file(&p).is_ok() && waits {
            return Some((ai, what));
        }
    }
    None
}

/// Called all the time by the program that records: starts one that is due, and the next one a little later.
pub fn tick() {
    static NEXT: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut next = NEXT.lock().unwrap();
        if config::test() || next.is_some_and(|t| t > Instant::now()) {
            return;
        }
        *next = Some(Instant::now() + Duration::from_secs(20));
    }
    // Reading the recodoos can take a moment on a slow disk.
    std::thread::spawn(|| {
        let Some((ai, what)) = due(&folder(), util::now_s()) else { return };
        let mut c = recodoo::helper_command(if ai == 1 { "process" } else { "ai2" }, &what);
        c.arg("--queued");
        match win::spawn(&mut c, false) {
            Ok(_) => util::log(&format!("queue: AI{ai} on {}", what.display())),
            Err(e) => {
                util::log(&format!("queue: AI{ai} on {} did not start: {e}", what.display()));
                put(&folder(), ai as u32, &what, util::now_s() + 60.0);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_wait_and_start_in_turn() {
        let base = std::env::temp_dir().join(format!("mindoo-queue-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (dir, raw, reco) = (base.join("queue"), base.join("raw"), base.join("CORE__x"));
        for d in [&raw, &reco] {
            std::fs::create_dir_all(d).unwrap();
        }
        let now = util::now_s();
        let (state, at, next, said) = plan(Wait::Usage(now + 600.0), "AI1", now);
        assert!(state == QUEUED && at.is_string() && next == now + 630.0 && said.contains("AI1 starts by itself at "), "{said}");
        // Far away, it is asked for before; and never again at once.
        assert_eq!(plan(Wait::Usage(now + 1e6), "AI1", now).2, now + AGAIN);
        assert_eq!(plan(Wait::Usage(now - 5.0), "AI1", now).2, now + 60.0);
        let (state, at, ..) = plan(Wait::Access, "AI2", now);
        assert!(state == NO_ACCESS && at.is_null());

        files::set_session(&raw, &json!({"id": "x", "status": "queued", "starts_at": files::moment(&now.into())})).unwrap();
        files::set_recodoo(&reco, &json!({"recodoo": 1, "file": "recodoo-00001.md", "title": "x", "ai2": "no-access"})).unwrap();
        assert!(files::session(&raw).unwrap()["starts_at"].is_string() && waits_for_ai1(&raw) && waits_for_ai2(&reco));
        put(&dir, 1, &raw, 100.0);
        put(&dir, 2, &reco, 200.0);
        put(&dir, 1, &raw, 150.0); // the same one again takes its place
        assert_eq!(read(&dir).len(), 2);
        assert_eq!(due(&dir, 120.0), None);
        assert_eq!(due(&dir, 160.0), Some((1, raw.clone())));
        assert_eq!(due(&dir, 160.0), None);
        assert_eq!(due(&dir, 200.0), Some((2, reco.clone())));
        // A chat took it over meanwhile.
        put(&dir, 2, &reco, 200.0);
        crate::handover::mark(&reco, crate::handover::TAKEN);
        assert_eq!((due(&dir, 300.0), read(&dir).len()), (None, 0));
        crate::handover::mark(&reco, QUEUED);
        let mut m = files::recodoo(&reco).unwrap();
        m["=done"] = json!([{"about": "Said by hand"}]);
        files::set_recodoo(&reco, &m).unwrap();
        assert!(!waits_for_ai2(&reco));
        std::fs::remove_dir_all(&base).unwrap();
    }
}
