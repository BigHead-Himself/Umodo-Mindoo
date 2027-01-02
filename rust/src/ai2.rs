//! AI2: a recodoo opened in a new, visible Claude Code chat (as python\recodoo\ai2.py and recodoo_ai2.pyw).
//!
//! By itself (a recodoo session with the menu's "AI2 at once" button on): once AI1 has written the recodoo, it opens
//! in a new tab of the Windows Terminal window with the most tabs, without taking the focus from whatever the user is
//! doing. Windows Terminal brings a window to the front whenever a tab opens in it, and `wt -w 0 nt` opens the tab in
//! the Terminal window used last. So: wait until the keyboard has rested 1.5 s (keys typed meanwhile would land in
//! that window), make the busiest window the one used last (to the front for a moment), open the tab and select again
//! the tab that was selected (`; ft -t <i>`), then give the focus back to the window that had it (and minimize the
//! Terminal window again if it was minimized). No Terminal window: a new one, minimized. The tab runs
//! scripts\ai2.ps1 (the chat itself: account, model, effort, name, the prompt).
//!
//! start-ai2.cmd (a double-click in the recodoo's folder) runs `mindoo ai2 <folder>`: the same tab in the same
//! window, but brought to the front and left there. It used to run `wt -w 0 nt` itself, which crashed Windows
//! Terminal (2026-11-28, every tab closed): the .cmd's own console opens in Terminal, and "the window used last" was
//! that window, closing as the .cmd ended. So the tab opens only once the .cmd's window is gone, in a window chosen
//! here. The menu's list of recodoos that wait for AI2 runs `mindoo ai2 <folder> --menu`: the same, without a .cmd to wait
//! for. Log: state\ai2.log.
//!
//! Before all that, the accounts are asked who has usage left. Nobody: the recodoo waits in the queue (queue.rs), which runs
//! `mindoo ai2 <folder> --queued` later.
//!
//! No recodoo needs a chat opened here: any chat can take it over (handover.rs).

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation as F;
use windows_sys::Win32::System::Threading as T;
use windows_sys::Win32::UI::WindowsAndMessaging as W;

use crate::accounts::Accounts;
use crate::{config, files, handover, queue, trust, util, win};

const WT_CLASS: &str = "CASCADIA_HOSTING_WINDOW_CLASS";

fn wt_exe() -> String {
    let p = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join(r"Microsoft\WindowsApps\wt.exe");
    if p.exists() { p.display().to_string() } else { "wt.exe".into() }
}

/// Visible Windows Terminal windows, topmost first (a hidden speech2text-claude one, of the old AHK version, left out).
fn terminal_windows() -> Vec<isize> {
    unsafe extern "system" fn cb(h: F::HWND, lp: F::LPARAM) -> windows_sys::core::BOOL {
        let out = unsafe { &mut *(lp as *mut Vec<isize>) };
        let hi = h as isize;
        if unsafe { W::IsWindowVisible(h) } != 0 && win::class_name(hi) == WT_CLASS && win::title(hi) != "speech2text-claude" {
            out.push(hi);
        }
        1
    }
    let mut out: Vec<isize> = Vec::new();
    unsafe { W::EnumWindows(Some(cb), &mut out as *mut _ as F::LPARAM) };
    out
}

/// (how many tabs, the index of the selected one or -1), through UI Automation.
fn tabs(hwnd: isize) -> (usize, i32) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Accessibility::*;
    unsafe {
        (|| -> windows::core::Result<(usize, i32)> {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let root = uia.ElementFromHandle(HWND(hwnd as _))?;
            let cond = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_TabItemControlTypeId.0))?;
            let all = root.FindAll(TreeScope_Descendants, &cond)?;
            let n = all.Length()?.max(0);
            let mut sel = -1;
            for i in 0..n {
                let el = all.GetElement(i)?;
                if let Ok(p) = el.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId) {
                    if p.CurrentIsSelected().map(|b| b.as_bool()).unwrap_or(false) {
                        sel = i;
                    }
                }
            }
            Ok((n as usize, sel))
        })()
        .unwrap_or((0, -1))
    }
}

