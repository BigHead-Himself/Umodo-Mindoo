//! Recodoo capture: `mindoo capture <session folder>`, one process per session, until <folder>\stop (the port of
//! python\recodoo\capture.py, 2026-12-02).
//!
//! What it records, in the session folder. A track (`*.tcore`, Umodo's format track/1) has one record per line; what each
//! kind holds is in kinds.md of Umodo-Core's formats:
//! - screen.mkv: the screen at 10 fps with the mouse pointer (screen.rs, ffmpeg; the processing adds the voice to it)
//! - voice.flac: the default microphone, 16 kHz mono, every sample (a second ffmpeg; Whisper's word times come from it)
//! - input.tcore: keys (down/up, their names, the characters they typed), mouse buttons (with the window under the
//!   pointer) and the wheel, from Raw Input (delivered to our own window: never slows the user's input down);
//!   "element" records: what UI Automation says was under each click (name, control type, bounds); "pause" /
//!   "continue" records
//! - mouse.tcore: [x, y] of the pointer, 30 times a second while it moves
//! - windows.tcore: the window in front (title, program, class, position) at each change; "list" records: the
//!   visible windows
//! - browser.tcore: the address bar of the browser in front (Chrome, Edge, Firefox, ...)
//! - explorer.tcore: the folder and the selected files of the File Explorer tab in front (the ACTIVE tab)
//! - clipboard.tcore (+ clipboard\*.png, *.txt): what was copied, by which program
//! - drawdoo.tcore: Drawdoo's state at each change (running, on, shown, peek, the drawdoo open). While it is
//!   on, clicks are drawing gestures ("drawing" in input.tcore, and no UI Automation lookup, which would only find
//!   Drawdoo's own window), and its keys never reach raw input (its hooks swallow them)
//! - behind.tcore: while Drawdoo shows pictures over the programs (a snip, CapsLock & D's picture of the screen), what is
//!   behind them: the windows, and the elements in them (behind.rs), when a picture comes or moves, when the windows
//!   behind change, and every 20 s if anything there changed. Clicks on such a picture get a "behind" record in
//!   input.tcore: the window and the element under it; a click on a sticky object while Drawdoo is off is "sticky"
//! - capture.recodoo: from when to when, the recordings with their beginnings, the pauses, the microphone, the screens
//!
//! Keys typed while a password manager or a Windows credential prompt is in front are logged without the key
//! (the setting recodoo/no-keys-in).
//!
//! Pause (<folder>\pause, written by the daemon): nothing is written to the streams, and the screen and microphone
//! recordings end; Continue starts them again as a new segment (screen.rs), and everything in front is written
//! again (window, list, URL, Explorer, Drawdoo). At the end the segments are merged on the session clock.
//!
//! The daemon that started it (MINDOO_OWNER, its process id) gone: the capture ends as at a stop, since nothing shows
//! that it records or could stop it any more (2026-12-25).

use std::collections::{HashMap, HashSet};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use windows_sys::Win32::Foundation as F;
use windows_sys::Win32::System::DataExchange as DE;
use windows_sys::Win32::UI::Input as RI;
use windows_sys::Win32::UI::Input::KeyboardAndMouse as K;
use windows_sys::Win32::UI::WindowsAndMessaging as W;

use crate::screen::{Recorder, Segment};
use crate::{behind, config, drawdoo, explorer, files, screen, selection, uia, util, win};

/// Drawdoo's windows (its see-through layers, its message window) and Mindoo's menu / widget: never the active
/// window, never listed.
const SKIP_CLASSES: [&str; 8] =
    ["DrawdooLayer", "Drawdoo", "Mindoo_Menu", "Mindoo_MenuTip", "Progman", "WorkerW", "Shell_TrayWnd", "tooltips_class32"];
const BROWSERS: [&str; 7] = ["chrome.exe", "msedge.exe", "brave.exe", "firefox.exe", "opera.exe", "vivaldi.exe", "arc.exe"];
const STREAMS: [&str; 8] = ["input", "mouse", "windows", "browser", "explorer", "clipboard", "drawdoo", "behind"];
const BUTTONS: [(u16, &str, &str); 10] = [
    (0x0001, "left", "button-down"),
    (0x0002, "left", "button-up"),
    (0x0004, "right", "button-down"),
    (0x0008, "right", "button-up"),
    (0x0010, "middle", "button-down"),
    (0x0020, "middle", "button-up"),
    (0x0040, "x1", "button-down"),
    (0x0080, "x1", "button-up"),
    (0x0100, "x2", "button-down"),
    (0x0200, "x2", "button-up"),
];
const CLIP_TIMER: usize = 7;

/// Work for the context thread (UI Automation and the shell).
enum Ctx {
    Element { t: f64, x: i32, y: i32 },
    Browser { hwnd: isize, exe: String },
    /// After `delay` s (0: now).
    Explorer { hwnd: isize, delay: f64 },
}

/// A click on what may be a picture over the programs, for the thread that knows what is behind.
struct Click {
    t: f64,
    x: i32,
    y: i32,
}

struct Stream {
    w: Mutex<Option<BufWriter<std::fs::File>>>,
    count: AtomicU64,
}

#[derive(Clone, Default)]
struct Fg {
    hwnd: isize,
    title: Option<String>,
    exe: String,
    rect: Option<[i32; 4]>,
}

struct Cap {
    dir: PathBuf,
    p0: Instant,
    epoch0: f64,
    paused: AtomicBool,
    stop: AtomicBool,
    /// Counts the Continues: the threads forget what they last wrote and write it all again.
    resets: AtomicU32,
    streams: HashMap<&'static str, Stream>,
    ctx: Mutex<Sender<Ctx>>,
    keys_down: Mutex<HashSet<u16>>,
    fg: Mutex<Fg>,
    no_keys: Vec<String>,
    clip_n: AtomicU32,
    dd_on: AtomicBool,
    /// Drawdoo shows pictures over the programs.
    covered: AtomicBool,
    clicks: Mutex<Sender<Click>>,
    errors: Mutex<Vec<String>>,
    hwnd: AtomicIsize,
}

static CAP: OnceLock<Arc<Cap>> = OnceLock::new();

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

impl Cap {
    /// Milliseconds since the session clock's origin, to 0.1 ms.
    fn t(&self) -> f64 {
        (self.p0.elapsed().as_secs_f64() * 10000.0).round() / 10.0
    }

