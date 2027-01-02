//! Mindoo's files, in Umodo's file formats. The folder `formats/` of Umodo-Core describes them: `recodoo.md`, `track.md`,
//! `settings.md`, and `kinds.md` says what the records of a session hold.
//!
//! In a session's folder:
//! - `_.recodoo`: the session: its name, what was chosen in the menu, how far it is. The daemon and the processing write it.
//! - `capture.recodoo`: what was recorded, from when to when, with its pauses. Only the capture writes it.
//! - `input.tcore`, `mouse.tcore`, `windows.tcore` ...: what happened, one line per record.
//!
//! In the folder of a finished recodoo: `_.recodoo`, with its task file, its projects, the AIs and the issues.
//!
//! Inside Mindoo they keep the shape that its code works with: the times of a session in milliseconds since it began, names
//! with underscores, rectangles as left, top, right, bottom. What Umodo's formats have a key for is written with that key, and
//! everything else as a key of Mindoo's own ("mindoo:auto-ai2"). What others wrote into a file stays there.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use umodo_formats::time::{read_utc, utc_text};
use umodo_formats::types::track::{Shape, TrackHead};
use umodo_formats::{doc::Lines, tracks};

use crate::util;

/// The session, or the finished recodoo, that a folder holds.
pub const RECODOO: &str = "_.recodoo";
/// What the capture recorded.
pub const CAPTURE: &str = "capture.recodoo";
const OWN: &str = "mindoo:";
/// A key of somebody else, while Mindoo has the file in hand.
const OTHERS: &str = "=";

/// Mindoo's names with several words. In files they have hyphens.
const NAMES: &[&str] = &[
    "ai1_branch", "ai1_effort", "ai1_model", "ai2_effort", "ai2_model", "ai2_since", "auto_ai2", "branch_text", "cached_same", "chat_words",
    "checked_out", "drawdoo_info", "duration_s", "file_only", "foreground_at_start", "image_error", "issues_switch", "list_ms", "lookup_ms",
    "manual_review", "new_branch", "starts_at", "out_dir", "paused_s", "prompt_file", "screen_restarts", "start_local", "text_file", "video_start", "voice_start", "whisper_s", "window_at",
    "work_branch",
];

type Keys = Map<String, Value>;

// --- names, places and times -----------------------------------------------------------------------------------------

fn numbers<const N: usize>(v: &Value) -> Option<[f64; N]> {
    let l = v.as_array()?.iter().map(|x| x.as_f64()).collect::<Option<Vec<f64>>>()?;
    l.try_into().ok()
}

fn number(x: f64) -> Value {
    if x.fract() == 0.0 && x.abs() < 1e15 { (x as i64).into() } else { x.into() }
}

/// An area as files have it: left, top, width, height.
fn area(v: &Value) -> Option<Value> {
    numbers::<4>(v).map(|[l, t, r, b]| json!([number(l), number(t), number(r - l), number(b - t)]))
}

/// As Mindoo's code has it: left, top, right, bottom.
fn rect(v: &Value) -> Option<Value> {
    numbers::<4>(v).map(|[l, t, w, h]| json!([number(l), number(t), number(l + w), number(t + h)]))
}

/// The names of what is an area, or a list of them: in Mindoo, and in files.
const AREAS: &[(&str, &str)] = &[("rect", "area"), ("work", "work-area"), ("seen", "seen")];

fn areas(v: &Value, one: fn(&Value) -> Option<Value>) -> Option<Value> {
    one(v).or_else(|| v.as_array()?.iter().map(one).collect::<Option<Vec<_>>>().map(Value::from))
}

/// The names (Mindoo's) of what can be a path, or a list of them. Files have `/` in paths, Windows has `\`.
const PATHS: &[&str] = &["cwd", "drawdoo", "file", "files", "focused", "folder", "out_dir", "path", "prompt_file", "raw", "recodoo", "selected", "staging"];

/// Whole paths with this sign between their folders. What isn't one stays.
fn with_sign(v: Value, sign: &str) -> Value {
    match v {
        Value::String(s) if matches!(s.as_bytes(), [d, b':', b'\\' | b'/', ..] if d.is_ascii_alphabetic()) || s.starts_with(r"\\") || s.starts_with("//") => s.replace(['\\', '/'], sign).into(),
        Value::Array(l) => l.into_iter().map(|v| with_sign(v, sign)).collect(),
        v => v,
    }
}

/// A key as the files have it, with what it holds.
fn out_pair(k: String, v: Value) -> (String, Value) {
    if let Some(((_, name), v)) = AREAS.iter().find(|a| a.0 == k).and_then(|a| Some((a, areas(&v, area)?))) {
        return (name.to_string(), v);
    }
    let v = if PATHS.contains(&k.as_str()) { with_sign(v, "/") } else { v };
    (if NAMES.contains(&k.as_str()) { k.replace('_', "-") } else { k }, outward(v))
}

/// A key as Mindoo's code has it.
fn in_pair(k: String, v: Value) -> (String, Value) {
    if let Some(((name, _), v)) = AREAS.iter().find(|a| a.1 == k).and_then(|a| Some((a, areas(&v, rect)?))) {
        return (name.to_string(), v);
    }
    let k = own_name(k);
    let v = if PATHS.contains(&k.as_str()) { with_sign(v, "\\") } else { v };
    (k, inward(v))
}

