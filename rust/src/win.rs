//! Win32 helpers: windows, processes, the clipboard, keys.

use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation as F;
use windows_sys::Win32::Graphics::Gdi as G;
use windows_sys::Win32::System::DataExchange as DE;
use windows_sys::Win32::System::Diagnostics::ToolHelp as TH;
use windows_sys::Win32::System::JobObjects as J;
use windows_sys::Win32::System::Memory as M;
use windows_sys::Win32::System::Threading as T;
use windows_sys::Win32::UI::HiDpi as D;
use windows_sys::Win32::UI::Input::KeyboardAndMouse as K;
use windows_sys::Win32::UI::WindowsAndMessaging as W;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn wide_os(s: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.encode_wide().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

pub fn h(hwnd: isize) -> F::HWND {
    hwnd as F::HWND
}

/// Physical pixels everywhere (cursor, windows, the screen recording).
pub fn dpi_aware() {
    unsafe { D::SetProcessDpiAwarenessContext(D::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

// --- windows and processes ----------------------------------------------------------------------------------

pub fn foreground() -> isize {
    unsafe { W::GetForegroundWindow() as isize }
}

/// The window's title without sending it a message (a hung window can't stall us).
pub fn title(hwnd: isize) -> String {
    let mut buf = [0u16; 1024];
    let n = unsafe { W::InternalGetWindowText(h(hwnd), buf.as_mut_ptr(), 1024) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn class_name(hwnd: isize) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { W::GetClassNameW(h(hwnd), buf.as_mut_ptr(), 256) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn window_pid(hwnd: isize) -> u32 {
    let mut pid = 0u32;
    unsafe { W::GetWindowThreadProcessId(h(hwnd), &mut pid) };
    pid
}

/// The full path of a process's program ("" when it can't be read).
pub fn exe_path(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    unsafe {
        let p = T::OpenProcess(T::PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = T::QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut n);
        F::CloseHandle(p);
        if ok == 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

pub fn exe_name(pid: u32) -> String {
    let p = exe_path(pid);
    p.rsplit('\\').next().unwrap_or("").to_string()
}

pub fn window_exe(hwnd: isize) -> String {
    if hwnd == 0 { String::new() } else { exe_name(window_pid(hwnd)) }
}

pub fn is_window(hwnd: isize) -> bool {
    hwnd != 0 && unsafe { W::IsWindow(h(hwnd)) } != 0
}

pub fn window_rect(hwnd: isize) -> [i32; 4] {
    let mut r = F::RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { W::GetWindowRect(h(hwnd), &mut r) };
    [r.left, r.top, r.right, r.bottom]
}

/// The top-level window under a point.
pub fn window_at(x: i32, y: i32) -> isize {
    unsafe {
        let w = W::WindowFromPoint(F::POINT { x, y });
        if w.is_null() { 0 } else { W::GetAncestor(w, W::GA_ROOT) as isize }
    }
}

/// The thread that made the window.
pub fn window_thread(hwnd: isize) -> u32 {
    unsafe { W::GetWindowThreadProcessId(h(hwnd), null_mut()) }
}

pub fn is_minimized(hwnd: isize) -> bool {
    unsafe { W::IsIconic(h(hwnd)) != 0 }
}

pub fn is_maximized(hwnd: isize) -> bool {
    unsafe { W::IsZoomed(h(hwnd)) != 0 }
}

pub fn find_window(class: &str) -> isize {
    let c = wide(class);
    unsafe { W::FindWindowW(c.as_ptr(), null()) as isize }
}

pub fn post(hwnd: isize, msg: u32, w: usize, l: isize) -> bool {
    unsafe { W::PostMessageW(h(hwnd), msg, w, l) != 0 }
}

/// Hands a text to a window, which can be another program's. True: it has taken it.
pub fn hand(hwnd: isize, kind: usize, text: &str) -> bool {
    let d = DE::COPYDATASTRUCT { dwData: kind, cbData: text.len() as u32, lpData: text.as_ptr() as *mut _ };
    let mut took = 0;
    unsafe { W::SendMessageTimeoutW(h(hwnd), W::WM_COPYDATA, 0, &d as *const _ as isize, W::SMTO_ABORTIFHUNG, 2000, &mut took) != 0 && took == 1 }
}

pub fn cursor() -> (i32, i32) {
    let mut p = F::POINT { x: 0, y: 0 };
    unsafe { W::GetCursorPos(&mut p) };
    (p.x, p.y)
}

fn monitor_info(mon: G::HMONITOR) -> G::MONITORINFO {
    let mut mi: G::MONITORINFO = unsafe { std::mem::zeroed() };
    mi.cbSize = std::mem::size_of::<G::MONITORINFO>() as u32;
    unsafe { G::GetMonitorInfoW(mon, &mut mi) };
    mi
}

/// The work area (left, top, right, bottom) of the screen at a point, or of the primary screen.
pub fn work_area(x: i32, y: i32, primary: bool) -> [i32; 4] {
    let p = if primary { F::POINT { x: 0, y: 0 } } else { F::POINT { x, y } };
    let mi = monitor_info(unsafe { G::MonitorFromPoint(p, G::MONITOR_DEFAULTTONEAREST) });
    let r = mi.rcWork;
    [r.left, r.top, r.right, r.bottom]
}

/// Pixels per point on the screen at this point (1.5 at 150 %).
pub fn scale_at(x: i32, y: i32) -> f32 {
    unsafe {
        let mon = G::MonitorFromPoint(F::POINT { x, y }, G::MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (96u32, 96u32);
        D::GetDpiForMonitor(mon, D::MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        dx as f32 / 96.0
    }
}

/// Every screen: rect, work area, primary, dpi.
pub fn monitors() -> serde_json::Value {
    unsafe extern "system" fn cb(mon: G::HMONITOR, _: G::HDC, _: *mut F::RECT, lp: F::LPARAM) -> windows_sys::core::BOOL {
        let out = unsafe { &mut *(lp as *mut Vec<serde_json::Value>) };
        let mi = monitor_info(mon);
        let (mut dx, mut dy) = (96u32, 96u32);
        unsafe { D::GetDpiForMonitor(mon, D::MDT_EFFECTIVE_DPI, &mut dx, &mut dy) };
        let (m, w) = (mi.rcMonitor, mi.rcWork);
        out.push(serde_json::json!({
            "rect": [m.left, m.top, m.right, m.bottom], "work": [w.left, w.top, w.right, w.bottom],
            "primary": mi.dwFlags & 1 != 0, "dpi": dx,
        }));
        1
    }
    let mut out: Vec<serde_json::Value> = Vec::new();
    unsafe { G::EnumDisplayMonitors(null_mut(), null(), Some(cb), &mut out as *mut _ as F::LPARAM) };
    serde_json::Value::Array(out)
}

/// Milliseconds since the last keyboard or mouse input anywhere.
pub fn idle_ms() -> u32 {
    let mut li = K::LASTINPUTINFO { cbSize: std::mem::size_of::<K::LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe { K::GetLastInputInfo(&mut li) };
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount() }.wrapping_sub(li.dwTime)
}

pub fn alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    unsafe {
        let p = T::OpenProcess(T::PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            // Access denied still means it exists.
            return F::GetLastError() == F::ERROR_ACCESS_DENIED;
        }
        let mut code = 0u32;
        let ok = T::GetExitCodeProcess(p, &mut code);
        F::CloseHandle(p);
        ok != 0 && code == F::STILL_ACTIVE as u32
    }
}

/// Every process with its parent (pid, parent pid, exe name).
pub fn processes() -> Vec<(u32, u32, String)> {
    let mut out = Vec::new();
    unsafe {
        let snap = TH::CreateToolhelp32Snapshot(TH::TH32CS_SNAPPROCESS, 0);
        if snap == F::INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: TH::PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<TH::PROCESSENTRY32W>() as u32;
        if TH::Process32FirstW(snap, &mut e) != 0 {
            loop {
                out.push((e.th32ProcessID, e.th32ParentProcessID, from_wide(&e.szExeFile)));
                if TH::Process32NextW(snap, &mut e) == 0 {
                    break;
                }
            }
        }
        F::CloseHandle(snap);
    }
    out
}

pub fn process_running(exe: &str) -> bool {
    processes().iter().any(|(_, _, n)| n.eq_ignore_ascii_case(exe))
}

pub fn kill(pid: u32) {
    unsafe {
        let p = T::OpenProcess(T::PROCESS_TERMINATE, 0, pid);
        if !p.is_null() {
            T::TerminateProcess(p, 1);
            F::CloseHandle(p);
        }
    }
}

/// The process and all its descendants.
pub fn kill_tree(pid: u32) {
    let procs = processes();
    let mut todo = vec![pid];
    let mut all = Vec::new();
    while let Some(p) = todo.pop() {
        all.push(p);
        for (c, parent, _) in &procs {
            if *parent == p && !all.contains(c) && *c != p {
                todo.push(*c);
            }
        }
    }
    for p in all.iter().rev() {
        kill(*p);
    }
}

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
pub const DETACHED_PROCESS: u32 = 0x0000_0008;
pub const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
pub const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;

/// A process of our own, outside any job, with no window. `console`: a hidden console of its own
/// (CREATE_NO_WINDOW) instead of none at all (DETACHED_PROCESS).
pub fn spawn(cmd: &mut Command, console: bool) -> std::io::Result<Child> {
    let flags = (if console { CREATE_NO_WINDOW } else { DETACHED_PROCESS }) | CREATE_NEW_PROCESS_GROUP;
    match cmd.creation_flags(flags | CREATE_BREAKAWAY_FROM_JOB).spawn() {
        Ok(c) => Ok(c),
        Err(_) => cmd.creation_flags(flags).spawn(), // a job that doesn't allow breaking away
    }
}

/// Children that must not outlive this process: Windows ends them when the job's last handle closes, which it does
/// however this process ends (killed or crashed too). Ending them properly first is still up to the caller.
pub struct Job(isize);

impl Job {
    /// None when Windows refuses (the children then run on as before).
    pub fn new() -> Option<Job> {
        unsafe {
            let h = J::CreateJobObjectW(null(), null());
            if h.is_null() {
                return None;
            }
            let job = Job(h as isize);
            let mut i: J::JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            i.BasicLimitInformation.LimitFlags = J::JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = std::mem::size_of_val(&i) as u32;
            (J::SetInformationJobObject(h, J::JobObjectExtendedLimitInformation, &i as *const _ as *const _, size) != 0).then_some(job)
        }
    }

    pub fn add(&self, child: &Child) -> bool {
        use std::os::windows::io::AsRawHandle;
        unsafe { J::AssignProcessToJobObject(self.0 as F::HANDLE, child.as_raw_handle() as F::HANDLE) != 0 }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        unsafe { F::CloseHandle(self.0 as F::HANDLE) };
    }
}

/// Another process, watched until it ends (its handle is kept, so a process that gets its number later isn't it).
pub struct Watch(isize, u32);

impl Watch {
    pub fn new(pid: u32) -> Watch {
        Watch(unsafe { T::OpenProcess(T::PROCESS_SYNCHRONIZE, 0, pid) } as isize, pid)
    }

    /// It has ended (or had already when the watch began).
    pub fn gone(&self) -> bool {
        if self.0 == 0 {
            return !alive(self.1); // not allowed to watch it: by its number then
        }
        unsafe { T::WaitForSingleObject(self.0 as F::HANDLE, 0) == F::WAIT_OBJECT_0 }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { F::CloseHandle(self.0 as F::HANDLE) };
        }
    }
}

/// Opens a file, folder or URI as a double-click would.
pub fn open(what: &str) -> bool {
    let w = wide(what);
    let op = wide("open");
    let r = unsafe { windows_sys::Win32::UI::Shell::ShellExecuteW(null_mut(), op.as_ptr(), w.as_ptr(), null(), null(), W::SW_SHOWNORMAL) };
    r as isize > 32
}

// --- the clipboard ------------------------------------------------------------------------------------------

pub const CF_UNICODETEXT: u32 = 13;
pub const CF_HDROP: u32 = 15;
pub const CF_DIB: u32 = 8;
pub const CF_DIBV5: u32 = 17;

pub fn clipboard_sequence() -> u32 {
    unsafe { DE::GetClipboardSequenceNumber() }
}

/// Opens the clipboard, retrying for about a second while another program has it open.
pub struct Clip;

impl Clip {
    pub fn open(owner: isize) -> Option<Clip> {
        for _ in 0..40 {
            if unsafe { DE::OpenClipboard(h(owner)) } != 0 {
                return Some(Clip);
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        None
    }
}

impl Drop for Clip {
    fn drop(&mut self) {
        unsafe { DE::CloseClipboard() };
    }
}

pub unsafe fn global_bytes(hmem: F::HANDLE) -> Option<Vec<u8>> {
    if hmem.is_null() {
        return None;
    }
    unsafe {
        let size = M::GlobalSize(hmem as F::HGLOBAL);
        let p = M::GlobalLock(hmem as F::HGLOBAL) as *const u8;
        if p.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(p, size).to_vec();
        M::GlobalUnlock(hmem as F::HGLOBAL);
        Some(v)
    }
}

unsafe fn global_from(bytes: &[u8]) -> F::HANDLE {
    unsafe {
        let hmem = M::GlobalAlloc(M::GMEM_MOVEABLE, bytes.len().max(1));
        if hmem.is_null() {
            return null_mut();
        }
        let p = M::GlobalLock(hmem) as *mut u8;
        if p.is_null() {
            F::GlobalFree(hmem);
            return null_mut();
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        M::GlobalUnlock(hmem);
        hmem as F::HANDLE
    }
}

pub fn set_clipboard(text: &str) -> bool {
    let Some(_c) = Clip::open(0) else { return false };
    unsafe {
        DE::EmptyClipboard();
        let w: Vec<u16> = wide(text);
        let bytes = std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len() * 2);
        let hmem = global_from(bytes);
        !hmem.is_null() && !DE::SetClipboardData(CF_UNICODETEXT, hmem).is_null()
    }
}

pub fn clipboard_text() -> Option<String> {
    let _c = Clip::open(0)?;
    unsafe {
        if DE::IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
            return None;
        }
        let bytes = global_bytes(DE::GetClipboardData(CF_UNICODETEXT))?;
        let w: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        Some(from_wide(&w))
    }
}

/// The files on the clipboard (copied in File Explorer).
pub fn clipboard_files() -> Vec<String> {
    let mut out = Vec::new();
    let Some(_c) = Clip::open(0) else { return out };
    unsafe {
        if DE::IsClipboardFormatAvailable(CF_HDROP) == 0 {
            return out;
        }
        let hdrop = DE::GetClipboardData(CF_HDROP);
        if hdrop.is_null() {
            return out;
        }
        use windows_sys::Win32::UI::Shell::DragQueryFileW;
        let n = DragQueryFileW(hdrop as _, 0xFFFF_FFFF, null_mut(), 0);
        for i in 0..n {
            let mut buf = [0u16; 1024];
            let len = DragQueryFileW(hdrop as _, i, buf.as_mut_ptr(), 1024);
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
    }
    out
}

/// The clipboard's picture as a DIB (header + pixels), when it holds one.
pub fn clipboard_dib() -> Option<Vec<u8>> {
    let _c = Clip::open(0)?;
    unsafe {
        if DE::IsClipboardFormatAvailable(CF_DIB) == 0 {
            return None;
        }
        global_bytes(DE::GetClipboardData(CF_DIB))
    }
}

/// Every format the clipboard holds as memory (all but bitmaps, palettes and metafiles, which Windows makes
/// again from the DIB and text): to put it back as it was.
pub struct ClipSnapshot(Vec<(u32, Vec<u8>)>);

pub fn clipboard_snapshot() -> Option<ClipSnapshot> {
    let _c = Clip::open(0)?;
    let mut out = Vec::new();
    unsafe {
        let mut f = DE::EnumClipboardFormats(0);
        while f != 0 {
            // CF_BITMAP 2, CF_METAFILEPICT 3, CF_PALETTE 9, CF_ENHMETAFILE 14 are GDI handles; the private
            // and GDI-object ranges too.
            let skip = matches!(f, 2 | 3 | 9 | 14) || (0x0200..=0x02FF).contains(&f) || (0x0300..=0x03FF).contains(&f);
            if !skip {
                if let Some(b) = global_bytes(DE::GetClipboardData(f)) {
                    out.push((f, b));
                }
            }
            f = DE::EnumClipboardFormats(f);
        }
    }
    Some(ClipSnapshot(out))
}

pub fn clipboard_restore(snap: &ClipSnapshot) -> bool {
    let Some(_c) = Clip::open(0) else { return false };
    unsafe {
        DE::EmptyClipboard();
        for (f, b) in &snap.0 {
            let hmem = global_from(b);
            if !hmem.is_null() && DE::SetClipboardData(*f, hmem).is_null() {
                F::GlobalFree(hmem as F::HGLOBAL);
            }
        }
    }
    true
}

// --- keys ---------------------------------------------------------------------------------------------------

/// Marks the keys Mindoo sends itself (dwExtraInfo).
pub const OURS: usize = 0x4D44_4F4F; // "MDOO"

fn key_input(vk: u16, up: bool) -> K::INPUT {
    let mut i: K::INPUT = unsafe { std::mem::zeroed() };
    i.r#type = K::INPUT_KEYBOARD;
    i.Anonymous.ki = K::KEYBDINPUT {
        wVk: vk,
        wScan: unsafe { K::MapVirtualKeyW(vk as u32, K::MAPVK_VK_TO_VSC) } as u16,
        dwFlags: if up { K::KEYEVENTF_KEYUP } else { 0 },
        time: 0,
        dwExtraInfo: OURS,
    };
    i
}

fn send_key(vk: u16, up: bool) -> u32 {
    let i = [key_input(vk, up)];
    unsafe { K::SendInput(1, i.as_ptr(), std::mem::size_of::<K::INPUT>() as i32) }
}

/// Waits up to `ms` for Windows to see `vk` down (or up); true when it does.
fn wait_key(vk: u16, down: bool, ms: u64) -> bool {
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    loop {
        if key_down(vk) == down {
            return true;
        }
        if std::time::Instant::now() >= end {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
}

/// Ctrl+C to the window in front, one key at a time. In one SendInput burst a keyboard hook that takes the Ctrl
/// and sends it again itself (an AutoHotkey remap such as `LCtrl::LCtrl`) lets the C through first: the program got
/// a plain "c", and a Ctrl let go out of order stayed down (Ctrl+Esc then opened the Start menu; 2026-12-04). So
/// each key waits until Windows has it, and Ctrl is let go again if it still shows down at the end.
pub fn send_ctrl_c() -> u32 {
    let mut sent = send_key(K::VK_LCONTROL, false);
    let held = wait_key(K::VK_CONTROL, true, 250);
    if held {
        sent += send_key(b'C' as u16, false);
        std::thread::sleep(std::time::Duration::from_millis(20));
        sent += send_key(b'C' as u16, true);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    sent += send_key(K::VK_LCONTROL, true);
    if !wait_key(K::VK_CONTROL, false, 250) {
        // Still down for Windows (a remap's own Ctrl down came after our up): once more.
        sent += send_key(K::VK_LCONTROL, true);
        let _ = wait_key(K::VK_CONTROL, false, 250);
    }
    if !held {
        crate::util::log("selection: Ctrl didn't go down within 250 ms: no Ctrl+C sent");
        return 0;
    }
    sent
}

/// What a key is called, as Umodo's formats call it (umodo_formats::keys): "F5", "LCtrl", "PageDown", "A".
pub fn key_name(vk: u16) -> String {
    let named = match vk {
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0D => "Enter",
        0x13 => "Pause",
        0x14 => "CapsLock",
        0x1B => "Esc",
        0x20 => "Space",
        0x21 => "PageUp",
        0x22 => "PageDown",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "Left",
        0x26 => "Up",
        0x27 => "Right",
        0x28 => "Down",
        0x2C => "PrintScreen",
        0x2D => "Insert",
        0x2E => "Delete",
        0x5B => "LWin",
        0x5C => "RWin",
        0x5D => "Menu",
        0x6A => "NumMultiply",
        0x6B => "NumAdd",
        0x6D => "NumSubtract",
        0x6E => "NumDot",
        0x6F => "NumDivide",
        0x90 => "NumLock",
        0x91 => "ScrollLock",
        0xA0 => "LShift",
        0xA1 => "RShift",
        0xA2 => "LCtrl",
        0xA3 => "RCtrl",
        0xA4 => "LAlt",
        0xA5 => "RAlt",
        0xA6 => "BrowserBack",
        0xA7 => "BrowserForward",
        0xAD => "Mute",
        0xAE => "VolumeDown",
        0xAF => "VolumeUp",
        0xB0 => "NextTrack",
        0xB1 => "PreviousTrack",
        0xB2 => "StopTrack",
        0xB3 => "PlayPause",
        _ => "",
    };
    match vk {
        _ if !named.is_empty() => named.into(),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        // The letter or sign that it types. (The highest bit: an accent that waits for its letter.)
        _ => match char::from_u32(unsafe { K::MapVirtualKeyW(vk as u32, K::MAPVK_VK_TO_CHAR) } & 0x7FFF_FFFF) {
            Some('+') => "Plus".into(),
            Some(c) if c > ' ' => c.to_uppercase().collect(),
            _ => format!("vk{vk:02X}"),
        },
    }
}

/// Whether a key is down as Windows sees it (keys a hook swallowed are not).
pub fn key_down(vk: u16) -> bool {
    (unsafe { K::GetAsyncKeyState(vk as i32) } as u16 & 0x8000) != 0
}

pub fn set_foreground(hwnd: isize) -> bool {
    unsafe { W::SetForegroundWindow(h(hwnd)) != 0 }
}

pub fn file_name(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}