    fn log(&self, what: &str) {
        util::log_in(&self.dir, "capture.log", what);
    }

    fn error(&self, where_: &str, what: &str) {
        let msg = cut(&format!("{where_}: {what}"), 500);
        self.log(&msg);
        let mut e = self.errors.lock().unwrap();
        e.push(msg);
        let n = e.len();
        if n > 20 {
            e.drain(..n - 20);
        }
    }

    /// A record (nothing while paused, unless `force`).
    fn put(&self, stream: &str, rec: &Value, force: bool) {
        if self.paused.load(Ordering::SeqCst) && !force {
            return;
        }
        let Some(s) = self.streams.get(stream) else { return };
        let line = files::line(rec, files::micros(self.epoch0));
        if let Some(w) = s.w.lock().unwrap().as_mut() {
            let _ = w.write_all(line.as_bytes());
            s.count.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn flush(&self) {
        for s in self.streams.values() {
            if let Some(w) = s.w.lock().unwrap().as_mut() {
                let _ = w.flush();
            }
        }
    }

    fn close(&self) {
        for s in self.streams.values() {
            if let Some(mut w) = s.w.lock().unwrap().take() {
                let _ = w.flush();
            }
        }
    }

    fn ask(&self, c: Ctx) {
        let _ = self.ctx.lock().unwrap().send(c);
    }

    fn fg(&self) -> Fg {
        self.fg.lock().unwrap().clone()
    }

    fn counts(&self) -> Value {
        let mut m = serde_json::Map::new();
        for k in STREAMS {
            m.insert(k.into(), self.streams[k].count.load(Ordering::Relaxed).into());
        }
        Value::Object(m)
    }
}

// --- raw input and the clipboard (a window of our own) -------------------------------------------------------

fn input_thread(cap: Arc<Cap>) {
    unsafe {
        let class = win::wide("RecodooCapture");
        let hinst = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
        let wc = W::WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
        };
        W::RegisterClassW(&wc);
        let title = win::wide("Recodoo capture");
        let hwnd = W::CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            W::WS_POPUP,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            cap.error("input thread", &format!("CreateWindowEx failed: {}", F::GetLastError()));
            return;
        }
        cap.hwnd.store(hwnd as isize, Ordering::SeqCst);
        let devs = [
            RI::RAWINPUTDEVICE { usUsagePage: 1, usUsage: 6, dwFlags: RI::RIDEV_INPUTSINK, hwndTarget: hwnd },
            RI::RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RI::RIDEV_INPUTSINK, hwndTarget: hwnd },
        ];
        if RI::RegisterRawInputDevices(devs.as_ptr(), 2, std::mem::size_of::<RI::RAWINPUTDEVICE>() as u32) == 0 {
            cap.log(&format!("RegisterRawInputDevices failed: {}", F::GetLastError()));
        }
        if DE::AddClipboardFormatListener(hwnd) == 0 {
            cap.log(&format!("AddClipboardFormatListener failed: {}", F::GetLastError()));
        }
        let mut msg: W::MSG = std::mem::zeroed();
        while W::GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            W::TranslateMessage(&msg);
            W::DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: F::HWND, msg: u32, wp: usize, lp: isize) -> isize {
    let Some(cap) = CAP.get() else { return unsafe { W::DefWindowProcW(hwnd, msg, wp, lp) } };
    match msg {
        W::WM_INPUT => {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| raw_input(cap, lp)));
            if r.is_err() {
                cap.error("raw input", "panic");
            }
            unsafe { W::DefWindowProcW(hwnd, msg, wp, lp) }
        }
        W::WM_CLIPBOARDUPDATE => {
            // Read it a moment later (the formats come in steps).
            unsafe { W::SetTimer(hwnd, CLIP_TIMER, 80, None) };
            0
        }
        W::WM_TIMER if wp == CLIP_TIMER => {
            unsafe { W::KillTimer(hwnd, CLIP_TIMER) };
            if !cap.paused.load(Ordering::SeqCst) {
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| clipboard(cap)));
                if r.is_err() {
                    cap.error("clipboard", "panic");
                }
            }
            0
        }
        W::WM_CLOSE => {
            unsafe {
                DE::RemoveClipboardFormatListener(hwnd);
                W::DestroyWindow(hwnd)
            };
            0
        }
        W::WM_DESTROY => {
            unsafe { W::PostQuitMessage(0) };
            0
        }
        _ => unsafe { W::DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn raw_input(cap: &Cap, lp: isize) {
    let hs = std::mem::size_of::<RI::RAWINPUTHEADER>() as u32;
    let mut size = 0u32;
    unsafe { RI::GetRawInputData(lp as RI::HRAWINPUT, RI::RID_INPUT, std::ptr::null_mut(), &mut size, hs) };
    if size == 0 {
        return;
    }
    let mut buf = vec![0u64; (size as usize).div_ceil(8)];
    if unsafe { RI::GetRawInputData(lp as RI::HRAWINPUT, RI::RID_INPUT, buf.as_mut_ptr() as _, &mut size, hs) } != size {
        return;
    }
    let ri = unsafe { &*(buf.as_ptr() as *const RI::RAWINPUT) };
    let t = cap.t();
    if ri.header.dwType == RI::RIM_TYPEKEYBOARD {
        key(cap, t, unsafe { &ri.data.keyboard });
    } else if ri.header.dwType == RI::RIM_TYPEMOUSE {
        let m = unsafe { &ri.data.mouse };
        let (flags, data) = unsafe { (m.Anonymous.Anonymous.usButtonFlags, m.Anonymous.Anonymous.usButtonData) };
        if flags == 0 {
            return;
        }
        let (x, y) = win::cursor();
        let fg = cap.fg();
        for (bit, button, event) in BUTTONS {
            if flags & bit == 0 {
                continue;
            }
            let mut rec = json!({"t": t, "event": event, "button": button, "x": x, "y": y});
            if event == "button-down" {
                let (on, w) = (cap.dd_on.load(Ordering::SeqCst), win::window_at(x, y));
                let pin = !on && win::class_name(w) == SKIP_CLASSES[0];
                if (on || pin) && cap.covered.load(Ordering::SeqCst) {
                    let _ = cap.clicks.lock().unwrap().send(Click { t, x, y });
                }
                if on {
                    rec["drawing"] = true.into(); // a Drawdoo gesture: under the pointer is Drawdoo's own window
                } else if pin {
                    rec["sticky"] = true.into(); // on a sticky object (a snip): nothing the program there got
                } else {
                    rec["window"] = w.into();
                    rec["title"] = cut(&win::title(w), 200).into();
                    rec["app"] = win::window_exe(w).into();
                    if !cap.paused.load(Ordering::SeqCst) {
                        cap.ask(Ctx::Element { t, x, y });
                    }
                }
            }
            cap.put("input", &rec, false);
            if event == "button-up" && fg.exe.eq_ignore_ascii_case("explorer.exe") {
                cap.ask(Ctx::Explorer { hwnd: fg.hwnd, delay: 0.3 });
            }
        }
        let d = data as i16 as f64 / 120.0;
        if flags & 0x0400 != 0 {
            cap.put("input", &json!({"t": t, "event": "wheel", "turns": d, "x": x, "y": y}), false);
        }
        if flags & 0x0800 != 0 {
            cap.put("input", &json!({"t": t, "event": "wheel-sideways", "turns": d, "x": x, "y": y}), false);
        }
    }
}

fn key(cap: &Cap, t: f64, k: &RI::RAWKEYBOARD) {
    let up = k.Flags & 1 != 0;
    let e0 = k.Flags & 2 != 0;
    let mut vk = k.VKey;
    if vk == 0 || vk == 0xFF {
        return;
    }
    vk = match vk {
        0x10 => {
            if k.MakeCode == 0x36 { 0xA1 } else { 0xA0 }
        }
        0x11 => {
            if e0 { 0xA3 } else { 0xA2 }
        }
        0x12 => {
            if e0 { 0xA5 } else { 0xA4 }
        }
        v => v,
    };
    let (repeat, down_now) = {
        let mut kd = cap.keys_down.lock().unwrap();
        let repeat = !up && kd.contains(&vk);
        if up {
            kd.remove(&vk);
        } else {
            kd.insert(vk);
        }
        (repeat, kd.clone())
    };
    let fg = cap.fg();
    if cap.no_keys.iter().any(|x| x.eq_ignore_ascii_case(&fg.exe)) {
        if !up {
            cap.put("input", &json!({"t": t, "event": "key-down", "hidden": true}), false);
        }
        return;
    }
    let mut rec = json!({"t": t, "event": if up { "key-up" } else { "key-down" }, "key": win::key_name(vk), "code": vk});
    if repeat {
        rec["again"] = true.into();
    }
    let with: Vec<&str> = [("Ctrl", [0xA2u16, 0xA3]), ("Shift", [0xA0, 0xA1]), ("Alt", [0xA4, 0xA5]), ("Win", [0x5B, 0x5C])]
        .iter()
        .filter(|(_, vks)| vks.iter().any(|v| down_now.contains(v)) && !vks.contains(&vk))
        .map(|(c, _)| *c)
        .collect();
    if !with.is_empty() {
        rec["with"] = with.into();
    }
    if !up {
        let typed = char_of(vk, k.MakeCode as u32 | if e0 { 0xE000 } else { 0 }, &down_now, fg.hwnd);
        if !typed.is_empty() {
            rec["typed"] = typed.into();
        }
    }
    cap.put("input", &rec, false);
    if up && fg.exe.eq_ignore_ascii_case("explorer.exe") {
        cap.ask(Ctx::Explorer { hwnd: fg.hwnd, delay: 0.3 });
    }
}

fn printable(s: &str) -> bool {
    s.chars().all(|c| !c.is_control() && !(c.is_whitespace() && c != ' '))
}

/// The character the key types with the modifiers held, in the keyboard layout of the window in front
/// (ToUnicodeEx with flag 4: no change to any keyboard state, so dead keys keep working).
fn char_of(vk: u16, scan: u32, down: &HashSet<u16>, fg: isize) -> String {
    if matches!(vk, 0x08 | 0x09 | 0x0D | 0x1B | 0x5B | 0x5C | 0x14) || (0xA0..=0xA5).contains(&vk) {
        return match vk {
            0x08 => "\u{8}",
            0x09 => "\t",
            0x0D => "\n",
            _ => "",
        }
        .into();
    }
    let mut state = [0u8; 256];
    for v in down {
        state[*v as usize & 0xFF] = 0x80;
    }
    for (generic, pair) in [(0x10usize, [0xA0u16, 0xA1]), (0x11, [0xA2, 0xA3]), (0x12, [0xA4, 0xA5])] {
        if pair.iter().any(|p| down.contains(p)) {
            state[generic] = 0x80;
        }
    }
    if (state[0x11] != 0 || state[0x12] != 0) && !(state[0xA3] != 0 || state[0xA5] != 0 || (state[0x11] != 0 && state[0x12] != 0)) {
        return String::new(); // a Ctrl or Alt shortcut, not text
    }
    let hkl = unsafe { K::GetKeyboardLayout(if fg != 0 { win::window_thread(fg) } else { 0 }) };
    let mut buf = [0u16; 8];
    let n = unsafe { K::ToUnicodeEx(vk as u32, scan & 0xFF, state.as_ptr(), buf.as_mut_ptr(), 8, 4, hkl) };
    if n > 0 {
        let s = String::from_utf16_lossy(&buf[..n as usize]);
        return if printable(&s) { s } else { String::new() };
    }
    if n < 0 {
        // a dead key (its accent)
        let accent = if buf[0] != 0 { String::from_utf16_lossy(&buf[..1]) } else { String::new() };
        return format!("◌{accent}");
    }
    String::new()
}

/// Width and height of a DIB.
fn dib_size(dib: &[u8]) -> Option<(i32, i32)> {
    if dib.len() < 12 {
        return None;
    }
    let rd = |o: usize| i32::from_le_bytes([dib[o], dib[o + 1], dib[o + 2], dib[o + 3]]);
    Some((rd(4), rd(8).abs()))
}

fn clipboard(cap: &Cap) {
    let t = cap.t();
    let owner = unsafe { DE::GetClipboardOwner() } as isize;
    let mut rec = json!({"t": t, "app": if owner != 0 { win::window_exe(owner) } else { String::new() }});
    let has_image;
    {
        let Some(_c) = win::Clip::open(0) else {
            rec["error"] = "clipboard busy".into();
            cap.put("clipboard", &rec, false);
            return;
        };
        let mut fmts = Vec::new();
        let mut f = unsafe { DE::EnumClipboardFormats(0) };
        while f != 0 {
            fmts.push(f);
            f = unsafe { DE::EnumClipboardFormats(f) };
        }
        rec["formats"] = fmts.len().into();
        if fmts.contains(&win::CF_UNICODETEXT) {
            if let Some(bytes) = unsafe { win::global_bytes(DE::GetClipboardData(win::CF_UNICODETEXT)) } {
                let w: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                let text = win::from_wide(&w);
                let chars = text.chars().count();
                if chars > 20000 {
                    let n = cap.clip_n.fetch_add(1, Ordering::SeqCst) + 1;
                    let name = format!("clipboard/{n:04}.txt");
                    let _ = std::fs::write(cap.dir.join(&name), text.as_bytes());
                    rec["text"] = cut(&text, 2000).into();
                    rec["file"] = name.into();
                    rec["chars"] = chars.into();
                } else {
                    rec["text"] = text.into();
                }
            }
        }
        if fmts.contains(&win::CF_HDROP) {
            let h = unsafe { DE::GetClipboardData(win::CF_HDROP) };
            if !h.is_null() {
                use windows_sys::Win32::UI::Shell::DragQueryFileW;
                let n = unsafe { DragQueryFileW(h as _, 0xFFFF_FFFF, std::ptr::null_mut(), 0) };
                let mut files = Vec::new();
                for i in 0..n.min(200) {
                    let mut b = [0u16; 1024];
                    let len = unsafe { DragQueryFileW(h as _, i, b.as_mut_ptr(), 1024) };
                    files.push(Value::String(String::from_utf16_lossy(&b[..len as usize])));
                }
                rec["files"] = Value::Array(files);
            }
        }
        has_image = fmts.contains(&win::CF_DIB) || fmts.contains(&win::CF_DIBV5) || fmts.contains(&2);
    }
    if has_image && rec.get("files").is_none() {
        match win::clipboard_dib() {
            Some(dib) => {
                let n = cap.clip_n.fetch_add(1, Ordering::SeqCst) + 1;
                let name = format!("clipboard/{n:04}.png");
                if selection::save_dib_png(&dib, &cap.dir.join(&name)) {
                    rec["image"] = name.into();
                    if let Some((w, h)) = dib_size(&dib) {
                        rec["size"] = json!([w, h]);
                    }
                } else {
                    rec["image_error"] = "a picture in a format not saved (not 24 or 32 bits)".into();
                }
            }
            None => rec["image_error"] = "no DIB".into(),
        }
    }
    cap.put("clipboard", &rec, false);
}

// --- polling: pointer, window in front, Drawdoo ------------------------------------------------------------------

struct Poll {
    last_xy: Option<(i32, i32)>,
    last_list: Option<Value>,
    dd_bits: Option<Option<u32>>,
    resets: u32,
}

fn poll_thread(cap: Arc<Cap>) {
    let mut p = Poll { last_xy: None, last_list: None, dd_bits: None, resets: 0 };
    let start = Instant::now();
    let (mut next_fg, mut next_list, mut next_browser, mut next_explorer) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    while !cap.stop.load(Ordering::SeqCst) {
        let r = cap.resets.load(Ordering::SeqCst);
        if r != p.resets {
            // after a Continue: everything in front written again
            p = Poll { last_xy: None, last_list: None, dd_bits: None, resets: r };
            *cap.fg.lock().unwrap() = Fg::default();
            next_fg = 0.0;
            next_list = 0.0;
        }
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let now = start.elapsed().as_secs_f64();
            let xy = win::cursor();
            if p.last_xy != Some(xy) {
                cap.put("mouse", &json!([cap.t(), xy.0, xy.1]), false);
                p.last_xy = Some(xy);
            }
            if now >= next_fg {
                next_fg = now + 0.2;
                foreground(&cap);
                drawdoo_state(&cap, &mut p);
            }
            if now >= next_list {
                next_list = now + 30.0;
                let lst = windows_list();
                if p.last_list.as_ref() != Some(&lst) {
                    cap.put("windows", &json!({"t": cap.t(), "event": "list", "windows": lst}), false);
                    p.last_list = Some(lst);
                }
            }
            if !cap.paused.load(Ordering::SeqCst) {
                let fg = cap.fg();
                let exe = fg.exe.to_lowercase();
                if BROWSERS.contains(&exe.as_str()) && now >= next_browser {
                    next_browser = now + 1.0;
                    cap.ask(Ctx::Browser { hwnd: fg.hwnd, exe });
                } else if exe == "explorer.exe" && now >= next_explorer {
                    next_explorer = now + 1.0;
                    cap.ask(Ctx::Explorer { hwnd: fg.hwnd, delay: 0.0 });
                }
            }
        }));
        if res.is_err() {
            cap.error("poll", "panic");
            std::thread::sleep(Duration::from_millis(500));
        }
        std::thread::sleep(Duration::from_millis(33));
    }
}