/// As the files have it.
fn outward(v: Value) -> Value {
    match v {
        Value::Object(m) => m.into_iter().map(|(k, v)| out_pair(k, v)).collect::<Keys>().into(),
        Value::Array(l) => l.into_iter().map(outward).collect::<Vec<_>>().into(),
        v => v,
    }
}

/// As Mindoo's code has it.
pub fn inward(v: Value) -> Value {
    match v {
        Value::Object(m) => m.into_iter().map(|(k, v)| in_pair(k, v)).collect::<Keys>().into(),
        Value::Array(l) => l.into_iter().map(inward).collect::<Vec<_>>().into(),
        v => v,
    }
}

fn own_name(k: String) -> String {
    let u = k.replace('-', "_");
    if NAMES.contains(&u.as_str()) { u } else { k }
}

/// Seconds since 1970 as microseconds.
pub fn micros(seconds: f64) -> i64 {
    (seconds * 1e6).round() as i64
}

/// This moment, as files say it.
pub fn now() -> Value {
    moment(&util::now_s().into())
}

/// Seconds since 1970 as files say them.
pub fn moment(v: &Value) -> Value {
    v.as_f64().filter(|s| *s > 0.0).map_or(Value::Null, |s| utc_text(micros(s)).into())
}

fn seconds(v: &Value) -> Value {
    v.as_str().and_then(read_utc).map_or(Value::Null, |t| (t as f64 / 1e6).into())
}

/// The moments in what a recording says of its parts.
fn moments(v: Value, one: fn(&Value) -> Value) -> Value {
    match v {
        Value::Object(m) => m
            .into_iter()
            .map(|(k, v)| {
                let v = if ["started", "ended", "video_start", "voice_start"].contains(&k.as_str()) { one(&v) } else { moments(v, one) };
                (k, v)
            })
            .filter(|(_, v)| !v.is_null())
            .collect::<Keys>()
            .into(),
        Value::Array(l) => l.into_iter().map(|v| moments(v, one)).collect(),
        v => v,
    }
}

// --- the recodoo files -----------------------------------------------------------------------------------------------

fn put(m: &mut Keys, k: &str, v: Value) {
    let nothing = match &v {
        Value::Null => true,
        Value::String(s) => s.is_empty(),
        Value::Array(l) => l.is_empty(),
        Value::Object(o) => o.is_empty(),
        _ => false,
    };
    if !nothing {
        m.insert(k.into(), v);
    }
}

fn take(m: &mut Keys, k: &str) -> Value {
    m.shift_remove(k).unwrap_or_default()
}

/// Everything that has no key of Umodo's.
fn rest(out: &mut Keys, m: Keys) {
    for (k, v) in m {
        match k.strip_prefix(OTHERS) {
            Some(k) => drop(out.insert(k.into(), v)),
            None => {
                let (k, v) = out_pair(k, v);
                put(out, &format!("{OWN}{k}"), v);
            }
        }
    }
}

fn from_rest(out: &mut Keys, m: Keys) {
    for (k, v) in m {
        match k.strip_prefix(OWN) {
            Some(k) => out.extend([in_pair(k.into(), v)]),
            None if k == "umodo" => {}
            None => drop(out.insert(format!("{OTHERS}{k}"), v)),
        }
    }
}

/// The projects with their branches; `folder`: where the work is.
fn places(targets: &Value, folder: &Value) -> Value {
    let mut out: Vec<Value> = vec![];
    for t in targets.as_array().into_iter().flatten() {
        let mut p = Keys::new();
        put(&mut p, "title", t["project"].clone());
        match t["branch"].as_str().unwrap_or_default() {
            "+new" => put(&mut p, "mindoo:new-branch", true.into()),
            b => match b.split_once(':').filter(|(repo, _)| repo.contains('/')) {
                Some((repo, b)) => {
                    put(&mut p, "branch", b.into());
                    put(&mut p, "web", format!("https://github.com/{repo}").into());
                }
                None => put(&mut p, "branch", b.into()),
            },
        }
        out.push(p.into());
    }
    if out.is_empty() && folder.is_string() {
        out.push(json!({}));
    }
    if let Some(p) = out.first_mut().and_then(|p| p.as_object_mut()) {
        put(p, "folder", with_sign(folder.clone(), "/"));
    }
    // Nothing was chosen, so there is nothing to say.
    if out.len() == 1 && out[0] == json!({}) { json!([]) } else { out.into() }
}

fn targets(places: &Value) -> (Value, Value) {
    let l = places.as_array().map(Vec::as_slice).unwrap_or_default();
    let one = |p: &Value| {
        let b = p["branch"].as_str().unwrap_or_default();
        let branch = match p["web"].as_str().and_then(|w| w.strip_prefix("https://github.com/")) {
            _ if p["mindoo:new-branch"] == true => "+new".into(),
            Some(repo) if !b.is_empty() => format!("{}:{b}", repo.trim_end_matches('/')),
            _ => b.to_string(),
        };
        json!({"project": p["title"].as_str().unwrap_or_default(), "branch": branch})
    };
    let folder = with_sign(l.iter().map(|p| p["folder"].clone()).find(|f| f.is_string()).unwrap_or_default(), "\\");
    (l.iter().map(one).collect(), folder)
}

