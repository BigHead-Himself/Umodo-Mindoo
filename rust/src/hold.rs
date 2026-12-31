//! `mindoo hold <pid> <stop file> [max seconds]`: holds Space in a chat's console without a window or the
//! keyboard (voice mode's hold-to-talk), as the Python version did.
//!
//! Attaches to the console of the process `pid` (the claude of a chat) and writes a Space key event into its
//! input every 30 ms: voice mode starts after 5 events at most 120 ms apart and stops 200 ms after the last.
//! The events go into that console only, not through Windows' keyboard input. Ends when the stop file appears
//! (its text "cancel": Esc first, which drops the recording), when the console is gone (exit 5) or after max
//! seconds (exit 4), if there is such a number and it isn't 0.

use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation as F;
use windows_sys::Win32::Storage::FileSystem as FS;
use windows_sys::Win32::System::Console as C;

fn key(h: F::HANDLE, vk: u16, scan: u16, ch: u16) -> bool {
    let mut recs: [C::INPUT_RECORD; 2] = unsafe { std::mem::zeroed() };
    for (i, down) in [1, 0].into_iter().enumerate() {
        recs[i].EventType = C::KEY_EVENT as u16;
        recs[i].Event.KeyEvent = C::KEY_EVENT_RECORD {
            bKeyDown: down,
            wRepeatCount: 1,
            wVirtualKeyCode: vk,
            wVirtualScanCode: scan,
            uChar: C::KEY_EVENT_RECORD_0 { UnicodeChar: ch },
            dwControlKeyState: 0,
        };
    }
    let mut written = 0u32;
    unsafe { C::WriteConsoleInputW(h, recs.as_ptr(), 2, &mut written) != 0 && written == 2 }
}

pub fn main(args: &[String]) -> i32 {
    let pid: u32 = args.first().and_then(|a| a.parse().ok()).unwrap_or(0);
    let Some(stop) = args.get(1).map(std::path::PathBuf::from) else { return 1 };
    let max_s: f64 = args.get(2).and_then(|a| a.parse().ok()).filter(|s| *s > 0.0).unwrap_or(f64::INFINITY);
    unsafe {
        C::FreeConsole();
        if C::AttachConsole(pid) == 0 {
            return 2;
        }
    }
    let name = crate::win::wide("CONIN$");
    let h = unsafe {
        FS::CreateFileW(name.as_ptr(), F::GENERIC_READ | F::GENERIC_WRITE, FS::FILE_SHARE_READ | FS::FILE_SHARE_WRITE, std::ptr::null(), FS::OPEN_EXISTING, 0, std::ptr::null_mut())
    };
    if h.is_null() || h == F::INVALID_HANDLE_VALUE {
        return 3;
    }
    unsafe { windows_sys::Win32::Media::timeBeginPeriod(1) };
    let t0 = Instant::now();
    let mut code = 0;
    loop {
        if stop.exists() {
            let how = std::fs::read_to_string(&stop).unwrap_or_default();
            if how.contains("cancel") {
                key(h, 0x1B, 0x01, 0x1B);
            }
            break;
        }
        if t0.elapsed().as_secs_f64() > max_s {
            code = 4;
            break;
        }
        if !key(h, 0x20, 0x39, b' ' as u16) {
            code = 5; // the chat is gone
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    unsafe {
        windows_sys::Win32::Media::timeEndPeriod(1);
        F::CloseHandle(h);
        C::FreeConsole();
    }
    code
}