fn foreground(cap: &Cap) {
    let h = win::foreground();
    // Drawdoo's own windows (its layers, its message window) never count as the active window.
    if h != 0 && SKIP_CLASSES[..4].contains(&win::class_name(h).as_str()) {
        return;
    }
    let title = if h != 0 { win::title(h) } else { String::new() };
    // The active window's place and size: written whenever they change, so drawings and clicks can be put in its
    // coordinates.
    let rect = if h != 0 { Some(win::window_rect(h)) } else { None };
    let old = cap.fg();
    if h == old.hwnd && old.title.as_deref() == Some(title.as_str()) {
        if h != 0 && rect != old.rect {
            cap.fg.lock().unwrap().rect = rect;
            cap.put("windows", &json!({"t": cap.t(), "event": "moved", "window": h, "rect": rect, "maximized": win::is_maximized(h)}), false);
        }
        return;
    }
    let changed_window = h != old.hwnd;
    let exe = win::window_exe(h);
    *cap.fg.lock().unwrap() = Fg { hwnd: h, title: Some(title.clone()), exe: exe.clone(), rect };
    let mut rec = json!({"t": cap.t(), "window": h, "title": cut(&title, 300), "app": exe});
    if h != 0 {
        rec["rect"] = json!(rect);
    }
    if changed_window && h != 0 {
        rec["class"] = win::class_name(h).into();
        rec["maximized"] = win::is_maximized(h).into();
        let e = exe.to_lowercase();
        if !cap.paused.load(Ordering::SeqCst) {
            if BROWSERS.contains(&e.as_str()) {
                cap.ask(Ctx::Browser { hwnd: h, exe: e });
            } else if e == "explorer.exe" {
                cap.ask(Ctx::Explorer { hwnd: h, delay: 0.2 });
            }
        }
    }
    cap.put("windows", &rec, false);
}

