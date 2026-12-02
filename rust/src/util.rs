//! Small shared things: the local time, ids, logs, key=value and JSON files written whole.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::config;

/// Milliseconds since 1970 (UTC).
pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Seconds since 1970 as a float (as Python's time.time()).
pub fn now_s() -> f64 {
    now_ms() as f64 / 1000.0
}

/// The local time: year, month, day, hour, minute, second, millisecond.
#[derive(Clone, Copy, Debug)]
pub struct Local {
    pub y: u16,
    pub mo: u16,
    pub d: u16,
    pub h: u16,
    pub mi: u16,
    pub s: u16,
    pub ms: u16,
}

pub fn local() -> Local {
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    Local { y: t.wYear, mo: t.wMonth, d: t.wDay, h: t.wHour, mi: t.wMinute, s: t.wSecond, ms: t.wMilliseconds }
}

impl Local {
    /// yyyy-mm-dd hh:mm:ss
    pub fn stamp(&self) -> String {
        format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", self.y, self.mo, self.d, self.h, self.mi, self.s)
    }
}

/// yyyymmddhhmmssmmm in local time: ids sort in the order they were made (as AutoHotkey's A_Now A_MSec).
pub fn new_id() -> String {
    static LAST: Mutex<String> = Mutex::new(String::new());
    let mut last = LAST.lock().unwrap();
    loop {
        let t = local();
        let id = format!("{:04}{:02}{:02}{:02}{:02}{:02}{:03}", t.y, t.mo, t.d, t.h, t.mi, t.s, t.ms);
        if *last != id {
            *last = id.clone();
            return id;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

static LOG_LOCK: Mutex<()> = Mutex::new(());

/// A line in state\<name> (daemon.log by default), the local time first; rotated at 300 kB.
pub fn log_to(name: &str, what: &str) {
    log_in(&config::state(), name, what);
}

pub fn log_in(folder: &Path, name: &str, what: &str) {
    let t = local();
    let line = format!("{}.{:03} {}\n", t.stamp(), t.ms, what.replace('\n', " | "));
    let _g = LOG_LOCK.lock();
    let path = folder.join(name);
    let _ = std::fs::create_dir_all(folder);
    if std::fs::metadata(&path).map(|m| m.len() > 300_000).unwrap_or(false) {
        let _ = std::fs::rename(&path, folder.join(format!("{name}.old")));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(line.as_bytes());
    }
}

pub fn log(what: &str) {
    log_to("daemon.log", what);
}

/// key=value lines (the chats' state files).
pub fn read_fields(path: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Ok(bytes) = std::fs::read(path) else { return out };
    let text = String::from_utf8_lossy(&bytes);
    for line in text.trim_start_matches('\u{feff}').lines() {
        if let Some((k, v)) = line.split_once('=') {
            out.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    out
}

/// The whole file at once (a temp file, then renamed), so a reader never sees half of it.
pub fn write_text(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = PathBuf::from(format!("{}.{}.tmp", path.display(), std::process::id()));
    std::fs::write(&tmp, text.as_bytes())?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

pub fn write_fields(path: &Path, fields: &[(&str, String)]) -> std::io::Result<()> {
    let mut s = String::new();
    for (k, v) in fields {
        s.push_str(k);
        s.push('=');
        s.push_str(&v.replace(['\r', '\n'], " "));
        s.push('\n');
    }
    write_text(path, &s)
}

pub fn read_json(path: &Path) -> Option<serde_json::Value> {
    let bytes = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

pub fn write_json(path: &Path, v: &serde_json::Value) -> std::io::Result<()> {
    write_text(path, &serde_json::to_string_pretty(v).unwrap_or_default())
}

/// The first `limit` characters, "...+" when there is more (the delivery tooltip).
pub fn preview(text: &str, limit: usize) -> String {
    let mut out: String = text.chars().take(limit).collect();
    if text.chars().count() > limit {
        out.push_str("...+");
    }
    out
}

/// Breaks lines longer than `width` at spaces (for a tooltip only).
pub fn wrap(text: &str, width: usize) -> String {
    let mut out = Vec::new();
    for line in text.replace('\r', "").split('\n') {
        let mut line: Vec<char> = line.chars().collect();
        while line.len() > width {
            let cut = line[..=width].iter().rposition(|c| *c == ' ').filter(|&c| c >= width / 2).unwrap_or(width);
            out.push(line[..cut].iter().collect::<String>().trim_end().to_string());
            line = line[cut..].iter().collect::<String>().trim_start().chars().collect();
        }
        out.push(line.into_iter().collect());
    }
    out.join("\n")
}

pub fn mmss(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// Runs a command with no window and waits for it (killed after `timeout`), `input` on its stdin: (exit code,
/// stdout, stderr); the code is -1 when it was killed. None: it did not start.
pub fn run_input(mut cmd: std::process::Command, input: Option<Vec<u8>>, timeout: std::time::Duration) -> Option<(i32, Vec<u8>, Vec<u8>)> {
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    let mut child = cmd
        .creation_flags(crate::win::CREATE_NO_WINDOW)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    // stdin, stdout and stderr on threads of their own (a full pipe would stall the child).
    let stdin = child.stdin.take();
    let ti = std::thread::spawn(move || {
        if let (Some(mut i), Some(data)) = (stdin, input) {
            let _ = i.write_all(&data);
        }
    });
    let mut out = child.stdout.take();
    let mut err = child.stderr.take();
    let to = std::thread::spawn(move || {
        let mut b = Vec::new();
        if let Some(o) = out.as_mut() {
            let _ = std::io::Read::read_to_end(o, &mut b);
        }
        b
    });
    let te = std::thread::spawn(move || {
        let mut b = Vec::new();
        if let Some(e) = err.as_mut() {
            let _ = std::io::Read::read_to_end(e, &mut b);
        }
        b
    });
    let code = wait(&mut child, timeout);
    let _ = ti.join();
    let o = to.join().unwrap_or_default();
    let e = te.join().unwrap_or_default();
    Some((code.unwrap_or(-1), o, e))
}

pub fn run(cmd: std::process::Command, timeout: std::time::Duration) -> Option<(i32, Vec<u8>, Vec<u8>)> {
    run_input(cmd, None, timeout)
}

/// Waits for a child up to `timeout`, then kills it. Its exit code (None: killed).
pub fn wait(child: &mut std::process::Child, timeout: std::time::Duration) -> Option<i32> {
    let end = std::time::Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(s)) => return Some(s.code().unwrap_or(-1)),
            Ok(None) => {}
            Err(_) => return None,
        }
        if std::time::Instant::now() >= end {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// A JSON-lines file as values (bad lines skipped; no file: none).
pub fn jsonl(path: &Path) -> Vec<serde_json::Value> {
    let Ok(bytes) = std::fs::read(path) else { return Vec::new() };
    String::from_utf8_lossy(&bytes)
        .lines()
        .filter_map(|l| {
            let l = l.trim();
            if l.is_empty() { None } else { serde_json::from_str(l).ok() }
        })
        .collect()
}

/// The first `n` characters.
pub fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// The last `n` characters.
pub fn tail(s: &str, n: usize) -> String {
    let c = s.chars().count();
    s.chars().skip(c.saturating_sub(n)).collect()
}

/// Python's truth of a JSON value: not null, false, 0, "", [] or {}.
pub fn truthy(v: &serde_json::Value) -> bool {
    use serde_json::Value as V;
    match v {
        V::Null => false,
        V::Bool(b) => *b,
        V::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        V::String(s) => !s.is_empty(),
        V::Array(a) => !a.is_empty(),
        V::Object(o) => !o.is_empty(),
    }
}

struct PyFormat;

impl serde_json::ser::Formatter for PyFormat {
    fn begin_array_value<W: ?Sized + std::io::Write>(&mut self, w: &mut W, first: bool) -> std::io::Result<()> {
        if first { Ok(()) } else { w.write_all(b", ") }
    }
    fn begin_object_key<W: ?Sized + std::io::Write>(&mut self, w: &mut W, first: bool) -> std::io::Result<()> {
        if first { Ok(()) } else { w.write_all(b", ") }
    }
    fn begin_object_value<W: ?Sized + std::io::Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        w.write_all(b": ")
    }
}

/// One line of JSON as Python's json.dumps(v, ensure_ascii=False) writes it (", " and ": " between items).
pub fn py_json(v: &serde_json::Value) -> String {
    use serde::Serialize;
    let mut out = Vec::new();
    let _ = v.serialize(&mut serde_json::Serializer::with_formatter(&mut out, PyFormat));
    String::from_utf8(out).unwrap_or_default()
}

/// A JSON value as text the way Python's str() shows it in an f-string (strings bare).
pub fn show(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => "None".into(),
        serde_json::Value::Bool(b) => if *b { "True".into() } else { "False".into() },
        other => other.to_string(),
    }
}
