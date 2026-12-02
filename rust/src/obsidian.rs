//! Dictations into Obsidian through the AdHoc plugin: a marker at the cursor, then the text in its place.
//!
//! - mark(id, kind): `obsidian://adhoc-s2t-mark?vault=N-ALL&id=<id>&kind=<tidydoo|markodoo>` puts 🎙️N (tidydoo) or
//!   📝N (markodoo) at the cursor of the note being worked on; AdHoc answers in <plugin>\s2t\<id>.txt (file=, n=,
//!   or error=), kept in state\<id>.target for the delivery.
//! - replace(id, text): a queue request {"action": "s2t-replace", "file", "n", "kind", "text"} in <plugin>\queue
//!   (handled at once while Obsidian runs, else when it next opens the vault); "" takes the marker out.

use std::time::{Duration, Instant};

use crate::{config, util, win};

fn mark_of(kind: &str) -> &'static str {
    if kind == "markodoo" { "📝" } else { "🎙️" }
}

/// Blocks up to 2 s for AdHoc's answer (run it off the controller's thread).
pub fn mark(cid: &str, kind: &str) -> bool {
    let answer = config::adhoc().join("s2t").join(format!("{cid}.txt"));
    let _ = std::fs::remove_file(&answer);
    if !win::open(&format!("obsidian://adhoc-s2t-mark?vault=N-ALL&id={cid}&kind={kind}")) {
        util::log("no marker: the obsidian:// link didn't open");
        return false;
    }
    let t0 = Instant::now();
    while !answer.exists() && t0.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(30));
    }
    std::thread::sleep(Duration::from_millis(20));
    let r = util::read_fields(&answer);
    let _ = std::fs::remove_file(&answer);
    let n: i64 = r.get("n").and_then(|n| n.parse().ok()).unwrap_or(0);
    match r.get("file") {
        Some(file) if !file.is_empty() && n > 0 => {
            let _ = util::write_fields(
                &config::state().join(format!("{cid}.target")),
                &[("file", file.clone()), ("n", n.to_string()), ("kind", kind.into())],
            );
            util::log(&format!("marker {}{n} in {file}", mark_of(kind)));
            true
        }
        _ => {
            util::log(&format!("no marker: {}", r.get("error").cloned().unwrap_or_else(|| "no answer from AdHoc".into())));
            false
        }
    }
}

/// Hands the text to AdHoc for the dictation's marker. Returns "→ <note> 🎙️N" while Obsidian runs, "" when there
/// was no marker, and "closed" when Obsidian isn't running (the note gets it when it opens).
pub fn replace(cid: &str, text: &str) -> String {
    let target = config::state().join(format!("{cid}.target"));
    let t = util::read_fields(&target);
    let _ = std::fs::remove_file(&target);
    let n: i64 = t.get("n").and_then(|n| n.parse().ok()).unwrap_or(0);
    let file = t.get("file").cloned().unwrap_or_default();
    if file.is_empty() || n <= 0 {
        return String::new();
    }
    let kind = match t.get("kind").map(|s| s.as_str()).unwrap_or("") {
        "synthesize" | "markodoo" => "markodoo",
        _ => "tidydoo",
    };
    let q = config::adhoc().join("queue");
    let _ = std::fs::create_dir_all(&q);
    let req = serde_json::json!({"action": "s2t-replace", "file": file, "n": n, "kind": kind, "text": text});
    let _ = util::write_text(&q.join(format!("s2t-{cid}.json")), &req.to_string());
    util::log(&format!("to Obsidian: {}{n} in {file} ({} characters)", mark_of(kind), text.chars().count()));
    if !win::process_running("obsidian.exe") {
        return "closed".into();
    }
    let note = std::path::Path::new(&file).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    format!("→ {note} {}{n}", mark_of(kind))
}