/// Drawdoo's state, written at each change. Asking also tells it we record (not while paused): it keeps to plain
/// strokes (no artistic look) while we ask.
fn drawdoo_state(cap: &Cap, p: &mut Poll) {
    let bits = drawdoo::state(!cap.paused.load(Ordering::SeqCst));
    if p.dd_bits == Some(bits) {
        return;
    }
    if cap.paused.load(Ordering::SeqCst) {
        // not written now: written at Continue (p is reset then)
        cap.dd_on.store(bits.is_some_and(|b| b & drawdoo::ACTIVE != 0), Ordering::SeqCst);
        return;
    }
    p.dd_bits = Some(bits);
    cap.covered.store(bits.is_some_and(|b| b & drawdoo::COVERS != 0), Ordering::SeqCst);
    cap.dd_on.store(bits.is_some_and(|b| b & drawdoo::ACTIVE != 0), Ordering::SeqCst);
    let mut rec = json!({"t": cap.t(), "running": bits.is_some()});
    if let Some(b) = bits {
        rec["on"] = (b & drawdoo::ACTIVE != 0).into();
        rec["shown"] = (b & drawdoo::VISIBLE != 0).into();
        rec["peek"] = (b & drawdoo::PEEK != 0).into();
        rec["objects"] = (b & drawdoo::OBJECTS != 0).into();
        rec["plain"] = (b & drawdoo::PLAIN != 0).into();
        rec["covers"] = (b & drawdoo::COVERS != 0).into();
        if let Some(v) = drawdoo::info().get("drawdoo") {
            rec["drawdoo"] = v.clone();
        }
    }
    cap.put("drawdoo", &rec, false);
}

