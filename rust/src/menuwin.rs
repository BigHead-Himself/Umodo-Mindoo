//! The menu's window: a layered window that never takes the focus (except while the name is typed), always on
//! top, kept out of screen recordings; the full menu or the reduced widget, the hover tips, and what the pointer
//! and keys do there. Runs on the UI thread; window procedures only queue events (see `ui`).

use std::collections::VecDeque;
use std::ptr::{null, null_mut};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation as F;
use windows_sys::Win32::Graphics::Gdi as G;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse as K;
use windows_sys::Win32::UI::WindowsAndMessaging as W;

use crate::handover::{self, Waiting};
use crate::menu::{self, Hit, Kind, ListItem, PairView, Phase, Picture, RecItem, Slot, Steps, View, WaitItem};
use crate::meter::Meter;
use crate::modes::{self, Choice, Mode};
use crate::shared::{Action, MenuCmd, SharedRef};
use crate::targets::{self, Target};
use crate::triage;
use crate::ui::{Ev, push};
use crate::{config, drawdoo, files, github, recorded, util, win};

/// What a row of the recording pop-up switches: Mindoo's widgets in recordings, or one of Drawdoo's options (its
/// bit in `drawdoo::OPTIONS`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RecAct {
    Mindoo,
    Drawdoo(usize),
}

/// The recording pop-up's rows as things are now (Mindoo's setting, Drawdoo's answer to command 30), and what each
/// switches; the same settings, in the same nesting, as Drawdoo's F6 menu.
fn rec_rows() -> (Vec<RecItem>, Vec<Option<RecAct>>) {
    rec_rows_for(recorded::recorded(), drawdoo::options(0, 0))
}

/// The rows for these answers (`dd` None: Drawdoo isn't running); `mindoo shot` draws them too.
pub fn rec_rows_for(mindoo: bool, dd: Option<u32>) -> (Vec<RecItem>, Vec<Option<RecAct>>) {
    let mut items = Vec::new();
    let mut acts = Vec::new();
    let mut row = |it: RecItem, act: Option<RecAct>| {
        items.push(it);
        acts.push(act);
    };
    row(RecItem { label: "Record Mindoo".into(), on: mindoo, enabled: true, ..Default::default() }, Some(RecAct::Mindoo));
    let b = dd.unwrap_or(0);
    let bit = |n: usize| b & (1 << n) != 0;
    let running = dd.is_some();
    row(
        RecItem { label: "Record Drawdoo".into(), on: bit(0), enabled: running, note: if running { String::new() } else { "not running".into() }, ..Default::default() },
        Some(RecAct::Drawdoo(0)),
    );
    let sub = running && bit(0);
    let head = |label: &str| RecItem { label: label.into(), level: 1, header: true, enabled: sub, ..Default::default() };
    let item = |label: &str, n: usize| RecItem { label: label.into(), level: 2, on: bit(n), enabled: sub, ..Default::default() };
    row(head("Recorded from Drawdoo"), None);
    row(item("Objects", 1), Some(RecAct::Drawdoo(1)));
    row(item("Widgets", 2), Some(RecAct::Drawdoo(2)));
    row(item("Magnifier", 3), Some(RecAct::Drawdoo(3)));
    row(head("Drawdoo magnifier shows"), None);
    // Recorded things are in the screen the magnifier copies: always in it; Mindoo's widgets as recorded.
    let forced = |n: usize, label: &str, by: bool| {
        if sub && by {
            RecItem { label: label.into(), level: 2, on: true, enabled: false, note: "recorded".into(), ..Default::default() }
        } else {
            item(label, n)
        }
    };
    row(forced(4, "Objects", bit(1)), Some(RecAct::Drawdoo(4)));
    row(forced(5, "Widgets", bit(2)), Some(RecAct::Drawdoo(5)));
    row(
        RecItem { label: "Mindoo widgets".into(), level: 2, on: mindoo, enabled: false, note: if mindoo { "recorded".into() } else { "not recorded".into() }, ..Default::default() },
        None,
    );
    // Mindoo's windows aren't Drawdoo's: "Record Drawdoo" doesn't matter for them.
    row(RecItem { enabled: running, ..head("Snipped by Drawdoo") }, None);
    row(item("Objects", 7), Some(RecAct::Drawdoo(7)));
    row(item("Widgets", 8), Some(RecAct::Drawdoo(8)));
    row(item("Magnifier", 9), Some(RecAct::Drawdoo(9)));
    row(RecItem { enabled: running, ..item("Mindoo widgets", 10) }, Some(RecAct::Drawdoo(10)));
    (items, acts)
}

/// A row's tooltip.
fn rec_tip(act: Option<RecAct>, it: &RecItem) -> String {
    let now = "\nA switch takes effect at once, also in the middle of a recording\n(what was recorded stays as it was)";
    match act {
        Some(RecAct::Mindoo) => format!(
            "Record Mindoo: {}\nMindoo's widgets (this menu, the widget, its tooltips) in screen\nrecordings: Mindoo's own and every other program's{now}",
            if it.on { "on" } else { "off" }
        ),
        Some(RecAct::Drawdoo(0)) if !it.enabled => "Record Drawdoo: Drawdoo isn't running".into(),
        Some(RecAct::Drawdoo(0)) => format!("Record Drawdoo: {}\nDrawdoo in screen recordings, its magnifier and its snips;\noff: in none of them (all that is Drawdoo's under it greyed){now}", if it.on { "on" } else { "off" }),
        Some(RecAct::Drawdoo(1)) => format!("Drawdoo's drawing in screen recordings{now}"),
        Some(RecAct::Drawdoo(2)) => format!("Drawdoo's widgets in screen recordings: points, handles, menus,\nnames, comments, parenting lines, its tips bar (as shown){now}"),
        Some(RecAct::Drawdoo(3)) => format!("Drawdoo's magnifier (F1) in screen recordings: recorded,\nit sits beside the pointer rather than on it{now}"),
        Some(RecAct::Drawdoo(4)) | Some(RecAct::Drawdoo(5)) if !it.note.is_empty() => {
            "Recorded, so in the screen the magnifier copies: always shown".into()
        }
        Some(RecAct::Drawdoo(4)) => "Drawdoo's drawing in its magnifier".into(),
        Some(RecAct::Drawdoo(5)) => "Drawdoo's widgets in its magnifier".into(),
        Some(RecAct::Drawdoo(7)) => "Drawdoo's drawing in its snips (LWin+Rmouse)".into(),
        Some(RecAct::Drawdoo(8)) => "Drawdoo's widgets in its snips".into(),
        Some(RecAct::Drawdoo(9)) => "Drawdoo's magnifier in its snips (when on, over the snip)".into(),
        Some(RecAct::Drawdoo(10)) => "Mindoo's widgets in Drawdoo's snips\n(they step into or out of the screen copy for that instant)".into(),
        _ if it.label == "Mindoo widgets" => "Mindoo's widgets in Drawdoo's magnifier: as Record Mindoo says\n(the magnifier copies the screen as recordings see it)".into(),
        _ => String::new(),
    }
}

pub const MENU_CLASS: &str = "Mindoo_Menu";
const TIP_CLASS: &str = "Mindoo_MenuTip";
const WM_MOUSELEAVE: u32 = 0x02A3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Hidden,
    Full,
    Reduced,
}

/// A mouse event on the menu window (client coordinates = picture coordinates).
#[derive(Clone, Copy, Debug)]
pub enum Mouse {
    Move(i32, i32),
    Down(i32, i32, bool),
    Up(i32, i32, bool),
    Wheel(i32, i32, i32),
    Leave,
}

