//! The UI thread: the hidden window AutoHotkey posts to (class S2T_Daemon), the menu, tooltips (timed ones by the
//! mouse, the recodoo line in the bottom right corner) and a tray balloon. Window procedures only queue events;
//! the loop handles them after each message, so nothing runs inside another window call.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::mpsc::Sender;
use std::time::Instant;

use serde_json::json;
use windows_sys::Win32::Foundation as F;
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell as S;
use windows_sys::Win32::UI::WindowsAndMessaging as W;

use crate::controller::{WM_CMD, WM_REFRESH};
use crate::menuwin::{self, MenuWin, Mouse};
use crate::modes::Mode;
use crate::shared::{Action, SharedRef};
use crate::tooltip::Tooltip;
use crate::{config, handover, umodo, util, win};

const WM_TRAY: u32 = 0x8533;
/// A text that is handed to the window (`win::hand`): the file that says where Umodo's door is.
pub const DOOR: usize = 37;
const TIMER_MS: u32 = 33;
/// While nothing runs and Umodo shows it all. What begins is said at once (`WM_REFRESH`).
const REST_MS: u32 = 250;

pub fn class() -> &'static str {
    if config::test() { "S2T_Daemon_Test" } else { "S2T_Daemon" }
}

#[derive(Clone, Copy, Debug)]
pub enum Ev {
    Cmd(u32, isize),
    Refresh,
    Timer,
    Tray(u32),
    Mouse(Mouse),
    Char(u32),
    Key(u32),
    FocusLost,
    CaptureLost,
    Close,
}

thread_local! {
    static EVENTS: RefCell<VecDeque<Ev>> = const { RefCell::new(VecDeque::new()) };
}

pub fn push(e: Ev) {
    EVENTS.with(|q| q.borrow_mut().push_back(e));
}