/// The visible, unowned, titled windows (at most 80).
fn windows_list() -> Value {
    unsafe extern "system" fn cb(h: F::HWND, lp: F::LPARAM) -> windows_sys::core::BOOL {
        let out = unsafe { &mut *(lp as *mut Vec<Value>) };
        let hi = h as isize;
        if unsafe { W::IsWindowVisible(h) } != 0 && unsafe { W::GetWindow(h, W::GW_OWNER) }.is_null() {
            let t = win::title(hi);
            if !t.is_empty() && !SKIP_CLASSES.contains(&win::class_name(hi).as_str()) {
                out.push(json!({"title": cut(&t, 200), "app": win::window_exe(hi), "rect": win::window_rect(hi), "minimized": win::is_minimized(hi)}));
            }
        }
        1
    }
    let mut out: Vec<Value> = Vec::new();
    unsafe { W::EnumWindows(Some(cb), &mut out as *mut _ as F::LPARAM) };
    out.truncate(80);
    Value::Array(out)
}

// --- UI Automation and the shell (COM, one thread) ---------------------------------------------------------------

fn context_thread(cap: Arc<Cap>, rx: Receiver<Ctx>) {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let mut uia = uia::Uia::new();
    if uia.is_none() {
        cap.error("context", "UI Automation is not available");
    }
    let mut last_url: HashMap<isize, String> = HashMap::new();
    let mut last_sel: Option<(isize, Value, Value)> = None;
    let mut delayed: Vec<(Instant, isize)> = Vec::new();
    let mut resets = 0u32;
    loop {
        let stopping = cap.stop.load(Ordering::SeqCst);
        let r = cap.resets.load(Ordering::SeqCst);
        if r != resets {
            resets = r;
            last_url.clear();
            last_sel = None;
        }
        let mut timeout = Duration::from_millis(200);
        if let Some(d) = delayed.iter().map(|d| d.0).min() {
            timeout = timeout.min(d.saturating_duration_since(Instant::now()));
        }
        let item = match rx.recv_timeout(timeout) {
            Ok(i) => Some(i),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if stopping && item.is_none() && delayed.is_empty() {
            break;
        }
        let now = Instant::now();
        let mut items: Vec<Ctx> = delayed.iter().filter(|d| d.0 <= now).map(|d| Ctx::Explorer { hwnd: d.1, delay: 0.0 }).collect();
        delayed.retain(|d| d.0 > now);
        items.extend(item);
        for it in items {
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match it {
                Ctx::Element { t, x, y } => {
                    if let Some(u) = uia.as_ref() {
                        cap.put("input", &json!({"t": t, "event": "element", "x": x, "y": y, "element": u.element_at(x, y)}), false);
                    }
                }
                Ctx::Browser { hwnd, exe } => {
                    if let Some(url) = uia.as_mut().and_then(|u| u.address_bar(hwnd, &exe)) {
                        if last_url.get(&hwnd) != Some(&url) {
                            last_url.insert(hwnd, url.clone());
                            cap.put(
                                "browser",
                                &json!({"t": cap.t(), "window": hwnd, "app": exe, "title": cut(&win::title(hwnd), 300), "url": url}),
                                false,
                            );
                        }
                    }
                }
                Ctx::Explorer { hwnd, delay } => {
                    if delay > 0.0 {
                        delayed.push((Instant::now() + Duration::from_secs_f64(delay), hwnd));
                        return;
                    }
                    if let Some(sel) = explorer::selection(hwnd) {
                        let key = (hwnd, sel["folder"].clone(), sel["selected"].clone());
                        if last_sel.as_ref() != Some(&key) {
                            last_sel = Some(key);
                            let mut rec = json!({"t": cap.t(), "window": hwnd});
                            if let (Some(r), Some(s)) = (rec.as_object_mut(), sel.as_object()) {
                                for (k, v) in s {
                                    r.insert(k.clone(), v.clone());
                                }
                            }
                            cap.put("explorer", &rec, false);
                        }
                    }
                }
            }));
            if res.is_err() {
                cap.error("context", "panic");
            }
        }
    }
    drop(uia);
    if init.is_ok() {
        unsafe { CoUninitialize() };
    }
}

// --- behind Drawdoo's pictures -----------------------------------------------------------------------------------

