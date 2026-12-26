//! The selection as context: before a mode starts, what is selected in the window in front is copied. If the
//! clipboard changes, its content becomes context for the AI; if it doesn't (nothing selected), nothing does.
//!
//! - Usually Ctrl+C, then up to `[selection] wait_ms` for the clipboard to change.
//! - Terminals (`[selection] terminals`): the selection is read through UI Automation instead and put on the
//!   clipboard by us. Ctrl+C there would reach the program when nothing is selected (in Claude Code it clears
//!   the prompt).
//! - Apps that copy the whole line when nothing is selected (`[selection] line_copy`: VS Code, Obsidian): one
//!   copied line ending in a line break counts as "nothing selected", and the clipboard is put back as it was.
//! - `[selection] skip`: not copied at all (Blender: Ctrl+C over a field copies its value).

use std::time::{Duration, Instant};

use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, IUIAutomationTextPattern, UIA_TextPatternId};

use crate::{config, util, win};

#[derive(Clone, Debug, Default)]
pub struct Context {
    pub text: String,
    pub files: Vec<String>,
    /// A copied picture as a DIB (CF_DIB: header + pixels).
    pub dib: Option<Vec<u8>>,
    /// The program it came from (exe).
    pub exe: String,
    pub title: String,
    /// How: "ctrl+c" or "uia".
    pub how: String,
}

impl Context {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.files.is_empty() && self.dib.is_none()
    }

    /// The context as text for a prompt (`image`: where the picture was saved, if it was).
    pub fn describe(&self, image: Option<&str>) -> String {
        let max = config::setting_num("selection/max-chars").max(500.0) as usize;
        let mut out = String::new();
        if !self.text.trim().is_empty() {
            let t: String = self.text.chars().take(max).collect();
            out.push_str(&t);
            if self.text.chars().count() > max {
                out.push_str(&format!("\n[... cut at {max} characters]"));
            }
        }
        if !self.files.is_empty() {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str("Files selected (copied):\n");
            for f in &self.files {
                out.push_str(&format!("- {f}\n"));
            }
        }
        if self.dib.is_some() {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            match image {
                Some(p) => out.push_str(&format!("A picture was copied: {p}")),
                None => out.push_str("A picture was copied (not available here)."),
            }
        }
        out
    }
}

fn listed(setting: &str, exe: &str) -> bool {
    config::setting_list(setting).iter().any(|x| x.eq_ignore_ascii_case(exe))
}

/// The text selected in the focused element, through UI Automation's TextPattern ("" when none).
pub fn uia_selection() -> String {
    unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED);
        let text = (|| -> windows::core::Result<String> {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let el = uia.GetFocusedElement()?;
            let tp: IUIAutomationTextPattern = el.GetCurrentPatternAs(UIA_TextPatternId)?;
            let ranges = tp.GetSelection()?;
            let mut out = String::new();
            for i in 0..ranges.Length()? {
                let r = ranges.GetElement(i)?;
                let t = r.GetText(-1)?.to_string();
                if !t.is_empty() {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(&t);
                }
            }
            Ok(out)
        })()
        .unwrap_or_default();
        if init.is_ok() {
            CoUninitialize();
        }
        text
    }
}

