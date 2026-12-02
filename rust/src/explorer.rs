//! File Explorer for the capture (as python\recodoo\explorer.py): the folder and the selected files of the ACTIVE tab
//! of a window.
//!
//! Windows 11 Explorer windows have tabs, each a shell window of its own in ShellWindows with the same top-level
//! HWND, so asking "the window's" selection gets the first tab's. The tab shown is the first "ShellTabWindowClass"
//! child of the window (the one on top of the Z-order); each tab's IShellBrowser (QueryService on its shell window)
//! answers GetWindow() with its own ShellTabWindowClass handle, which picks the right shell window (Lexikos' approach
//! for AutoHotkey; tested in Python 2026-11-27 with two tabs). The folder and the selection then come from the tab's
//! view (IFolderView2), as parsing names (a file's full path; "::{...}" for places like This PC).
//! Call from a thread that initialized COM.

use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, IDispatch, IServiceProvider};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::*;
use windows::core::Interface;

use crate::win;

const EXPLORER_CLASSES: [&str; 2] = ["CabinetWClass", "ExploreWClass"];

fn active_tab(top: isize) -> isize {
    let c = win::wide("ShellTabWindowClass");
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::FindWindowExW(win::h(top), std::ptr::null_mut(), c.as_ptr(), std::ptr::null())
            as isize
    }
}

fn browser(w: &IDispatch) -> Option<IShellBrowser> {
    let sp: IServiceProvider = w.cast().ok()?;
    unsafe {
        sp.QueryService::<IShellBrowser>(&SID_STopLevelBrowser)
            .or_else(|_| sp.QueryService::<IShellBrowser>(&IShellBrowser::IID))
            .ok()
    }
}

/// The ShellTabWindowClass handle of one shell window (an Explorer tab), 0 when it can't tell.
fn tab_window(w: &IDispatch) -> isize {
    browser(w).and_then(|b| unsafe { b.GetWindow() }.ok()).map(|h| h.0 as isize).unwrap_or(0)
}

/// The shell windows (tabs) of Explorer window `top`.
fn shell_windows(top: isize) -> Vec<IDispatch> {
    let mut out = Vec::new();
    unsafe {
        let Ok(sw) = CoCreateInstance::<_, IShellWindows>(&ShellWindows, None, CLSCTX_ALL) else { return out };
        let n = sw.Count().unwrap_or(0);
        for i in 0..n {
            let Ok(d) = sw.Item(&VARIANT::from(i)) else { continue };
            let Ok(wb) = d.cast::<IWebBrowser2>() else { continue };
            if wb.HWND().map(|h| h.0 as isize) == Ok(top) {
                out.push(d);
            }
        }
    }
    out
}

fn pwstr(p: windows::core::PWSTR) -> String {
    let s = unsafe { p.to_string() }.unwrap_or_default();
    unsafe { CoTaskMemFree(Some(p.0 as _)) };
    s
}

fn item_path(i: &IShellItem) -> Option<String> {
    unsafe { i.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) }.ok().map(pwstr)
}

/// {folder, selected: [paths], focused, tabs} of the active tab, None when it isn't an Explorer window.
pub fn selection(top: isize) -> Option<serde_json::Value> {
    if !EXPLORER_CLASSES.contains(&win::class_name(top).as_str()) {
        return None;
    }
    let tabs = shell_windows(top);
    let mut out = serde_json::json!({"folder": null, "selected": [], "focused": null, "tabs": tabs.len()});
    let tab = active_tab(top);
    let w = if tab != 0 { tabs.iter().find(|w| tab_window(w) == tab) } else { None };
    let w = match w {
        Some(w) => w,
        None if tabs.len() == 1 => &tabs[0],
        None => {
            out["error"] = "active tab not found".into();
            return Some(out);
        }
    };
    let res = (|| -> windows::core::Result<()> {
        unsafe {
            let b = browser(w).ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_NOINTERFACE))?;
            let view = b.QueryActiveShellView()?;
            let fv: IFolderView2 = view.cast()?;
            if let Ok(pf) = fv.GetFolder::<IPersistFolder2>() {
                if let Ok(pidl) = pf.GetCurFolder() {
                    if let Ok(name) = SHGetNameFromIDList(pidl, SIGDN_DESKTOPABSOLUTEPARSING) {
                        out["folder"] = pwstr(name).into();
                    }
                    CoTaskMemFree(Some(pidl as _));
                }
            }
            let mut selected = Vec::new();
            if let Ok(arr) = fv.Items::<IShellItemArray>(SVGIO_SELECTION) {
                let n = arr.GetCount().unwrap_or(0);
                for i in 0..n.min(200) {
                    if let Some(p) = arr.GetItemAt(i).ok().and_then(|it| item_path(&it)) {
                        selected.push(serde_json::Value::String(p));
                    }
                }
                if n > 200 {
                    out["more"] = (n - 200).into();
                }
            }
            out["selected"] = serde_json::Value::Array(selected);
            if let Ok(f) = fv.GetFocusedItem() {
                if f >= 0 {
                    if let Some(p) = fv.GetItem::<IShellItem>(f).ok().and_then(|it| item_path(&it)) {
                        out["focused"] = p.into();
                    }
                }
            }
            Ok(())
        }
    })();
    if let Err(e) = res {
        // e.g. Home, a search, a tab still loading
        out["error"] = e.message().chars().take(200).collect::<String>().into();
    }
    if out["folder"].is_null() {
        if let Ok(wb) = w.cast::<IWebBrowser2>() {
            let name = unsafe { wb.LocationURL() }.map(|s| s.to_string()).unwrap_or_default();
            let name = if name.is_empty() { unsafe { wb.LocationName() }.map(|s| s.to_string()).unwrap_or_default() } else { name };
            if !name.is_empty() {
                out["folder"] = name.into();
            }
        }
    }
    Some(out)
}
