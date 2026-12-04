//! Esc & Space, Mindoo's own: while a mode runs (a dictation, a recodoo session, or one starting) a low-level
//! keyboard hook of Mindoo's takes Esc held with Space and sends what runs (command 16, as AutoHotkey's
//! `Esc & Space` does).
//!
//! Why (2026-12-04): AutoHotkey's `#If S2T_RecordingAny()` / `Esc & Space` posted nothing at all (no command 16 in
//! daemon.log over a whole afternoon); Space and Esc went on to the program in front instead. The hook is set
//! again each time a mode starts (and when AutoHotkey says hello while one runs), so it comes before AutoHotkey's
//! hook, which a reload puts first; AutoHotkey's own Esc & Space stays as it is, for when it is first.
//!
//! What it does with the keys while armed, as AutoHotkey does with a prefix key:
//! - Esc down: held back (its auto-repeat too).
//! - Space while Esc is held: command 16; Space (down, repeats, up) and that Esc never reach any program.
//! - Esc let go without Space: the program gets Esc then (down and up), as with AutoHotkey's prefix keys.
//! - Another key while Esc is held: Esc down and that key are sent on, in that order; the rest passes.
//!
//! Keys Mindoo sends itself carry `win::OURS` and pass untouched.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};

use windows_sys::Win32::Foundation as F;
use windows_sys::Win32::System::Threading as T;
use windows_sys::Win32::UI::Input::KeyboardAndMouse as K;
use windows_sys::Win32::UI::WindowsAndMessaging as W;

use crate::{controller, util, win};

static THREAD: AtomicU32 = AtomicU32::new(0);
static UI: AtomicIsize = AtomicIsize::new(0);
static ARMED: AtomicBool = AtomicBool::new(false);

const MSG_ARM: u32 = W::WM_APP + 1;
const MSG_DISARM: u32 = W::WM_APP + 2;
/// Keys to send on (wParam: up to 4 (vk, up) pairs packed in a u64: vk << 1 | up, 16 bits each; lParam: count).
const MSG_SEND: u32 = W::WM_APP + 3;

#[derive(Default)]
struct Keys {
    esc: bool,
    used: bool,
    passed: bool,
    space: bool,
}

thread_local! {
    static HOOK: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    static STATE: std::cell::RefCell<Keys> = std::cell::RefCell::new(Keys::default());
}

/// The hook's thread (it only waits for messages; the hook runs on it). `ui`: the window commands go to.
pub fn start(ui: isize) {
    UI.store(ui, Ordering::SeqCst);
    let _ = std::thread::Builder::new().name("esc-space".into()).spawn(|| {
        THREAD.store(unsafe { T::GetCurrentThreadId() }, Ordering::SeqCst);
        let mut msg: W::MSG = unsafe { std::mem::zeroed() };
        unsafe { W::PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, W::PM_NOREMOVE) }; // the queue exists now
        while unsafe { W::GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
            match msg.message {
                MSG_ARM => {
                    unhook();
                    let h = unsafe { W::SetWindowsHookExW(W::WH_KEYBOARD_LL, Some(proc), std::ptr::null_mut(), 0) };
                    HOOK.with(|c| c.set(h as isize));
                    STATE.with(|s| *s.borrow_mut() = Keys::default());
                    if h.is_null() {
                        util::log(&format!("Esc & Space: the keyboard hook failed ({})", unsafe { F::GetLastError() }));
                    }
                }
                MSG_DISARM => unhook(),
                MSG_SEND => {
                    let n = msg.lParam as usize;
                    let packed = msg.wParam as u64;
                    let mut inputs = Vec::new();
                    for i in 0..n.min(4) {
                        let v = (packed >> (16 * i)) & 0xFFFF;
                        inputs.push(input((v >> 1) as u16, v & 1 == 1));
                    }
                    // One at a time (an AutoHotkey remap re-sends keys itself; a burst could reach a program out of order).
                    for i in &inputs {
                        unsafe { K::SendInput(1, i, std::mem::size_of::<K::INPUT>() as i32) };
                        std::thread::sleep(std::time::Duration::from_millis(8));
                    }
                }
                _ => {}
            }
        }
    });
}

fn unhook() {
    let h = HOOK.with(|c| c.replace(0));
    if h != 0 {
        unsafe { W::UnhookWindowsHookEx(h as W::HHOOK) };
    }
}

