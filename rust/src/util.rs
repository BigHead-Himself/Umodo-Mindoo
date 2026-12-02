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