unsafe extern "system" fn main_proc(hwnd: F::HWND, msg: u32, wparam: F::WPARAM, lparam: F::LPARAM) -> F::LRESULT {
    match msg {
        // Drawdoo's (recorded.rs), answered at once: 30 Mindoo's widgets in recordings or not, 31 whether they are,
        // 33 in / out of the screen copy for a snip.
        WM_CMD if wparam == 30 => {
            crate::recorded::set_recorded(lparam != 0);
            push(Ev::Refresh);
            return 1;
        }
        WM_CMD if wparam == 31 => return 1 | ((crate::recorded::recorded() as F::LRESULT) << 1),
        WM_CMD if wparam == 33 => {
            crate::recorded::force(lparam.clamp(0, 2) as u8);
            return 1;
        }
        // Umodo's app Mindoo (umodo.rs)
        WM_CMD if wparam == 34 => return crate::umodo::state(lparam == 1),
        WM_CMD => push(Ev::Cmd(wparam as u32, lparam)),
        WM_REFRESH => push(Ev::Refresh),
        W::WM_COPYDATA if lparam != 0 => {
            let d = unsafe { &*(lparam as *const COPYDATASTRUCT) };
            if d.dwData != DOOR || d.lpData.is_null() {
                return 0;
            }
            let b = unsafe { std::slice::from_raw_parts(d.lpData as *const u8, d.cbData as usize) };
            let Ok(file) = std::str::from_utf8(b) else { return 0 };
            umodo::join(Path::new(file));
            return 1;
        }
        W::WM_TIMER => push(Ev::Timer),
        WM_TRAY => push(Ev::Tray((lparam & 0xFFFF) as u32)),
        W::WM_CLOSE => push(Ev::Close),
        W::WM_DESTROY => unsafe { W::PostQuitMessage(0) },
        _ => return unsafe { W::DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    0
}

struct Ui {
    hwnd: F::HWND,
    tx: Sender<Action>,
    shared: SharedRef,
    menu: MenuWin,
    flash: Tooltip,
    corner: Tooltip,
    flash_until: Option<Instant>,
    tray: bool,
    balloon_open: Option<String>,
    /// What Umodo was told for the line in the corner, and which one that was.
    told: Option<String>,
    link: u64,
    /// It looks around less often.
    rests: bool,
}

impl Ui {
    fn handle(&mut self, e: Ev) -> bool {
        match e {
            Ev::Cmd(17, ahk) => {
                let _ = self.tx.send(Action::Cmd(0, ahk));
                if umodo::there() {
                    umodo::tell(json!({"kind": "menu"}));
                } else {
                    self.menu.toggle();
                }
            }
            Ev::Cmd(9, _) => {
                util::log("quit (command 9)");
                let _ = self.tx.send(Action::Quit);
                return false;
            }
            Ev::Cmd(35, _) => self.menu.take(&crate::umodo::wanted()),
            Ev::Cmd(36, _) => self.menu.say(),
            Ev::Cmd(c @ 41..=43, _) => {
                let mode = [Mode::Tidy, Mode::Marko, Mode::Reco][c as usize - 41];
                let _ = self.tx.send(Action::Start { mode, by_key: false, fg: win::foreground() });
            }
            Ev::Cmd(44, _) => {
                let _ = self.tx.send(Action::Dictate);
            }
            Ev::Cmd(38, _) => handover::refresh(std::time::Duration::ZERO),
            // Umodo's hotkeys: they start one, or send the one that runs.
            Ev::Cmd(c @ 51..=53, _) => {
                let _ = if self.shared.lock().unwrap().run.mode.is_some() {
                    self.tx.send(Action::Send)
                } else {
                    let mode = [Mode::Tidy, Mode::Marko, Mode::Reco][c as usize - 51];
                    self.menu.choose(mode);
                    self.tx.send(Action::Start { mode, by_key: false, fg: win::foreground() })
                };
            }
            // "AI2 at once": during a recodoo as AutoHotkey's, and otherwise for the next one.
            Ev::Cmd(54, _) => {
                let runs = self.shared.lock().unwrap().run.mode == Some(Mode::Reco);
                if runs {
                    let _ = self.tx.send(Action::Cmd(15, 0));
                } else {
                    let text = if self.menu.turn_ai2() { "🧠⚡ recodoo: AI2 starts at once" } else { "🧠 recodoo: AI2 waits until you start it" };
                    self.shared.lock().unwrap().flash(text, 2.0);
                    self.refresh();
                }
            }
            Ev::Cmd(c, ahk) => {
                let _ = self.tx.send(Action::Cmd(c, ahk));
            }
            Ev::Refresh | Ev::Timer => self.refresh(),
            Ev::Tray(ev) => {
                if ev == 0x405 || ev == W::WM_LBUTTONUP {
                    // NIN_BALLOONUSERCLICK, or a click on the icon
                    if let Some(p) = &self.balloon_open {
                        win::open(p);
                    }
                    self.remove_tray();
                } else if ev == 0x404 {
                    self.remove_tray(); // NIN_BALLOONTIMEOUT
                }
            }
            Ev::Mouse(m) => {
                self.menu.mouse(m);
                self.menu.redraw(false);
            }
            Ev::Char(c) => {
                self.menu.char(c);
                self.menu.redraw(false);
            }
            Ev::Key(k) => {
                self.menu.key(k);
                self.menu.redraw(false);
            }
            Ev::FocusLost => self.menu.focus_lost(),
            Ev::CaptureLost => self.menu.capture_lost(),
            Ev::Close => {
                let _ = self.tx.send(Action::Quit);
                return false;
            }
        }
        true
    }

    fn refresh(&mut self) {
        let (flashes, balloons, corner, cmds) = {
            let mut sh = self.shared.lock().unwrap();
            (std::mem::take(&mut sh.flashes), std::mem::take(&mut sh.balloons), sh.corner.clone(), std::mem::take(&mut sh.menu))
        };
        for c in cmds {
            self.menu.command(c);
        }
        let there = umodo::there();
        let rests = there && self.shared.lock().unwrap().run.mode.is_none();
        if std::mem::replace(&mut self.rests, rests) != rests {
            unsafe { W::SetTimer(self.hwnd, 1, if rests { REST_MS } else { TIMER_MS }, None) };
        }
        if there {
            return self.tell(flashes, balloons, corner);
        }
        self.told = None;
        let (mx, my) = win::cursor();
        for (text, secs) in flashes {
            if text.is_empty() {
                self.flash.hide();
                self.flash_until = None;
                continue;
            }
            self.flash.show(&text, mx + 16, my + 16, true);
            self.flash_until = Some(Instant::now() + std::time::Duration::from_secs_f32(secs));
        }
        if self.flash_until.is_some_and(|t| Instant::now() > t) {
            self.flash.hide();
            self.flash_until = None;
        }
        match corner {
            Some(t) => {
                let [_, _, r, b] = win::work_area(0, 0, true);
                self.corner.show(&t, r - 4, b - 4, false);
            }
            None => self.corner.hide(),
        }
        for (title, text, open) in balloons {
            self.balloon(&title, &text, open);
        }
        self.menu.tick();
    }

    /// Umodo shows all of it.
    fn tell(&mut self, flashes: VecDeque<(String, f32)>, notes: VecDeque<(String, String, Option<String>)>, corner: Option<String>) {
        self.flash.hide();
        self.flash_until = None;
        self.corner.hide();
        for (text, secs) in flashes {
            umodo::flash(&text, secs);
        }
        for (title, text, open) in notes {
            umodo::tell(json!({"kind": "note", "title": title, "text": text, "open": open}));
        }
        // Another Umodo hasn't heard of it yet.
        let by = umodo::shown_by();
        if std::mem::replace(&mut self.link, by) != by {
            self.told = None;
        }
        if corner != self.told {
            umodo::tell(json!({"kind": "corner", "text": corner}));
            self.told = corner;
        }
        umodo::watch();
        self.menu.leave();
        self.menu.tick();
    }

    fn balloon(&mut self, title: &str, text: &str, open: Option<String>) {
        self.balloon_open = open;
        let mut d: S::NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        d.cbSize = std::mem::size_of::<S::NOTIFYICONDATAW>() as u32;
        d.hWnd = self.hwnd;
        d.uID = 1;
        d.uFlags = S::NIF_ICON | S::NIF_MESSAGE | S::NIF_TIP | S::NIF_INFO;
        d.uCallbackMessage = WM_TRAY;
        d.hIcon = unsafe { W::LoadIconW(null_mut(), W::IDI_INFORMATION) };
        let put = |dst: &mut [u16], s: &str| {
            let w: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
            dst[..w.len()].copy_from_slice(&w);
            dst[w.len()] = 0;
        };
        put(&mut d.szTip, "Mindoo");
        put(&mut d.szInfo, text);
        put(&mut d.szInfoTitle, title);
        d.dwInfoFlags = S::NIIF_INFO;
        let ok = unsafe { S::Shell_NotifyIconW(if self.tray { S::NIM_MODIFY } else { S::NIM_ADD }, &d) };
        if ok != 0 {
            self.tray = true;
        } else {
            util::log("balloon failed");
        }
    }

    fn remove_tray(&mut self) {
        if self.tray {
            let mut d: S::NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
            d.cbSize = std::mem::size_of::<S::NOTIFYICONDATAW>() as u32;
            d.hWnd = self.hwnd;
            d.uID = 1;
            unsafe { S::Shell_NotifyIconW(S::NIM_DELETE, &d) };
            self.tray = false;
        }
    }
}

/// Makes the hidden window (before the controller starts: it posts to it).
pub fn create_window() -> isize {
    menuwin::register(class(), Some(main_proc));
    let c = win::wide(class());
    let t = win::wide("Mindoo daemon");
    let hwnd = unsafe { W::CreateWindowExW(0, c.as_ptr(), t.as_ptr(), W::WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), GetModuleHandleW(null()), null()) };
    unsafe {
        // Let AutoHotkey's posts through whatever the integrity levels.
        W::ChangeWindowMessageFilterEx(hwnd, WM_CMD, W::MSGFLT_ALLOW, null_mut());
        W::ChangeWindowMessageFilterEx(hwnd, W::WM_COPYDATA, W::MSGFLT_ALLOW, null_mut());
        W::SetTimer(hwnd, 1, TIMER_MS, None);
    }
    hwnd as isize
}

/// The message loop until quit.
pub fn run(hwnd: isize, tx: Sender<Action>, shared: SharedRef) {
    let _com = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
    let mut menu = MenuWin::new(tx.clone(), shared.clone());
    // What was chosen in Umodo while this didn't run.
    let wanted = crate::umodo::wanted();
    if wanted.as_object().is_some_and(|w| !w.is_empty()) {
        menu.take(&wanted);
    }
    let mut ui = Ui {
        hwnd: hwnd as F::HWND,
        tx,
        shared,
        menu,
        flash: Tooltip::new(),
        corner: Tooltip::new(),
        flash_until: None,
        tray: false,
        balloon_open: None,
        told: None,
        link: 0,
        rests: false,
    };
    let mut msg: W::MSG = unsafe { std::mem::zeroed() };
    'outer: loop {
        let got = unsafe { W::GetMessageW(&mut msg, null_mut(), 0, 0) };
        if got <= 0 {
            break;
        }
        unsafe {
            W::TranslateMessage(&msg);
            W::DispatchMessageW(&msg);
        }
        while let Some(e) = EVENTS.with(|q| q.borrow_mut().pop_front()) {
            if !ui.handle(e) {
                break 'outer;
            }
        }
    }
    ui.remove_tray();
    ui.menu.close();
    unsafe { W::DestroyWindow(ui.hwnd) };
}