fn input(vk: u16, up: bool) -> K::INPUT {
    let mut i: K::INPUT = unsafe { std::mem::zeroed() };
    i.r#type = K::INPUT_KEYBOARD;
    i.Anonymous.ki = K::KEYBDINPUT {
        wVk: vk,
        wScan: unsafe { K::MapVirtualKeyW(vk as u32, K::MAPVK_VK_TO_VSC) } as u16,
        dwFlags: if up { K::KEYEVENTF_KEYUP } else { 0 } | if EXTENDED.contains(&vk) { K::KEYEVENTF_EXTENDEDKEY } else { 0 },
        time: 0,
        dwExtraInfo: win::OURS,
    };
    i
}

/// Keys that need the extended flag to be the same key (arrows, Insert, Delete, Home, End, PgUp, PgDn, RCtrl, RAlt...).
const EXTENDED: [u16; 14] = [0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2D, 0x2E, 0xA3, 0xA5, 0x5B, 0x5C];

fn send_on(keys: &[(u16, bool)]) {
    let mut packed = 0u64;
    for (i, (vk, up)) in keys.iter().take(4).enumerate() {
        packed |= (((*vk as u64) << 1) | *up as u64) << (16 * i);
    }
    unsafe { W::PostThreadMessageW(THREAD.load(Ordering::SeqCst), MSG_SEND, packed as usize, keys.len().min(4) as isize) };
}

/// On while a mode runs (`on`); setting it on again puts the hook first again (after AutoHotkey reloaded).
pub fn arm(on: bool, again: bool) {
    let was = ARMED.swap(on, Ordering::SeqCst);
    if on == was && !(on && again) {
        return;
    }
    let t = THREAD.load(Ordering::SeqCst);
    if t != 0 {
        unsafe { W::PostThreadMessageW(t, if on { MSG_ARM } else { MSG_DISARM }, 0, 0) };
    }
}

unsafe extern "system" fn proc(code: i32, wparam: F::WPARAM, lparam: F::LPARAM) -> F::LRESULT {
    if code >= 0 {
        let k = unsafe { &*(lparam as *const W::KBDLLHOOKSTRUCT) };
        let ours = k.flags & W::LLKHF_INJECTED != 0 && k.dwExtraInfo == win::OURS;
        if !ours && ARMED.load(Ordering::Relaxed) {
            let down = wparam as u32 == W::WM_KEYDOWN || wparam as u32 == W::WM_SYSKEYDOWN;
            if take(k.vkCode as u16, down) {
                return 1;
            }
        }
    }
    unsafe { W::CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

/// Whether the key event is taken (never reaches anything after this hook).
fn take(vk: u16, down: bool) -> bool {
    const ESC: u16 = 0x1B;
    const SPACE: u16 = 0x20;
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        match (vk, down) {
            (ESC, true) => {
                if !s.esc {
                    *s = Keys { esc: true, ..Keys::default() };
                }
                !s.passed
            }
            (ESC, false) => {
                if !s.esc {
                    return false;
                }
                let (used, passed) = (s.used, s.passed);
                s.esc = false;
                if passed {
                    return false;
                }
                if !used {
                    send_on(&[(ESC, false), (ESC, true)]);
                }
                true
            }
            (SPACE, true) if s.esc && !s.passed => {
                if !s.used {
                    s.used = true;
                    s.space = true;
                    win::post(UI.load(Ordering::SeqCst), controller::WM_CMD, 16, 0);
                }
                true
            }
            (SPACE, false) if s.space => {
                s.space = false;
                true
            }
            (_, true) if s.esc && !s.used && !s.passed => {
                // Another key with Esc held: not ours. Esc down first, then this key, as they came.
                s.passed = true;
                send_on(&[(ESC, false), (vk, false)]);
                true
            }
            _ => false,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reset() {
        STATE.with(|s| *s.borrow_mut() = Keys::default());
    }

    #[test]
    fn esc_space_is_taken_whole() {
        reset();
        assert!(take(0x1B, true));
        assert!(take(0x1B, true)); // auto-repeat
        assert!(take(0x20, true));
        assert!(take(0x20, true));
        assert!(take(0x20, false));
        assert!(take(0x1B, false));
        assert!(!take(0x41, true)); // later keys pass
    }

    #[test]
    fn esc_alone_and_other_keys_pass_on() {
        reset();
        assert!(take(0x1B, true));
        assert!(take(0x1B, false)); // sent on as down + up (MSG_SEND)
        assert!(take(0x1B, true));
        assert!(take(0x41, true)); // Esc + A: both sent on
        assert!(!take(0x41, false));
        assert!(!take(0x20, true)); // Space after another key: passes
        assert!(!take(0x20, false));
        assert!(!take(0x1B, false));
        assert!(!take(0x20, true)); // Space alone
    }
}