/// Brings a window to the front from a background process (input attached to the foreground thread's).
fn activate(hwnd: isize) -> bool {
    if hwnd == 0 || !win::is_window(hwnd) {
        return false;
    }
    if win::foreground() == hwnd {
        return true;
    }
    unsafe {
        let mut msg: W::MSG = std::mem::zeroed();
        W::PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, 0); // a message queue, which AttachThreadInput needs
        if win::is_minimized(hwnd) {
            W::ShowWindow(win::h(hwnd), W::SW_RESTORE);
        }
        let fg = win::foreground();
        let me = T::GetCurrentThreadId();
        let other = if fg != 0 { win::window_thread(fg) } else { 0 };
        let attached = other != 0 && other != me && T::AttachThreadInput(me, other, 1) != 0;
        W::BringWindowToTop(win::h(hwnd));
        W::SetForegroundWindow(win::h(hwnd));
        if attached {
            T::AttachThreadInput(me, other, 0);
        }
    }
    for _ in 0..25 {
        if win::foreground() == hwnd {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn show_min_no_activate(hwnd: isize) {
    unsafe { W::ShowWindow(win::h(hwnd), W::SW_SHOWMINNOACTIVE) };
}

/// Waits until no Terminal window has closed for 0.6 s (start-ai2.cmd's own window, closing as it ends).
fn settle_windows(log: &dyn Fn(&str), limit: Duration) {
    let t0 = Instant::now();
    let (mut last, mut since) = (terminal_windows().len(), Instant::now());
    while t0.elapsed() < limit {
        std::thread::sleep(Duration::from_millis(100));
        let n = terminal_windows().len();
        if n < last {
            (last, since) = (n, Instant::now());
        } else if since.elapsed() >= Duration::from_millis(600) {
            return;
        }
    }
    log("AI2: the Terminal windows did not settle; going on");
}

fn spawn_wt(args: &[String]) -> bool {
    Command::new(wt_exe()).args(args).creation_flags(win::CREATE_NO_WINDOW).spawn().is_ok()
}

/// How a start went.
#[derive(Debug, PartialEq)]
pub enum Began {
    /// It runs there (for the balloon).
    At(String),
    /// It waits in the queue: why, and until when.
    Waits(String),
    /// Nothing was started.
    No,
}

/// Starts AI2 on the recodoo in folder, or puts it into the queue when no account can take it, and notes which. focus: leave the
/// new tab selected and its window in front (a double-click on start-ai2.cmd) instead of giving the focus back.
pub fn start(folder: &Path, log: &dyn Fn(&str), focus: bool) -> Began {
    let meta = files::recodoo(folder).unwrap_or_default();
    let cwd = meta["cwd"].as_str().map(String::from).unwrap_or_else(|| config::setting_folder("recodoo/default-folder"));
    let account = match Accounts::new(log).best() {
        Ok(a) => a,
        Err(wait) => return Began::Waits(queue::add_ai2(folder, wait)),
    };
    let at = open_tab("AI2", &config::ai2_ps1(), &[&folder.display().to_string()], &[&account], &config::chat_start_dir(&cwd), log, true, focus);
    handover::mark(folder, if at.is_empty() { handover::WAITS } else { handover::STARTED });
    if at.is_empty() { Began::No } else { Began::At(at) }
}

/// A visible chat in a new tab of the Windows Terminal window with the most tabs (as AI2's): the tab runs
/// `pwsh -File <ps1> <args> <cwd> <after>` in cwd (a profile may go elsewhere). Also recodoo's single-stage AI1 (scripts\ai1.ps1,
/// Dual Stage off). trust: make cwd trusted first (not for test scripts).
#[allow(clippy::too_many_arguments)]
pub fn open_tab(who: &str, ps1: &Path, args: &[&str], after: &[&str], cwd: &str, log: &dyn Fn(&str), trust: bool, focus: bool) -> String {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
    }
    let cwd = if !cwd.is_empty() && Path::new(cwd).is_dir() { cwd.to_string() } else { config::home().display().to_string() };
    if trust {
        trust::ensure(&cwd, log); // no "Is this a project you trust?" dialog in front of the chat
    }
    let t0 = Instant::now();
    while win::idle_ms() < 1500 && t0.elapsed() < Duration::from_secs(120) {
        std::thread::sleep(Duration::from_millis(200));
    }
    let tab: Vec<String> = [
        "nt", "-p", "PowerShell 7", "-d", &cwd, "pwsh.exe", "-NoExit", "-ExecutionPolicy", "Bypass", "-File",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain([ps1.display().to_string()])
    .chain(args.iter().map(|a| a.to_string()))
    .chain([cwd.clone()])
    .chain(after.iter().map(|a| a.to_string()))
    .collect();
    let fg = win::foreground();
    let wins = terminal_windows();
    if wins.is_empty() {
        let mut args = vec!["-w".to_string(), "new".into()];
        args.extend(tab);
        if !spawn_wt(&args) {
            log(&format!("{who}: wt.exe did not start"));
            return String::new();
        }
        if focus {
            log(&format!("{who}: no Windows Terminal window: a new one"));
            return "a new Windows Terminal window".into();
        }
        let t1 = Instant::now();
        let mut new = 0;
        while new == 0 && t1.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
            new = terminal_windows().into_iter().find(|h| !wins.contains(h)).unwrap_or(0);
        }
        if new != 0 {
            show_min_no_activate(new);
        }
        if fg != 0 {
            activate(fg);
        }
        log(&format!("{who}: no Windows Terminal window: a new one, minimized"));
        return "a new Windows Terminal window (minimized)".into();
    }
    let counts: Vec<(isize, (usize, i32))> = wins.iter().map(|h| (*h, tabs(*h))).collect();
    // the most tabs; a tie: the topmost
    let (target, (n, sel)) = counts.iter().fold(counts[0], |best, c| if c.1.0 > best.1.0 { *c } else { best });
    let was_min = win::is_minimized(target);
    if target != fg && !activate(target) {
        log(&format!("{who}: the busiest Terminal window did not come to the front; wt opens the tab in the one used last"));
    }
    let mut args = vec!["-w".to_string(), "0".into()];
    args.extend(tab);
    if sel >= 0 && !focus {
        args.extend([";".into(), "ft".into(), "-t".into(), sel.to_string()]);
    }
    if !spawn_wt(&args) {
        log(&format!("{who}: wt.exe did not start"));
        return String::new();
    }
    let t1 = Instant::now();
    while t1.elapsed() < Duration::from_secs(8) && tabs(target).0 <= n {
        std::thread::sleep(Duration::from_millis(100));
    }
    if focus {
        log(&format!("{who}: a new tab in \"{}\" ({n} tabs before), in front", win::title(target)));
        return format!("a new tab of \"{}\"", win::title(target));
    }
    std::thread::sleep(Duration::from_millis(300)); // the ft that selects the old tab again
    if was_min {
        show_min_no_activate(target);
    }
    if fg != 0 && fg != target {
        activate(fg);
    }
    let name = win::title(target);
    log(&format!("{who}: a new tab in \"{name}\" ({n} tabs before), the focus back to \"{}\"", win::title(fg)));
    format!("a new tab of \"{name}\"")
}

fn say(what: &str) {
    util::log_to("ai2.log", what);
}

/// start-ai2.cmd (the parent) ends right after starting this; its console tab closes with it.
fn wait_for_parent(limit: Duration) {
    let me = std::process::id();
    let Some(parent) = win::processes().into_iter().find(|p| p.0 == me).map(|p| p.1) else { return };
    unsafe {
        let h = T::OpenProcess(T::PROCESS_SYNCHRONIZE, 0, parent);
        if !h.is_null() {
            T::WaitForSingleObject(h, limit.as_millis() as u32);
            F::CloseHandle(h);
        }
    }
}

/// mindoo ai2 <recodoo folder> [--script <test .ps1>] [--no-focus] [--menu]: start-ai2.cmd's launcher, and the menu's
/// (--menu). Focus: the new tab stays in front; --no-focus, for tests: as when AI2 starts by itself, the focus goes back.
/// --queued: from the queue, if the recodoo still waits in it. --unqueue: takes it out of the queue, and it waits as before.
/// mindoo ai2 --probe: only logs the Terminal windows and their tabs (state\ai2.log).
pub fn main(args: &[String]) -> i32 {
    let mut args = args.to_vec();
    let mut script: Option<PathBuf> = None;
    if let Some(i) = args.iter().position(|a| a == "--script") {
        script = args.get(i + 1).map(PathBuf::from);
        args.drain(i..(i + 2).min(args.len()));
    }
    if args.iter().any(|a| a == "--probe") {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
        for h in terminal_windows() {
            let (n, sel) = tabs(h);
            say(&format!("probe: Terminal window {h:#x} \"{}\": {n} tabs, selected {sel}, minimized {}", win::title(h), win::is_minimized(h)));
        }
        say(&format!("probe: wt = {}, ai2.ps1 = {} (exists {})", wt_exe(), config::ai2_ps1().display(), config::ai2_ps1().exists()));
        return 0;
    }
    let focus = !args.iter().any(|a| a == "--no-focus");
    let (queued, unqueue) = (args.iter().any(|a| a == "--queued"), args.iter().any(|a| a == "--unqueue"));
    let focus = focus && !queued;
    let who = if queued { "the queue" } else if args.iter().any(|a| a == "--menu") { "the menu" } else { "start-ai2.cmd" };
    args.retain(|a| !a.starts_with("--"));
    let Some(f) = args.first() else { return 2 };
    // "%~dp0." (the .cmd's folder): GetFullPathName drops the "\."
    let folder = std::path::absolute(f).unwrap_or_else(|_| PathBuf::from(f));
    win::dpi_aware();
    say(&format!("{who}: {}{}", folder.display(), if unqueue { ", out of the queue" } else { "" }));
    if (queued || unqueue) && !queue::waits_for_ai2(&folder) {
        return 0; // a chat has it already, or somebody said that it is done
    }
    if unqueue {
        return i32::from(!handover::mark(&folder, handover::WAITS));
    }
    let res = (|| -> Result<String, String> {
        let info = files::recodoo(&folder).ok_or_else(|| format!("no _.recodoo in {}", folder.display()))?;
        if who == "start-ai2.cmd" {
            wait_for_parent(Duration::from_secs(10));
            settle_windows(&say, Duration::from_secs(4));
        }
        let no = "no tab of Windows Terminal could be opened";
        if let Some(s) = &script {
            let at = open_tab("AI2", s, &[&folder.display().to_string()], &[], &config::chat_start_dir(info["cwd"].as_str().unwrap_or("")), &say, false, focus);
            return if at.is_empty() { Err(no.into()) } else { Ok(at) };
        }
        let title = util::cut(info["title"].as_str().unwrap_or(""), 120);
        match start(&folder, &say, focus) {
            Began::At(at) => {
                if queued {
                    crate::process::notify(&format!("AI2 started: {}", win::file_name(&folder)), &format!("{title} — in {at}"), Some(&folder));
                }
                Ok(at)
            }
            Began::Waits(why) => {
                // It was said when it came into the queue.
                if !queued {
                    crate::process::notify(&format!("AI2 waits: {}", win::file_name(&folder)), &format!("{title} — {why}"), Some(&folder));
                }
                Ok(format!("the queue: {why}"))
            }
            Began::No if queued => {
                crate::process::notify(&format!("AI2 did not start: {}", win::file_name(&folder)), &format!("{title} — {no}"), Some(&folder));
                Ok("no tab".into())
            }
            Began::No => Err(no.into()),
        }
    })();
    match res {
        Ok(where_) => {
            say(&format!("{who}: AI2 in {where_}"));
            0
        }
        Err(e) => {
            say(&format!("{who}: failed: {e}"));
            let text = win::wide(&format!("AI2 didn't start for {}:\n{e}\n\nLog: state\\ai2.log", folder.display()));
            let title = win::wide(&format!("Mindoo: {who}"));
            unsafe { W::MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), W::MB_ICONERROR | W::MB_TOPMOST) };
            1
        }
    }
}