/// Copies the selection of the window `fg` (the one in front when the mode started). None: nothing selected,
/// or copying is off / skipped for that program. Blocks up to about half a second: run it on a thread of its own.
pub fn copy(fg: isize) -> Option<Context> {
    if !config::setting_on("selection/copy") || fg == 0 {
        return None;
    }
    let exe = win::window_exe(fg);
    let class = win::class_name(fg);
    let title = win::title(fg);
    if listed("selection/skip", &exe) {
        util::log(&format!("selection: not copied in {exe}"));
        return None;
    }
    if win::foreground() != fg {
        util::log("selection: another window came to the front, not copied");
        return None;
    }
    let t0 = Instant::now();
    let terminal = listed("selection/terminals", &exe) || class == "CASCADIA_HOSTING_WINDOW_CLASS" || class == "ConsoleWindowClass";
    if terminal {
        let text = uia_selection();
        if text.trim().is_empty() {
            util::log(&format!("selection: nothing selected in {exe} (UI Automation, {} ms)", t0.elapsed().as_millis()));
            return None;
        }
        win::set_clipboard(&text);
        util::log(&format!("selection: {} characters from {exe} (UI Automation, {} ms)", text.chars().count(), t0.elapsed().as_millis()));
        return Some(Context { text, exe, title, how: "uia".into(), ..Default::default() });
    }
    let line_copy = listed("selection/line-copy", &exe);
    let snap = if line_copy { win::clipboard_snapshot() } else { None };
    let seq0 = win::clipboard_sequence();
    win::send_ctrl_c();
    let wait = Duration::from_millis(config::setting_num("selection/wait-ms").clamp(100.0, 3000.0) as u64);
    while win::clipboard_sequence() == seq0 && t0.elapsed() < wait {
        std::thread::sleep(Duration::from_millis(10));
    }
    if win::clipboard_sequence() == seq0 {
        util::log(&format!("selection: nothing selected in {exe} (the clipboard didn't change in {} ms)", wait.as_millis()));
        return None;
    }
    std::thread::sleep(Duration::from_millis(40)); // the program may still be adding formats
    let text = win::clipboard_text().unwrap_or_default();
    let files = win::clipboard_files();
    let dib = if text.is_empty() && files.is_empty() { win::clipboard_dib() } else { None };
    if line_copy && files.is_empty() && (text.ends_with('\n')) && text.trim_end_matches(['\r', '\n']).lines().count() <= 1 {
        if let Some(s) = &snap {
            win::clipboard_restore(s);
        }
        util::log(&format!("selection: {exe} copied its current line (nothing selected): clipboard put back"));
        return None;
    }
    let c = Context { text, files, dib, exe: exe.clone(), title, how: "ctrl+c".into() };
    if c.is_empty() {
        util::log(&format!("selection: the clipboard changed in {exe} but holds nothing usable"));
        return None;
    }
    util::log(&format!(
        "selection: {} characters, {} files{} from {exe} ({} ms)",
        c.text.chars().count(),
        c.files.len(),
        if c.dib.is_some() { ", a picture" } else { "" },
        t0.elapsed().as_millis()
    ));
    Some(c)
}

/// A DIB (CF_DIB) as a PNG file.
pub fn save_dib_png(dib: &[u8], path: &std::path::Path) -> bool {
    // BITMAPINFOHEADER: size, width, height (negative: top-down), planes, bit count, compression...
    if dib.len() < 40 {
        return false;
    }
    let rd = |o: usize| i32::from_le_bytes([dib[o], dib[o + 1], dib[o + 2], dib[o + 3]]);
    let hsize = rd(0) as usize;
    let (w, h) = (rd(4), rd(8));
    let bits = u16::from_le_bytes([dib[14], dib[15]]);
    let compression = rd(16);
    let colors = rd(32) as usize;
    if w <= 0 || h == 0 || !(bits == 24 || bits == 32) {
        return false;
    }
    let mut off = hsize;
    if compression == 3 && hsize == 40 {
        off += 12; // BI_BITFIELDS masks after a plain header
    }
    off += colors * 4;
    let (wu, hu) = (w as usize, h.unsigned_abs() as usize);
    let stride = (wu * bits as usize / 8).div_ceil(4) * 4;
    if dib.len() < off + stride * hu {
        return false;
    }
    let mut rgba = vec![0u8; wu * hu * 4];
    for y in 0..hu {
        let src_row = if h > 0 { hu - 1 - y } else { y };
        let row = &dib[off + src_row * stride..];
        for x in 0..wu {
            let (b, g, r, a) = if bits == 32 {
                (row[x * 4], row[x * 4 + 1], row[x * 4 + 2], 255)
            } else {
                (row[x * 3], row[x * 3 + 1], row[x * 3 + 2], 255)
            };
            let o = (y * wu + x) * 4;
            rgba[o..o + 4].copy_from_slice(&[r, g, b, a]);
        }
    }
    let info = skia_safe::ImageInfo::new((w, hu as i32), skia_safe::ColorType::RGBA8888, skia_safe::AlphaType::Opaque, None);
    let Some(pixmap) = skia_safe::Pixmap::new(&info, &mut rgba, wu * 4) else { return false };
    let mut out = Vec::new();
    skia_safe::png_encoder::encode(&pixmap, &mut out, &skia_safe::png_encoder::Options::default()) && std::fs::write(path, out).is_ok()
}
