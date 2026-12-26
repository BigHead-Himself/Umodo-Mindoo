//! UI Automation for the capture (as python\recodoo\uia.py): the element under a point, a browser's address bar.
//! Use from the one thread that made it (COM initialized there).

use std::collections::HashMap;

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::core::BSTR;

pub fn control_type(id: i32) -> String {
    const NAMES: [&str; 41] = [
        "Button", "Calendar", "CheckBox", "ComboBox", "Edit", "Hyperlink", "Image", "ListItem", "List", "Menu", "MenuBar",
        "MenuItem", "ProgressBar", "RadioButton", "ScrollBar", "Slider", "Spinner", "StatusBar", "Tab", "TabItem", "Text",
        "ToolBar", "ToolTip", "Tree", "TreeItem", "Custom", "Group", "Thumb", "DataGrid", "DataItem", "Document",
        "SplitButton", "Window", "Pane", "Header", "HeaderItem", "Table", "TitleBar", "Separator", "SemanticZoom", "AppBar",
    ];
    usize::try_from(id - 50000).ok().and_then(|i| NAMES.get(i)).map(|s| s.to_string()).unwrap_or_else(|| id.to_string())
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// name, type, class, id (when it has one), rect of an element.
fn describe(el: &IUIAutomationElement) -> serde_json::Map<String, serde_json::Value> {
    let mut out = serde_json::Map::new();
    unsafe {
        let _ = (|| -> windows::core::Result<()> {
            out.insert("name".into(), cut(&el.CurrentName()?.to_string(), 200).into());
            out.insert("type".into(), control_type(el.CurrentControlType()?.0).into());
            out.insert("class".into(), cut(&el.CurrentClassName()?.to_string(), 80).into());
            let aid = el.CurrentAutomationId()?.to_string();
            if !aid.is_empty() {
                out.insert("id".into(), cut(&aid, 80).into());
            }
            let r = el.CurrentBoundingRectangle()?;
            out.insert("rect".into(), serde_json::json!([r.left, r.top, r.right, r.bottom]));
            Ok(())
        })();
    }
    out
}

pub struct Uia {
    uia: IUIAutomation,
    address: HashMap<isize, IUIAutomationElement>,
}

impl Uia {
    pub fn new() -> Option<Uia> {
        let uia: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.ok()?;
        Some(Uia { uia, address: HashMap::new() })
    }

    /// What is under the point (a click): name, control type, class, automation id, bounds, and its parent's
    /// (a list's or a toolbar's) when the element has no name.
    pub fn element_at(&self, x: i32, y: i32) -> serde_json::Value {
        let el = match unsafe { self.uia.ElementFromPoint(POINT { x, y }) } {
            Ok(e) => e,
            Err(e) => return serde_json::json!({"error": cut(&e.message(), 120)}),
        };
        let mut d = describe(&el);
        if d.get("name").and_then(|n| n.as_str()).is_none_or(|n| n.is_empty()) {
            if let Ok(p) = unsafe { self.uia.ControlViewWalker().and_then(|w| w.GetParentElement(&el)) } {
                d.insert("parent".into(), serde_json::Value::Object(describe(&p)));
            }
        }
        serde_json::Value::Object(d)
    }

    fn value(el: &IUIAutomationElement) -> Option<String> {
        unsafe {
            let v = el.GetCurrentPropertyValue(UIA_ValueValuePropertyId).ok()?;
            if v.is_empty() {
                return None;
            }
            Some(BSTR::try_from(&v).map(|b| b.to_string()).unwrap_or_else(|_| v.to_string()))
        }
    }

    /// The text of a browser's address bar (Chrome, Edge, Brave, Opera, Vivaldi: the window's first Edit;
    /// Firefox: the urlbar), None when there is none. The element is kept per window.
    pub fn address_bar(&mut self, hwnd: isize, exe: &str) -> Option<String> {
        if let Some(el) = self.address.get(&hwnd) {
            match unsafe { el.GetCurrentPropertyValue(UIA_ValueValuePropertyId) } {
                Ok(_) => return Uia::value(el),
                Err(_) => {
                    self.address.remove(&hwnd);
                }
            }
        }
        unsafe {
            let root = self.uia.ElementFromHandle(HWND(hwnd as _)).ok()?;
            let edit = self.uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_EditControlTypeId.0)).ok()?;
            let cond = if exe.eq_ignore_ascii_case("firefox.exe") {
                let id = self.uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from("urlbar-input")).ok()?;
                self.uia.CreateAndCondition(&edit, &id).ok()?
            } else {
                edit
            };
            let el = root.FindFirst(TreeScope_Descendants, &cond).ok()?;
            let v = Uia::value(&el);
            self.address.insert(hwnd, el);
            v
        }
    }
}
