//! Drawdoo, as recodoo sees it (the Umodo-Drawdoo repository, checked out in C:\WORKSPACE\UMOD\apps\drawdoo; built
//! 2026-11-29; as python\recodoo\drawdoo.py).
//!
//! Drawdoo draws points, lines, arrows, rectangles, ellipses and free-hand lines over the screen (CapsLock & d on and
//! off, CapsLock & f hide / show, CapsLock & g a new file). While a recodoo session records, its drawing window is in
//! the screen recording (the editing marks are not), its keys never reach the capture's raw input (its hooks swallow
//! them), and clicks while it is on are drawing gestures, not clicks on programs.
//!
//! - state(recording): its state bits now (1 on, 2 shown, 4 peeking, 8 has objects, 16 glitch pixels, 32 names,
//!   64 scribbles, 128 plain strokes shown for a recording, 256 pictures cover something: `covers`); None when it isn't running. recording=true (the capture,
//!   five times a second) also tells it a recodoo records: for 2.5 s after each, everyone sees plain strokes, so the
//!   video never shows its artistic looks (F5 glitch pixels, F6 scribbles); the looks come back after.
//! - recording_ended(): the looks back at once (the capture, once the screen recorder has stopped or paused)
//! - info(): its state.json

use std::path::PathBuf;
use std::time::{Duration, Instant};

use windows_sys::Win32::UI::WindowsAndMessaging as W;

use crate::{util, win};

pub const ACTIVE: u32 = 1;
pub const VISIBLE: u32 = 2;
pub const PEEK: u32 = 4;
pub const OBJECTS: u32 = 8;
pub const PLAIN: u32 = 128;
pub const COVERS: u32 = 256;

const MSG_CMD: u32 = 0x8541;

fn send(cmd: usize) -> Option<u32> {
    send_with(cmd, 0)
}

/// Its message window. Tests: MINDOO_DRAWDOO_PID names a Drawdoo of their own beside the user's (with
/// MINDOO_DRAWDOO_DIR, where its state.json is).
fn window() -> isize {
    let Some(pid) = std::env::var("MINDOO_DRAWDOO_PID").ok().and_then(|p| p.parse::<u32>().ok()) else { return win::find_window("Drawdoo") };
    let class = win::wide("Drawdoo");
    let mut h = std::ptr::null_mut();
    loop {
        h = unsafe { W::FindWindowExW(std::ptr::null_mut(), h, class.as_ptr(), std::ptr::null()) };
        if h.is_null() || win::window_pid(h as isize) == pid {
            return h as isize;
        }
    }
}

fn send_with(cmd: usize, lparam: isize) -> Option<u32> {
    let h = window();
    if h == 0 {
        return None;
    }
    let mut res: usize = 0;
    let ok = unsafe { W::SendMessageTimeoutW(win::h(h), MSG_CMD, cmd, lparam, W::SMTO_ABORTIFHUNG, 100, &mut res) };
    if ok == 0 { None } else { Some(res as u32) }
}

/// What Drawdoo's recordings, magnifier and snips show (its F6 menu; command 30, 2026-12-04): the 11 bits of
/// drawdoo_edit::capture::BITS (record, rec_objects, rec_widgets, rec_magnifier, mag_objects, mag_widgets,
/// mag_mindoo, snip_objects, snip_widgets, snip_magnifier, snip_mindoo), after setting those in `mask` to
/// `values` (mask 0: only asks). None when Drawdoo isn't running, or is older than the command (its answer lacks
/// bit 15).
pub fn options(mask: u32, values: u32) -> Option<u32> {
    let l = (((mask & 0x7FF) as isize) << 16) | (values & 0x7FF) as isize;
    send_with(30, l).filter(|b| b & 0x8000 != 0).map(|b| b & 0x7FF)
}


/// Drawdoo's state bits, None when it isn't running (or busy). `recording`: a recodoo records (command 20, plain
/// strokes for the next 2.5 s); else only asks (command 10).
pub fn state(recording: bool) -> Option<u32> {
    send(if recording { 20 } else { 10 })
}

/// The recording is over or paused (command 21): Drawdoo's artistic look, if one is on, comes back at once.
pub fn recording_ended() {
    send(21);
}