const WRITES: &str = "write the task";
const DOES: &str = "do the task";
const BOTH: &str = "write and do the task";

fn worker(does: &str, model: Value, effort: Value, account: Value) -> Value {
    let mut m = Keys::new();
    put(&mut m, "does", does.into());
    put(&mut m, "model", model);
    put(&mut m, "effort", effort);
    put(&mut m, "account", account);
    m.into()
}

/// The AIs. With one stage, one of them does both.
fn workers(m: &mut Keys) -> Value {
    let mut one = take(m, "ai1");
    let mut get = |k: &str, own: &str| if one[k].is_null() { take(m, own) } else { one[k].take() };
    let (model, effort, account) = (get("model", "ai1_model"), get("effort", "ai1_effort"), get("account", "ai1_account"));
    let (model2, effort2) = (take(m, "ai2_model"), take(m, "ai2_effort"));
    match take(m, "dual_stage") {
        Value::Null if [&model, &model2, &account].iter().all(|v| v.is_null()) => Value::Null,
        Value::Bool(false) => {
            // The sliders of the AI that isn't there keep where they were.
            if model2 != model || effort2 != effort {
                put(m, "ai2_model", model2);
                put(m, "ai2_effort", effort2);
            }
            json!([worker(BOTH, model, effort, account)])
        }
        _ => json!([worker(WRITES, model, effort, account), worker(DOES, model2, effort2, Value::Null)]),
    }
}

fn from_workers(ai: &Value, m: &mut Keys) {
    let Some(l) = ai.as_array().filter(|l| !l.is_empty()) else { return };
    let find = |does: &str| l.iter().find(|w| w["does"] == does);
    let both = find(BOTH);
    m.insert("dual_stage".into(), both.is_none().into());
    let mut give = |w: &Value, a: &str| {
        for k in ["model", "effort", "account"] {
            if let Some(v) = w.get(k) {
                m.entry(format!("{a}_{k}")).or_insert(v.clone());
            }
        }
    };
    if let Some(w) = both.or(find(WRITES)) {
        give(w, "ai1");
    }
    if let Some(w) = find(DOES) {
        give(w, "ai2");
    }
}

/// What the daemon and the processing know about a session.
fn session_out(mut m: Keys) -> Keys {
    let mut o = Keys::new();
    o.insert("umodo".into(), "recodoo/1".into());
    put(&mut o, "id", take(&mut m, "id"));
    put(&mut o, "title", take(&mut m, "name"));
    put(&mut o, "from", moment(&take(&mut m, "start")));
    put(&mut o, "to", moment(&take(&mut m, "end")));
    let (mut closed, mut open) = (vec![], Value::Null);
    for p in take(&mut m, "pauses").as_array().into_iter().flatten() {
        match (moment(&p["start"]), moment(&p["end"])) {
            (from, Value::Null) => open = from,
            (from, to) => closed.push(json!([from, to])),
        }
    }
    put(&mut o, "pauses", closed.into());
    put(&mut o, "places", places(&take(&mut m, "targets"), &Value::Null));
    put(&mut o, "ai", workers(&mut m));
    put(&mut o, "mindoo:paused-since", open);
    rest(&mut o, m);
    o
}

fn session_in(mut o: Keys) -> Keys {
    let mut m = Keys::new();
    put(&mut m, "id", take(&mut o, "id"));
    put(&mut m, "name", take(&mut o, "title"));
    put(&mut m, "start", seconds(&take(&mut o, "from")));
    put(&mut m, "end", seconds(&take(&mut o, "to")));
    let mut pauses: Vec<Value> = take(&mut o, "pauses").as_array().into_iter().flatten().map(|p| json!({"start": seconds(&p[0]), "end": seconds(&p[1])})).collect();
    if let from @ Value::Number(_) = seconds(&take(&mut o, "mindoo:paused-since")) {
        pauses.push(json!({"start": from}));
    }
    m.insert("pauses".into(), pauses.into());
    put(&mut m, "targets", targets(&take(&mut o, "places")).0);
    let ai = take(&mut o, "ai");
    from_rest(&mut m, o);
    from_workers(&ai, &mut m);
    m
}

