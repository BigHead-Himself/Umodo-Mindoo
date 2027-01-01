//! What is behind the pictures Drawdoo shows over the programs (a snip, CapsLock & D's picture of the screen), for the
//! capture (2026-12-25): a picture hides the programs from the user's eyes and from the video, not from Windows, so
//! their windows and what UI Automation says is in them are written while it is there (behind.tcore, `behind_thread` in
//! capture.rs; behind.md after the session).
//!
//! Only what the pictures cover, and only the part of each window that would show there without them. Never a password
//! field's content, and nothing of the programs in recodoo/no-keys-in but their titles.
//!
//! `mindoo capture --behind <left> <top> <right> <bottom> [out.json]`: the same look at a place on the screen now.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Accessibility::*;
use windows::core::Interface;
use windows_sys::Win32::Foundation as F;
use windows_sys::Win32::Graphics::Dwm;
use windows_sys::Win32::UI::WindowsAndMessaging as W;

use crate::{uia, util, win};

pub type Rect = [i32; 4];

/// The classes that are never "behind": Drawdoo's and Mindoo's own, Umodo's panels over the screen, tooltips.
const NOT: [&str; 6] = ["DrawdooLayer", "Drawdoo", "UmodoOver", "Mindoo_Menu", "Mindoo_MenuTip", "tooltips_class32"];
/// A look takes at most this long, a window at most that; and at most so many elements are visited and kept.
const LOOK: Duration = Duration::from_millis(4000);
const PER_WINDOW: Duration = Duration::from_millis(2500);
const VISITED: usize = 3000;
const KEPT: usize = 900;
const TEXT: usize = 6000;

fn cross(a: &Rect, b: &Rect) -> Option<Rect> {
    let r = [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])];
    (r[0] < r[2] && r[1] < r[3]).then_some(r)
}

pub fn holds(r: &Rect, x: i32, y: i32) -> bool {
    x >= r[0] && x < r[2] && y >= r[1] && y < r[3]
}

fn area(r: &Rect) -> i64 {
    (r[2] - r[0]).max(0) as i64 * (r[3] - r[1]).max(0) as i64
}

/// The parts of `from` not under `r`.
fn minus(from: &[Rect], r: &Rect) -> Vec<Rect> {
    let mut out = Vec::new();
    for a in from {
        let Some(c) = cross(a, r) else {
            out.push(*a);
            continue;
        };
        for p in [[a[0], a[1], a[2], c[1]], [a[0], c[3], a[2], a[3]], [a[0], c[1], c[0], c[3]], [c[2], c[1], a[2], c[3]]] {
            if p[0] < p[2] && p[1] < p[3] {
                out.push(p);
            }
        }
    }
    out
}

/// A window behind the pictures; `seen`: the parts of it that would show where they are.
#[derive(Clone, Debug, PartialEq)]
pub struct Win {
    pub hwnd: isize,
    pub title: String,
    pub exe: String,
    pub class: String,
    pub rect: Rect,
    pub seen: Vec<Rect>,
}

/// Which parts of each window (top first: rect, and whether it hides what is under it) would show in `covers`.
fn shown(covers: &[Rect], windows: &[(Rect, bool)]) -> Vec<Vec<Rect>> {
    let mut left: Vec<Rect> = Vec::new();
    for c in covers {
        // (covers over each other count once)
        let mut parts = vec![*c];
        for l in &left {
            parts = minus(&parts, l);
        }
        left.extend(parts);
    }
    windows
        .iter()
        .map(|(r, solid)| {
            let seen: Vec<Rect> = left.iter().filter_map(|l| cross(l, r)).collect();
            if *solid && !seen.is_empty() {
                left = minus(&left, r);
            }
            seen
        })
        .collect()
}

