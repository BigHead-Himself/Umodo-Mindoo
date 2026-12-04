//! Tracking tooltips: the same control AutoHotkey's ToolTip uses (tooltips_class32 with common controls 6, from
//! the exe's manifest), click-through, in screen recordings or not as "Record Mindoo" says (recorded.rs). Create
//! and use them on the thread that runs the message loop.

use std::ptr::null_mut;

use windows_sys::Win32::Foundation as F;
use windows_sys::Win32::UI::Controls as C;
use windows_sys::Win32::UI::WindowsAndMessaging as W;

use crate::win;


pub struct Tooltip {
    hwnd: F::HWND,
    text: Vec<u16>,
    ti: Box<C::TTTOOLINFOW>,
    shown: String,
    pos: Option<(i32, i32)>,
}

impl Tooltip {
    pub fn new() -> Tooltip {
        let class = win::wide("tooltips_class32");
        let ex = W::WS_EX_TOPMOST | W::WS_EX_TOOLWINDOW | W::WS_EX_NOACTIVATE | W::WS_EX_TRANSPARENT | W::WS_EX_LAYERED;
        let hwnd = unsafe {
            W::CreateWindowExW(ex, class.as_ptr(), std::ptr::null(), W::WS_POPUP | C::TTS_ALWAYSTIP | C::TTS_NOPREFIX, 0, 0, 0, 0, null_mut(), null_mut(), null_mut(), std::ptr::null())
        };
        unsafe {
            W::SetLayeredWindowAttributes(hwnd, 0, 255, W::LWA_ALPHA);
        }
        // In or out of screen recordings as "Record Mindoo" says (recorded.rs).
        crate::recorded::register(hwnd as isize);
        let mut text = vec![0u16; 4096];
        text[0] = 0;
        let mut ti: Box<C::TTTOOLINFOW> = Box::new(unsafe { std::mem::zeroed() });
        ti.cbSize = std::mem::size_of::<C::TTTOOLINFOW>() as u32;
        ti.uFlags = C::TTF_TRACK | C::TTF_ABSOLUTE;
        ti.lpszText = text.as_mut_ptr();
        unsafe {
            W::SendMessageW(hwnd, C::TTM_ADDTOOLW, 0, &*ti as *const _ as isize);
            W::SendMessageW(hwnd, C::TTM_SETMAXTIPWIDTH, 0, 2000); // lines break at "\n" only
        }
        Tooltip { hwnd, text, ti, shown: String::new(), pos: None }
    }

    /// Shows `text` with its corner at (x, y), kept on the screen (left of / above the point when it would
    /// leave the work area; `near_cursor` false: just pushed back inside).
    pub fn show(&mut self, text: &str, x: i32, y: i32, near_cursor: bool) {
        if text != self.shown {
            let w: Vec<u16> = text.encode_utf16().take(4000).collect();
            self.text[..w.len()].copy_from_slice(&w);
            self.text[w.len()] = 0;
            self.ti.lpszText = self.text.as_mut_ptr();
            unsafe { W::SendMessageW(self.hwnd, C::TTM_UPDATETIPTEXTW, 0, &*self.ti as *const _ as isize) };
        }
        if self.shown.is_empty() {
            unsafe { W::SendMessageW(self.hwnd, C::TTM_TRACKACTIVATE, 1, &*self.ti as *const _ as isize) };
        }
        self.shown = text.to_string();
        let [l, t, r, b] = win::work_area(x, y, false);
        let [wl, wt, wr, wb] = win::window_rect(self.hwnd as isize);
        let (w, h) = (wr - wl, wb - wt);
        let (mut x, mut y) = (x, y);
        if x + w > r {
            x = l.max(if near_cursor { x - w - 36 } else { r - w });
        }
        if y + h > b {
            y = t.max(if near_cursor { y - h - 44 } else { b - h });
        }
        if self.pos != Some((x, y)) {
            let lp = ((y as isize & 0xFFFF) << 16) | (x as isize & 0xFFFF);
            unsafe { W::SendMessageW(self.hwnd, C::TTM_TRACKPOSITION, 0, lp) };
            self.pos = Some((x, y));
        }
        unsafe { W::SetWindowPos(self.hwnd, W::HWND_TOPMOST, 0, 0, 0, 0, W::SWP_NOMOVE | W::SWP_NOSIZE | W::SWP_NOACTIVATE) };
    }

    pub fn hide(&mut self) {
        if !self.shown.is_empty() {
            unsafe { W::SendMessageW(self.hwnd, C::TTM_TRACKACTIVATE, 0, &*self.ti as *const _ as isize) };
            self.shown.clear();
            self.pos = None;
        }
    }

    pub fn shown(&self) -> &str {
        &self.shown
    }
}