/// What the capture recorded. Its `epoch0`: when the clock of the session began, which all its times count from.
fn capture_out(mut m: Keys) -> Keys {
    let mut o = Keys::new();
    let start = take(&mut m, "epoch0");
    let at = |ms: &Value| ms.as_f64().map_or(Value::Null, |ms| moment(&json!(start.as_f64().unwrap_or(0.0) + ms / 1000.0)));
    o.insert("umodo".into(), "recodoo/1".into());
    put(&mut o, "about", "What was recorded in this session. What came of it is in the file beside this one, _.recodoo.".into());
    put(&mut o, "from", moment(&start));
    put(&mut o, "to", moment(&take(&mut m, "ended")));
    put(&mut o, "tracks", take(&mut m, "streams").as_array().into_iter().flatten().filter_map(|s| Some(track_name(kind_of(s.as_str()?)?.0))).collect::<Vec<_>>().into());
    let (mut closed, mut open) = (vec![], Value::Null);
    for p in take(&mut m, "pauses").as_array().into_iter().flatten() {
        match (at(&p["t"]), at(&p["t_end"])) {
            (from, Value::Null) => open = from,
            (from, to) => closed.push(json!([from, to])),
        }
    }
    put(&mut o, "pauses", closed.into());
    let mut media = vec![];
    let mut recorded = |file: &str, shows: &str, from: Value, words: bool| {
        let mut r = Keys::new();
        put(&mut r, "file", file.into());
        put(&mut r, "shows", shows.into());
        put(&mut r, "from", moment(&from));
        if words {
            put(&mut r, "words", "words.tcore".into());
        }
        media.push(Value::from(r));
    };
    if m.get("screen").is_some_and(|s| s["ok"] == true) {
        recorded("screen.mkv", "screen", m["screen"]["video_start"].take(), false);
    }
    if let Some(v) = m.get_mut("voice").filter(|v| v["file"].is_string()) {
        let file = v["file"].take();
        recorded(file.as_str().unwrap_or("voice.flac"), "voice", v["start"].take(), true);
    }
    put(&mut o, "media", media.into());
    put(&mut o, "mindoo:paused-since", open);
    for k in ["screen", "voice"] {
        if let Some(v) = m.get_mut(k).and_then(|v| v.as_object_mut()) {
            v.retain(|_, v| !v.is_null());
        }
    }
    if let Some(v) = m.get_mut("segments") {
        *v = moments(v.take(), moment);
    }
    rest(&mut o, m);
    o
}

fn capture_in(mut o: Keys) -> Keys {
    let mut m = Keys::new();
    let start = seconds(&take(&mut o, "from"));
    let from = start.as_f64().unwrap_or(0.0);
    let ms = |v: &Value| seconds(v).as_f64().map_or(Value::Null, |s| (((s - from) * 1e6).round() / 1e3).into());
    put(&mut m, "epoch0", start);
    m.insert("ended".into(), seconds(&take(&mut o, "to")));
    let mut pauses: Vec<Value> = take(&mut o, "pauses").as_array().into_iter().flatten().map(|p| json!({"start": seconds(&p[0]), "t": ms(&p[0]), "t_end": ms(&p[1])})).collect();
    let open = take(&mut o, "mindoo:paused-since");
    if open.is_string() {
        pauses.push(json!({"start": seconds(&open), "t": ms(&open)}));
    }
    m.insert("pauses".into(), pauses.into());
    let media = take(&mut o, "media");
    for k in ["about", "tracks"] {
        take(&mut o, k);
    }
    from_rest(&mut m, o);
    if let Some(v) = m.get_mut("segments") {
        *v = moments(v.take(), seconds);
    }
    for r in media.as_array().into_iter().flatten() {
        let (k, at) = if r["shows"] == "voice" { ("voice", "start") } else { ("screen", "video_start") };
        let v = m.entry(k).or_insert_with(|| json!({}));
        if v.is_object() {
            v[at] = seconds(&r["from"]);
            if k == "voice" {
                v["file"] = r["file"].clone();
            }
        }
    }
    m
}

/// A finished recodoo, in its own folder. (And what AI1 writes of it: see prompts\recodoo-ai1.md.)
fn filed_out(mut m: Keys) -> Keys {
    let mut o = Keys::new();
    o.insert("umodo".into(), "recodoo/1".into());
    put(&mut o, "id", take(&mut m, "recodoo").as_u64().map_or(Value::Null, |n| format!("recodoo-{n:05}").into()));
    put(&mut o, "title", take(&mut m, "title"));
    let created = m.get("created").cloned().unwrap_or_default();
    let from = take(&mut m, "start");
    put(&mut o, "from", moment(if from.is_null() { &created } else { &from }));
    put(&mut o, "to", moment(&take(&mut m, "end")));
    put(&mut o, "summary", take(&mut m, "summary"));
    put(&mut o, "task", take(&mut m, "file"));
    // `project` and `projects` follow from these.
    let (one, all) = (take(&mut m, "project"), take(&mut m, "projects"));
    let mut t = take(&mut m, "targets");
    if t.as_array().is_none_or(|l| l.is_empty()) {
        let l = if all.is_array() { all } else { json!([one]) };
        t = l.as_array().into_iter().flatten().filter(|p| p.is_string()).map(|p| json!({"project": p, "branch": ""})).collect();
    }
    put(&mut o, "places", places(&t, &take(&mut m, "cwd")));
    put(&mut o, "ai", workers(&mut m));
    let shots = take(&mut m, "screenshots");
    let mut files: Vec<Value> = shots.as_array().into_iter().flatten().filter_map(|s| Some(format!("screenshots/{}", s.as_str()?).into())).collect();
    files.extend(take(&mut m, "files").as_array().into_iter().flatten().cloned());
    put(&mut o, "files", files.into());
    put(&mut o, "commands", take(&mut m, "commands"));
    let mut issues: Vec<Value> = take(&mut m, "=issues").as_array().cloned().unwrap_or_default();
    addresses(m.get("github").unwrap_or(&Value::Null), &mut issues);
    put(&mut o, "issues", issues.into());
    put(&mut o, "mindoo:created", moment(&take(&mut m, "created")));
    if let Some(l) = m.get_mut("chosen").and_then(|c| c.as_object_mut()) {
        // As in the session.
        let t = places(&take(l, "targets"), &Value::Null);
        put(l, "places", t);
        l.retain(|_, v| !v.is_null() && v != "");
    }
    rest(&mut o, m);
    o
}