/// The windows behind the pictures at `covers`, top first.
pub fn windows(covers: &[Rect]) -> Vec<Win> {
    unsafe extern "system" fn cb(h: F::HWND, lp: F::LPARAM) -> windows_sys::core::BOOL {
        unsafe { &mut *(lp as *mut Vec<isize>) }.push(h as isize);
        1
    }
    let mut all: Vec<isize> = Vec::new();
    unsafe { W::EnumWindows(Some(cb), &mut all as *mut _ as F::LPARAM) };
    let mut out = Vec::new();
    for h in all {
        if unsafe { W::IsWindowVisible(win::h(h)) } == 0 || win::is_minimized(h) || attribute::<u32>(h, Dwm::DWMWA_CLOAKED as u32).unwrap_or(0) != 0 {
            continue;
        }
        let class = win::class_name(h);
        let ex = unsafe { W::GetWindowLongPtrW(win::h(h), W::GWL_EXSTYLE) } as u32;
        // Click-through windows (overlays) are nothing the user could mean.
        if NOT.contains(&class.as_str()) || class == "WorkerW" || ex & W::WS_EX_TRANSPARENT != 0 {
            continue;
        }
        // Its frame without the invisible borders Windows adds.
        let rect = attribute::<F::RECT>(h, Dwm::DWMWA_EXTENDED_FRAME_BOUNDS as u32).map(|r| [r.left, r.top, r.right, r.bottom]).unwrap_or_else(|| win::window_rect(h));
        if (rect[2] - rect[0]) < 8 || (rect[3] - rect[1]) < 8 || !covers.iter().any(|c| cross(c, &rect).is_some()) {
            continue;
        }
        out.push(Win { hwnd: h, title: util::cut(&win::title(h), 300), exe: win::window_exe(h), class, rect, seen: Vec::new() });
    }
    out.retain(|w| !["umodo-drawdoo.exe", "drawdoo.exe", "mindoo.exe"].contains(&w.exe.to_lowercase().as_str()));
    let seen = shown(covers, &out.iter().map(|w| (w.rect, true)).collect::<Vec<_>>());
    for (w, s) in out.iter_mut().zip(seen) {
        w.seen = s;
    }
    // A sliver of a window (its shadow's edge, a pixel row) is not something behind the picture.
    out.retain(|w| w.seen.iter().map(area).sum::<i64>() >= 200);
    out
}

fn attribute<T: Default>(h: isize, what: u32) -> Option<T> {
    let mut v = T::default();
    let r = unsafe { Dwm::DwmGetWindowAttribute(win::h(h), what, &mut v as *mut T as *mut _, std::mem::size_of::<T>() as u32) };
    (r == 0).then_some(v)
}

pub struct Looker {
    uia: IUIAutomation,
    cache: IUIAutomationCacheRequest,
    all: IUIAutomationCondition,
}

impl Looker {
    /// On the thread that will use it (COM initialized there).
    pub fn new() -> Option<Looker> {
        unsafe {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
            // A program that doesn't answer is left after a second, not after the twenty it would be.
            if let Ok(u2) = uia.cast::<IUIAutomation2>() {
                let _ = u2.SetConnectionTimeout(1000);
                let _ = u2.SetTransactionTimeout(1000);
            }
            let cache = uia.CreateCacheRequest().ok()?;
            for p in [
                UIA_NamePropertyId,
                UIA_ControlTypePropertyId,
                UIA_ClassNamePropertyId,
                UIA_AutomationIdPropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_IsOffscreenPropertyId,
                UIA_IsPasswordPropertyId,
                UIA_ValueValuePropertyId,
                UIA_ToggleToggleStatePropertyId,
                UIA_SelectionItemIsSelectedPropertyId,
            ] {
                cache.AddProperty(p).ok()?;
            }
            let all = uia.ControlViewCondition().ok()?;
            Some(Looker { uia, cache, all })
        }
    }