/// Looks at what is behind the pictures Drawdoo shows (behind.rs): on a thread of its own, since a look can take
/// seconds. Never more than a fifth of the time.
fn behind_thread(cap: Arc<Cap>, rx: Receiver<Click>) {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
    let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut looker = None;
    /// The pictures' places and the windows behind them; looked at when it changes.
    type Seen = (Vec<Value>, Vec<behind::Win>);
    /// Where they are, whatever the titles say (one with a spinner in it changes all the time).
    fn places(s: &Seen) -> (Vec<Value>, Vec<(isize, behind::Rect)>) {
        (s.0.clone(), s.1.iter().map(|w| (w.hwnd, w.rect)).collect())
    }
    let mut before = None;
    let mut last: Option<(Seen, Vec<Value>, Instant, Duration)> = None;
    let mut resets = 0u32;
    // Clicks not answered yet (before the first look).
    let mut clicks: Vec<Click> = Vec::new();
    loop {
        let click = match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if cap.stop.load(Ordering::SeqCst) && click.is_none() {
            break;
        }
        let r = cap.resets.load(Ordering::SeqCst);
        if r != resets {
            resets = r;
            last = None;
        }
        if cap.paused.load(Ordering::SeqCst) {
            continue;
        }
        if !cap.covered.load(Ordering::SeqCst) {
            before = None;
            clicks.clear();
            if last.take().is_some() {
                cap.put("behind", &json!({"t": cap.t(), "covers": []}), false);
            }
            continue;
        }
        let clicked = click.is_some();
        clicks.extend(click);
        let answer = |clicks: &mut Vec<Click>, covers: &[Value], looked: &[Value]| {
            for c in clicks.drain(..) {
                let Some(cover) = behind::cover_at(covers, c.x, c.y) else { continue };
                if let Some(mut rec) = behind::at(looked, c.x, c.y) {
                    rec["cover"] = cover.clone();
                    rec["t"] = c.t.into();
                    rec["event"] = "behind".into();
                    cap.put("input", &rec, false);
                }
            }
        };
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if let (true, Some((seen, looked, ..))) = (clicked, &last) {
                answer(&mut clicks, &seen.0, looked);
                return;
            }
            let covers: Vec<Value> = drawdoo::covers().iter().map(|c| json!({"what": c["what"], "name": c["name"], "rect": c["rect"]})).collect();
            let rects: Vec<behind::Rect> = covers.iter().filter_map(|c| serde_json::from_value(c["rect"].clone()).ok()).collect();
            if rects.is_empty() {
                return;
            }
            let now: Seen = (covers, behind::windows(&rects));
            // Not while a picture or a window moves: once it is where it was a quarter of a second ago.
            let still = before.as_ref() == Some(&places(&now));
            before = Some(places(&now));
            let due = match &last {
                None => true,
                Some((was, _, at, took)) => {
                    // A title alone: no hurry.
                    let wait = if places(was) != places(&now) { 1 } else if *was != now { 10 } else { 20 };
                    at.elapsed() >= Duration::from_secs(wait).max(*took * 5)
                }
            };
            if !due || !(still || last.is_none()) {
                return;
            }
            if looker.is_none() {
                looker = behind::Looker::new();
            }
            let Some(l) = &looker else { return };
            let (t, t0) = (cap.t(), Instant::now());
            let looked = l.look(&now.1, &cap.no_keys);
            let took = t0.elapsed();
            // What is as it was is not written again ("same").
            let old = last.as_ref().map(|l| l.1.clone()).unwrap_or_default();
            let mut news = last.as_ref().is_none_or(|l| l.0.0 != now.0 || l.1.len() != looked.len());
            let written: Vec<Value> = looked
                .iter()
                .map(|w| {
                    let mut w = w.clone();
                    let o = old.iter().find(|o| o["window"] == w["window"]);
                    if o.is_some_and(|o| o["elements"] == w["elements"] && o["title"] == w["title"]) {
                        news |= o.is_some_and(|o| o["rect"] != w["rect"]);
                        if let Some(m) = w.as_object_mut() {
                            m.remove("elements");
                        }
                        w["same"] = true.into();
                    } else {
                        news = true;
                    }
                    w
                })
                .collect();
            if news {
                cap.put("behind", &json!({"t": t, "ms": took.as_millis() as u64, "covers": now.0, "windows": written}), false);
            }
            answer(&mut clicks, &now.0, &looked);
            last = Some((now, looked, Instant::now(), took));
        }));
        if res.is_err() {
            cap.error("behind", "panic");
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    drop(looker);
    if init.is_ok() {
        unsafe { CoUninitialize() };
    }
}

// --- the session ---------------------------------------------------------------------------------------------------

struct Run {
    cap: Arc<Cap>,
    rec: Recorder,
    segs: Vec<Segment>,
    pauses: Vec<Value>,
    /// Where the merged screen.mkv starts (its first part that holds frames).
    video_start: Option<f64>,
}

impl Run {
    fn screen_ok(&self) -> bool {
        self.segs.iter().any(|s| s.screen_ok)
    }

    fn write_info(&self, running: bool) {
        let dir = &self.cap.dir;
        let first_screen = self.segs.iter().find(|s| s.screen_ok);
        let first_voice = self.segs.iter().find(|s| s.voice_ok);
        let mode = first_screen.map(|s| s.mode.clone()).unwrap_or_default();
        let mic = first_voice.map(|s| s.mic.clone()).unwrap_or_default();
        // After the merge screen.mkv / voice.flac start where their first segment did.
        let video_start = self.video_start.or_else(|| first_screen.and_then(|s| s.video_start(dir))).or_else(|| screen::video_start(dir));
        let voice_start = first_voice.and_then(|s| s.voice_start(dir));
        let info = json!({
            "epoch0": self.cap.epoch0, "streams": STREAMS, "running": running, "ended": if running { Value::Null } else { util::now_s().into() },
            "monitors": win::monitors(),
            "screen": {"ok": self.screen_ok(), "mode": mode, "mic": mic, "video_start": video_start},
            "voice": {"mic": mic, "file": if first_voice.is_some() { Some("voice.flac") } else { None }, "start": voice_start},
            "counts": self.cap.counts(), "errors": self.cap.errors.lock().unwrap().clone(), "pid": std::process::id(),
            "capture": "rust",
            "segments": self.segs.iter().map(|s| s.json(dir)).collect::<Vec<_>>(),
            "pauses": self.pauses,
        });
        let _ = files::set_capture(dir, &info);
    }

