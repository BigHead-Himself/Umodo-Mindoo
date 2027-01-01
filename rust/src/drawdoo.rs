//! Drawdoo, as recodoo sees it (the Umodo-Drawdoo repository, checked out in C:\WORKSPACE\UMOD\apps\drawdoo; built
//! 2026-11-29; as python\recodoo\drawdoo.py).
//!
//! Drawdoo draws points, lines, arrows, rectangles, ellipses and free-hand lines over the screen (CapsLock & d on and
//! off, CapsLock & f hide / show, CapsLock & g a new file). While a recodoo session records, its drawing window is in
//! the screen recording (the editing marks are not), its keys never reach the capture's raw input (its hooks swallow
//! them), and clicks while it is on are drawing gestures, not clicks on programs.
//!
//! - state(recording): its state bits now (1 on, 2 shown, 4 peeking, 8 has objects, 16 glitch pixels, 32 names,
//!   64 scribbles, 128 plain strokes shown for a recording, 256 pictures cover something: `covers` in info()); None when it isn't running. recording=true (the capture,
//!   five times a second) also tells it a recodoo records: for 2.5 s after each, everyone sees plain strokes, so the
//!   video never shows its artistic looks (F5 glitch pixels, F6 scribbles); the looks come back after.
//! - recording_ended(): the looks back at once (the capture, once the screen recorder has stopped or paused)
//! - info(): what it shows now, the last record of its track `draw.view`
//!
//! Its files are in Umodo's file formats (Umodo-Core, `formats/`: draw.md, track.md, kinds.md).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use umodo_formats::history::{FOUND, History, Past};
use umodo_formats::tracks::{self, Tracks};
use windows_sys::Win32::UI::WindowsAndMessaging as W;

use crate::{files, util, win};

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
/// MINDOO_DRAWDOO_DIR, the folder with its tracks).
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

/// What it notes down while it runs.
fn noted() -> Tracks {
    Tracks::new(&app_dir().join("tracks"), &tracks::device(), "drawdoo")
}

/// What it shows: on, shown, the drawdoo, the folder of its ideks, covers ... ({}: nobody knows).
pub fn info() -> Value {
    noted().last("draw.view").and_then(|r| r.v).filter(|v| v.is_object()).unwrap_or_else(|| json!({}))
}

/// The pictures it shows over the programs now (state bit 256 while there are any, 2026-12-25): each {object, name,
/// what: "screen" (CapsLock & D's picture of the screen) / "snip" / "picture", rect, file}.
pub fn covers() -> Vec<Value> {
    files::inward(info()["covers"].take()).as_array().cloned().unwrap_or_default()
}

// --- after the session (the processing) ----------------------------------------------------------------------------

/// Where Drawdoo keeps its ideks: where it says, else O:\Mindoos\Drawdoos or Documents\Drawdoos.
pub fn data_dir() -> Option<PathBuf> {
    if let Some(d) = info()["folder"].as_str().map(PathBuf::from).filter(|d| d.is_dir()) {
        return Some(d);
    }
    [PathBuf::from(r"O:\Mindoos\Drawdoos"), crate::config::home().join(r"Documents\Drawdoos")].into_iter().find(|p| p.is_dir())
}

/// The program of Drawdoo (for --describe): the one that wrote the newest track, else where it is installed or built. Free mode
/// was a program of its own until 2027.
pub fn exe() -> Option<PathBuf> {
    let at = app_dir().join("tracks").join(tracks::device()).join(r"drawdoo\draw.view");
    let newest = std::fs::read_dir(at).into_iter().flatten().flatten().map(|e| e.path()).max();
    let mut c: Vec<PathBuf> = newest.and_then(|p| Some(files::source(&p)?["exe"].as_str()?.into())).into_iter().collect();
    for dir in [app_dir(), PathBuf::from(r"C:\WORKSPACE\UMOD\apps\drawdoo\target\release"), PathBuf::from(r"C:\WORKSPACE\UMOD\apps\drawdoo\target\debug")] {
        c.extend(["umodo-drawdoo.exe", "drawdoo.exe"].map(|n| dir.join(n)));
    }
    c.into_iter().find(|p| p.is_file())
}