    /// Each window with the elements of it that would show where the pictures are, in reading order of its tree:
    /// type, name, value / text, id, rect, depth. `quiet`: programs of which only the title is said.
    pub fn look(&self, wins: &[Win], quiet: &[String]) -> Vec<Value> {
        let t0 = Instant::now();
        wins.iter()
            .map(|w| {
                let mut v = json!({"window": w.hwnd, "title": w.title, "app": w.exe, "class": w.class, "rect": w.rect, "seen": w.seen});
                if quiet.iter().any(|q| q.eq_ignore_ascii_case(&w.exe)) {
                    v["quiet"] = true.into();
                } else {
                    let (els, whole) = self.elements(w, (Instant::now() + PER_WINDOW).min(t0 + LOOK));
                    v["elements"] = els.into();
                    if !whole {
                        v["cut"] = true.into();
                    }
                }
                v
            })
            .collect()
    }

    fn elements(&self, w: &Win, end: Instant) -> (Vec<Value>, bool) {
        let mut out: Vec<Value> = Vec::new();
        let Ok(root) = (unsafe { self.uia.ElementFromHandleBuildCache(HWND(w.hwnd as _), &self.cache) }) else { return (out, false) };
        // (the element, its depth among those kept, the name of the one kept above it)
        let mut stack = vec![(root, 0usize, w.title.clone())];
        let mut visited = 0;
        while let Some((el, depth, above)) = stack.pop() {
            if visited >= VISITED || out.len() >= KEPT || Instant::now() >= end {
                return (out, false);
            }
            visited += 1;
            let r = unsafe { el.CachedBoundingRectangle() }.map(|r| [r.left, r.top, r.right, r.bottom]).unwrap_or_default();
            let there = area(&r) > 0;
            if visited > 1 {
                let off = unsafe { el.CachedIsOffscreen() }.is_ok_and(|b| b.as_bool());
                if off || (there && !w.seen.iter().any(|s| cross(s, &r).is_some())) {
                    continue;
                }
            }
            let children = children(unsafe { el.FindAllBuildCache(TreeScope_Children, &self.all, &self.cache) });
            let (mut depth, mut name_above) = (depth, above);
            if visited > 1 && there {
                if let Some(mut e) = said(&el, &name_above, children.is_empty()) {
                    e["depth"] = depth.into();
                    e["rect"] = json!(r);
                    if let Some(n) = e["name"].as_str() {
                        name_above = n.to_string();
                    }
                    out.push(e);
                    depth += 1;
                }
            }
            for c in children.into_iter().rev() {
                stack.push((c, depth, name_above.clone()));
            }
        }
        (out, true)
    }
}

fn children(found: windows::core::Result<IUIAutomationElementArray>) -> Vec<IUIAutomationElement> {
    let Ok(a) = found else { return Vec::new() };
    let n = unsafe { a.Length() }.unwrap_or(0);
    (0..n).filter_map(|i| unsafe { a.GetElement(i) }.ok()).collect()
}