fn filed_in(mut o: Keys) -> Keys {
    let mut m = Keys::new();
    let id = take(&mut o, "id");
    put(&mut m, "recodoo", id.as_str().and_then(|s| s.rsplit('-').next()?.parse::<u64>().ok()).map_or(Value::Null, Value::from));
    for (k, to) in [("title", "title"), ("summary", "summary"), ("task", "file"), ("commands", "commands")] {
        put(&mut m, to, take(&mut o, k));
    }
    put(&mut m, "start", seconds(&take(&mut o, "from")));
    put(&mut m, "end", seconds(&take(&mut o, "to")));
    let (t, folder) = targets(&take(&mut o, "places"));
    let projects: Vec<String> = t.as_array().into_iter().flatten().filter_map(|t| t["project"].as_str()).filter(|p| !p.is_empty()).map(String::from).collect();
    if !projects.is_empty() {
        m.insert("project".into(), crate::targets::prefix(&projects).into());
        m.insert("projects".into(), projects.into());
    }
    put(&mut m, "targets", t);
    put(&mut m, "cwd", folder);
    let files = take(&mut o, "files");
    let (shots, files): (Vec<&str>, Vec<&str>) = files.as_array().into_iter().flatten().filter_map(|f| f.as_str()).partition(|f| f.starts_with("screenshots/"));
    m.insert("screenshots".into(), shots.iter().map(|s| Value::from(&s["screenshots/".len()..])).collect());
    m.insert("files".into(), json!(files));
    put(&mut m, "=issues", take(&mut o, "issues"));
    put(&mut m, "created", seconds(&take(&mut o, "mindoo:created")));
    let ai = take(&mut o, "ai");
    from_rest(&mut m, o);
    if let Some(c) = m.get_mut("chosen").and_then(|c| c.as_object_mut()) {
        let p = take(c, "places");
        c.insert("targets".into(), targets(&p).0);
    }
    from_workers(&ai, &mut m);
    if ai.is_array() {
        let one: Keys = ["account", "model", "effort"].iter().map(|k| (k.to_string(), take(&mut m, &format!("ai1_{k}")))).collect();
        m.insert("ai1".into(), one.into());
    }
    m
}

/// The issues that were filed: every address of one in what is known about GitHub.
fn addresses(v: &Value, out: &mut Vec<Value>) {
    match v {
        Value::String(s) if s.starts_with("https://github.com/") && s.split('/').nth(5) == Some("issues") && !out.contains(v) => out.push(v.clone()),
        Value::Array(l) => l.iter().for_each(|v| addresses(v, out)),
        Value::Object(m) => m.values().for_each(|v| addresses(v, out)),
        _ => {}
    }
}

/// What a file says. An AI may have written it: comments, single quotes and bare backslashes in paths are read too.
fn read(path: &Path, shape: fn(Keys) -> Keys) -> Option<Value> {
    let text = std::fs::read(path).ok()?;
    match umodo_formats::json::read(&String::from_utf8_lossy(&text)).ok()?.0 {
        Value::Object(m) => Some(shape(m).into()),
        _ => None,
    }
}

fn write(path: &Path, v: &Value, shape: fn(Keys) -> Keys) -> std::io::Result<()> {
    util::write_text(path, &umodo_formats::json::print(&shape(v.as_object().cloned().unwrap_or_default()).into()))
}

pub fn session(dir: &Path) -> Option<Value> {
    read(&dir.join(RECODOO), session_in)
}

pub fn set_session(dir: &Path, v: &Value) -> std::io::Result<()> {
    write(&dir.join(RECODOO), v, session_out)
}

pub fn capture(dir: &Path) -> Option<Value> {
    read(&dir.join(CAPTURE), capture_in)
}

pub fn set_capture(dir: &Path, v: &Value) -> std::io::Result<()> {
    write(&dir.join(CAPTURE), v, capture_out)
}

pub fn recodoo(folder: &Path) -> Option<Value> {
    read(&folder.join(RECODOO), filed_in)
}

pub fn set_recodoo(folder: &Path, v: &Value) -> std::io::Result<()> {
    write(&folder.join(RECODOO), v, filed_out)
}

// --- what happened: one line per record ------------------------------------------------------------------------------

/// The tracks of a session: the name of the file, the kind of its records with the version of their meaning, their shape.
const KINDS: &[(&str, &str, Shape)] = &[
    ("input", "mindoo.input/1", Shape::Event),
    ("mouse", "mindoo.mouse/1", Shape::State),
    ("windows", "mindoo.windows/1", Shape::Event),
    ("browser", "mindoo.browser/1", Shape::State),
    ("explorer", "mindoo.explorer/1", Shape::State),
    ("clipboard", "mindoo.clipboard/1", Shape::Event),
    ("drawdoo", "mindoo.drawdoo/1", Shape::State),
    ("behind", "mindoo.behind/1", Shape::State),
    ("chunks", "mindoo.chunk/1", Shape::Event),
    ("words", "mindoo.word/1", Shape::Event),
    ("transcript", "mindoo.said/1", Shape::Event),
    ("frames", "mindoo.frame/1", Shape::Event),
    ("git", "mindoo.git/1", Shape::State),
    ("drawdoo-steps", "draw.op/1", Shape::Event),
];