/// What happened in Drawdoo during a session. All times in milliseconds since 1970.
#[derive(Default)]
pub struct Found {
    /// What it showed (`draw.view`), whenever that changed; the first can be from before the session.
    pub views: Vec<(f64, Value)>,
    /// Its selection, whenever it changed: {t, file, active, selected}, the first with `before` if it was so already.
    pub selections: Vec<Value>,
    /// What was done, in order: the steps of the histories, each with the drawdoo's `file` (its name) and `path`, and
    /// `object`: what it was about, as it was right after it.
    pub steps: Vec<Value>,
    /// The drawdoos that were changed.
    pub files: BTreeMap<String, PathBuf>,
}

/// `C:\...\drawdoo-00012.draw`: "drawdoo-00012".
pub fn name_of(path: &str) -> String {
    let n = win::file_name(Path::new(path));
    n.strip_suffix(".draw").unwrap_or(&n).to_string()
}

pub fn for_session(start_ms: f64, end_ms: f64) -> Found {
    let (from, to) = ((start_ms * 1000.0) as i64, (end_ms * 1000.0) as i64);
    let mut out = Found::default();
    let ms = |r: &umodo_formats::types::track::Record| r.t.micros().unwrap_or(0) as f64 / 1000.0;
    for r in noted().between("draw.view", from, to) {
        out.views.push((ms(&r), r.v.unwrap_or_default()));
    }
    for r in noted().between("draw.selection", from - 2_000_000, to + 2_000_000) {
        let t = ms(&r);
        let Some(mut v) = r.v.filter(|v| v.is_object()) else { continue };
        if t < start_ms - 2000.0 {
            // Which drawing had the active point when the session began.
            v["before"] = true.into();
        }
        v["t"] = t.into();
        v["file"] = v["drawdoo"].as_str().map(name_of).unwrap_or_default().into();
        out.selections.push(v);
    }
    let Some(d) = data_dir() else { return out };
    // Drawdoos live in ideks, folders in the drawdoos folder; those of snips in `snips`.
    let folders = |d: &Path| -> Vec<PathBuf> {
        let mut l: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        l.sort();
        l
    };
    for folder in folders(&d).into_iter().chain(folders(&d.join("snips"))) {
        for p in std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|e| e.path()) {
            let n = win::file_name(&p);
            let Some(draw) = n.strip_suffix(".tcore").filter(|n| n.ends_with(".draw")) else { continue };
            // A file that was written last before the session has nothing from it.
            if umodo_formats::history::written(&p).is_none_or(|t| t < from - 5_000_000) {
                continue;
            }
            let draw = folder.join(draw);
            let steps = steps_of(&draw, from, to);
            if !steps.is_empty() {
                out.files.insert(name_of(&draw.to_string_lossy()), draw);
                out.steps.extend(steps);
            }
        }
    }
    out.steps.sort_by(|a, b| a["t"].as_f64().unwrap_or(0.0).total_cmp(&b["t"].as_f64().unwrap_or(0.0)));
    out
}

/// The steps of one drawdoo between two moments (in microseconds).
fn steps_of(draw: &Path, from: i64, to: i64) -> Vec<Value> {
    let Ok(h) = History::load(draw, None) else { return vec![] };
    let now = umodo_formats::disk::read(draw).ok().and_then(|t| Some(umodo_formats::json::read(&t).ok()?.0)).unwrap_or_default();
    let (name, path) = (name_of(&draw.to_string_lossy()), draw.display().to_string());
    // From how it is now back to the session, a step at a time: a step only holds what it changed.
    let mut past = Past::new(now);
    let mut out = vec![];
    for s in h.steps.iter().rev() {
        let t = s.t.micros().unwrap_or(0);
        if t < from {
            break;
        }
        if t <= to && s.did.as_deref() != Some(FOUND) {
            let mut v = serde_json::to_value(s).unwrap_or_default();
            let mut ids: Vec<&str> = s.changes.iter().filter_map(|c| c.id.as_deref()).collect();
            ids.sort();
            ids.dedup();
            if let [id] = ids[..] {
                v["object"] = past.thing(id).cloned().unwrap_or_default();
            }
            v["t"] = (t as f64 / 1000.0).into();
            v["file"] = name.clone().into();
            v["path"] = path.clone().into();
            out.push(v);
        }
        past.back(s);
    }
    out.reverse();
    out
}