    fn start_segment(&mut self) {
        let n = self.segs.len() as u32 + 1;
        // Drawdoo draws plain strokes for the video before the first frame (its artistic looks are for the user).
        if !drawdoo::wait_plain(Duration::from_millis(600)) {
            self.cap.log("drawdoo: no plain strokes after 0.6 s (recording anyway)");
        }
        let seg = self.rec.start(n);
        self.cap.log(&format!(
            "segment {n}: screen {}; microphone {}",
            if seg.screen_ok { seg.mode.as_str() } else { "FAILED" },
            if seg.voice_ok { seg.mic.as_str() } else { "none" }
        ));
        self.segs.push(seg);
    }

    fn stop_segment(&mut self) {
        if let Some(seg) = self.segs.last_mut() {
            if seg.ended.is_none() {
                Recorder::stop(seg, Duration::from_secs(15));
            }
        }
        drawdoo::recording_ended();
    }

    /// The segments back into screen.mkv and voice.flac (screen.rs merge).
    fn merge(&mut self) {
        let dir = self.cap.dir.clone();
        let restarted = self.segs.iter().any(|s| !s.screen_extra.is_empty());
        if self.segs.len() < 2 && !restarted {
            return;
        }
        let cap = self.cap.clone();
        let log = move |s: &str| cap.log(s);
        // Each segment's screen recordings, those started again after a stop included (screen.rs restart_screen).
        // (A recording killed rather than stopped can leave an empty file: left out, or the merge fails.)
        let shots: Vec<(String, f64)> = self.segs.iter().flat_map(|s| s.screen_parts(&dir)).filter(|(f, _)| screen::duration(&dir.join(f)) > 0.0).collect();
        self.video_start = screen::merge(&dir, &shots, "screen.mkv", false, &log);
        let voices: Vec<(String, f64)> = self
            .segs
            .iter()
            .filter(|s| s.voice_ok)
            .filter_map(|s| Some((s.files().2, s.voice_start(&dir)?)))
            .filter(|(f, _)| dir.join(f).exists())
            .collect();
        screen::merge(&dir, &voices, "voice.flac", true, &log);
    }
}

pub fn main(args: &[String]) -> i32 {
    if args.first().map(|s| s.as_str()) == Some("--probe") {
        return probe(args.get(1).map(PathBuf::from));
    }
    if args.first().map(|s| s.as_str()) == Some("--behind") {
        return behind::probe(&args[1..]);
    }
    let Some(folder) = args.first() else { return 2 };
    let dir = PathBuf::from(folder);
    let _ = std::fs::create_dir_all(dir.join("clipboard"));
    let r = std::panic::catch_unwind(|| run(&dir));
    match r {
        Ok(code) => code,
        Err(p) => {
            util::log_in(&dir, "capture.log", &format!("capture died: {p:?}"));
            1
        }
    }
}

/// `mindoo capture --probe <out.json>`: what the capture would see now, without recording (to check the parts):
/// the microphone, the window under the pointer, every Explorer window's active tab, every browser's address bar,
/// the window list, Drawdoo.
fn probe(out: Option<PathBuf>) -> i32 {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    win::dpi_aware();
    let mut devices = None;
    let mic = screen::microphone(&mut devices);
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let mut uia = uia::Uia::new();
    let (x, y) = win::cursor();
    let list = windows_list();
    let mut explorers = Vec::new();
    let mut browsers = Vec::new();
    unsafe extern "system" fn cb(h: F::HWND, lp: F::LPARAM) -> windows_sys::core::BOOL {
        let out = unsafe { &mut *(lp as *mut Vec<isize>) };
        if unsafe { W::IsWindowVisible(h) } != 0 {
            out.push(h as isize);
        }
        1
    }
    let mut all: Vec<isize> = Vec::new();
    unsafe { W::EnumWindows(Some(cb), &mut all as *mut _ as F::LPARAM) };
    let t0 = Instant::now();
    for h in all {
        let exe = win::window_exe(h).to_lowercase();
        if let Some(sel) = explorer::selection(h) {
            explorers.push(json!({"window": h, "title": win::title(h), "selection": sel}));
        } else if BROWSERS.contains(&exe.as_str()) && !win::title(h).is_empty() && win::class_name(h).starts_with("Chrome_WidgetWin") {
            let t = Instant::now();
            let url = uia.as_mut().and_then(|u| u.address_bar(h, &exe));
            let again = uia.as_mut().and_then(|u| u.address_bar(h, &exe));
            browsers.push(json!({"window": h, "app": exe, "title": win::title(h), "url": url, "cached_same": url == again, "ms": t.elapsed().as_millis() as u64}));
        }
    }
    let res = json!({
        "default_mic_id": screen::default_mic_id(), "mic": [mic.0, mic.1], "dshow": devices.unwrap_or_default(),
        "cursor": [x, y], "element": uia.as_ref().map(|u| u.element_at(x, y)), "window_at": win::title(win::window_at(x, y)),
        "explorers": explorers, "browsers": browsers, "lookup_ms": t0.elapsed().as_millis() as u64,
        "windows": list, "drawdoo": drawdoo::state(false), "drawdoo_info": drawdoo::info(),
    });
    let text = serde_json::to_string_pretty(&res).unwrap_or_default();
    match out {
        Some(p) => {
            let _ = std::fs::write(p, text);
        }
        None => println!("{text}"),
    }
    0
}

fn open_stream(dir: &Path, name: &str) -> Stream {
    let f = std::fs::OpenOptions::new().create(true).append(true).open(files::track(dir, name)).ok();
    let f = f.map(|mut f| {
        if f.metadata().is_ok_and(|m| m.len() == 0) {
            let _ = f.write_all(files::head(name).as_bytes());
        }
        f
    });
    Stream { w: Mutex::new(f.map(|f| BufWriter::with_capacity(1 << 16, f))), count: AtomicU64::new(0) }
}