fn kind_of(name: &str) -> Option<(&'static str, Shape)> {
    KINDS.iter().find(|k| k.0 == name).map(|k| (k.1, k.2))
}

/// What a track is called wherever it lies: the device, who recorded it, its kind.
fn track_name(kind: &str) -> String {
    format!("{}/mindoo/{}", tracks::device(), kind.split('/').next().unwrap_or(kind))
}

/// The first line of a track.
pub fn head(name: &str) -> String {
    let (kind, shape) = kind_of(name).unwrap_or(("mindoo.record/1", Shape::Event));
    let source = json!({"app": "mindoo", "version": env!("CARGO_PKG_VERSION")});
    let head = TrackHead { track: Some(track_name(kind)), kind: Some(kind.into()), shape: Some(shape), source: source.as_object().cloned().unwrap_or_default(), ..Default::default() };
    Lines::<TrackHead>::new(head, vec![]).text()
}

pub fn track(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.tcore"))
}

/// A record as a line. Its `t` (and its `end`, if it lasts) counts milliseconds since `start`, which is in microseconds
/// since 1970. A list has `t` as its first entry.
pub fn line(r: &Value, start: i64) -> String {
    let at = |v: &Value| start + (v.as_f64().unwrap_or(0.0) * 1000.0).round() as i64;
    let mut out = Keys::new();
    match r {
        Value::Array(l) => {
            out.insert("t".into(), at(l.first().unwrap_or(&Value::Null)).into());
            out.insert("v".into(), l.get(1..).unwrap_or_default().into());
        }
        r => {
            let mut m = r.as_object().cloned().unwrap_or_default();
            let t = at(&take(&mut m, "t"));
            out.insert("t".into(), t.into());
            if m.get("end").is_some_and(|e| e.is_number()) {
                out.insert("d".into(), (at(&take(&mut m, "end")) - t).max(0).into());
            }
            m.retain(|_, v| !v.is_null());
            out.insert("v".into(), outward(m.into()));
        }
    }
    umodo_formats::json::line(&out.into()) + "\n"
}

/// The records of a track, with the times that `line` was given. Lines that can't be read are left out.
pub fn records(path: &Path, start: i64) -> Vec<Value> {
    let Ok(text) = umodo_formats::disk::read(path) else { return vec![] };
    let ms = |us: i64| (us as f64) / 1000.0;
    text.lines()
        .skip(1)
        .filter_map(|l| {
            let r: Value = serde_json::from_str(l).ok()?;
            let t = r["t"].as_i64()?;
            Some(match r["v"].clone() {
                Value::Array(l) => std::iter::once(ms(t - start).into()).chain(l).collect(),
                v => {
                    let mut m = Keys::new();
                    m.insert("t".into(), ms(t - start).into());
                    if let Some(d) = r["d"].as_i64() {
                        m.insert("end".into(), ms(t + d - start).into());
                    }
                    if let Value::Object(v) = inward(v) {
                        m.extend(v);
                    }
                    m.into()
                }
            })
        })
        .collect()
}

/// Steps of drawdoos, as they stand in their histories; `of` says which drawdoo each belongs to.
pub fn write_steps(dir: &Path, steps: &[Value]) -> std::io::Result<()> {
    let text = steps.iter().fold(head("drawdoo-steps"), |text, s| {
        let mut m = s.as_object().cloned().unwrap_or_default();
        let path = take(&mut m, "path").as_str().unwrap_or_default().replace('\\', "/");
        for k in ["file", "object", "ts"] {
            take(&mut m, k);
        }
        m["t"] = ((m["t"].as_f64().unwrap_or(0.0) * 1000.0).round() as i64).into();
        m.insert("of".into(), path.into());
        text + &umodo_formats::json::line(&m.into()) + "\n"
    });
    util::write_text(&track(dir, "drawdoo-steps"), &text)
}

/// A track that is written at once.
pub fn write_track(dir: &Path, name: &str, records: &[Value], start: i64) -> std::io::Result<()> {
    let text = records.iter().fold(head(name), |s, r| s + &line(r, start));
    util::write_text(&track(dir, name), &text)
}

/// What the first line of a track says about where its records come from.
pub fn source(path: &Path) -> Option<Value> {
    let text = umodo_formats::disk::read(path).ok()?;
    serde_json::from_str::<Value>(text.lines().next()?).ok()?.get("source").cloned().map(inward)
}

// --- settings --------------------------------------------------------------------------------------------------------

/// What a file of settings holds, by name. A sign that is missing in it is guessed, and what was guessed is in the log.
pub fn settings(path: &Path) -> Result<Keys, String> {
    // Not half of what an editor is writing just now.
    let text = umodo_formats::disk::read_whole(path, |t, _| if umodo_formats::json::read_strict(t).is_ok() { 0 } else { 4 })?;
    let (mut v, repairs) = umodo_formats::json::read(&text).map_err(|e| e.to_string())?;
    for r in repairs.iter().filter(|r| r.unsure) {
        util::log(&format!("{}, line {}: {}", path.display(), r.line, r.what));
    }
    match v["set"].take() {
        Value::Object(m) => Ok(m),
        Value::Null if v.is_object() => Ok(Keys::new()),
        _ => Err("it has no settings under \"set\"".into()),
    }
}