/// Before the screen recorder starts: tells Drawdoo a recodoo records and waits until it shows plain strokes
/// (bit 128). True at once when it isn't running.
pub fn wait_plain(timeout: Duration) -> bool {
    let end = Instant::now() + timeout;
    loop {
        match state(true) {
            None => return true,
            Some(b) if b & PLAIN != 0 => return true,
            _ => {}
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

pub fn app_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("MINDOO_DRAWDOO_DIR") {
        return PathBuf::from(d);
    }
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\Anon\AppData\Local"))
        .join("Umodo")
        .join("Drawdoo")
}

/// Its state.json ({} when there is none).
pub fn info() -> serde_json::Value {
    util::read_json(&app_dir().join("state.json")).unwrap_or_else(|| serde_json::json!({}))
}

/// The pictures it shows over the programs now (its state.json; state bit 256 while there are any, 2026-12-25): each
/// {id, name, what: "screen" (CapsLock & D's picture of the screen) / "snip" / "picture", rect, file}.
pub fn covers() -> Vec<serde_json::Value> {
    info()["covers"].as_array().cloned().unwrap_or_default()
}

// --- after the session (the processing) ----------------------------------------------------------------------------

/// Where Drawdoo keeps its files: state.json's "dir", else O:\Mindoos\Drawdoos or Documents\Drawdoos.
pub fn data_dir() -> Option<PathBuf> {
    if let Some(d) = info()["dir"].as_str().map(PathBuf::from).filter(|d| d.is_dir()) {
        return Some(d);
    }
    [PathBuf::from(r"O:\Mindoos\Drawdoos"), crate::config::home().join(r"Documents\Drawdoos")].into_iter().find(|p| p.is_dir())
}

/// drawdoo.exe (for --describe).
pub fn exe() -> Option<PathBuf> {
    let mut c: Vec<PathBuf> = info()["exe"].as_str().map(PathBuf::from).into_iter().collect();
    c.push(app_dir().join("drawdoo.exe"));
    c.push(PathBuf::from(r"C:\WORKSPACE\UMOD\apps\drawdoo\target\release\drawdoo.exe"));
    c.push(PathBuf::from(r"C:\WORKSPACE\UMOD\apps\drawdoo\target\debug\drawdoo.exe"));
    c.into_iter().find(|p| p.is_file())
}

fn t_of(v: &serde_json::Value) -> f64 {
    v["t"].as_f64().unwrap_or(0.0)
}

/// The events and operations between two Unix times (ms), and the files they touched:
/// {dir, events: [...], ops: [{file, ...op}], files: {name: {snapshot, ops}}}.
pub fn for_session(start_ms: f64, end_ms: f64) -> serde_json::Value {
    use serde_json::{Value, json};
    let Some(d) = data_dir() else { return json!({"dir": null, "events": [], "ops": [], "files": {}}) };
    let evs = util::jsonl(&d.join("events.jsonl"));
    let mut events: Vec<Value> = evs.iter().filter(|e| (start_ms - 2000.0..=end_ms + 2000.0).contains(&t_of(e))).cloned().collect();
    // Which drawing had the active point when the session began (selected before it started).
    if let Some(prior) = evs.iter().filter(|e| e["ev"] == "selection" && t_of(e) < start_ms - 2000.0).next_back() {
        let mut p = prior.clone();
        p["before"] = true.into();
        events.insert(0, p);
    }
    // Drawdoos live in idexes (folders with an idex.json) since 2026-12-01; older ones in the folder itself.
    let mut folders = vec![d.clone(), d.join(".deleted")];
    if let Ok(rd) = std::fs::read_dir(&d) {
        let mut idx: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir() && p.join("idex.json").exists()).collect();
        idx.sort();
        folders.extend(idx);
    }
    let mut ops: Vec<Value> = Vec::new();
    let mut files = serde_json::Map::new();
    for folder in folders {
        let Ok(rd) = std::fs::read_dir(&folder) else { continue };
        for p in rd.flatten().map(|e| e.path()) {
            let n = win::file_name(&p);
            let Some(name) = n.strip_suffix(".ops.jsonl") else { continue };
            let fresh = std::fs::metadata(&p)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                .is_some_and(|d| d.as_millis() as f64 >= start_ms - 5000.0);
            if !fresh {
                continue;
            }
            let hits: Vec<Value> = util::jsonl(&p).into_iter().filter(|op| (start_ms..=end_ms).contains(&t_of(op))).collect();
            if !hits.is_empty() {
                files.insert(
                    name.to_string(),
                    json!({"snapshot": folder.join(format!("{name}.json")).display().to_string(), "ops": p.display().to_string()}),
                );
                for mut op in hits {
                    op["file"] = name.into();
                    ops.push(op);
                }
            }
        }
    }
    ops.sort_by(|a, b| t_of(a).total_cmp(&t_of(b)).then(a["seq"].as_i64().unwrap_or(0).cmp(&b["seq"].as_i64().unwrap_or(0))));
    json!({"dir": d.display().to_string(), "events": events, "ops": ops, "files": files})
}

/// The drawing as it was at until_ms (later operations taken back), with what each object looked like and pointed
/// at, written to `out` by drawdoo.exe --describe. Without the program: the snapshot as it is now.
pub fn describe(snapshot: &std::path::Path, until_ms: f64, out: &std::path::Path) -> bool {
    if let Some(x) = exe() {
        let mut c = std::process::Command::new(x);
        c.arg("--describe").arg(snapshot).args(["--until", &(until_ms as i64).to_string(), "--out"]).arg(out);
        if util::run(c, Duration::from_secs(60)).is_some_and(|r| r.0 == 0) && out.exists() {
            return true;
        }
    }
    std::fs::copy(snapshot, out).is_ok()
}

fn xy(p: (f64, f64)) -> String {
    format!("({}, {})", p.0.round_ties_even() as i64, p.1.round_ties_even() as i64)
}

/// 'on "Fat" (slider) in "Blender" (blender.exe)' from an object's targets.
pub fn target_words(targets: &serde_json::Value) -> String {
    let Some(ts) = targets.as_array().filter(|a| !a.is_empty()) else { return String::new() };
    // an arrow's head or a shape's centre first
    let t = ts.iter().find(|c| matches!(c["at"].as_str(), Some("head" | "centre" | "point"))).unwrap_or(&ts[0]);
    let (el, w) = (&t["element"], &t["window"]);
    let mut parts = Vec::new();
    let name = el["name"].as_str().filter(|s| !s.is_empty()).or(el["parent"]["name"].as_str()).unwrap_or("").trim().to_string();
    let typ = el["type"].as_str().unwrap_or("");
    if !name.is_empty() {
        parts.push(format!("\"{}\" ({typ})", util::cut(&name, 80)));
    } else if !typ.is_empty() {
        parts.push(format!("a {typ}"));
    }
    let (title, exe) = (w["title"].as_str().unwrap_or(""), w["exe"].as_str().unwrap_or(""));
    if !title.is_empty() || !exe.is_empty() {
        parts.push(format!("in \"{}\" ({exe})", util::cut(title, 80)));
    }
    parts.join(" ")
}

/// Where an object is, from its points: a closed shape around its centre, an arrow to its head, a line between its
/// ends, a point at itself.
pub fn shape_words(o: &serde_json::Value) -> String {
    let Some(pts) = o["points"].as_array().filter(|a| !a.is_empty()) else { return String::new() };
    let pts: Vec<(f64, f64)> = pts.iter().map(|p| (p["x"].as_f64().unwrap_or(0.0), p["y"].as_f64().unwrap_or(0.0))).collect();
    if pts.len() == 1 {
        return format!("at {}", xy(pts[0]));
    }
    let (x0, x1) = pts.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
    let (y0, y1) = pts.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.1), a.1.max(p.1)));
    if util::truthy(&o["closed"]) && pts.len() >= 3 {
        return format!("around {}, {} x {}", xy(((x0 + x1) / 2.0, (y0 + y1) / 2.0)), (x1 - x0).round_ties_even() as i64, (y1 - y0).round_ties_even() as i64);
    }
    if util::truthy(&o["arrow"]) {
        return format!("from {} pointing at {}", xy(pts[0]), xy(pts[pts.len() - 1]));
    }
    format!("from {} to {}", xy(pts[0]), xy(pts[pts.len() - 1]))
}