/// How many steps of a drawdoo came after a moment (ms).
pub fn later(draw: &Path, ms: f64) -> usize {
    History::load(draw, None).map_or(0, |h| h.steps.iter().filter(|s| s.t.micros().is_some_and(|t| t as f64 > ms * 1000.0)).count())
}

/// The drawing as it was at until_ms (later steps taken back), with what each object looked like and pointed at,
/// written to `out` by Drawdoo's program (--describe). Without that: as it is now.
pub fn describe(draw: &Path, until_ms: f64, out: &Path) -> bool {
    if let Some(x) = exe() {
        let mut c = std::process::Command::new(x);
        c.arg("--describe").arg(draw).args(["--until", &(until_ms as i64).to_string(), "--out"]).arg(out);
        if util::run(c, Duration::from_secs(60)).is_some_and(|r| r.0 == 0) && out.exists() {
            return true;
        }
    }
    std::fs::copy(draw, out).is_ok()
}

/// What changed in how the user sees the drawings, from what Drawdoo showed one after the other.
pub fn seen_lines(views: &[(f64, Value)]) -> Vec<(f64, &'static str)> {
    let mut out = vec![];
    for w in views.windows(2) {
        let ((_, was), (t, is)) = (&w[0], &w[1]);
        if !was.is_object() || !is.is_object() {
            continue; // it began or ended
        }
        let changed = |k: &str| util::truthy(&was[k]) != util::truthy(&is[k]);
        if changed("shown") && (util::truthy(&was["objects"]) || util::truthy(&is["objects"])) {
            out.push((*t, if util::truthy(&is["shown"]) { "✏️ drawings shown" } else { "✏️ drawings hidden" }));
        }
        if changed("names") {
            out.push((*t, if util::truthy(&is["names"]) { "✏️ names shown above the selected drawings (Space+N)" } else { "✏️ names hidden" }));
        }
        if was["look"] != is["look"] {
            out.push((*t, match is["look"].as_str() {
                Some("glitch") => "✏️ the user sees the drawings as glitchy pixels (F5; the video shows plain strokes)",
                Some("scribbles") => "✏️ the user sees the drawings as pencil scribbles (F6; the video shows plain strokes)",
                _ => "✏️ the drawings are smooth strokes again",
            }));
        }
    }
    out
}

/// The points of an object: [x, y], or {"at": [x, y], ...} for one that has more to say.
fn points(o: &Value) -> Vec<(f64, f64)> {
    let one = |p: &Value| {
        let p = if p.is_object() { &p["at"] } else { p };
        Some((p[0].as_f64()?, p[1].as_f64()?))
    };
    o["points"].as_array().into_iter().flatten().filter_map(one).collect()
}

/// Left, top, right, bottom.
fn extent(pts: &[(f64, f64)]) -> (f64, f64, f64, f64) {
    pts.iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |a, p| (a.0.min(p.0), a.1.min(p.1), a.2.max(p.0), a.3.max(p.1)))
}

/// The middle of an object.
pub fn middle(o: &Value) -> Option<(f64, f64)> {
    let pts = points(o);
    let (l, t, r, b) = extent(&pts);
    (!pts.is_empty()).then_some(((l + r) / 2.0, (t + b) / 2.0))
}

fn xy(p: (f64, f64)) -> String {
    format!("({}, {})", p.0.round_ties_even() as i64, p.1.round_ties_even() as i64)
}

/// 'on "Fat" (slider) in "Blender" (blender.exe)' from what an object points at (its `points-at`).
pub fn target_words(points_at: &Value) -> String {
    let Some(ts) = points_at.as_array().filter(|a| !a.is_empty()) else { return String::new() };
    // What an arrow's end or the inside of a closed shape is on comes first.
    let t = ts.iter().find(|t| matches!(t["by"].as_str(), Some("end" | "inside"))).unwrap_or(&ts[0]);
    let text = |k: &str| t[k].as_str().unwrap_or("").trim().to_string();
    let mut parts = Vec::new();
    let (name, typ) = (if text("element").is_empty() { text("within") } else { text("element") }, text("type"));
    if !name.is_empty() {
        parts.push(format!("\"{}\" ({typ})", util::cut(&name, 80)));
    } else if !typ.is_empty() {
        parts.push(format!("a {typ}"));
    }
    let (title, app) = (text("window"), text("app"));
    if !title.is_empty() || !app.is_empty() {
        parts.push(format!("in \"{}\" ({app})", util::cut(&title, 80)));
    }
    parts.join(" ")
}