/// `of`: what they are the settings of, such as "mindoo/menu". What else is in the file stays.
pub fn set_settings(path: &Path, of: &str, set: &Value) -> std::io::Result<()> {
    let was = umodo_formats::disk::read(path).ok().and_then(|t| Some(umodo_formats::json::read(&t).ok()?.0));
    let mut v = was.filter(|v| v["umodo"].is_string()).unwrap_or_else(|| json!({"umodo": "settings/1", "of": of}));
    v["set"] = set.clone();
    util::write_text(path, &umodo_formats::json::print(&v))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(v: Value) -> Keys {
        v.as_object().cloned().unwrap()
    }

    /// Reads as what was written, twice, and is what the format says.
    fn there_and_back(v: &Value, out: fn(Keys) -> Keys, back: fn(Keys) -> Keys) -> Value {
        let file = Value::from(out(keys(v.clone())));
        let file: Value = serde_json::from_str(&file.to_string()).unwrap();
        let again = Value::from(back(keys(file.clone())));
        assert_eq!(&again, v, "{file:#}");
        assert_eq!(Value::from(out(keys(again))), file);
        let odd: Vec<&String> = file.as_object().unwrap().keys().filter(|k| k.contains('_')).collect();
        assert!(odd.is_empty(), "{odd:?}");
        serde_json::from_value::<umodo_formats::types::own::Recodoo>(file.clone()).unwrap();
        file
    }

    #[test]
    fn a_session() {
        let mut v = json!({
            "id": "2026-12-26__10-12-03-120", "name": "round-corners", "start": 1798276323.12, "end": 1798276783.5,
            "pauses": [{"start": 1798276400.5, "end": 1798276422.0}],
            "targets": [{"project": "UMOD-Core", "branch": "me/Core:round"}, {"project": "", "branch": "+new"}, {"project": "META", "branch": ""}],
            "status": "recording", "start_local": "2026-12-26 10:12:03", "raw": "O:\\Mindoos\\raw\\x", "monitors": [[0, 0, 2560, 1440]],
            "foreground_at_start": {"title": "a_b.rs", "app": "Code.exe"}, "auto_ai2": false, "issues": true,
            "file_only": false, "manual_review": true, "priority": "High", "suggestions": false,
            "selection": {"from": "Code.exe", "chars": 12, "text_file": "selection.txt"},
            "dual_stage": true, "ai1_model": "opus", "ai1_effort": "xhigh", "ai2_model": "opus", "ai2_effort": "max",
        });
        let f = there_and_back(&v, session_out, session_in);
        assert_eq!((&f["from"], &f["title"]), (&json!("2026-12-26T09:12:03.12Z"), &json!("round-corners")));
        assert_eq!(f["places"], json!([{"title": "UMOD-Core", "branch": "round", "web": "https://github.com/me/Core"}, {"mindoo:new-branch": true}, {"title": "META"}]));
        assert_eq!(f["ai"][1], json!({"does": "do the task", "model": "opus", "effort": "max"}));
        assert_eq!((&f["mindoo:foreground-at-start"]["title"], &f["mindoo:raw"]), (&json!("a_b.rs"), &json!("O:/Mindoos/raw/x")));

        // One AI does it all; a pause is under way; and somebody else noted something in the file.
        v["dual_stage"] = false.into();
        v["ai2_model"] = "sonnet".into();
        v["pauses"] = json!([{"start": 1798276400.5, "end": 1798276422.0}, {"start": 1798276500.25}]);
        v["=tags"] = json!(["work"]);
        v["=other:thing"] = json!({"a_b": 1});
        let f = there_and_back(&v, session_out, session_in);
        assert_eq!((f["ai"].as_array().unwrap().len(), &f["ai"][0]["does"], &f["tags"], &f["other:thing"]), (1, &json!(BOTH), &json!(["work"]), &json!({"a_b": 1})));
        assert_eq!((f["pauses"].as_array().unwrap().len(), &f["mindoo:paused-since"]), (1, &json!("2026-12-26T09:15:00.25Z")));
    }

    #[test]
    fn a_recording() {
        let v = json!({
            "epoch0": 1798276323.123456, "ended": 1798276783.5, "pauses": [{"start": 1798276324.623456, "t": 1500.0, "t_end": 2500.5}],
            "running": false, "monitors": [{"rect": [-10, 0, 10, 10], "work": [-10, 0, 10, 9], "dpi": 96}], "screen": {"ok": true, "mode": "ddagrab", "mic": "Mic", "video_start": 1798276323.5},
            "voice": {"mic": "Mic", "start": 1798276323.6, "file": "voice.flac"}, "counts": {"input": 3}, "errors": ["x: y"],
            "segments": [{"n": 1, "started": 1798276323.25, "ended": 1798276783.5, "screen": "screen-1.mkv", "video_start": 1798276323.5, "screen_restarts": [{"file": "screen-1r2.mkv", "video_start": 1798276400.0}]}],
        });
        let f = there_and_back(&v, capture_out, capture_in);
        assert_eq!(f["media"], json!([{"file": "screen.mkv", "shows": "screen", "from": "2026-12-26T09:12:03.5Z"}, {"file": "voice.flac", "shows": "voice", "from": "2026-12-26T09:12:03.6Z", "words": "words.tcore"}]));
        assert_eq!(f["pauses"], json!([["2026-12-26T09:12:04.623456Z", "2026-12-26T09:12:05.623956Z"]]));
        assert_eq!(f["mindoo:segments"][0]["screen-restarts"], json!([{"file": "screen-1r2.mkv", "video-start": "2026-12-26T09:13:20Z"}]));
        assert_eq!(f["mindoo:monitors"], json!([{"area": [-10, 0, 20, 10], "work-area": [-10, 0, 20, 9], "dpi": 96}]));
    }

    #[test]
    fn a_finished_recodoo() {
        let v = json!({
            "recodoo": 12, "title": "Rounder corners", "summary": "Round.", "file": "recodoo-00012.md", "commands": ["/summary"],
            "start": 1798276323.12, "end": 1798276783.5, "project": "CORE_META", "projects": ["CORE", "META"],
            "targets": [{"project": "CORE", "branch": "me/Core:round"}, {"project": "META", "branch": ""}], "cwd": "C:\\Work\\Core",
            "screenshots": ["001.png"], "files": ["log.txt"], "=issues": ["https://github.com/me/Core/issues/7"], "created": 1798276900.5, "name": "round-corners",
            "session": "2026", "raw": "O:\\raw", "ai2": "waits", "ai2_since": "2026-12-26T09:22:00Z", "github": {"repos": [{"repo": "me/Core", "issues": [{"number": 7, "url": "https://github.com/me/Core/issues/7"}], "new_branch": "x"}]},
            "chosen": {"targets": [{"project": "CORE", "branch": "me/Core:round"}], "name": "round-corners"}, "triggers": ["summary"], "chat_words": "ok",
            "file_only": true, "skipped": {"projects": ["DRAW"], "choices": {"issues": true, "manual_review": true, "ai2_model": "opus"}}, "then": "ai2", "split": "DRAW__round",
            "dual_stage": true, "ai2_model": "opus", "ai2_effort": "max", "ai1": {"account": "b", "model": "opus", "effort": "high"},
        });
        let mut o = keys(v.clone());
        o.sort_keys();
        let f = there_and_back(&v, filed_out, filed_in);
        assert_eq!((&f["id"], &f["task"], &f["files"]), (&json!("recodoo-00012"), &json!("recodoo-00012.md"), &json!(["screenshots/001.png", "log.txt"])));
        assert_eq!(f["places"][0], json!({"title": "CORE", "branch": "round", "web": "https://github.com/me/Core", "folder": "C:/Work/Core"}));

        // As an AI may write it.
        let p = std::env::temp_dir().join(format!("mindoo-files-{}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join(RECODOO), "{umodo: 'recodoo/1', title: 'A \"b\"', summary: 's', // why\n \"places\": [{\"title\": \"META\", \"folder\": \"C:\\Work\\new\"},], \"mindoo:name\": \"a-b\", \"mindoo:triggers\": [\"summary\"]}").unwrap();
        let r = recodoo(&p).unwrap();
        assert_eq!((&r["title"], &r["projects"], &r["cwd"], &r["name"], &r["triggers"]), (&json!("A \"b\""), &json!(["META"]), &json!("C:\\Work\\new"), &json!("a-b"), &json!(["summary"])));
        std::fs::remove_dir_all(&p).unwrap();
    }

    #[test]
    fn records_of_a_session() {
        let d = std::env::temp_dir().join(format!("mindoo-tracks-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let start = 1_798_276_323_123_456;
        let all = [
            json!({"t": 1234.5, "event": "click", "x": 3, "rect": [10, 20, 110, 70], "seen": [[0, 1, 2, 3], [4, 5, 6, 7]], "element": {"rect": [1.5, 2.0, 3.0, 4.0], "window_at": "x"}, "folder": "This PC", "selected": ["C:\\a b\\c.txt", r"\\nas\d"]}),
            json!({"t": 1300.1, "end": 1450.0, "w": "this", "p": 0.93}),
        ];
        write_track(&d, "input", &all, start).unwrap();
        let text = std::fs::read_to_string(track(&d, "input")).unwrap();
        let l: Vec<Value> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!((&l[0]["umodo"], &l[0]["kind"]), (&json!("track/1"), &json!("mindoo.input/1")));
        assert_eq!(l[1], json!({"t": 1_798_276_324_357_956i64, "v": {"event": "click", "x": 3, "area": [10, 20, 100, 50], "seen": [[0, 1, 2, 2], [4, 5, 2, 2]], "element": {"area": [1.5, 2, 1.5, 2], "window-at": "x"}, "folder": "This PC", "selected": ["C:/a b/c.txt", "//nas/d"]}}));
        assert_eq!(l[2]["d"], 149_900);
        let mut back = records(&track(&d, "input"), start);
        back[0]["element"]["rect"] = json!([1.5, 2.0, 3.0, 4.0]);
        assert_eq!(back, all);
        write_track(&d, "mouse", &[json!([33.3, 5, -6])], start).unwrap();
        assert_eq!(records(&track(&d, "mouse"), start), [json!([33.3, 5, -6])]);
        assert_eq!(source(&track(&d, "mouse")).unwrap()["app"], "mindoo");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