/// What an element says: None when it says nothing of its own (a nameless pane, a label repeating the button it is on).
fn said(el: &IUIAutomationElement, above: &str, leaf: bool) -> Option<Value> {
    let text = |r: windows::core::Result<windows::core::BSTR>| r.map(|b| b.to_string()).unwrap_or_default();
    unsafe {
        let typ = uia::control_type(el.CachedControlType().ok()?.0);
        let class = text(el.CachedClassName());
        let name = util::cut(text(el.CachedName()).trim(), 300);
        let mut out = json!({"type": typ});
        if !name.is_empty() {
            if typ == "Text" && class != "TermControl" && above.contains(&name) {
                return None;
            }
            out["name"] = name.clone().into();
        }
        let secret = el.CachedIsPassword().is_ok_and(|b| b.as_bool());
        let mut value = String::new();
        if secret {
            out["password"] = true.into();
        } else {
            value = el.GetCachedPropertyValue(UIA_ValueValuePropertyId).ok().and_then(|v| windows::core::BSTR::try_from(&v).ok()).map(|b| b.to_string()).unwrap_or_default();
            // An editor's or a terminal's content: what of it shows, not the whole file.
            let writing = typ == "Edit" || class == "TermControl" || (typ == "Document" && leaf);
            if writing && (value.is_empty() || value.chars().count() > 400) {
                if let Some(t) = visible_text(el) {
                    out["text"] = t.into();
                    value.clear();
                }
            }
            if !value.is_empty() && value != name {
                out["value"] = util::cut(&value, 2000).into();
            }
        }
        if name.is_empty() && value.is_empty() && out.get("text").is_none() && !secret {
            return None;
        }
        let id = text(el.CachedAutomationId());
        if !id.is_empty() {
            out["id"] = util::cut(&id, 80).into();
        }
        if el.GetCachedPropertyValue(UIA_ToggleToggleStatePropertyId).ok().and_then(|v| i32::try_from(&v).ok()) == Some(1) {
            out["on"] = true.into();
        }
        if el.GetCachedPropertyValue(UIA_SelectionItemIsSelectedPropertyId).ok().and_then(|v| bool::try_from(&v).ok()) == Some(true) {
            out["selected"] = true.into();
        }
        Some(out)
    }
}