pub unsafe extern "system" fn menu_proc(hwnd: F::HWND, msg: u32, wparam: F::WPARAM, lparam: F::LPARAM) -> F::LRESULT {
    let pt = || ((lparam & 0xFFFF) as i16 as i32, ((lparam >> 16) & 0xFFFF) as i16 as i32);
    match msg {
        W::WM_SETCURSOR if (lparam & 0xFFFF) as u32 == W::HTCLIENT && GRIP_HOVER.with(|g| g.get()) => {
            // Over the bar on top: the four-way arrow (it moves the menu).
            unsafe { W::SetCursor(W::LoadCursorW(null_mut(), W::IDC_SIZEALL)) };
            return 1;
        }
        W::WM_MOUSEACTIVATE => {
            let editing = EDITING.with(|e| e.get());
            return if editing { W::MA_ACTIVATE as F::LRESULT } else { W::MA_NOACTIVATE as F::LRESULT };
        }
        W::WM_MOUSEMOVE => push(Ev::Mouse(Mouse::Move(pt().0, pt().1))),
        W::WM_LBUTTONDOWN | W::WM_LBUTTONDBLCLK => push(Ev::Mouse(Mouse::Down(pt().0, pt().1, false))),
        W::WM_LBUTTONUP => push(Ev::Mouse(Mouse::Up(pt().0, pt().1, false))),
        W::WM_RBUTTONDOWN | W::WM_RBUTTONDBLCLK => push(Ev::Mouse(Mouse::Down(pt().0, pt().1, true))),
        W::WM_RBUTTONUP => push(Ev::Mouse(Mouse::Up(pt().0, pt().1, true))),
        W::WM_MOUSEWHEEL => {
            let (sx, sy) = pt();
            let mut p = F::POINT { x: sx, y: sy };
            unsafe { G::ScreenToClient(hwnd, &mut p) };
            push(Ev::Mouse(Mouse::Wheel(p.x, p.y, ((wparam >> 16) & 0xFFFF) as i16 as i32)));
            return 0;
        }
        WM_MOUSELEAVE => push(Ev::Mouse(Mouse::Leave)),
        W::WM_CHAR => push(Ev::Char(wparam as u32)),
        W::WM_KEYDOWN => push(Ev::Key(wparam as u32)),
        W::WM_KILLFOCUS => push(Ev::FocusLost),
        W::WM_CAPTURECHANGED => push(Ev::CaptureLost),
        _ => return unsafe { W::DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    0
}

pub unsafe extern "system" fn tip_proc(hwnd: F::HWND, msg: u32, wparam: F::WPARAM, lparam: F::LPARAM) -> F::LRESULT {
    if msg == W::WM_MOUSEACTIVATE {
        return W::MA_NOACTIVATE as F::LRESULT;
    }
    unsafe { W::DefWindowProcW(hwnd, msg, wparam, lparam) }
}

thread_local! {
    static EDITING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The pointer is over the bar on top (WM_SETCURSOR shows the move cursor).
    static GRIP_HOVER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn register(class: &str, proc_: W::WNDPROC) {
    let name = win::wide(class);
    let wc = W::WNDCLASSEXW {
        cbSize: std::mem::size_of::<W::WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: proc_,
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: unsafe { GetModuleHandleW(null()) },
        hIcon: null_mut(),
        hCursor: unsafe { W::LoadCursorW(null_mut(), W::IDC_ARROW) },
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: name.as_ptr(),
        hIconSm: null_mut(),
    };
    unsafe { W::RegisterClassExW(&wc) };
}

fn layered(class: &str, click_through: bool) -> F::HWND {
    let c = win::wide(class);
    let t = win::wide("Mindoo");
    let mut ex = W::WS_EX_LAYERED | W::WS_EX_NOACTIVATE | W::WS_EX_TOPMOST | W::WS_EX_TOOLWINDOW;
    if click_through {
        ex |= W::WS_EX_TRANSPARENT;
    }
    let hwnd = unsafe { W::CreateWindowExW(ex, c.as_ptr(), t.as_ptr(), W::WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), GetModuleHandleW(null()), null()) };
    // In or out of screen recordings as "Record Mindoo" says (recorded.rs; out by default, in for a test instance,
    // whose screenshots check the menu).
    crate::recorded::register(hwnd as isize);
    hwnd
}

/// Shows a picture with its top left corner at `at` (screen pixels).
fn show(hwnd: F::HWND, pic: &Picture, at: (i32, i32)) {
    unsafe {
        let screen = G::GetDC(null_mut());
        let mem = G::CreateCompatibleDC(screen);
        let mut info: G::BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<G::BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = pic.width;
        info.bmiHeader.biHeight = -pic.height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = G::BI_RGB;
        let mut bits: *mut core::ffi::c_void = null_mut();
        let dib = G::CreateDIBSection(mem, &info, G::DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if !dib.is_null() && !bits.is_null() {
            std::ptr::copy_nonoverlapping(pic.pixels.as_ptr(), bits as *mut u8, pic.pixels.len());
            let old = G::SelectObject(mem, dib);
            let blend = G::BLENDFUNCTION { BlendOp: G::AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: G::AC_SRC_ALPHA as u8 };
            let dst = F::POINT { x: at.0, y: at.1 };
            let size = F::SIZE { cx: pic.width, cy: pic.height };
            let src = F::POINT { x: 0, y: 0 };
            W::UpdateLayeredWindow(hwnd, screen, &dst, &size, mem, &src, 0, &blend, W::ULW_ALPHA);
            G::SelectObject(mem, old);
            G::DeleteObject(dib);
        }
        G::DeleteDC(mem);
        G::ReleaseDC(null_mut(), screen);
        if W::IsWindowVisible(hwnd) == 0 {
            W::SetWindowPos(hwnd, W::HWND_TOPMOST, 0, 0, 0, 0, W::SWP_NOMOVE | W::SWP_NOSIZE | W::SWP_NOACTIVATE | W::SWP_SHOWWINDOW);
        }
    }
}

fn hide(hwnd: F::HWND) {
    unsafe { W::ShowWindow(hwnd, W::SW_HIDE) };
}

struct Drag {
    hit: Hit,
    start: (i32, i32),
    win: (i32, i32),
    moved: bool,
    right: bool,
}

/// recodoo: a project/branch pair as chosen: the project's place in modes::projects() (0 = AUTO), and the branch ("" =
/// AUTO, "+new", "<owner/name>:<branch>").
#[derive(Clone, Debug, Default, PartialEq)]
struct Pair {
    project: usize,
    branch: String,
}

impl Pair {
    /// "" = AUTO.
    fn project_name(&self) -> String {
        if self.project == 0 { String::new() } else { modes::projects().get(self.project).cloned().unwrap_or_default() }
    }
}

fn kind_of(project: &str) -> Kind {
    match project {
        "" | "AUTO" => Kind::Auto,
        p if github::has_repo(p) => Kind::Repo,
        _ => Kind::NoRepo,
    }
}

/// The project list: AUTO and the settings' projects, each with its icon.
pub fn project_items() -> Vec<ListItem> {
    modes::projects().into_iter().map(|p| ListItem { kind: Some(kind_of(&p)), label: p, ..Default::default() }).collect()
}

pub struct MenuWin {
    hwnd: F::HWND,
    tip_hwnd: F::HWND,
    tx: Sender<Action>,
    shared: SharedRef,
    pub form: Form,
    pic: Picture,
    pos: (i32, i32),
    widget_pos: Option<(i32, i32)>,
    /// The mode chosen in the top row.
    mode: Mode,
    /// The writer's (tidydoo, markodoo) or AI2's (recodoo) model and effort, per mode.
    model: [usize; 3],
    effort: [usize; 3],
    /// recodoo's AI1, and the Dual Stage button (kept in state\menu.json; off: SOLO AI, with AI2's sliders).
    ai1_model: usize,
    ai1_effort: usize,
    dual: bool,
    /// recodoo's AI2 at once button (state\menu.json).
    ai2: bool,
    /// recodoo's Issues button and the settings for issues under it (state\menu.json).
    issues: bool,
    screenshots: bool,
    file_only: bool,
    review: bool,
    /// How important the issues are (its place in `triage::PRIORITIES`): one recodoo's, as its name is, so the next one doesn't
    /// become urgent by accident. Whether its list is open.
    priority: usize,
    priority_open: bool,
    priority_hover: Option<usize>,
    /// "Selected projects are suggestions.": set in Umodo's settings, not in this menu (state\menu.json).
    suggestions: bool,
    /// recodoo's project/branch pairs, never none (one recodoo's, as the name is); the pair whose list is open.
    pairs: Vec<Pair>,
    branch_open: Option<usize>,
    branch_hover: Option<usize>,
    name: String,
    name_before: String,
    editing: bool,
    caret: usize,
    prev_fg: isize,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    drag: Option<Drag>,
    slider: Option<Hit>,
    /// What the wheel turned last, and where the pointer was: it goes on turning that while the pointer rests there,
    /// also when the menu moved under it (a Branch box came, and the menu had to stay inside the screen).
    wheel_on: Option<(Hit, (i32, i32))>,
    tracking: bool,
    cancel_armed: Option<Instant>,
    project_open: Option<usize>,
    project_hover: Option<usize>,
    /// The recodoos that wait for AI2, as they are drawn; their list is open, and how far it is scrolled.
    waiting: Vec<Waiting>,
    wait_open: bool,
    wait_scroll: usize,
    /// recodoo's recording pop-up (the last button of the second row), the row under the pointer, and its rows
    /// as last asked (Drawdoo is asked again every 400 ms while it is open).
    rec_open: bool,
    rec_hover: Option<usize>,
    rec_rows: std::cell::RefCell<(Option<Instant>, Vec<RecItem>, Vec<Option<RecAct>>)>,
    levels: VecDeque<f32>,
    meter: Meter,
    tip_for: Option<(Hit, Instant)>,
    tip_shown: Option<Hit>,
    by_key: bool,
    dirty: bool,
    last_sig: String,
    blink_t0: Instant,
}

/// What each recodoo starts with.
fn usual_priority() -> usize {
    triage::rank(Some(triage::usual()))
}

fn state_file() -> std::path::PathBuf {
    config::state().join("menu.json")
}

impl MenuWin {
    pub fn new(tx: Sender<Action>, shared: SharedRef) -> MenuWin {
        register(MENU_CLASS, Some(menu_proc));
        register(TIP_CLASS, Some(tip_proc));
        let hwnd = layered(MENU_CLASS, false);
        let tip_hwnd = layered(TIP_CLASS, true);
        let saved = serde_json::Value::from(files::settings(&state_file()).unwrap_or_default());
        let widget_pos = saved["widget"].as_array().and_then(|a| Some((a.first()?.as_i64()? as i32, a.get(1)?.as_i64()? as i32)));
        let mode = match saved["mode"].as_str() {
            Some("markodoo") => Mode::Marko,
            Some("recodoo") => Mode::Reco,
            _ => Mode::Tidy,
        };
        let dual = saved["dual"].as_bool().unwrap_or_else(modes::dual_default);
        let ai2 = saved["ai2"].as_bool().unwrap_or_else(modes::ai2_default);
        let issues = saved["issues"].as_bool().unwrap_or_else(modes::issues_default);
        let screenshots = saved["screenshots"].as_bool().unwrap_or_else(modes::screenshots_default);
        let file_only = saved["file-only"].as_bool().unwrap_or_else(modes::file_only_default);
        let review = saved["manual-review"].as_bool().unwrap_or_else(modes::review_default);
        let suggestions = saved["suggestions"].as_bool().unwrap_or_else(modes::suggestions_default);
        let mut m = MenuWin {
            hwnd,
            tip_hwnd,
            tx,
            shared,
            form: Form::Hidden,
            pic: Picture::default(),
            pos: (0, 0),
            widget_pos,
            mode,
            model: [0; 3],
            effort: [0; 3],
            ai1_model: 0,
            ai1_effort: 0,
            dual,
            ai2,
            issues,
            screenshots,
            file_only,
            review,
            priority: usual_priority(),
            priority_open: false,
            priority_hover: None,
            suggestions,
            pairs: vec![Pair::default()],
            branch_open: None,
            branch_hover: None,
            name: String::new(),
            name_before: String::new(),
            editing: false,
            caret: 0,
            prev_fg: 0,
            hover: None,
            pressed: None,
            drag: None,
            slider: None,
            wheel_on: None,
            tracking: false,
            cancel_armed: None,
            project_open: None,
            project_hover: None,
            waiting: Vec::new(),
            wait_open: false,
            wait_scroll: 0,
            rec_open: false,
            rec_hover: None,
            rec_rows: std::cell::RefCell::new((None, Vec::new(), Vec::new())),
            levels: VecDeque::new(),
            meter: Meter::new(),
            tip_for: None,
            tip_shown: None,
            by_key: false,
            dirty: true,
            last_sig: String::new(),
            blink_t0: Instant::now(),
        };
        for md in [Mode::Tidy, Mode::Marko, Mode::Reco] {
            m.model[md.index()] = m.steps_model(md).default;
            m.effort[md.index()] = m.steps_effort(md).default;
        }
        m.ai1_model = m.steps(Slot::Ai1, true).default;
        m.ai1_effort = m.steps(Slot::Ai1, false).default;
        m.publish();
        handover::refresh(Duration::ZERO);
        m
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd as isize
    }

    fn steps_model(&self, md: Mode) -> Steps {
        let (labels, default) = modes::steps("menu/models", &md.default_model());
        let pos = self.model[md.index()].min(labels.len() - 1);
        Steps { labels, pos, default }
    }

    fn steps_effort(&self, md: Mode) -> Steps {
        let (labels, default) = modes::steps("menu/efforts", &md.default_effort());
        let pos = self.effort[md.index()].min(labels.len() - 1);
        Steps { labels, pos, default }
    }

    /// A slider's steps: `slot` Main = the mode's own (the writer's, or recodoo's AI2), Ai1 = recodoo's AI1;
    /// `model`: the model slider, else the effort one.
    fn steps(&self, slot: Slot, model: bool) -> Steps {
        match slot {
            Slot::Main => self.steps_for(self.current_mode(), slot, model),
            Slot::Ai1 => self.steps_for(Mode::Reco, slot, model),
        }
    }

    /// The same for a given mode (no lock taken: for code that holds the shared state).
    fn steps_for(&self, md: Mode, slot: Slot, model: bool) -> Steps {
        match (slot, model) {
            (Slot::Main, true) => self.steps_model(md),
            (Slot::Main, false) => self.steps_effort(md),
            (Slot::Ai1, true) => {
                let (labels, default) = modes::steps("menu/models", &modes::ai1_default_model());
                Steps { pos: self.ai1_model.min(labels.len() - 1), labels, default }
            }
            (Slot::Ai1, false) => {
                let (labels, default) = modes::steps("menu/efforts", &modes::ai1_default_effort());
                Steps { pos: self.ai1_effort.min(labels.len() - 1), labels, default }
            }
        }
    }

    /// Sets a slider's position (kept within its steps).
    fn set_pos(&mut self, slot: Slot, model: bool, pos: usize) {
        let n = self.steps(slot, model).labels.len();
        let pos = pos.min(n.saturating_sub(1));
        let i = self.current_mode().index();
        let target = match (slot, model) {
            (Slot::Main, true) => &mut self.model[i],
            (Slot::Main, false) => &mut self.effort[i],
            (Slot::Ai1, true) => &mut self.ai1_model,
            (Slot::Ai1, false) => &mut self.ai1_effort,
        };
        if *target != pos {
            *target = pos;
            self.publish();
        }
    }

    /// The Branch list of a pair's project (read in the background; github::menu_items).
    fn branch_items(&self, pair: usize) -> Vec<github::BranchItem> {
        github::menu_items(&self.pairs.get(pair).map(|p| p.project_name()).unwrap_or_default())
    }

    /// The Issues button can be on: a pair's project has a repository that files issues.
    fn issues_available(&self) -> bool {
        self.pairs.iter().any(|p| github::issues_available(&p.project_name()))
    }

    /// The pairs' projects in words (for the Issues button's messages).
    fn projects_said(&self) -> String {
        let v: Vec<String> = self.pairs.iter().map(|p| p.project_name()).filter(|p| !p.is_empty()).collect();
        if v.is_empty() { "no project".into() } else { v.join(", ") }
    }

    /// Another pair fits: under the most there can be, and the menu still inside the screen (with every pair's Branch
    /// box, which a project with a repository brings).
    fn can_add(&self, scale: f32) -> bool {
        let [_, t, _, b] = win::work_area(self.pos.0 + 20, self.pos.1 + 20, false);
        self.pairs.len() < targets::MAX && menu::panel_h(true, self.dual && !self.only_files(), self.filing(), &vec![true; self.pairs.len() + 1], !self.waiting.is_empty()) * scale + 8.0 <= (b - t) as f32
    }

    /// The panel's top, kept inside a screen's `t`..`b` with room below for the Branch boxes not shown yet, so that the
    /// menu stays where it is when one comes.
    fn top_inside(&self, v: &View, py: i32, ph: i32, t: i32, b: i32) -> i32 {
        let most = (menu::panel_h(v.reco_rows(), v.two(), v.filing(), &vec![true; v.pairs.len()], !v.waiting.is_empty()) * v.scale).ceil() as i32;
        py.min(b - ph.max(most) - 4).max(t + 4)
    }

    /// A pair's project set (its branch, one of the old project's, back to AUTO; no Branch list without a repository).
    fn set_project(&mut self, pair: usize, project: usize) {
        let Some(p) = self.pairs.get_mut(pair) else { return };
        if p.project != project {
            *p = Pair { project, branch: String::new() };
            if self.branch_open == Some(pair) && kind_of(&self.pairs[pair].project_name()) != Kind::Repo {
                self.branch_open = None;
            }
        }
        self.publish();
    }

    fn set_priority(&mut self, n: usize) {
        self.priority = n.min(triage::PRIORITIES.len() - 1);
        self.publish();
    }

    fn set_branch(&mut self, pair: usize, branch: String) {
        let Some(p) = self.pairs.get_mut(pair) else { return };
        p.branch = branch;
        self.publish();
    }

    /// There will be issues, so their settings show and count.
    fn filing(&self) -> bool {
        self.issues && self.issues_available()
    }

    /// They are filed, and nobody works on them yet: no Dual Stage then, whatever was chosen.
    fn only_files(&self) -> bool {
        self.filing() && self.file_only
    }

    /// The choices into the shared state (the controller reads them at Start and Send).
    fn publish(&mut self) {
        let targets: Vec<Target> = self.pairs.iter().map(|p| Target::new(&p.project_name(), &p.branch)).collect();
        let (issues, only_files) = (self.filing(), self.only_files());
        let dual = self.dual && !only_files;
        let mut ch: [Choice; 3] = Default::default();
        let chosen = |st: &Steps| if st.pos == st.default { String::new() } else { st.label().to_string() };
        // Dual Stage off: the one AI (AI1 in the processing: it files the recodoo and carries it out) takes the
        // SOLO AI sliders, which are AI2's.
        let (a1m, a1e) = if dual || only_files {
            (chosen(&self.steps(Slot::Ai1, true)), chosen(&self.steps(Slot::Ai1, false)))
        } else {
            (self.steps_model(Mode::Reco).label().to_string(), self.steps_effort(Mode::Reco).label().to_string())
        };
        for md in [Mode::Tidy, Mode::Marko, Mode::Reco] {
            let reco = md == Mode::Reco;
            ch[md.index()] = Choice {
                model: chosen(&self.steps_model(md)),
                effort: chosen(&self.steps_effort(md)),
                targets: if reco { targets.clone() } else { Vec::new() },
                name: if reco { self.name.trim().to_string() } else { String::new() },
                ai1_model: if reco { a1m.clone() } else { String::new() },
                ai1_effort: if reco { a1e.clone() } else { String::new() },
                dual: reco && dual,
                ai2: reco && dual && self.ai2,
                issues: reco && issues,
                screenshots: reco && issues && self.screenshots,
                file_only: reco && only_files,
                review: reco && issues && self.review,
                priority: if reco && issues { triage::PRIORITIES[self.priority].into() } else { String::new() },
                suggestions: reco && self.suggestions,
            };
        }
        self.shared.lock().unwrap().choices = ch;
        let _ = self.tx.send(Action::Choices);
        self.dirty = true;
        self.say();
    }

    /// What is chosen, and what there is to choose from, for Umodo's app Mindoo (umodo.rs).
    pub fn say(&self) {
        let per = |f: &dyn Fn(Mode) -> Steps| serde_json::json!({"tidydoo": f(Mode::Tidy).label(), "markodoo": f(Mode::Marko).label(), "recodoo": f(Mode::Reco).label()});
        let kind = |k: Kind| match k {
            Kind::Auto => "auto",
            Kind::Repo => "repo",
            Kind::NoRepo => "folder",
        };
        let pairs: Vec<serde_json::Value> = (0..self.pairs.len())
            .map(|n| {
                let p = &self.pairs[n];
                let l: Vec<serde_json::Value> = self.branch_items(n).iter().map(|b| serde_json::json!({"name": b.label, "is": b.value, "note": b.note})).collect();
                serde_json::json!({"project": p.project_name(), "kind": kind(kind_of(&p.project_name())), "branch": p.branch, "branches": l})
            })
            .collect();
        crate::umodo::write(&serde_json::json!({
            "mode": self.mode.name(), "dual": self.dual, "ai2": self.ai2, "issues": self.issues, "issues-possible": self.issues_available(),
            "screenshots": self.screenshots, "file-only": self.file_only, "manual-review": self.review, "suggestions": self.suggestions, "name": self.name,
            "priority": triage::PRIORITIES[self.priority].to_lowercase(), "usual-priority": triage::usual().to_lowercase(),
            "models": self.steps_model(Mode::Reco).labels, "efforts": self.steps_effort(Mode::Reco).labels,
            "model": per(&|m| self.steps_model(m)), "effort": per(&|m| self.steps_effort(m)),
            "ai1-model": self.steps(Slot::Ai1, true).label(), "ai1-effort": self.steps(Slot::Ai1, false).label(),
            "projects": modes::projects().iter().skip(1).map(|p| serde_json::json!({"name": p, "kind": kind(kind_of(p))})).collect::<Vec<_>>(),
            "pairs": pairs, "most": targets::MAX, "folder": config::setting_folder("recodoo/folder").replace('\\', "/"),
        }));
    }

    /// Takes over what was chosen in Umodo.
    pub fn take(&mut self, v: &serde_json::Value) {
        let on = |k: &str, was: bool| v[k].as_bool().unwrap_or(was);
        (self.dual, self.ai2, self.issues, self.screenshots) = (on("dual", self.dual), on("ai2", self.ai2), on("issues", self.issues), on("screenshots", self.screenshots));
        (self.file_only, self.review, self.suggestions) = (on("file-only", self.file_only), on("manual-review", self.review), on("suggestions", self.suggestions));
        if let Some(s) = v["name"].as_str() {
            self.name = s.into();
        }
        if let Some(p) = v["priority"].as_str().and_then(triage::priority) {
            self.priority = triage::rank(Some(p));
        }
        let place = |st: Steps, to: &serde_json::Value| to.as_str().and_then(|s| st.labels.iter().position(|l| l.eq_ignore_ascii_case(s)));
        for m in [Mode::Tidy, Mode::Marko, Mode::Reco] {
            if let Some(p) = place(self.steps_model(m), &v["model"][m.name()]) {
                self.model[m.index()] = p;
            }
            if let Some(p) = place(self.steps_effort(m), &v["effort"][m.name()]) {
                self.effort[m.index()] = p;
            }
            // While something runs, its mode stays.
            if v["mode"] == m.name() && self.shared.lock().unwrap().run.mode.is_none() {
                self.mode = m;
            }
        }
        if let Some(p) = place(self.steps(Slot::Ai1, true), &v["ai1-model"]) {
            self.ai1_model = p;
        }
        if let Some(p) = place(self.steps(Slot::Ai1, false), &v["ai1-effort"]) {
            self.ai1_effort = p;
        }
        if let Some(l) = v["pairs"].as_array() {
            let all = modes::projects();
            let text = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
            self.pairs = l.iter().take(targets::MAX).map(|p| Pair { project: all.iter().skip(1).position(|a| *a == text(&p["project"])).map_or(0, |n| n + 1), branch: text(&p["branch"]) }).collect();
            if self.pairs.is_empty() {
                self.pairs.push(Pair::default());
            }
            (self.project_open, self.branch_open) = (None, None);
        }
        self.save();
        self.publish();
    }

    fn save(&self) {
        let mut j = serde_json::json!({"mode": self.mode.name(), "dual": self.dual, "ai2": self.ai2, "issues": self.issues, "screenshots": self.screenshots});
        (j["file-only"], j["manual-review"], j["suggestions"]) = (self.file_only.into(), self.review.into(), self.suggestions.into());
        if let Some((x, y)) = self.widget_pos {
            j["widget"] = serde_json::json!([x, y]);
        }
        let _ = files::set_settings(&state_file(), "mindoo/menu", &j);
    }

    // --- forms ------------------------------------------------------------------------------------------------

    /// CapsLock & Space: hidden -> full at the pointer; full -> reduced while something runs, else hidden;
    /// reduced -> full.
    pub fn toggle(&mut self) {
        let running = self.shared.lock().unwrap().run.mode.is_some();
        match self.form {
            Form::Hidden => {
                if let Some(m) = self.shared.lock().unwrap().run.mode {
                    self.mode = m;
                }
                let (x, y) = win::cursor();
                self.open_full_at(x, y);
            }
            Form::Full if running => self.reduce(),
            Form::Full => self.close(),
            Form::Reduced => self.expand(),
        }
    }

    pub fn command(&mut self, c: MenuCmd) {
        match c {
            MenuCmd::Reduced(mode) => {
                self.mode = mode;
                self.by_key = true;
                if self.form == Form::Hidden && !crate::umodo::there() {
                    self.form = Form::Reduced;
                    self.redraw(true);
                }
                self.dirty = true;
            }
            MenuCmd::Ai2(on) => self.set_ai2(on),
            MenuCmd::Ended => {
                self.cancel_armed = None;
                // The project/branch pairs, the name and the priority belong to one recodoo.
                self.pairs = vec![Pair::default()];
                self.priority = usual_priority();
                self.priority_open = false;
                self.project_open = None;
                self.branch_open = None;
                self.name.clear();
                self.publish();
                if self.form == Form::Reduced && self.by_key && !config::setting_on("menu/keep-after-hotkey") {
                    self.close();
                }
                self.by_key = false;
                self.dirty = true;
            }
        }
    }

    /// Umodo shows the menu from now on.
    pub fn leave(&mut self) {
        if self.form != Form::Hidden {
            self.close();
        }
    }

    /// The next recording is to be one of these.
    pub fn choose(&mut self, mode: Mode) {
        if self.mode != mode {
            self.mode = mode;
            self.save();
            self.publish();
        }
    }

    /// "AI2 at once" on or off. How it is now.
    pub fn turn_ai2(&mut self) -> bool {
        self.set_ai2(!self.ai2);
        self.ai2
    }

    fn set_ai2(&mut self, on: bool) {
        self.ai2 = on;
        self.save();
        self.publish();
    }

    /// The recodoos that wait for AI2 as they were read last, read again in the background when older than this.
    fn update_waiting(&mut self, older: Duration) {
        handover::refresh(older);
        self.waiting = handover::waiting();
        if self.waiting.is_empty() {
            self.wait_open = false;
        }
        self.wait_scroll = self.wait_scroll.min(self.waiting.len().saturating_sub(1));
    }

    fn open_full_at(&mut self, x: i32, y: i32) {
        self.update_waiting(Duration::from_secs(1));
        self.form = Form::Full;
        self.by_key = false;
        let s = win::scale_at(x, y);
        let v = self.view(s);
        let pic = menu::full(&v);
        let m = menu::margin(s) as i32;
        let [l, t, r, b] = win::work_area(x, y, false);
        let (pw, ph) = (pic.width - 2 * m, pic.height - 2 * m);
        let px = (x - pw / 2).clamp(l + 4, (r - pw - 4).max(l));
        let py = self.top_inside(&v, y + 12, ph, t, b);
        self.pos = (px - m, py - m);
        self.pic = pic;
        show(self.hwnd, &self.pic, self.pos);
        self.dirty = true;
    }

    fn widget_default(&self) -> (i32, i32) {
        let [_, _, r, b] = win::work_area(0, 0, true);
        let s = win::scale_at(r - 10, b - 10);
        let size = (menu::WIDGET as f32 * s).round() as i32;
        (r - size - 16, b - size - 16)
    }

    fn reduce(&mut self) {
        self.end_edit(true);
        self.priority_open = false;
        self.project_open = None;
        self.branch_open = None;
        self.wait_open = false;
        self.wheel_on = None;
        self.form = Form::Reduced;
        self.hide_tip();
        self.redraw(true);
    }

    fn expand(&mut self) {
        let (wx, wy) = self.pos;
        self.update_waiting(Duration::from_secs(1));
        self.form = Form::Full;
        let s = win::scale_at(wx, wy);
        let v = self.view(s);
        let pic = menu::full(&v);
        let m = menu::margin(s) as i32;
        let [l, t, r, b] = win::work_area(wx, wy, false);
        let (pw, ph) = (pic.width - 2 * m, pic.height - 2 * m);
        // The panel's nearest corner where the widget is, inside the screen.
        let wsize = (menu::WIDGET as f32 * s) as i32;
        let px = if wx + pw > r - 4 { wx + wsize - pw } else { wx };
        let py = if wy + ph > b - 4 { wy + wsize - ph } else { wy };
        self.pos = (px.clamp(l + 4, (r - pw - 4).max(l)) - m, self.top_inside(&v, py, ph, t, b) - m);
        self.pic = pic;
        show(self.hwnd, &self.pic, self.pos);
        self.hide_tip();
        self.dirty = true;
    }

    pub fn close(&mut self) {
        self.end_edit(true);
        self.priority_open = false;
        self.project_open = None;
        self.branch_open = None;
        self.rec_open = false;
        self.wait_open = false;
        self.wheel_on = None;
        self.form = Form::Hidden;
        self.hide_tip();
        hide(self.hwnd);
        self.save();
    }

    // --- drawing ----------------------------------------------------------------------------------------------

    fn view(&self, scale: f32) -> View {
        let sh = self.shared.lock().unwrap();
        let run = &sh.run;
        let running = run.mode.is_some();
        let mode = run.mode.unwrap_or(self.mode);
        let blink = (self.blink_t0.elapsed().as_millis() / 530) % 2 == 0;
        let secs = run.elapsed().as_secs();
        let pair_view = |p: &Pair| {
            let project = p.project_name();
            let kind = kind_of(&project);
            let listed = github::menu_items(&project);
            let values: Vec<String> = listed.iter().map(|b| b.value.clone()).collect();
            let mut branches: Vec<ListItem> = listed.into_iter().map(|b| ListItem { label: b.label, note: b.note, dim: b.dim, kind: None }).collect();
            let branch = match values.iter().position(|v| *v == p.branch) {
                Some(i) => i,
                None if p.branch.is_empty() => 0,
                None => {
                    // chosen, but not in the list (yet): shown as it is
                    let label = p.branch.split_once(':').map(|x| x.1.to_string()).unwrap_or_else(|| p.branch.clone());
                    branches.push(ListItem { label, ..Default::default() });
                    branches.len() - 1
                }
            };
            PairView { project, kind, branches, branch }
        };
        View {
            scale,
            mode: Some(mode),
            running,
            phase: if running { run.phase } else { Phase::Idle },
            model: self.steps_model(mode),
            effort: self.steps_effort(mode),
            ai1_model: self.steps(Slot::Ai1, true),
            ai1_effort: self.steps(Slot::Ai1, false),
            dual: self.dual,
            ai2: self.ai2,
            issues: self.issues,
            issues_enabled: self.issues_available(),
            screenshots: self.screenshots,
            file_only: self.file_only,
            review: self.review,
            priority: self.priority,
            priority_open: self.priority_open,
            priority_hover: self.priority_hover,
            pairs: self.pairs.iter().map(pair_view).collect(),
            can_add: self.can_add(scale),
            branch_open: self.branch_open,
            branch_hover: self.branch_hover,
            projects: project_items(),
            project_open: self.project_open,
            project_hover: self.project_hover,
            name: self.name.clone(),
            name_editing: self.editing,
            caret: self.caret,
            caret_on: blink,
            timer: util::mmss(secs),
            dot_on: (run.elapsed().as_millis() / 600) % 2 == 0,
            levels: self.levels.iter().copied().collect(),
            hover: self.hover,
            pressed: self.pressed,
            cancel_armed: self.cancel_armed.is_some(),
            waiting: if mode == Mode::Reco { self.waiting.iter().map(wait_item).collect() } else { Vec::new() },
            wait_open: self.wait_open,
            wait_scroll: self.wait_scroll,
            rec_open: self.rec_open,
            rec_items: if self.rec_open { self.rec_items().0 } else { Vec::new() },
            rec_hover: self.rec_hover,
        }
    }

    /// The recording pop-up's rows (asked again when 400 ms old).
    fn rec_items(&self) -> (Vec<RecItem>, Vec<Option<RecAct>>) {
        let mut c = self.rec_rows.borrow_mut();
        if c.0.is_none_or(|t| t.elapsed() > Duration::from_millis(400)) {
            let (items, acts) = rec_rows();
            *c = (Some(Instant::now()), items, acts);
        }
        (c.1.clone(), c.2.clone())
    }

    fn rec_refresh(&self) {
        self.rec_rows.borrow_mut().0 = None;
    }

    fn phase(&self) -> Phase {
        let sh = self.shared.lock().unwrap();
        if sh.run.mode.is_some() { sh.run.phase } else { Phase::Idle }
    }

    /// Draws again when something changed (`force`: now).
    pub fn redraw(&mut self, force: bool) {
        if self.form == Form::Hidden {
            return;
        }
        match self.form {
            Form::Full => {
                let s = win::scale_at(self.pos.0 + 20, self.pos.1 + 20);
                let v = self.view(s);
                let sig = format!(
                    "{:?}|{:?}|{}|{}|{}|{:?}|{:?}|{}|{}|{:?}|{:?}|{}|{:?}|{}",
                    v.mode, v.phase, v.model.pos, v.effort.pos, v.can_add, v.hover, v.pressed, v.name, v.caret, v.project_hover, v.cancel_armed, v.timer, v.project_open, v.dot_on
                ) + &format!("{}{}|{}|{}|{}", v.caret_on && v.name_editing, v.ai2, v.dual, v.ai1_model.pos, v.ai1_effort.pos)
                    + &format!(
                        "|{}{}{}{}{}|{:?}|{:?}|{}|{}",
                        v.issues,
                        v.issues_enabled,
                        v.screenshots,
                        v.file_only,
                        v.review,
                        v.branch_open,
                        v.branch_hover,
                        v.pairs.iter().map(|p| format!("{},{:?},{},{};", p.project, p.kind, p.branch, p.branches.len())).collect::<String>(),
                        github::generation()
                    )
                    + &format!("|{}{}{:?}", v.priority, v.priority_open, v.priority_hover)
                    + &format!("|{}{}{}", v.wait_open, v.wait_scroll, v.waiting.iter().map(|w| format!("{},{};", w.label, w.note)).collect::<String>())
                    + &format!("|{}|{:?}|{}", v.rec_open, v.rec_hover, v.rec_items.iter().map(|i| format!("{}{}", i.on as u8, i.enabled as u8)).collect::<String>());
                let live = matches!(v.phase, Phase::Recording | Phase::Starting);
                if !force && !live && sig == self.last_sig && !self.dirty {
                    return;
                }
                self.last_sig = sig;
                let old_h = self.pic.height;
                self.pic = menu::full(&v);
                // Grown (the recodoo rows, a Branch box): still inside the screen.
                if self.pic.height != old_h && self.drag.is_none() {
                    let m = menu::margin(s) as i32;
                    let [l, t, r, b] = win::work_area(self.pos.0 + m, self.pos.1 + m, false);
                    let (pw, ph) = (self.pic.width - 2 * m, self.pic.height - 2 * m);
                    let px = (self.pos.0 + m).clamp(l + 4, (r - pw - 4).max(l));
                    let py = self.top_inside(&v, self.pos.1 + m, ph, t, b);
                    self.pos = (px - m, py - m);
                }
            }
            Form::Reduced => {
                let pos = self.widget_pos.unwrap_or_else(|| self.widget_default());
                let s = win::scale_at(pos.0 + 10, pos.1 + 10);
                let phase = self.phase();
                let pulse = ((self.blink_t0.elapsed().as_secs_f32() * 3.0).sin() + 1.0) / 2.0;
                let hover = self.hover == Some(Hit::Widget);
                let pressed = self.pressed == Some(Hit::Widget) || self.drag.as_ref().is_some_and(|d| !d.moved && d.hit == Hit::Widget);
                let sig = format!("{phase:?}{hover}{pressed}");
                if !force && phase != Phase::Recording && sig == self.last_sig && !self.dirty {
                    return;
                }
                self.last_sig = sig;
                self.pic = menu::widget(phase, hover, pressed, pulse, s);
                // Keep it on a screen.
                let [l, t, r, b] = win::work_area(pos.0, pos.1, false);
                let p = (pos.0.clamp(l, (r - self.pic.width).max(l)), pos.1.clamp(t, (b - self.pic.height).max(t)));
                self.widget_pos = Some(p);
                self.pos = p;
            }
            Form::Hidden => {}
        }
        self.dirty = false;
        show(self.hwnd, &self.pic, self.pos);
    }

    /// Every 33 ms from the UI's timer.
    pub fn tick(&mut self) {
        if self.form == Form::Hidden {
            let on = crate::umodo::watched() && self.phase() == Phase::Recording;
            crate::umodo::shows(if on { self.meter.peak().sqrt() } else { 0.0 }, false);
            return;
        }
        if self.form == Form::Full && self.current_mode() == Mode::Reco {
            self.update_waiting(Duration::from_secs(5));
        }
        let phase = self.phase();
        let level = if matches!(phase, Phase::Recording | Phase::Starting) { self.meter.peak() } else { 0.0 };
        // A little smoothing, and a square root so speech shows.
        let last = self.levels.back().copied().unwrap_or(0.0);
        let shown = level.sqrt().max(last * 0.6);
        self.levels.push_back(shown);
        crate::umodo::shows(shown, self.form == Form::Full);
        while self.levels.len() > 90 {
            self.levels.pop_front();
        }
        if let Some(t) = self.cancel_armed {
            if t.elapsed() > Duration::from_secs(3) {
                self.cancel_armed = None;
            }
        }
        // The hover tip, almost at once.
        if let Some((hit, since)) = self.tip_for {
            if self.tip_shown != Some(hit) && since.elapsed() > Duration::from_millis(60) && self.drag.is_none() && self.slider.is_none() {
                self.show_tip(hit);
            }
        }
        self.redraw(false);
    }

    // --- tips -------------------------------------------------------------------------------------------------

    fn tip_text(&self, hit: Hit) -> String {
        let sh = self.shared.lock().unwrap();
        let run = &sh.run;
        let running = run.mode.is_some();
        let mode = run.mode.unwrap_or(self.mode);
        let phase = if running { run.phase } else { Phase::Idle };
        let reco = mode == Mode::Reco;
        let slot = match hit {
            Hit::ModelSlider(s) | Hit::ModelReset(s) | Hit::EffortSlider(s) | Hit::EffortReset(s) => s,
            _ => Slot::Main,
        };
        let model = self.steps_for(mode, slot, true);
        let effort = self.steps_for(mode, slot, false);
        let whose = match (mode, slot) {
            (Mode::Reco, Slot::Ai1) if self.dual || self.only_files() => "AI1's (it filters the session into the recodoo)",
            (Mode::Reco, Slot::Ai1) => "AI1's (it files the recodoo, then carries it out)",
            (Mode::Reco, Slot::Main) if self.dual => "AI2's (it carries the recodoo out)",
            (Mode::Reco, Slot::Main) => "SOLO AI's (it files the recodoo, then carries it out)",
            _ => "The writer's",
        };
        match hit {
            Hit::Mode(Mode::Tidy) => "tidydoo: a dictation, tidied up\n(CapsLock+LCtrl starts one at once)".into(),
            Hit::Mode(Mode::Marko) => "markodoo: a dictation, its main ideas in Markdown\n(CapsLock+LWin starts one at once)".into(),
            Hit::Mode(Mode::Reco) => "recodoo: voice, screen and actions, written up as a task for AI2\n(CapsLock+LAlt starts one at once)".into(),
            Hit::Grip => "Drag to move the menu".into(),
            Hit::Eye => "Reduce to the widget\n(right-click it to come back; drag it to move it)".into(),
            Hit::DualStage if self.only_files() => "Dual Stage: off, because File only is on\nthe issues are filed, and nobody works on them yet".into(),
            Hit::DualStage if self.dual => {
                "Dual Stage: on\nAI1 filters the session into a recodoo, AI2 (another chat) carries it out\nclick: off (SOLO AI does both, in a visible chat)".into()
            }
            Hit::DualStage => "Dual Stage: off\nSOLO AI files the recodoo, then carries it out itself in a visible chat\nclick: on (AI1 filters, AI2 carries out)".into(),
            Hit::Ai2 => {
                let state = if self.ai2 {
                    "on\nAI2 starts by itself, in a new chat, once AI1 is done\nclick: off (the recodoo waits, its name goes to the clipboard)"
                } else {
                    "off\nonce AI1 is done, recodoo-<name> is on the clipboard: any chat you\npaste it into carries it out (or start AI2 from this menu)\nclick: on (AI2 starts by itself, in a new chat)"
                };
                let note = if self.only_files() { "\n(doesn't count: File only is on)" } else if self.dual { "\n(CapsLock+Insert during a recodoo)" } else { "\n(counts only with Dual Stage on: SOLO AI always goes on by itself)" };
                format!("AI2 at once: {state}{note}")
            }
            Hit::Waiting => "Recodoos that AI1 has finished and that AI2 hasn't got yet\nclick: their list".into(),
            Hit::WaitRow(i) => self.waiting.get(i).map_or(String::new(), |w| util::wrap(&format!("recodoo-{:05}: {}\n{}", w.number, w.title, w.summary), 60)),
            Hit::WaitCopy(i) => self.waiting.get(i).map_or(String::new(), |w| format!("Copy {}\npasted into any chat, that chat carries it out", handover::name(&w.folder))),
            Hit::WaitRun(_) => "Start AI2 on it, in a new chat (as its start-ai2.cmd does)".into(),
            Hit::ModelSlider(_) => format!("{whose} model: {}\n(drag, click or scroll)", model.label()),
            Hit::ModelReset(_) => format!("Back to the default model ({})", model.labels.get(model.default).cloned().unwrap_or_default()),
            Hit::EffortSlider(_) => format!("{whose} effort: {}\n(drag, click or scroll)", effort.label()),
            Hit::EffortReset(_) => format!("Back to the default effort ({})", effort.labels.get(effort.default).cloned().unwrap_or_default()),
            Hit::Project(_) | Hit::ProjectItem(_) if self.pairs.len() > 1 => {
                "Project: AUTO = AI1 chooses this one (it leaves the pair out\nwhen the task works on no other project) · click or scroll\nbook: has a repository, its branch shows below · folder: has none".into()
            }
            Hit::Project(_) | Hit::ProjectItem(_) => "Project: AUTO = AI1 chooses · click or scroll\nbook: has a repository, its branch shows below · folder: has none".into(),
            Hit::AddPair if self.pairs.len() >= targets::MAX => format!("{} project/branch pairs at most", targets::MAX),
            Hit::AddPair => "Add another project and branch\none recodoo for several projects, or several branches of one\n(AUTO in any of them: AI chooses that one)".into(),
            Hit::RemovePair(_) => "Take this project and branch out".into(),
            Hit::Issues => {
                if !self.issues_available() {
                    format!("Issues: {} has no GitHub repository that files issues\n(\"repositories\" in your settings names them)", self.projects_said())
                } else if self.issues {
                    "Issues: on\nAI1 picks the requests worth tracking, Mindoo files them as GitHub issues\n(at once, or after Manual review)\nclick: off".into()
                } else {
                    "Issues: off (nothing goes to GitHub)\nclick: on (requests worth tracking become GitHub issues)".into()
                }
            }
            Hit::Screenshots => {
                let state = if self.screenshots {
                    "on\nthe issues carry the recodoo's screenshots\nclick: off (they stay on disk; the issues describe them in words)"
                } else {
                    "off\nthe screenshots stay on disk; the issues describe them in words\nclick: on (the issues carry them)"
                };
                format!("Screenshots on GitHub: {state}")
            }
            Hit::FileOnly if self.file_only => "File only: on\nthe issues are filed, but not worked on yet, only later (no Dual Stage)\nclick: off".into(),
            Hit::FileOnly => "File only: off\nthe issues are filed, and then worked on\nclick: on (they are only filed)".into(),
            Hit::Review if self.review => "Manual review: on\nthe issues are filed once you have read them and say so\n(Umodo's Mindoo: right-click the recodoo, File its issues)\nclick: off".into(),
            Hit::Review => "Manual review: off\nthe issues are filed as soon as AI1 has written them\nclick: on (you read them first)".into(),
            Hit::Priority | Hit::PriorityItem(_) => {
                "Priority of this recodoo's issues: what comes first\nAI1 gives one of them another priority when what you said calls for it\n(the next recodoo starts with the usual one again) · click or scroll".into()
            }
            Hit::Branch(_) | Hit::BranchItem(_) => {
                "Branch to work on: AUTO = AI chooses (the checked-out one\nwhen the task continues it, else a new one; never the default\nbranch unless you pick it here) · click or scroll".into()
            }
            Hit::Name => "The recodoo's name (its folder, AI2's chat)\nempty: AI1 chooses · click to type, Enter to keep".into(),
            Hit::Timer => "Recording time".into(),
            Hit::Meter => "Microphone level".into(),
            Hit::Cancel if phase == Phase::Idle => "Quit (close the menu)".into(),
            Hit::Cancel if self.cancel_armed.is_some() => "Click again to cancel: nothing is sent".into(),
            Hit::Cancel => "Cancel: nothing is sent (click twice)\n(CapsLock+Delete)".into(),
            Hit::Middle => match phase {
                Phase::Idle => format!("Start {}", mode.name()),
                Phase::Paused => "Continue".into(),
                _ => "Pause: no voice or capture until Continue".into(),
            },
            Hit::Send if reco && self.dual && self.ai2 => "Send to AI1 (Esc+Space)\nAI2 starts by itself once AI1 is done".into(),
            Hit::Send if reco && self.dual => "Send to AI1 (Esc+Space)\nthe recodoo then waits for AI2, its name on the clipboard".into(),
            Hit::Send if reco => "Send to SOLO AI (Esc+Space): it files the recodoo,\nthen carries it out in a visible chat (Dual Stage off)".into(),
            Hit::Send => "Send (Esc+Space)".into(),
            Hit::Widget => {
                let what = if running { format!("{} {} · {}", mode.emoji(), mode.name(), util::mmss(run.elapsed().as_secs())) } else { "Mindoo".into() };
                format!("{what}\nright-click: the menu · drag: move it")
            }
            Hit::Recording if self.rec_open => "Recording options (click: close)".into(),
            Hit::Recording => "Recording options: what screen recordings show of Mindoo\nand Drawdoo, what Drawdoo's magnifier and snips show\n(Drawdoo's F6 menu has the same)".into(),
            Hit::RecItem(i) => {
                let (items, acts) = self.rec_items();
                items.get(i).map(|it| rec_tip(acts.get(i).copied().flatten(), it)).unwrap_or_default()
            }
            Hit::Panel | Hit::RecPanel | Hit::WaitPanel => String::new(),
        }
    }

    fn show_tip(&mut self, hit: Hit) {
        let text = self.tip_text(hit);
        if text.is_empty() {
            self.hide_tip();
            return;
        }
        let Some(r) = self.pic.region(hit) else { return };
        let s = win::scale_at(self.pos.0, self.pos.1);
        let pic = menu::tip(&text, s);
        let (cx, by) = (self.pos.0 + (r[0] + r[2] / 2.0) as i32, self.pos.1 + (r[1] + r[3]) as i32);
        let [l, t, rr, b] = win::work_area(cx, by, false);
        let mut x = cx - pic.width / 2;
        let mut y = by - (6.0 * s) as i32;
        if y + pic.height > b {
            y = self.pos.1 + r[1] as i32 - pic.height + (6.0 * s) as i32;
        }
        x = x.clamp(l, (rr - pic.width).max(l));
        y = y.clamp(t, (b - pic.height).max(t));
        show(self.tip_hwnd, &pic, (x, y));
        self.tip_shown = Some(hit);
    }

    fn hide_tip(&mut self) {
        if self.tip_shown.take().is_some() {
            hide(self.tip_hwnd);
        }
    }

    // --- input ------------------------------------------------------------------------------------------------

    pub fn mouse(&mut self, m: Mouse) {
        match m {
            Mouse::Move(x, y) => {
                if !self.tracking {
                    let mut t = K::TRACKMOUSEEVENT { cbSize: std::mem::size_of::<K::TRACKMOUSEEVENT>() as u32, dwFlags: K::TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
                    unsafe { K::TrackMouseEvent(&mut t) };
                    self.tracking = true;
                }
                if let Some(d) = &mut self.drag {
                    let (cx, cy) = win::cursor();
                    let (dx, dy) = (cx - d.start.0, cy - d.start.1);
                    let mut started = false;
                    if !d.moved && (dx.abs() > 3 || dy.abs() > 3) {
                        d.moved = true;
                        started = true;
                    }
                    let (moved, win0) = (d.moved, d.win);
                    if started {
                        self.hide_tip();
                    }
                    if moved {
                        self.pos = (win0.0 + dx, win0.1 + dy);
                        if self.form == Form::Reduced {
                            self.widget_pos = Some(self.pos);
                        }
                        show(self.hwnd, &self.pic, self.pos);
                    }
                    return;
                }
                if let Some(h) = self.slider {
                    self.slide(h, x);
                    return;
                }
                let hit = self.pic.hit(x as f32, y as f32);
                if self.project_open.is_some() {
                    self.project_hover = match hit {
                        Some(Hit::ProjectItem(i)) => Some(i),
                        _ => None,
                    };
                }
                if self.priority_open {
                    self.priority_hover = match hit {
                        Some(Hit::PriorityItem(i)) => Some(i),
                        _ => None,
                    };
                }
                if self.branch_open.is_some() {
                    self.branch_hover = match hit {
                        Some(Hit::BranchItem(i)) => Some(i),
                        _ => None,
                    };
                }
                if self.rec_open {
                    let h = match hit {
                        Some(Hit::RecItem(i)) => Some(i),
                        _ => None,
                    };
                    if h != self.rec_hover {
                        self.rec_hover = h;
                        self.dirty = true;
                    }
                }
                if hit != self.hover {
                    self.hover = hit;
                    GRIP_HOVER.with(|g| g.set(hit == Some(Hit::Grip)));
                    self.hide_tip();
                    self.tip_for = hit.filter(|h| *h != Hit::Panel).map(|h| (h, Instant::now()));
                    self.dirty = true;
                }
            }
            Mouse::Leave => {
                self.tracking = false;
                if self.drag.is_none() && self.slider.is_none() {
                    self.hover = None;
                    GRIP_HOVER.with(|g| g.set(false));
                    self.tip_for = None;
                    self.project_hover = None;
                    self.branch_hover = None;
                    self.priority_hover = None;
                    self.rec_hover = None;
                    self.hide_tip();
                    self.dirty = true;
                }
            }
            Mouse::Down(x, y, right) => {
                self.wheel_on = None;
                self.hide_tip();
                self.tip_for = None;
                let hit = self.pic.hit(x as f32, y as f32);
                if self.editing && hit != Some(Hit::Name) {
                    self.end_edit(false);
                }
                let off_project = self.project_open.is_some_and(|i| !matches!(hit, Some(Hit::ProjectItem(_))) && hit != Some(Hit::Project(i)));
                let off_branch = self.branch_open.is_some_and(|i| !matches!(hit, Some(Hit::BranchItem(_))) && hit != Some(Hit::Branch(i)));
                let off_rec = self.rec_open && !matches!(hit, Some(Hit::RecItem(_)) | Some(Hit::Recording) | Some(Hit::RecPanel));
                let off_wait = self.wait_open && !matches!(hit, Some(Hit::Waiting | Hit::WaitRow(_) | Hit::WaitCopy(_) | Hit::WaitRun(_) | Hit::WaitPanel));
                let off_priority = self.priority_open && !matches!(hit, Some(Hit::Priority | Hit::PriorityItem(_)));
                if off_project || off_branch || off_rec || off_wait || off_priority {
                    if off_priority {
                        self.priority_open = false;
                    }
                    if off_project {
                        self.project_open = None;
                    }
                    if off_branch {
                        self.branch_open = None;
                    }
                    if off_rec {
                        self.rec_open = false;
                        self.rec_hover = None;
                    }
                    if off_wait {
                        self.wait_open = false;
                    }
                    self.dirty = true;
                    if hit == Some(Hit::Panel) {
                        return;
                    }
                }
                unsafe { K::SetCapture(self.hwnd) };
                match hit {
                    Some(h @ (Hit::Panel | Hit::Widget | Hit::Grip)) => {
                        self.drag = Some(Drag { hit: h, start: win::cursor(), win: self.pos, moved: false, right });
                        self.pressed = Some(h);
                    }
                    Some(h @ (Hit::ModelSlider(_) | Hit::EffortSlider(_))) if !right => {
                        self.slider = Some(h);
                        self.pressed = Some(h);
                        self.slide(h, x);
                    }
                    Some(h) => self.pressed = Some(h),
                    None => {}
                }
                self.dirty = true;
            }
            Mouse::Up(x, y, right) => {
                unsafe { K::ReleaseCapture() };
                let hit = self.pic.hit(x as f32, y as f32);
                let pressed = self.pressed.take();
                self.slider = None;
                self.dirty = true;
                if let Some(d) = self.drag.take() {
                    if d.moved {
                        if self.form == Form::Reduced {
                            self.widget_pos = Some(self.pos);
                            self.save();
                        }
                        return;
                    }
                    if right && d.hit == Hit::Widget || right && self.form == Form::Reduced {
                        self.expand();
                        return;
                    }
                    if self.form == Form::Reduced {
                        return; // a click without dragging: nothing (right-click opens the menu)
                    }
                    let _ = d.right;
                    return;
                }
                if hit.is_some() && hit == pressed {
                    self.click(hit.unwrap());
                }
            }
            Mouse::Wheel(x, y, delta) => {
                let step = if delta > 0 { -1 } else { 1 };
                let at = win::cursor();
                let hit = match self.wheel_on {
                    Some((h, p)) if p == at && self.pic.region(h).is_some() => Some(h),
                    _ => self.pic.hit(x as f32, y as f32),
                };
                self.wheel_on = hit.map(|h| (h, at));
                // the pair under the pointer, or whose list is
                let pair = match hit {
                    Some(Hit::Project(i) | Hit::Branch(i)) => i,
                    Some(Hit::ProjectItem(_)) => self.project_open.unwrap_or(0),
                    _ => self.branch_open.unwrap_or(0),
                };
                match hit {
                    Some(Hit::ModelSlider(sl) | Hit::ModelReset(sl)) => self.step(sl, true, -step),
                    Some(Hit::EffortSlider(sl) | Hit::EffortReset(sl)) => self.step(sl, false, -step),
                    Some(Hit::Project(_) | Hit::ProjectItem(_)) => {
                        let n = modes::projects().len() as i32;
                        let now = self.pairs.get(pair).map(|p| p.project).unwrap_or(0) as i32;
                        self.set_project(pair, (now + step).clamp(0, n - 1) as usize);
                    }
                    Some(Hit::Priority | Hit::PriorityItem(_)) => self.set_priority((self.priority as i32 + step).max(0) as usize),
                    Some(Hit::Branch(_) | Hit::BranchItem(_)) => {
                        let items = self.branch_items(pair);
                        let i = items.iter().position(|b| self.pairs.get(pair).is_some_and(|p| p.branch == b.value)).unwrap_or(0) as i32;
                        let j = (i + step).clamp(0, items.len() as i32 - 1) as usize;
                        if let Some(b) = items.get(j) {
                            self.set_branch(pair, b.value.clone());
                        }
                    }
                    Some(Hit::WaitRow(_) | Hit::WaitCopy(_) | Hit::WaitRun(_) | Hit::WaitPanel) => {
                        // Another row lies under the pointer then.
                        self.wheel_on = None;
                        let shown = self.pic.regions.iter().filter(|r| matches!(r.0, Hit::WaitRow(_))).count();
                        let most = self.waiting.len().saturating_sub(shown) as i32;
                        self.wait_scroll = (self.wait_scroll as i32 + step).clamp(0, most) as usize;
                    }
                    _ => {}
                }
                self.hide_tip();
                if let Some(h) = self.hover {
                    self.tip_for = Some((h, Instant::now()));
                }
            }
        }
    }

    fn current_mode(&self) -> Mode {
        self.shared.lock().unwrap().run.mode.unwrap_or(self.mode)
    }

    /// The wheel: one step up or down.
    fn step(&mut self, slot: Slot, model: bool, d: i32) {
        let st = self.steps(slot, model);
        let pos = (st.pos as i32 + d).clamp(0, st.labels.len() as i32 - 1) as usize;
        self.set_pos(slot, model, pos);
    }

    /// A slider follows the pointer: the nearest step.
    fn slide(&mut self, h: Hit, x: i32) {
        let Some(r) = self.pic.region(h) else { return };
        let (slot, model) = match h {
            Hit::ModelSlider(sl) => (sl, true),
            Hit::EffortSlider(sl) => (sl, false),
            _ => return,
        };
        let s = win::scale_at(self.pos.0, self.pos.1);
        let (x0, x1) = (r[0] + 8.0 * s, r[0] + r[2] - 8.0 * s);
        let n = self.steps(slot, model).labels.len();
        let f = ((x as f32 - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0);
        self.set_pos(slot, model, (f * (n - 1) as f32).round() as usize);
    }

    fn click(&mut self, hit: Hit) {
        let (running, phase, run_mode) = {
            let sh = self.shared.lock().unwrap();
            (sh.run.mode.is_some(), sh.run.phase, sh.run.mode)
        };
        match hit {
            Hit::Mode(m) => {
                if running && run_mode != Some(m) {
                    self.shared.lock().unwrap().flash(format!("{} is running", run_mode.unwrap().name()), 1.5);
                } else {
                    self.mode = m;
                    self.save();
                }
            }
            Hit::Eye => self.reduce(),
            Hit::ModelReset(sl) => {
                let d = self.steps(sl, true).default;
                self.set_pos(sl, true, d);
            }
            Hit::EffortReset(sl) => {
                let d = self.steps(sl, false).default;
                self.set_pos(sl, false, d);
            }
            Hit::DualStage => {
                if self.only_files() {
                    self.shared.lock().unwrap().flash("There is no Dual Stage while File only is on", 2.0);
                } else {
                    self.dual = !self.dual;
                    self.save();
                    self.publish();
                }
                self.tip_for = Some((Hit::DualStage, Instant::now()));
            }
            Hit::Ai2 => {
                if self.dual && !self.only_files() {
                    self.set_ai2(!self.ai2);
                } else {
                    self.shared.lock().unwrap().flash("AI2 at once counts only with Dual Stage on", 2.0);
                }
                self.tip_for = Some((Hit::Ai2, Instant::now()));
            }
            Hit::Waiting => {
                self.wait_open = !self.wait_open;
                self.wait_scroll = 0;
                self.project_open = None;
                self.branch_open = None;
                self.rec_open = false;
            }
            Hit::WaitCopy(i) => {
                let Some(w) = self.waiting.get(i) else { return };
                let name = handover::name(&w.folder);
                let msg = if win::set_clipboard(&name) { format!("On the clipboard: {name}\n(paste it into the chat that is to carry it out)") } else { "The clipboard is in use by another program: try again".into() };
                self.shared.lock().unwrap().flash(msg, 2.5);
            }
            Hit::WaitRun(i) => {
                let Some(w) = self.waiting.get(i) else { return };
                let ok = handover::run(&w.folder);
                util::log(&format!("the menu: AI2 on {}{}", w.folder.display(), if ok { "" } else { ": did not start" }));
                let msg = if ok { format!("AI2 opens on {} once the keyboard and the mouse rest", w.name) } else { "AI2 did not start (state\\daemon.log)".into() };
                self.shared.lock().unwrap().flash(msg, 3.0);
                self.update_waiting(Duration::from_secs(5));
            }
            Hit::WaitRow(_) | Hit::WaitPanel => {}
            Hit::Issues => {
                if self.issues_available() {
                    self.issues = !self.issues;
                    self.save();
                    self.publish();
                } else {
                    let p = self.projects_said();
                    self.shared.lock().unwrap().flash(format!("{p} has no GitHub repository for issues (\"repositories\" in your settings)"), 2.5);
                }
                self.tip_for = Some((Hit::Issues, Instant::now()));
            }
            Hit::Screenshots | Hit::FileOnly | Hit::Review => {
                let on = match hit {
                    Hit::Screenshots => &mut self.screenshots,
                    Hit::FileOnly => &mut self.file_only,
                    _ => &mut self.review,
                };
                *on = !*on;
                self.save();
                self.publish();
                self.tip_for = Some((hit, Instant::now()));
            }
            Hit::Priority => {
                self.priority_open = !self.priority_open;
                self.priority_hover = None;
                (self.project_open, self.branch_open, self.rec_open, self.wait_open) = (None, None, false, false);
            }
            Hit::PriorityItem(i) => {
                self.priority_open = false;
                self.set_priority(i);
            }
            Hit::Recording => {
                self.rec_open = !self.rec_open;
                self.rec_hover = None;
                self.project_open = None;
                self.branch_open = None;
                self.wait_open = false;
                self.rec_refresh();
            }
            Hit::RecItem(i) => {
                let (items, acts) = self.rec_items();
                let (Some(it), Some(Some(act))) = (items.get(i), acts.get(i)) else { return };
                let msg = match *act {
                    RecAct::Mindoo => {
                        recorded::set_recorded(!it.on);
                        format!("Mindoo's widgets {} screen recordings from now on", if it.on { "out of" } else { "in" })
                    }
                    RecAct::Drawdoo(n) => match drawdoo::options(1 << n, if it.on { 0 } else { 1 << n }) {
                        Some(_) => format!("Drawdoo: {} {}", rec_what(n), if it.on { "off" } else { "on" }),
                        None => "Drawdoo didn't answer (not running, or older than this option)".into(),
                    },
                };
                self.shared.lock().unwrap().flash(msg, 2.0);
                self.rec_refresh();
                self.tip_for = Some((hit, Instant::now()));
            }
            Hit::RecPanel => {}
            Hit::Project(pair) => {
                self.project_open = if self.project_open == Some(pair) { None } else { Some(pair) };
                self.branch_open = None;
                self.rec_open = false;
            }
            Hit::ProjectItem(i) => {
                if let Some(pair) = self.project_open.take() {
                    self.set_project(pair, i);
                }
            }
            Hit::Branch(pair) => {
                self.branch_open = if self.branch_open == Some(pair) { None } else { Some(pair) };
                self.project_open = None;
                self.rec_open = false;
            }
            Hit::BranchItem(i) => {
                if let Some(pair) = self.branch_open.take() {
                    if let Some(b) = self.branch_items(pair).get(i) {
                        self.set_branch(pair, b.value.clone());
                    }
                }
            }
            Hit::AddPair => {
                if self.can_add(win::scale_at(self.pos.0 + 20, self.pos.1 + 20)) {
                    self.pairs.push(Pair::default());
                    self.publish();
                } else {
                    self.shared.lock().unwrap().flash("No room for another project and branch", 1.5);
                }
            }
            Hit::RemovePair(i) => {
                if self.pairs.len() > 1 && i < self.pairs.len() {
                    self.pairs.remove(i);
                    self.publish();
                }
            }
            Hit::Name => self.begin_edit(),
            Hit::Cancel => {
                if !running {
                    self.close();
                } else if self.cancel_armed.is_some() {
                    self.cancel_armed = None;
                    let _ = self.tx.send(Action::Cancel);
                } else {
                    self.cancel_armed = Some(Instant::now());
                    self.tip_for = Some((Hit::Cancel, Instant::now() - Duration::from_secs(1)));
                }
            }
            Hit::Middle => {
                if !running {
                    let fg = self.focus_back();
                    let _ = self.tx.send(Action::Start { mode: self.mode, by_key: false, fg });
                } else if phase != Phase::Starting {
                    let _ = self.tx.send(Action::PauseContinue);
                }
            }
            Hit::Send => {
                if running {
                    self.end_edit(false);
                    let _ = self.tx.send(Action::Send);
                }
            }
            Hit::Timer | Hit::Meter | Hit::Panel | Hit::Grip | Hit::Widget | Hit::ModelSlider(_) | Hit::EffortSlider(_) => {}
        }
        self.dirty = true;
    }

    /// The window to copy the selection from: the one in front (ours only while the name is typed: then the one
    /// before is brought back first).
    fn focus_back(&mut self) -> isize {
        let fg = win::foreground();
        if fg == self.hwnd as isize {
            self.end_edit(false);
            if self.prev_fg != 0 && win::is_window(self.prev_fg) {
                win::set_foreground(self.prev_fg);
                std::thread::sleep(Duration::from_millis(60));
                return self.prev_fg;
            }
        }
        fg
    }

    // --- the name field ---------------------------------------------------------------------------------------

    fn begin_edit(&mut self) {
        if self.editing {
            return;
        }
        self.prev_fg = win::foreground();
        self.editing = true;
        EDITING.with(|e| e.set(true));
        self.name_before = self.name.clone();
        self.caret = self.name.chars().count();
        self.blink_t0 = Instant::now();
        win::set_foreground(self.hwnd as isize);
        unsafe { K::SetFocus(self.hwnd) };
        self.dirty = true;
    }

    /// `restore`: Esc, or the menu closed: the name as it was.
    fn end_edit(&mut self, restore: bool) {
        if !self.editing {
            return;
        }
        self.editing = false;
        EDITING.with(|e| e.set(false));
        if restore {
            self.name = self.name_before.clone();
        }
        self.publish();
        if win::foreground() == self.hwnd as isize && self.prev_fg != 0 && win::is_window(self.prev_fg) {
            win::set_foreground(self.prev_fg);
        }
        self.dirty = true;
    }

    pub fn key(&mut self, vk: u32) {
        if !self.editing {
            return;
        }
        let n = self.name.chars().count();
        match vk {
            0x25 => self.caret = self.caret.saturating_sub(1),                  // Left
            0x27 => self.caret = (self.caret + 1).min(n),                       // Right
            0x24 => self.caret = 0,                                             // Home
            0x23 => self.caret = n,                                             // End
            0x2E if self.caret < n => {
                let mut v: Vec<char> = self.name.chars().collect();
                v.remove(self.caret);
                self.name = v.into_iter().collect();
            }
            _ => {}
        }
        self.blink_t0 = Instant::now();
        self.dirty = true;
    }

    pub fn char(&mut self, ch: u32) {
        if !self.editing {
            return;
        }
        let mut v: Vec<char> = self.name.chars().collect();
        match ch {
            0x0D => {
                self.end_edit(false);
                return;
            }
            0x1B => {
                self.end_edit(true);
                return;
            }
            0x08 => {
                if self.caret > 0 {
                    v.remove(self.caret - 1);
                    self.caret -= 1;
                }
            }
            0x16 => {
                // Ctrl+V: the clipboard's first line
                let t = win::clipboard_text().unwrap_or_default();
                let line: Vec<char> = t.lines().next().unwrap_or("").chars().take(80).collect();
                for (i, c) in line.iter().enumerate() {
                    v.insert(self.caret + i, *c);
                }
                self.caret += line.len();
            }
            0x01 => self.caret = v.len(), // Ctrl+A
            c if c >= 0x20 => {
                if let Some(c) = char::from_u32(c) {
                    if v.len() < 80 {
                        v.insert(self.caret, c);
                        self.caret += 1;
                    }
                }
            }
            _ => {}
        }
        self.name = v.into_iter().collect();
        self.blink_t0 = Instant::now();
        self.dirty = true;
    }

    pub fn focus_lost(&mut self) {
        if self.editing {
            self.editing = false;
            EDITING.with(|e| e.set(false));
            self.publish();
        }
    }

    pub fn capture_lost(&mut self) {
        if self.drag.is_some() || self.slider.is_some() {
            if let Some(d) = self.drag.take() {
                if d.moved && self.form == Form::Reduced {
                    self.widget_pos = Some(self.pos);
                    self.save();
                }
            }
            self.slider = None;
            self.pressed = None;
            self.dirty = true;
        }
    }

    /// For `mindoo shot`: the picture as it would be drawn.
    pub fn picture(&self) -> &Picture {
        &self.pic
    }

    /// Test hooks: a click at a control, as if the pointer did it.
    pub fn test_click(&mut self, hit: Hit, right: bool) -> bool {
        let Some(r) = self.pic.region(hit) else { return false };
        let (x, y) = ((r[0] + r[2] / 2.0) as i32, (r[1] + r[3] / 2.0) as i32);
        self.mouse(Mouse::Move(x, y));
        self.mouse(Mouse::Down(x, y, right));
        self.mouse(Mouse::Up(x, y, right));
        true
    }

    pub fn window_pos(&self) -> (i32, i32) {
        self.pos
    }
}

/// How long ago, for the list of the recodoos that wait.
fn age(seconds: f64) -> String {
    let m = (seconds / 60.0).max(0.0) as u64;
    match m {
        0 => "just now".into(),
        1..=59 => format!("{m} min"),
        60..=2879 => format!("{} h", m / 60),
        _ => format!("{} days", m / 1440),
    }
}

fn wait_item(w: &Waiting) -> WaitItem {
    WaitItem { label: w.name.clone(), note: format!("{} · {}", w.project, age(util::now_s() - w.created)) }
}

/// A Drawdoo option in words (the flash after a switch).
fn rec_what(n: usize) -> &'static str {
    match n {
        0 => "recorded",
        1 => "objects recorded",
        2 => "widgets recorded",
        3 => "magnifier recorded",
        4 => "objects in the magnifier",
        5 => "widgets in the magnifier",
        6 => "Mindoo widgets in the magnifier",
        7 => "objects in snips",
        8 => "widgets in snips",
        9 => "magnifier in snips",
        _ => "Mindoo widgets in snips",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_drawdoo_greys_only_what_is_drawdoos() {
        let usable = |mindoo: bool, dd: Option<u32>| -> Vec<RecAct> {
            let (items, acts) = rec_rows_for(mindoo, dd);
            assert_eq!(items.len(), acts.len());
            items.iter().zip(&acts).filter(|(i, a)| i.enabled && a.is_some()).filter_map(|(_, a)| *a).collect()
        };
        use RecAct::{Drawdoo as D, Mindoo as M};
        assert_eq!(usable(true, Some(1)), [M, D(0), D(1), D(2), D(3), D(4), D(5), D(7), D(8), D(9), D(10)]);
        // Mindoo's widgets in a snip aren't Drawdoo's, and their heading isn't greyed either.
        assert_eq!(usable(true, Some(0)), [M, D(0), D(10)]);
        assert!(rec_rows_for(true, Some(0)).0.iter().any(|i| i.header && i.enabled && i.label == "Snipped by Drawdoo"));
        assert_eq!(usable(true, None), [M]);
    }
}