fn run(dir: &Path) -> i32 {
    win::dpi_aware();
    let (tx, rx) = mpsc::channel();
    let (click_tx, click_rx) = mpsc::channel();
    let cap = Arc::new(Cap {
        dir: dir.to_path_buf(),
        p0: Instant::now(),
        // (To the microsecond, as it is written down.)
        epoch0: files::micros(util::now_s()) as f64 / 1e6,
        paused: AtomicBool::new(false),
        stop: AtomicBool::new(false),
        resets: AtomicU32::new(0),
        streams: STREAMS.iter().map(|n| (*n, open_stream(dir, n))).collect(),
        ctx: Mutex::new(tx),
        keys_down: Mutex::new(HashSet::new()),
        fg: Mutex::new(Fg::default()),
        no_keys: config::setting_list("recodoo/no-keys-in"),
        clip_n: AtomicU32::new(0),
        dd_on: AtomicBool::new(false),
        covered: AtomicBool::new(false),
        clicks: Mutex::new(click_tx),
        errors: Mutex::new(Vec::new()),
        hwnd: AtomicIsize::new(0),
    });
    let _ = CAP.set(cap.clone());
    cap.log(&format!("capture started (pid {}, rust)", std::process::id()));
    let threads = vec![
        std::thread::Builder::new().name("input".into()).spawn({
            let c = cap.clone();
            move || input_thread(c)
        }),
        std::thread::Builder::new().name("poll".into()).spawn({
            let c = cap.clone();
            move || poll_thread(c)
        }),
        std::thread::Builder::new().name("context".into()).spawn({
            let c = cap.clone();
            move || context_thread(c, rx)
        }),
        std::thread::Builder::new().name("behind".into()).spawn({
            let c = cap.clone();
            move || behind_thread(c, click_rx)
        }),
    ];
    let mut run = Run { cap: cap.clone(), rec: Recorder::new(dir), segs: Vec::new(), pauses: Vec::new(), video_start: None };
    run.write_info(true);
    run.start_segment();
    run.write_info(true);
    let stop_file = dir.join("stop");
    let pause_file = dir.join("pause");
    let owner = std::env::var("MINDOO_OWNER").ok().and_then(|p| p.parse().ok()).map(win::Watch::new);
    let max_s = config::setting_num("recodoo/max-minutes").max(1.0) * 60.0;
    let mut paused_total = 0.0f64;
    let mut paused_at: Option<Instant> = None;
    let mut last_flush = Instant::now();
    let mut told_voice = 0u32;
    loop {
        if stop_file.exists() || !dir.exists() {
            break;
        }
        if owner.as_ref().is_some_and(|o| o.gone()) {
            cap.log("Mindoo's daemon is gone: the recording ends here (the session stays in this folder, not processed)");
            break;
        }
        let rec_s = cap.p0.elapsed().as_secs_f64() - paused_total - paused_at.map(|p| p.elapsed().as_secs_f64()).unwrap_or(0.0);
        if rec_s > max_s + 30.0 {
            cap.log("recodoo/max-minutes (+30 s) reached");
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
        let want_pause = pause_file.exists();
        if want_pause != cap.paused.load(Ordering::SeqCst) {
            if want_pause {
                cap.put("input", &json!({"t": cap.t(), "event": "pause"}), true);
                cap.paused.store(true, Ordering::SeqCst);
                paused_at = Some(Instant::now());
                run.pauses.push(json!({"start": util::now_s(), "t": cap.t()}));
                cap.log("pause (pause file)");
                run.stop_segment();
            } else {
                cap.paused.store(false, Ordering::SeqCst);
                cap.resets.fetch_add(1, Ordering::SeqCst);
                if let Some(p) = paused_at.take() {
                    paused_total += p.elapsed().as_secs_f64();
                }
                if let Some(last) = run.pauses.last_mut() {
                    last["end"] = util::now_s().into();
                    last["t_end"] = cap.t().into();
                }
                cap.put("input", &json!({"t": cap.t(), "event": "continue"}), true);
                cap.log("continue (pause file gone)");
                if !stop_file.exists() {
                    run.start_segment();
                }
            }
            run.write_info(true);
        }
        if last_flush.elapsed() >= Duration::from_secs(1) {
            cap.flush();
            last_flush = Instant::now();
        }
        let mut info_due = false;
        if let Some(seg) = run.segs.last_mut() {
            if seg.ended.is_none() {
                if let Some(p) = seg.screen.as_mut() {
                    if let Some(st) = p.try_wait().ok().flatten() {
                        cap.log(&format!("ffmpeg (screen, segment {}) stopped by itself ({st}): started again as soon as it can", seg.n));
                        seg.screen = None;
                        seg.screen_lost = Some(Instant::now());
                        seg.screen_try = None;
                        info_due = true;
                    }
                }
                // Started again every 2 s until it runs (Desktop Duplication fails while the secure desktop is shown).
                let due = seg.screen_try.is_none_or(|t| t.elapsed() >= Duration::from_secs(2));
                if seg.screen.is_none() && due && !cap.paused.load(Ordering::SeqCst) && !stop_file.exists() {
                    if let Some(lost) = seg.screen_lost {
                        seg.screen_try = Some(Instant::now());
                        if run.rec.restart_screen(seg) {
                            let f = seg.screen_extra.last().map(|e| e.0.clone()).unwrap_or_default();
                            cap.log(&format!("screen recording started again after {:.1} s: {f}", lost.elapsed().as_secs_f64()));
                            info_due = true;
                        }
                    }
                }
            }
        }
        if info_due {
            run.write_info(true);
        }
        if let Some(seg) = run.segs.last_mut() {
            if seg.ended.is_none() {
                if let Some(p) = seg.voice.as_mut() {
                    if told_voice != seg.n && p.try_wait().ok().flatten().is_some() {
                        told_voice = seg.n;
                        cap.log(&format!("ffmpeg (microphone, segment {}) stopped by itself", seg.n));
                    }
                }
            }
        }
    }
    cap.stop.store(true, Ordering::SeqCst);
    if let Some(last) = run.pauses.last_mut() {
        if last.get("end").is_none() {
            last["end"] = util::now_s().into();
            last["t_end"] = cap.t().into();
        }
    }
    run.stop_segment();
    let h = cap.hwnd.load(Ordering::SeqCst);
    if h != 0 {
        win::post(h, W::WM_CLOSE, 0, 0);
    }
    // The threads end by themselves (stop flag, WM_CLOSE, the queue); 5 s at most.
    let t0 = Instant::now();
    let handles: Vec<_> = threads.into_iter().flatten().collect();
    while t0.elapsed() < Duration::from_secs(5) && handles.iter().any(|h| !h.is_finished()) {
        std::thread::sleep(Duration::from_millis(50));
    }
    cap.put("windows", &json!({"t": cap.t(), "event": "list", "windows": windows_list()}), true);
    cap.close();
    if dir.exists() {
        run.merge();
        run.write_info(false);
    }
    cap.log("capture stopped");
    0
}