fn visible_text(el: &IUIAutomationElement) -> Option<String> {
    let mut out = String::new();
    unsafe {
        let p: IUIAutomationTextPattern = el.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
        let ranges = p.GetVisibleRanges().ok()?;
        for i in 0..ranges.Length().ok()? {
            let left = TEXT.saturating_sub(out.chars().count());
            if left == 0 {
                break;
            }
            out.push_str(&ranges.GetElement(i).ok()?.GetText(left as i32).ok()?.to_string());
        }
    }
    let lines: Vec<&str> = out.split(['\r', '\n']).map(|l| l.trim_end()).filter(|l| !l.is_empty()).collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// The topmost of the pictures at a point (`covers` are listed bottom first).
pub fn cover_at(covers: &[Value], x: i32, y: i32) -> Option<&Value> {
    covers.iter().rev().find(|c| serde_json::from_value::<Rect>(c["rect"].clone()).is_ok_and(|r| holds(&r, x, y)))
}

/// The window behind a point and the smallest element there, from the last look: {title, app, element}.
pub fn at(looked: &[Value], x: i32, y: i32) -> Option<Value> {
    let rect = |v: &Value| -> Rect {
        let mut r = [0; 4];
        for (i, n) in r.iter_mut().enumerate() {
            *n = v[i].as_i64().unwrap_or(0) as i32;
        }
        r
    };
    let w = looked.iter().find(|w| w["seen"].as_array().is_some_and(|s| s.iter().any(|r| holds(&rect(r), x, y))))?;
    let mut out = json!({"title": w["title"], "app": w["app"]});
    let mut best: Option<(i64, &Value)> = None;
    for e in w["elements"].as_array().into_iter().flatten() {
        let r = rect(&e["rect"]);
        if holds(&r, x, y) && best.is_none_or(|b| area(&r) <= b.0) {
            best = Some((area(&r), e));
        }
    }
    if let Some((_, e)) = best {
        out["element"] = e.clone();
    }
    Some(out)
}

// --- after the session (the processing) ----------------------------------------------------------------------------

fn text_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn cover_words(c: &Value) -> String {
    match text_of(&c["what"]) {
        "screen" => "the picture of the screen (CapsLock & D)".into(),
        "snip" => format!("the snip \"{}\"", text_of(&c["name"])),
        _ => format!("the picture \"{}\"", text_of(&c["name"])),
    }
}

fn place(r: &Value) -> String {
    format!("[{}]", r.as_array().map(|a| a.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(" ")).unwrap_or_default())
}

fn window_words(w: &Value) -> String {
    let title = if text_of(&w["title"]).is_empty() { "(no title)" } else { text_of(&w["title"]) };
    format!("\"{}\" ({})", util::cut(title, 100), text_of(&w["app"]))
}

fn is_shell(w: &Value) -> bool {
    ["Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Progman"].contains(&text_of(&w["class"]))
}

/// What a click on one of Drawdoo's pictures or sticky objects was on, from its "behind" record (Null: none).
pub fn click_words(r: &Value) -> String {
    if !r["cover"].is_object() {
        return "taken by Drawdoo (a corner of a snip, or a drawing pinned on the screen), not a click in a program".into();
    }
    let mut out = format!("on {} (Drawdoo's, not a click in a program)", cover_words(&r["cover"]));
    if r["app"].is_string() {
        let el = &r["element"];
        let what = if el.is_object() { format!("{} \"{}\" in ", text_of(&el["type"]), util::cut(text_of(&el["name"]), 100)).replace(" \"\"", "") } else { String::new() };
        out.push_str(&format!("; behind it there: {what}{}", window_words(r)));
    }
    out
}

/// An element as a line of behind.md (and its text, indented under it).
fn line(e: &Value) -> String {
    let ind = "  ".repeat(e["depth"].as_u64().unwrap_or(0).min(8) as usize);
    let mut s = format!("{ind}- {}", text_of(&e["type"]));
    if !text_of(&e["name"]).is_empty() {
        s.push_str(&format!(" \"{}\"", text_of(&e["name"]).replace(['\r', '\n'], " ")));
    }
    if !text_of(&e["value"]).is_empty() {
        s.push_str(&format!(" = \"{}\"", util::cut(&text_of(&e["value"]).replace(['\r', '\n'], "⏎"), 400)));
    }
    for (k, w) in [("on", "on"), ("selected", "selected"), ("password", "a password field")] {
        if util::truthy(&e[k]) {
            s.push_str(&format!(" ({w})"));
        }
    }
    s.push_str(&format!(" {}", place(&e["rect"])));
    for l in util::cut(text_of(&e["text"]), 3000).lines() {
        s.push_str(&format!("\n{ind}  | {l}"));
    }
    s
}

/// behind.md and the timeline's lines (session ms, text) from behind.tcore; `fmt`: a time as the timeline writes it.
pub fn report(stream: &[Value], fmt: &dyn Fn(f64) -> String) -> Option<(String, Vec<(f64, String)>)> {
    const LINES: usize = 400;
    const ALL: usize = 5000;
    if !stream.iter().any(|r| r["windows"].is_array()) {
        return None;
    }
    let mut md = vec![
        "# Behind the pictures".to_string(),
        String::new(),
        "While Drawdoo showed a picture over the programs (a snip, or CapsLock & D's picture of the whole screen), the video and \
         the frames show only the picture. This is what was behind it then: the windows, and what Windows (UI Automation) says \
         was in them there, each with its place on the screen [left top right bottom]. \"| \" lines are text that showed in an \
         editor or a terminal. The picture itself may show another moment than the programs behind it: what the user says \
         about what they see is about the picture (the frames)."
            .to_string(),
    ];
    let mut events = Vec::new();
    // Per window: when it was last written in full, and its lines.
    let mut known: std::collections::HashMap<String, (String, Vec<String>)> = std::collections::HashMap::new();
    let mut last: Option<(Value, Vec<String>)> = None;
    for r in stream {
        let t = r["t"].as_f64().unwrap_or(0.0);
        let covers = r["covers"].as_array().cloned().unwrap_or_default();
        if covers.is_empty() {
            if last.take().is_some() {
                events.push((t, "🔎 no picture covers the programs any more".to_string()));
                md.extend([String::new(), format!("## [{}] No picture covers the programs any more", fmt(t))]);
            }
            continue;
        }
        let over: Vec<String> = covers.iter().map(cover_words).collect();
        let empty = Vec::new();
        let wins = r["windows"].as_array().unwrap_or(&empty);
        let named: Vec<String> = wins.iter().filter(|w| !is_shell(w)).map(window_words).collect();
        let here = (r["covers"].clone(), wins.iter().map(|w| w["window"].to_string()).collect::<Vec<_>>());
        if last.as_ref() != Some(&here) {
            let what = if named.is_empty() { "no window".to_string() } else { named.join(", ") };
            events.push((t, format!("🔎 behind {}: {what} (behind.md)", over.join(" and "))));
        }
        last = Some(here);
        if md.len() > ALL {
            continue;
        }
        let places: Vec<String> = covers.iter().zip(&over).map(|(c, o)| format!("{o} {}", place(&c["rect"]))).collect();
        md.extend([String::new(), format!("## [{}] Behind {}", fmt(t), places.join(" and "))]);
        for w in wins {
            let key = w["window"].to_string();
            md.extend([String::new(), format!("### {} {}", window_words(w), place(&w["rect"]))]);
            if util::truthy(&w["quiet"]) {
                md.push("Not looked into (a program whose keys aren't recorded either).".into());
                continue;
            }
            if util::truthy(&w["same"]) {
                md.push(format!("As at [{}].", known.get(&key).map(|k| k.0.clone()).unwrap_or_default()));
                continue;
            }
            let lines: Vec<String> = w["elements"].as_array().unwrap_or(&empty).iter().map(line).collect();
            let old = known.insert(key, (fmt(t), lines.clone()));
            let new: Vec<&String> = match &old {
                Some((_, o)) => lines.iter().filter(|l| !o.contains(l)).collect(),
                None => lines.iter().collect(),
            };
            match &old {
                Some((at, _)) if new.len() * 2 < lines.len() => {
                    md.push(format!("As at [{at}], but for:"));
                    if new.is_empty() {
                        md.push("- (some of it gone)".into());
                    }
                    md.extend(new.iter().take(LINES).map(|l| l.to_string()));
                }
                _ => {
                    if lines.is_empty() {
                        md.push("(It says nothing of what is in it.)".into());
                    }
                    md.extend(lines.iter().take(LINES).cloned());
                    if lines.len() > LINES {
                        md.push(format!("- … {} more (behind.tcore)", lines.len() - LINES));
                    }
                }
            }
            if util::truthy(&w["cut"]) {
                md.push("(Not all of it: it was too much, or the program answered too slowly.)".into());
            }
        }
    }
    if md.len() > ALL {
        md.extend([String::new(), "(The rest is in behind.tcore.)".into()]);
    }
    Some((md.join("\n") + "\n", events))
}

/// `mindoo capture --behind <left> <top> <right> <bottom> [out.json]`.
pub fn probe(args: &[String]) -> i32 {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    let r: Vec<i32> = args.iter().take(4).filter_map(|a| a.parse().ok()).collect();
    let Ok(rect) = Rect::try_from(r) else { return 2 };
    win::dpi_aware();
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let Some(l) = Looker::new() else { return 1 };
    let t = Instant::now();
    let wins = windows(&[rect]);
    let listed = t.elapsed().as_millis() as u64;
    let looked = l.look(&wins, &crate::config::setting_list("recodoo/no-keys-in"));
    let v = json!({"list_ms": listed, "ms": t.elapsed().as_millis() as u64, "windows": looked});
    let text = serde_json::to_string_pretty(&v).unwrap_or_default();
    match args.get(4) {
        Some(p) => return (std::fs::write(p, text).is_err()) as i32,
        None => println!("{text}"),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_shows_behind_a_picture_only_where_no_other_window_is_over_it() {
        let covers = [[0, 0, 1000, 800], [900, 0, 1200, 100]];
        let wins = [([100, 100, 500, 500], true), ([0, 0, 1000, 800], true), ([0, 0, 2000, 1000], true)];
        let s = shown(&covers, &wins);
        let total = |v: &Vec<Rect>| v.iter().map(area).sum::<i64>();
        assert_eq!(total(&s[0]), 400 * 400);
        assert_eq!(total(&s[1]), 1000 * 800 - 400 * 400);
        assert_eq!(total(&s[2]), 200 * 100, "only beside the second one: {:?}", s[2]);
        assert!(!s[1].iter().any(|r| holds(r, 300, 300)));
    }

    #[test]
    fn a_point_finds_the_smallest_element_of_the_window_that_shows_there() {
        let looked = vec![
            json!({"title": "A", "app": "a.exe", "seen": [[0, 0, 100, 100]], "elements": [
                {"type": "Group", "name": "all", "rect": [0, 0, 100, 100]}, {"type": "Button", "name": "Save", "rect": [10, 10, 40, 30]}]}),
            json!({"title": "B", "app": "b.exe", "seen": [[100, 0, 300, 100]], "elements": []}),
        ];
        assert_eq!(at(&looked, 20, 20).unwrap()["element"]["name"], "Save");
        assert_eq!(at(&looked, 80, 80).unwrap()["element"]["name"], "all");
        assert_eq!(at(&looked, 150, 20).unwrap(), json!({"title": "B", "app": "b.exe"}));
        assert!(at(&looked, 500, 20).is_none());
        let covers = [json!({"what": "screen", "name": "picture-1", "rect": [0, 0, 100, 100]}), json!({"what": "snip", "name": "picture-2", "rect": [0, 0, 50, 50]})];
        assert_eq!(cover_at(&covers, 20, 20).unwrap()["name"], "picture-2");
        assert_eq!(cover_at(&covers, 80, 20).unwrap()["name"], "picture-1");
        let mut r = at(&looked, 20, 20).unwrap();
        r["cover"] = covers[1].clone();
        assert_eq!(click_words(&r), "on the snip \"picture-2\" (Drawdoo's, not a click in a program); behind it there: Button \"Save\" in \"A\" (a.exe)");
        assert_eq!(click_words(&Value::Null), "taken by Drawdoo (a corner of a snip, or a drawing pinned on the screen), not a click in a program");
    }

    #[test]
    fn the_report_says_each_window_once_in_full_and_then_what_changed() {
        let covers = json!([{"what": "snip", "name": "picture-3", "rect": [0, 0, 400, 300]}]);
        let el = |n: &str| json!({"type": "Button", "name": n, "depth": 0, "rect": [1, 2, 3, 4]});
        let win = |els: Vec<Value>| json!({"window": 5, "title": "Mail", "app": "mail.exe", "rect": [0, 0, 800, 600], "elements": els});
        let stream = vec![
            json!({"t": 1000.0, "covers": covers, "windows": [win(vec![el("Send"), el("Reply"), json!({"type": "Edit", "text": "Dear all\nHello", "depth": 1, "rect": [1, 2, 3, 4]})]),
                {"window": 6, "title": "", "app": "explorer.exe", "class": "Shell_TrayWnd", "rect": [0, 0, 1, 1], "elements": []}]}),
            json!({"t": 21000.0, "covers": covers, "windows": [win(vec![el("Send"), el("Reply"), el("Forward")]),
                {"window": 6, "title": "", "app": "explorer.exe", "class": "Shell_TrayWnd", "rect": [0, 0, 1, 1], "same": true}]}),
            json!({"t": 30000.0, "covers": []}),
        ];
        let (md, ev) = report(&stream, &|t| format!("{}s", t / 1000.0)).unwrap();
        assert_eq!(ev.len(), 2, "{ev:?}");
        assert_eq!(ev[0].1, "🔎 behind the snip \"picture-3\": \"Mail\" (mail.exe) (behind.md)");
        assert!(md.contains("  - Edit [1 2 3 4]\n    | Dear all\n    | Hello"), "{md}");
        assert!(md.contains("As at [1s], but for:\n- Button \"Forward\" [1 2 3 4]"), "{md}");
        assert_eq!(md.matches("Button \"Send\"").count(), 1);
        assert!(report(&[], &|t| t.to_string()).is_none());
    }
}