/// Where an object is, from its points: a closed shape around its centre, an arrow to its head, a line between its
/// ends, a point at itself.
pub fn shape_words(o: &Value) -> String {
    let pts = points(o);
    if pts.len() < 2 {
        return pts.first().map(|p| format!("at {}", xy(*p))).unwrap_or_default();
    }
    let (x0, y0, x1, y1) = extent(&pts);
    if util::truthy(&o["closed"]) && pts.len() >= 3 {
        return format!("around {}, {} x {}", xy(((x0 + x1) / 2.0, (y0 + y1) / 2.0)), (x1 - x0).round_ties_even() as i64, (y1 - y0).round_ties_even() as i64);
    }
    if util::truthy(&o["arrow"]) {
        return format!("from {} pointing at {}", xy(pts[0]), xy(pts[pts.len() - 1]));
    }
    format!("from {} to {}", xy(pts[0]), xy(pts[pts.len() - 1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_done_to_a_drawdoo() {
        let d = std::env::temp_dir().join(format!("mindoo-drawdoo-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let draw = d.join("drawdoo-00007.draw");
        let object = |points: Value| json!({"object": "arrow", "id": "ab12", "name": "arrow-1", "arrow": true, "points": points});
        let (mut h, mut now) = (History::new("drawdoo-00007.draw", Some("draw.op")), json!({"umodo": "draw/1", "objects": []}));
        let mut step = |to: Value, did: &str, t: i64| {
            let r = h.note(&now, &to, "user", did, &format!("{did} arrow-1")).unwrap();
            r.t = umodo_formats::types::track::Moment::Micros(t);
            now = to;
        };
        step(json!({"umodo": "draw/1", "objects": [object(json!([[10, 10], [50, 20]]))]}), "drew", 1_000_000);
        step(json!({"umodo": "draw/1", "objects": [object(json!([[10, 10], {"at": [90, 20], "width": 5}]))]}), "moved", 2_000_000);
        step(json!({"umodo": "draw/1", "objects": []}), "deleted-points", 9_000_000);
        h.save(&draw).unwrap();
        std::fs::write(&draw, now.to_string()).unwrap();
        let steps = steps_of(&draw, 500_000, 3_000_000);
        let said: Vec<_> = steps.iter().map(|s| (s["t"].as_f64().unwrap(), s["did"].as_str().unwrap(), s["file"].as_str().unwrap(), shape_words(&s["object"]))).collect();
        assert_eq!(said, [
            (1000.0, "drew", "drawdoo-00007", "from (10, 10) pointing at (50, 20)".to_string()),
            (2000.0, "moved", "drawdoo-00007", "from (10, 10) pointing at (90, 20)".to_string()),
        ]);
        assert_eq!(later(&draw, 3000.0), 1);
        assert_eq!((middle(&steps[1]["object"]), middle(&Value::Null)), (Some((50.0, 15.0)), None));
        let at = json!([{"by": "start", "at": [1, 1], "window": "Notes"}, {"by": "end", "at": [9, 9], "window": "Blender", "app": "blender.exe", "element": "Fat", "type": "slider"}]);
        assert_eq!(target_words(&at), "\"Fat\" (slider) in \"Blender\" (blender.exe)");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn what_the_user_sees_of_it() {
        let views = [
            (0.0, Value::Null),
            (1.0, json!({"on": true, "shown": true, "objects": 0})),
            (2.0, json!({"on": true, "shown": true, "objects": 1, "names": true})),
            (3.0, json!({"on": true, "shown": false, "objects": 1, "names": true, "look": "glitch"})),
            (4.0, json!({"on": false, "shown": true, "objects": 1, "names": true})),
        ];
        let said: Vec<_> = seen_lines(&views).into_iter().map(|(t, l)| (t, l.trim_start_matches("✏️ ").split(" (").next().unwrap())).collect();
        assert_eq!(said, [
            (2.0, "names shown above the selected drawings"),
            (3.0, "drawings hidden"),
            (3.0, "the user sees the drawings as glitchy pixels"),
            (4.0, "drawings shown"),
            (4.0, "the drawings are smooth strokes again"),
        ]);
    }
}
