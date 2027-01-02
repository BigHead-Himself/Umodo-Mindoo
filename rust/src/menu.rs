//! The Mindoo menu, drawn with Skia on the processor into a picture that a layered window shows (as Umodo's own
//! floating menus are). Two forms: the full menu (CapsLock & Space) and the reduced widget (45 x 45 px). This
//! module only lays out and draws; `menuwin` owns the window and the input. Sizes are pixels at 100 % scaling.
//!
//! Colours: Umodo Web's Dark Umodo theme (umodo_web\src\common.css), a first, generic look until Umodo's flexible
//! UI and its theme take over.

use skia_safe::{
    BlurStyle, Color, Font, FontMgr, FontStyle, ImageInfo, MaskFilter, Paint, PaintStyle, Point, RRect, Rect, TileMode, Typeface, font::Edging,
    gradient_shader, surfaces,
};

use crate::modes::Mode;
use crate::triage::PRIORITIES;

// --- theme --------------------------------------------------------------------------------------------------

const fn rgb(c: u32) -> Color {
    Color::new(0xFF00_0000 | c)
}
const fn argb(a: u8, c: u32) -> Color {
    Color::new(((a as u32) << 24) | c)
}

pub const PANEL: Color = argb(0xF5, 0x12151b);
pub const RAISED: Color = rgb(0x181c24);
pub const HOVER: Color = rgb(0x232937);
pub const PRESS: Color = rgb(0x2b3244);
pub const INSET: Color = rgb(0x0f1217);
pub const BORDER: Color = rgb(0x232832);
pub const BORDER_STRONG: Color = rgb(0x2f3542);
pub const TEXT: Color = rgb(0xe7e9ee);
pub const TEXT2: Color = rgb(0xb9bfcb);
pub const MUTED: Color = rgb(0x858d9e);
pub const FAINT: Color = rgb(0x5a6273);
pub const ACCENT: Color = rgb(0x8b9cff);
pub const ACCENT_LIGHT: Color = rgb(0xc7d0ff);
pub const MINOR: Color = rgb(0x42dbad);
pub const DANGER: Color = rgb(0xff6b7a);
pub const STAR: Color = rgb(0xffc857);

pub fn mode_color(m: Mode) -> Color {
    match m {
        Mode::Tidy => rgb(0x8b9cff),
        Mode::Marko => rgb(0xb08bff),
        Mode::Reco => rgb(0x42dbad),
    }
}

fn soft(c: Color, a: u8) -> Color {
    Color::from_argb(a, c.r(), c.g(), c.b())
}

// Segoe Fluent Icons (Windows 11) / Segoe MDL2 Assets (Windows 10) code points.
pub mod icon {
    pub const MIC: char = '\u{E720}';
    pub const LIST: char = '\u{E8FD}';
    pub const VIDEO: char = '\u{E714}';
    pub const EYE: char = '\u{E890}';
    pub const UNDO: char = '\u{E7A7}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const RENAME: char = '\u{E8AC}';
    pub const DOWN: char = '\u{E70D}';
    pub const CLOSE: char = '\u{E8BB}';
    pub const DELETE: char = '\u{E74D}';
    pub const PAUSE: char = '\u{E769}';
    pub const PLAY: char = '\u{E768}';
    pub const SEND: char = '\u{E724}';
    pub const BOLT: char = '\u{E945}';
    pub const WARN: char = '\u{E7BA}';
    pub const CAMERA: char = '\u{E722}';
    pub const ADD: char = '\u{E710}';
    pub const ROBOT: char = '\u{E99A}';
    pub const COPY: char = '\u{E8C8}';
    pub const UP: char = '\u{E70E}';
    pub const DOCUMENT: char = '\u{E8A5}';
    pub const CHECKLIST: char = '\u{E9D5}';
    pub const FLAG: char = '\u{E7C1}';
}

/// What a priority is shown with, by its place in `triage::PRIORITIES` (as GitHub shows them: pink, red, yellow, green).
pub fn priority_color(n: usize) -> Color {
    [rgb(0xff8fd0), rgb(0xff6b7a), rgb(0xffc857), rgb(0x42dbad)][n.min(3)]
}

pub fn mode_icon(m: Mode) -> char {
    match m {
        Mode::Tidy => icon::MIC,
        Mode::Marko => icon::LIST,
        Mode::Reco => icon::VIDEO,
    }
}

// --- what is drawn ------------------------------------------------------------------------------------------

/// Which model / effort pair a slider sets: the writer's (tidydoo, markodoo) or AI2's (recodoo), or recodoo's AI1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Main,
    Ai1,
}

/// Where a control is: what the pointer is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// The bevelled bar on top (drag moves the menu).
    Grip,
    Mode(Mode),
    Eye,
    /// recodoo: the Dual Stage button (the first of the on/off buttons under the top row).
    DualStage,
    /// recodoo: the AI2 at once button (the second): AI2 starts by itself once AI1 is done, else the recodoo waits.
    Ai2,
    /// recodoo: the Issues button (the third).
    Issues,
    /// recodoo, in the row under those buttons, which is only there while Issues is on: the recodoo's screenshots go to GitHub
    /// with its issues; the issues are only filed, for later; the user reads them before they are filed.
    Screenshots,
    FileOnly,
    Review,
    /// recodoo, in the row under those, as long as it is there: how important its issues are, and the open list's items.
    Priority,
    PriorityItem(usize),
    /// recodoo: the Recording button (the fifth): a pop-up of what screen recordings, Drawdoo's magnifier and its
    /// snips show (2026-12-04; Drawdoo's F6 menu), its items, and its background.
    Recording,
    RecItem(usize),
    RecPanel,
    ModelSlider(Slot),
    ModelReset(Slot),
    EffortSlider(Slot),
    EffortReset(Slot),
    /// recodoo: a project/branch pair's project (the pair's number, from 0), and the open list's items.
    Project(usize),
    ProjectItem(usize),
    /// recodoo: the pair's branch to work on (under its project, when that has a repository).
    Branch(usize),
    BranchItem(usize),
    /// recodoo, with more than one pair: takes the pair out.
    RemovePair(usize),
    /// recodoo: the plus button under the pairs: one more.
    AddPair,
    Name,
    Timer,
    Meter,
    /// recodoo: the button under the microphone's row, only there while recodoos wait for AI2; its list: a row, the row's
    /// buttons (copy its name, start AI2 on it), and its background.
    Waiting,
    WaitRow(usize),
    WaitCopy(usize),
    WaitRun(usize),
    WaitPanel,
    Cancel,
    Middle,
    Send,
    /// The panel itself, between controls (drag moves the menu).
    Panel,
    /// The reduced widget's button.
    Widget,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    /// Nothing runs: Start.
    #[default]
    Idle,
    /// Copying the selection, or waiting for a chat: recording comes next.
    Starting,
    Recording,
    Paused,
}

/// An entry of a drop-down list: its text, a note at the right (dim), whether it is dimmed itself, and (the project
/// list) its icon.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListItem {
    pub label: String,
    pub note: String,
    pub dim: bool,
    pub kind: Option<Kind>,
}

/// What an entry of the project list is, told by its icon (2026-12-26): AUTO (a robot: AI1 chooses), a project with a
/// GitHub repository (a book, as GitHub's own mark for one, in the mode's colour), one without (a grey folder).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Auto,
    Repo,
    NoRepo,
}

/// One step slider's state.
#[derive(Clone, Debug, Default)]
pub struct Steps {
    pub labels: Vec<String>,
    pub pos: usize,
    pub default: usize,
}

impl Steps {
    pub fn label(&self) -> &str {
        self.labels.get(self.pos).map(|s| s.as_str()).unwrap_or("")
    }
}

/// recodoo: a project/branch pair as it shows: the project ("" = AUTO), what it is (only one with a repository has the
/// Branch box under it), its Branch list (AUTO first), the chosen entry.
#[derive(Clone, Debug, Default)]
pub struct PairView {
    pub project: String,
    pub kind: Kind,
    pub branches: Vec<ListItem>,
    pub branch: usize,
}

/// Everything the full menu shows at one moment.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub scale: f32,
    /// The mode chosen in the top row (the running one while one runs).
    pub mode: Option<Mode>,
    pub running: bool,
    pub phase: Phase,
    /// The writer's (tidydoo, markodoo) or AI2's (recodoo) model and effort.
    pub model: Steps,
    pub effort: Steps,
    /// recodoo: AI1's model and effort, and the Dual Stage button (off: one AI files the recodoo and carries it out
    /// itself: only the AI2 section shows, as "SOLO AI", and its sliders choose that AI's model and effort).
    pub ai1_model: Steps,
    pub ai1_effort: Steps,
    pub dual: bool,
    /// recodoo: the AI2 at once button; it counts only with Dual Stage on.
    pub ai2: bool,
    /// recodoo: the Issues button, and whether it can be on (a project has a GitHub repository that files issues).
    pub issues: bool,
    pub issues_enabled: bool,
    /// recodoo: the settings for issues (the screenshots go with them; they are only filed; the user reads them first). They
    /// show and count only with Issues on.
    pub screenshots: bool,
    pub file_only: bool,
    pub review: bool,
    /// How important the issues are (its place in `triage::PRIORITIES`), whether its list is open, the item under the pointer.
    pub priority: usize,
    pub priority_open: bool,
    pub priority_hover: Option<usize>,
    /// recodoo: the project/branch pairs, one or more, and whether there is room for another.
    pub pairs: Vec<PairView>,
    pub can_add: bool,
    /// The pair whose Branch list is open; the entry under the pointer.
    pub branch_open: Option<usize>,
    pub branch_hover: Option<usize>,
    /// The project list: AUTO first.
    pub projects: Vec<ListItem>,
    /// The pair whose project list is open; the item under the pointer.
    pub project_open: Option<usize>,
    pub project_hover: Option<usize>,
    pub name: String,
    pub name_editing: bool,
    /// The caret, in characters.
    pub caret: usize,
    pub caret_on: bool,
    pub timer: String,
    pub dot_on: bool,
    /// Microphone levels, 0..1, the newest last.
    pub levels: Vec<f32>,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub cancel_armed: bool,
    /// recodoo: the ones that wait for AI2 (none: no button), whether their list is open, and how many rows of it are
    /// scrolled away.
    pub waiting: Vec<WaitItem>,
    pub wait_open: bool,
    pub wait_scroll: usize,
    /// recodoo: the recording pop-up is open, its rows, the row under the pointer.
    pub rec_open: bool,
    pub rec_items: Vec<RecItem>,
    pub rec_hover: Option<usize>,
}

impl View {
    pub fn reco_rows(&self) -> bool {
        self.mode == Some(Mode::Reco)
    }

    /// There will be issues, so their settings show.
    pub fn filing(&self) -> bool {
        self.reco_rows() && self.issues && self.issues_enabled
    }

    /// The issues are filed, and nobody works on them yet: there is no Dual Stage then, whatever was chosen.
    pub fn only_files(&self) -> bool {
        self.filing() && self.file_only
    }

    /// Dual Stage, as it counts.
    pub fn two(&self) -> bool {
        self.dual && !self.only_files()
    }
}

/// A recodoo that waits for AI2: its name, and its project and age.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WaitItem {
    pub label: String,
    pub note: String,
}

/// A row of the list of them: two lines, and two buttons at its right.
const WAIT_ROW_H: f32 = 32.0;

/// One row of the recording pop-up: a section's title (`header`), or a switch, `level` deep.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecItem {
    pub label: String,
    pub level: u8,
    pub header: bool,
    pub on: bool,
    pub enabled: bool,
    /// Why it can't be switched, or what decides it ("recorded", "not running").
    pub note: String,
}

/// The recording pop-up's rows: a section title, a switch.
const REC_HEAD_H: f32 = 17.0;
const REC_ITEM_H: f32 = 20.0;
const REC_INDENT: f32 = 10.0;

fn rec_popup_h(items: &[RecItem]) -> f32 {
    items.iter().map(|i| if i.header { REC_HEAD_H } else { REC_ITEM_H }).sum::<f32>() + 8.0
}

/// A drawn picture: premultiplied BGRA pixels (what UpdateLayeredWindow wants), and where each control is.
#[derive(Clone, Debug, Default)]
pub struct Picture {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
    pub regions: Vec<(Hit, [f32; 4])>,
    /// The panel inside the picture (after the shadow's margin): x, y, w, h.
    pub panel: [f32; 4],
}

impl Picture {
    /// The control at a point of the picture (the last region drawn wins: the open list is on top).
    pub fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.regions.iter().rev().find(|(_, r)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]).map(|(h, _)| *h)
    }

    pub fn region(&self, hit: Hit) -> Option<[f32; 4]> {
        self.regions.iter().find(|(h, _)| *h == hit).map(|(_, r)| *r)
    }

    pub fn png(&self) -> Option<Vec<u8>> {
        let info = ImageInfo::new_n32_premul((self.width, self.height), None);
        let mut pixels = self.pixels.clone();
        let pixmap = skia_safe::Pixmap::new(&info, &mut pixels, self.width as usize * 4)?;
        let mut out = Vec::new();
        skia_safe::png_encoder::encode(&pixmap, &mut out, &skia_safe::png_encoder::Options::default()).then_some(out)
    }
}

// --- fonts --------------------------------------------------------------------------------------------------

thread_local! {
    static FACES: std::cell::RefCell<Vec<(String, Typeface)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn typeface(families: &[&str], style: FontStyle) -> Typeface {
    let key = format!("{}|{:?}", families.join(","), style);
    FACES.with(|faces| {
        if let Some((_, tf)) = faces.borrow().iter().find(|(f, _)| *f == key) {
            return tf.clone();
        }
        let mgr = FontMgr::new();
        let tf = families
            .iter()
            .find_map(|f| mgr.match_family_style(f, style))
            .or_else(|| mgr.legacy_make_typeface(None, style))
            .expect("the system has a font");
        faces.borrow_mut().push((key, tf.clone()));
        tf
    })
}

fn font(families: &[&str], style: FontStyle, size: f32) -> Font {
    let mut f = Font::from_typeface(typeface(families, style), size);
    f.set_edging(Edging::AntiAlias);
    f.set_subpixel(true);
    f
}

fn ui_font(size: f32) -> Font {
    font(&["Segoe UI Variable Text", "Segoe UI"], FontStyle::normal(), size)
}

fn icon_font(size: f32) -> Font {
    font(&["Segoe Fluent Icons", "Segoe MDL2 Assets"], FontStyle::normal(), size)
}

fn mono_font(size: f32) -> Font {
    font(&["Cascadia Mono", "Consolas"], FontStyle::normal(), size)
}

fn paint(c: Color) -> Paint {
    let mut p = Paint::default();
    p.set_color(c);
    p.set_anti_alias(true);
    p
}

fn stroke(c: Color, w: f32) -> Paint {
    let mut p = paint(c);
    p.set_style(PaintStyle::Stroke);
    p.set_stroke_width(w);
    p
}

fn rect(r: [f32; 4]) -> Rect {
    Rect::from_xywh(r[0], r[1], r[2], r[3])
}

/// Text centred vertically in a box, from its left edge.
fn text_left(c: &skia_safe::Canvas, s: &str, f: &Font, col: Color, x: f32, r: [f32; 4]) {
    let (_, m) = f.metrics();
    let y = r[1] + r[3] / 2.0 - (m.ascent + m.descent) / 2.0;
    c.draw_str(s, (x, y), f, &paint(col));
}

/// A glyph or text centred in a box (by its ink).
fn centred(c: &skia_safe::Canvas, s: &str, f: &Font, col: Color, r: [f32; 4]) {
    let (_, b) = f.measure_str(s, None);
    let x = r[0] + r[2] / 2.0 - (b.left + b.right) / 2.0;
    let y = r[1] + r[3] / 2.0 - (b.top + b.bottom) / 2.0;
    c.draw_str(s, (x, y), f, &paint(col));
}

/// Text cut to fit `width`, with an ellipsis where it was cut.
fn fit(f: &Font, text: &str, width: f32) -> String {
    if f.measure_str(text, None).0 <= width {
        return text.to_string();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let s: String = chars.iter().collect::<String>() + "…";
        if f.measure_str(&s, None).0 <= width {
            return s;
        }
    }
    String::new()
}

// --- the full menu ------------------------------------------------------------------------------------------

pub const PANEL_W: f32 = 224.0;
const MARGIN: f32 = 14.0;
const PAD: f32 = 8.0;
const GAP: f32 = 5.0;
const TOP_H: f32 = 32.0;
const ROW_H: f32 = 24.0;
const BTN_H: f32 = 32.0;
const LABEL_W: f32 = 52.0;
/// The bevelled bar on top: two thirds of a row (2026-12-04: twice the first third, the user's choice).
const GRIP_H: f32 = 2.0 * ROW_H / 3.0;
/// recodoo: the AI sections (two rows each, a frame, the vertical title at the left): AI1 and AI2 with Dual Stage
/// on, SOLO AI alone with it off.
const SEC_PAD: f32 = 3.0;
const SEC_H: f32 = 2.0 * ROW_H + GAP + 2.0 * SEC_PAD;
const SEC_LABEL_W: f32 = 16.0;
/// The sections' colours: AI1 (the filter) purple, AI2 (the task; SOLO AI with Dual Stage off) recodoo's mint.
pub const AI1_COLOR: Color = rgb(0xb08bff);
pub const AI2_COLOR: Color = rgb(0x42dbad);
/// recodoo's on/off buttons (Dual Stage, AI2 at once, Issues, those for issues) shine in this orange when on, as the chosen mode's
/// button does in its colour: OKLCH lightness 0.75, chroma 0.16, hue 60 (the user's "60/360, 16 ... orange").
pub const TOGGLE_COLOR: Color = rgb(0xf6922e);

/// recodoo: a project/branch pair in its frame: the project's row, and the branch's (as high as an AI section then)
/// when the project has a repository.
fn pair_h(repo: bool) -> f32 {
    if repo { SEC_H } else { ROW_H + 2.0 * SEC_PAD }
}
/// The plus button under the pairs (as high as the bar on top).
const ADD_H: f32 = GRIP_H;

/// The panel's height at 100 %: 195 for tidydoo / markodoo; recodoo 315, or 379 with Dual Stage on, 35 more for each
/// project/branch pair after the first, 29 more for each pair with a Branch box, and 29 with the button for the recodoos
/// that wait for AI2, and 58 with the settings for issues. `pairs`: whether each has a Branch box.
pub fn panel_h(reco_rows: bool, dual: bool, issues: bool, pairs: &[bool], waiting: bool) -> f32 {
    let row = ROW_H + GAP;
    // the grip, the top row, and the line under it with a gap above and below
    let mut h = GAP + GRIP_H + GAP + TOP_H + GAP + GAP;
    if reco_rows {
        h += row; // Dual Stage, AI2 at once, Issues, Recording
        h += if issues { 2.0 * row } else { 0.0 }; // Screenshots, File only, Manual review; Priority
        h += if dual { 2.0 } else { 1.0 } * (SEC_H + GAP);
        let pairs = if pairs.is_empty() { &[false] } else { pairs };
        h += pairs.iter().map(|repo| pair_h(*repo) + GAP).sum::<f32>() + ADD_H + GAP;
        h += row; // name
        h += if waiting { row } else { 0.0 };
    } else {
        h += 2.0 * row;
    }
    h + row + BTN_H + PAD // timer, buttons
}

pub fn margin(scale: f32) -> f32 {
    MARGIN * scale
}

struct Ctx<'a> {
    c: &'a skia_safe::Canvas,
    v: &'a View,
    s: f32,
    regions: Vec<(Hit, [f32; 4])>,
}

impl Ctx<'_> {
    fn state(&self, hit: Hit) -> (bool, bool) {
        (self.v.hover == Some(hit), self.v.pressed == Some(hit))
    }

    /// A raised button's face. `on`: chosen (it shines in `tint`); `enabled` false: dim. Returns its icon's colour.
    fn button_face(&mut self, hit: Hit, r: [f32; 4], tint: Color, on: bool, enabled: bool) -> Color {
        let (hover, press) = self.state(hit);
        let s = self.s;
        let rr = RRect::new_rect_xy(rect(r), 7.0 * s, 7.0 * s);
        let back = if on {
            soft(tint, if press { 0x48 } else if hover { 0x38 } else { 0x26 })
        } else if press && enabled {
            PRESS
        } else if hover && enabled {
            HOVER
        } else {
            RAISED
        };
        self.c.draw_rrect(rr, &paint(back));
        let edge = if on { soft(tint, 0xC0) } else if hover && enabled { BORDER_STRONG } else { BORDER };
        self.c.draw_rrect(RRect::new_rect_xy(rect(r).with_inset((0.5 * s, 0.5 * s)), 7.0 * s, 7.0 * s), &stroke(edge, s));
        self.regions.push((hit, r));
        if !enabled { FAINT } else if on { tint } else if hover { TEXT } else { TEXT2 }
    }

    /// A raised icon button. `on`: chosen (tinted with `tint`); `enabled` false: dim.
    fn button(&mut self, hit: Hit, r: [f32; 4], glyph: char, tint: Color, on: bool, enabled: bool) {
        let col = self.button_face(hit, r, tint, on, enabled);
        centred(self.c, &glyph.to_string(), &icon_font(15.0 * self.s), col, r);
    }

    /// One of recodoo's on/off buttons (Dual Stage, AI2 at once, Issues, those for issues): an icon, no title; on, it shines orange as
    /// the chosen mode's button does in its colour. Dim (and never shining) when it can't be on.
    fn toggle(&mut self, hit: Hit, r: [f32; 4], on: bool, enabled: bool) {
        let col = self.button_face(hit, r, TOGGLE_COLOR, on && enabled, enabled);
        let s = self.s;
        match hit {
            Hit::DualStage => stages_icon(self.c, r, col, s),
            Hit::Ai2 => centred(self.c, &icon::BOLT.to_string(), &icon_font(13.5 * s), col, r),
            Hit::Issues => issue_icon(self.c, r, col, s),
            Hit::Recording => record_icon(self.c, r, col, s),
            Hit::FileOnly => centred(self.c, &icon::DOCUMENT.to_string(), &icon_font(13.5 * s), col, r),
            Hit::Review => centred(self.c, &icon::CHECKLIST.to_string(), &icon_font(13.5 * s), col, r),
            _ => centred(self.c, &icon::CAMERA.to_string(), &icon_font(13.5 * s), col, r),
        }
    }

    /// The recording pop-up under its button, as wide as the panel's inside: section titles, and a switch per
    /// setting (orange when on), each level indented; a greyed row says why at its right.
    fn rec_popup(&mut self, x0: f32, top: f32, w: f32, items: &[RecItem], hover: Option<usize>) {
        let s = self.s;
        let lr = [x0, top, w, rec_popup_h(items) * s];
        let mut lsh = paint(argb(0x90, 0x000000));
        lsh.set_mask_filter(MaskFilter::blur(BlurStyle::Normal, 4.0 * s, None));
        self.c.draw_rrect(RRect::new_rect_xy(rect(lr).with_offset((0.0, 2.0 * s)), 7.0 * s, 7.0 * s), &lsh);
        self.c.draw_rrect(RRect::new_rect_xy(rect(lr), 7.0 * s, 7.0 * s), &paint(RAISED));
        self.c.draw_rrect(RRect::new_rect_xy(rect(lr).with_inset((0.5 * s, 0.5 * s)), 7.0 * s, 7.0 * s), &stroke(soft(TOGGLE_COLOR, 0x90), s));
        self.regions.push((Hit::RecPanel, lr));
        let f = ui_font(12.0 * s);
        let hf = ui_font(10.5 * s);
        let nf = ui_font(10.0 * s);
        let mut y = lr[1] + 4.0 * s;
        for (i, it) in items.iter().enumerate() {
            let ind = it.level as f32 * REC_INDENT * s;
            if it.header {
                let r = [lr[0] + 8.0 * s + ind - REC_INDENT * s * 0.5, y, lr[2] - 16.0 * s - ind, REC_HEAD_H * s];
                text_left(self.c, &fit(&hf, &it.label.to_uppercase(), r[2]), &hf, if it.enabled { soft(TOGGLE_COLOR, 0xD0) } else { FAINT }, r[0], r);
                y += REC_HEAD_H * s;
                continue;
            }
            let ir = [lr[0] + 3.0 * s + ind, y, lr[2] - 6.0 * s - ind, REC_ITEM_H * s];
            if hover == Some(i) && it.enabled {
                self.c.draw_rrect(RRect::new_rect_xy(rect(ir), 5.0 * s, 5.0 * s), &paint(HOVER));
            }
            // The switch: a small pill, its knob right and orange when on.
            let sw = [ir[0] + 4.0 * s, ir[1] + ir[3] / 2.0 - 5.0 * s, 18.0 * s, 10.0 * s];
            let on_col = if it.enabled { TOGGLE_COLOR } else { soft(TOGGLE_COLOR, 0x60) };
            let track = if it.on { soft(on_col, 0x55) } else { INSET };
            self.c.draw_rrect(RRect::new_rect_xy(rect(sw), 5.0 * s, 5.0 * s), &paint(track));
            self.c.draw_rrect(RRect::new_rect_xy(rect(sw).with_inset((0.5 * s, 0.5 * s)), 5.0 * s, 5.0 * s), &stroke(if it.on { on_col } else { BORDER_STRONG }, 0.8 * s));
            let kx = if it.on { sw[0] + sw[2] - 5.0 * s } else { sw[0] + 5.0 * s };
            self.c.draw_circle((kx, sw[1] + sw[3] / 2.0), 3.6 * s, &paint(if it.on { on_col } else if it.enabled { TEXT2 } else { FAINT }));
            let note_w = if it.note.is_empty() { 0.0 } else { nf.measure_str(&it.note, None).0.min(ir[2] * 0.42) };
            if note_w > 0.0 {
                text_left(self.c, &fit(&nf, &it.note, note_w + 0.5), &nf, FAINT, ir[0] + ir[2] - note_w - 5.0 * s, ir);
            }
            let lx = sw[0] + sw[2] + 7.0 * s;
            let room = ir[0] + ir[2] - lx - if note_w > 0.0 { note_w + 9.0 * s } else { 4.0 * s };
            text_left(self.c, &fit(&f, &it.label, room), &f, if it.enabled { TEXT } else { MUTED }, lx, ir);
            if it.enabled {
                self.regions.push((Hit::RecItem(i), ir));
            }
            y += REC_ITEM_H * s;
        }
    }

    /// The recodoos that wait for AI2, over the rows above their button, the newest on top: each with its name, its
    /// project and age, and two buttons (copy, start AI2). When there are more than fit under `top`, the wheel scrolls.
    fn wait_popup(&mut self, anchor: [f32; 4], items: &[WaitItem], scroll: usize, top: f32) {
        let s = self.s;
        let row_h = WAIT_ROW_H * s;
        let bottom = anchor[1] - 2.0 * s;
        let fits = (((bottom - top - 8.0 * s) / row_h).floor().max(1.0) as usize).min(items.len());
        let first = scroll.min(items.len() - fits);
        let h = fits as f32 * row_h + 6.0 * s;
        let lr = [anchor[0], bottom - h, anchor[2], h];
        let mut lsh = paint(argb(0x90, 0x000000));
        lsh.set_mask_filter(MaskFilter::blur(BlurStyle::Normal, 4.0 * s, None));
        self.c.draw_rrect(RRect::new_rect_xy(rect(lr).with_offset((0.0, 2.0 * s)), 7.0 * s, 7.0 * s), &lsh);
        self.c.draw_rrect(RRect::new_rect_xy(rect(lr), 7.0 * s, 7.0 * s), &paint(RAISED));
        self.c.draw_rrect(RRect::new_rect_xy(rect(lr).with_inset((0.5 * s, 0.5 * s)), 7.0 * s, 7.0 * s), &stroke(soft(AI2_COLOR, 0x90), s));
        self.regions.push((Hit::WaitPanel, lr));
        let bar = if items.len() > fits { 5.0 * s } else { 0.0 };
        let (f, nf) = (ui_font(12.0 * s), ui_font(10.0 * s));
        for (n, (i, it)) in items.iter().enumerate().skip(first).take(fits).enumerate() {
            let r = [lr[0] + 3.0 * s, lr[1] + 3.0 * s + n as f32 * row_h, lr[2] - 6.0 * s - bar, row_h];
            if [Hit::WaitRow(i), Hit::WaitCopy(i), Hit::WaitRun(i)].map(Some).contains(&self.v.hover) {
                self.c.draw_rrect(RRect::new_rect_xy(rect(r), 5.0 * s, 5.0 * s), &paint(HOVER));
            }
            self.regions.push((Hit::WaitRow(i), r));
            let side = 24.0 * s;
            let by = r[1] + (row_h - side) / 2.0;
            let run = [r[0] + r[2] - side - 4.0 * s, by, side, side];
            let copy = [run[0] - side - 4.0 * s, by, side, side];
            let room = copy[0] - r[0] - 11.0 * s;
            text_left(self.c, &fit(&f, &it.label, room), &f, TEXT, r[0] + 6.0 * s, [r[0], r[1] + 2.0 * s, room, 16.0 * s]);
            text_left(self.c, &fit(&nf, &it.note, room), &nf, MUTED, r[0] + 6.0 * s, [r[0], r[1] + 16.0 * s, room, 13.0 * s]);
            for (hit, br, glyph) in [(Hit::WaitCopy(i), copy, icon::COPY), (Hit::WaitRun(i), run, icon::PLAY)] {
                let col = self.button_face(hit, br, AI2_COLOR, self.v.hover == Some(hit), true);
                centred(self.c, &glyph.to_string(), &icon_font(12.0 * s), col, br);
            }
        }
        if bar > 0.0 {
            let (y0, room) = (lr[1] + 5.0 * s, h - 10.0 * s);
            let part = |n: usize| room * n as f32 / items.len() as f32;
            let r = [lr[0] + lr[2] - 7.0 * s, y0 + part(first), 3.0 * s, part(fits)];
            self.c.draw_rrect(RRect::new_rect_xy(rect(r), 1.5 * s, 1.5 * s), &paint(FAINT));
        }
    }

    fn slider(&mut self, hit: Hit, reset: Hit, r: [f32; 4], st: &Steps, tint: Color) {
        let s = self.s;
        // The value at the left.
        let label_r = [r[0], r[1], LABEL_W * s, r[3]];
        let f = ui_font(12.5 * s);
        text_left(self.c, &fit(&f, &capital(st.label()), LABEL_W * s), &f, TEXT, r[0] + 2.0 * s, label_r);
        // The reset button at the right.
        let rb = [r[0] + r[2] - ROW_H * s, r[1], ROW_H * s, r[3]];
        let at_default = st.pos == st.default;
        self.button(reset, rb, icon::UNDO, tint, false, !at_default);
        // The track between them.
        let tx0 = r[0] + LABEL_W * s + 8.0 * s;
        let tx1 = rb[0] - 10.0 * s;
        let cy = r[1] + r[3] / 2.0;
        let n = st.labels.len().max(2);
        let x_of = |i: usize| tx0 + (tx1 - tx0) * i as f32 / (n - 1) as f32;
        let (hover, press) = self.state(hit);
        self.c.draw_rrect(RRect::new_rect_xy(Rect::from_ltrb(tx0 - 2.0 * s, cy - 2.0 * s, tx1 + 2.0 * s, cy + 2.0 * s), 2.0 * s, 2.0 * s), &paint(INSET));
        self.c.draw_rrect(
            RRect::new_rect_xy(Rect::from_ltrb(tx0 - 2.0 * s, cy - 2.0 * s, tx1 + 2.0 * s, cy + 2.0 * s), 2.0 * s, 2.0 * s),
            &stroke(BORDER_STRONG, 0.8 * s),
        );
        let kx = x_of(st.pos.min(n - 1));
        self.c.draw_rrect(RRect::new_rect_xy(Rect::from_ltrb(tx0 - 2.0 * s, cy - 2.0 * s, kx, cy + 2.0 * s), 2.0 * s, 2.0 * s), &paint(soft(tint, 0xB0)));
        for i in 0..n {
            let col = if i == st.default { MUTED } else { BORDER_STRONG };
            self.c.draw_circle((x_of(i), cy + 7.0 * s), if i == st.default { 1.6 * s } else { 1.2 * s }, &paint(col));
        }
        let kr = if press { 7.0 } else if hover { 6.5 } else { 5.5 } * s;
        self.c.draw_circle((kx, cy), kr + 1.0 * s, &paint(soft(Color::BLACK, 0x70)));
        self.c.draw_circle((kx, cy), kr, &paint(if hover || press { ACCENT_LIGHT } else { TEXT2 }));
        self.c.draw_circle((kx, cy), kr * 0.45, &paint(tint));
        self.regions.push((hit, [tx0 - 8.0 * s, r[1], tx1 - tx0 + 16.0 * s, r[3]]));
    }

    /// A sunken field (the project list's box, the name).
    fn field(&mut self, hit: Hit, r: [f32; 4], glyph: char, text: &str, placeholder: bool, editing: bool, tint: Color) {
        let s = self.s;
        let (hover, _) = self.state(hit);
        let rr = RRect::new_rect_xy(rect(r), 6.0 * s, 6.0 * s);
        self.c.draw_rrect(rr, &paint(INSET));
        let edge = if editing { tint } else if hover { BORDER_STRONG } else { BORDER };
        self.c.draw_rrect(RRect::new_rect_xy(rect(r).with_inset((0.5 * s, 0.5 * s)), 6.0 * s, 6.0 * s), &stroke(edge, if editing { 1.3 * s } else { s }));
        let ir = [r[0] + 2.0 * s, r[1], r[3], r[3]];
        centred(self.c, &glyph.to_string(), &icon_font(11.5 * s), if editing { tint } else { FAINT }, ir);
        let f = ui_font(12.5 * s);
        let x = r[0] + r[3] + 4.0 * s;
        let listed = matches!(hit, Hit::Project(_) | Hit::Branch(_) | Hit::Priority);
        let w = r[2] - r[3] - 8.0 * s - if listed { 16.0 * s } else { 0.0 };
        let shown = fit(&f, text, w);
        text_left(self.c, &shown, &f, if placeholder { MUTED } else { TEXT }, x, r);
        if editing && self.v.caret_on && hit == Hit::Name {
            let before: String = text.chars().take(self.v.caret).collect();
            let cx = x + if placeholder { 0.0 } else { f.measure_str(&before, None).0 } + 0.5 * s;
            self.c.draw_line((cx, r[1] + 5.0 * s), (cx, r[1] + r[3] - 5.0 * s), &stroke(TEXT, 1.2 * s));
        }
        if matches!(hit, Hit::Branch(_)) {
            branch_icon(self.c, ir, if editing { tint } else { FAINT }, s);
        }
        if hit == Hit::Priority {
            centred(self.c, &icon::FLAG.to_string(), &icon_font(11.5 * s), priority_color(self.v.priority), ir);
        }
        if listed {
            let cr = [r[0] + r[2] - 20.0 * s, r[1], 16.0 * s, r[3]];
            centred(self.c, &icon::DOWN.to_string(), &icon_font(9.5 * s), if hover { TEXT } else { MUTED }, cr);
        }
        self.regions.push((hit, r));
    }

    /// The bar on top: raised, lit from above, with an engraved groove in the middle (a place to grab).
    fn grip(&mut self, r: [f32; 4]) {
        let s = self.s;
        let (hover, press) = self.state(Hit::Grip);
        let round = r[3] / 2.0;
        let rr = RRect::new_rect_xy(rect(r), round, round);
        let (top, bottom) = if press { (rgb(0x1c212b), rgb(0x252b38)) } else if hover { (rgb(0x2c3342), rgb(0x1b1f28)) } else { (rgb(0x242a36), rgb(0x161a21)) };
        let mut fill = paint(top);
        fill.set_shader(gradient_shader::linear((Point::new(0.0, r[1]), Point::new(0.0, r[1] + r[3])), &[top, bottom][..], None, TileMode::Clamp, None, None));
        self.c.draw_rrect(rr, &fill);
        // The bevel: light along the top edge, dark along the bottom one.
        let mut edge = stroke(BORDER, 0.9 * s);
        edge.set_shader(gradient_shader::linear(
            (Point::new(0.0, r[1]), Point::new(0.0, r[1] + r[3])),
            &[argb(if press { 0x30 } else { 0x70 }, 0x9aa4ba), argb(0x00, 0x9aa4ba), argb(0x00, 0x000000), argb(0xC0, 0x05070a)][..],
            Some(&[0.0, 0.45, 0.55, 1.0][..]),
            TileMode::Clamp,
            None,
            None,
        ));
        self.c.draw_rrect(RRect::new_rect_xy(rect(r).with_inset((0.45 * s, 0.45 * s)), round, round), &edge);
        // The groove: a dark line with a light one under it.
        let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        let half = 22.0 * s;
        let mut dark = stroke(argb(0xE0, 0x07090d), 1.2 * s);
        dark.set_stroke_cap(skia_safe::paint::Cap::Round);
        self.c.draw_line((cx - half, cy - 0.5 * s), (cx + half, cy - 0.5 * s), &dark);
        let mut light = stroke(argb(if hover { 0x80 } else { 0x55 }, 0xb9bfcb), 0.8 * s);
        light.set_stroke_cap(skia_safe::paint::Cap::Round);
        self.c.draw_line((cx - half, cy + 0.8 * s), (cx + half, cy + 0.8 * s), &light);
        self.regions.push((Hit::Grip, r));
    }

    /// An open drop-down list under (or over, near the panel's bottom) its box: the chosen entry marked, each one's
    /// icon (the project list) before its text and its note at the right.
    #[allow(clippy::too_many_arguments)]
    fn list(&mut self, anchor: [f32; 4], items: &[ListItem], chosen: usize, hover: Option<usize>, hit: fn(usize) -> Hit, tint: Color, bottom: f32, top: f32) {
        let s = self.s;
        let item_h = 20.0 * s;
        let lh = items.len() as f32 * item_h + 6.0 * s;
        let mut ly = anchor[1] + anchor[3] + 2.0 * s;
        if ly + lh > bottom - 2.0 * s {
            ly = (bottom - 2.0 * s - lh).max(top + 2.0 * s);
        }
        let lr = [anchor[0], ly, anchor[2], lh];
        let mut lsh = paint(argb(0x90, 0x000000));
        lsh.set_mask_filter(MaskFilter::blur(BlurStyle::Normal, 4.0 * s, None));
        self.c.draw_rrect(RRect::new_rect_xy(rect(lr).with_offset((0.0, 2.0 * s)), 7.0 * s, 7.0 * s), &lsh);
        self.c.draw_rrect(RRect::new_rect_xy(rect(lr), 7.0 * s, 7.0 * s), &paint(RAISED));
        self.c.draw_rrect(RRect::new_rect_xy(rect(lr).with_inset((0.5 * s, 0.5 * s)), 7.0 * s, 7.0 * s), &stroke(BORDER_STRONG, s));
        self.regions.push((Hit::Panel, lr));
        let f = ui_font(12.5 * s);
        let nf = ui_font(10.5 * s);
        for (i, it) in items.iter().enumerate() {
            let ir = [lr[0] + 3.0 * s, lr[1] + 3.0 * s + i as f32 * item_h, lr[2] - 6.0 * s, item_h];
            let is_chosen = i == chosen;
            if hover == Some(i) {
                self.c.draw_rrect(RRect::new_rect_xy(rect(ir), 5.0 * s, 5.0 * s), &paint(HOVER));
            }
            if is_chosen {
                self.c.draw_circle((ir[0] + 8.0 * s, ir[1] + ir[3] / 2.0), 2.5 * s, &paint(tint));
            }
            let note_w = if it.note.is_empty() { 0.0 } else { nf.measure_str(&it.note, None).0.min(ir[2] * 0.45) };
            if note_w > 0.0 {
                let shown = fit(&nf, &it.note, note_w + 0.5);
                text_left(self.c, &shown, &nf, FAINT, ir[0] + ir[2] - note_w - 6.0 * s, ir);
            }
            let icon_w = if let Some(kind) = it.kind {
                kind_icon(self.c, kind, [ir[0] + 15.0 * s, ir[1], 16.0 * s, ir[3]], tint, s);
                19.0 * s
            } else {
                0.0
            };
            let room = ir[2] - 24.0 * s - icon_w - if note_w > 0.0 { note_w + 10.0 * s } else { 0.0 };
            let col = if is_chosen { tint } else if it.dim { MUTED } else { TEXT };
            text_left(self.c, &fit(&f, &it.label, room), &f, col, ir[0] + 18.0 * s + icon_w, ir);
            self.regions.push((hit(i), ir));
        }
    }

    /// A framed section in its own colour, with its title written upwards in a box along the left edge.
    fn section(&mut self, r: [f32; 4], title: &str, col: Color) {
        let s = self.s;
        let rr = RRect::new_rect_xy(rect(r), 7.0 * s, 7.0 * s);
        self.c.draw_rrect(rr, &paint(soft(col, 0x10)));
        self.c.draw_rrect(RRect::new_rect_xy(rect(r).with_inset((0.5 * s, 0.5 * s)), 7.0 * s, 7.0 * s), &stroke(soft(col, 0x58), s));
        let lr = [r[0] + SEC_PAD * s, r[1] + SEC_PAD * s, SEC_LABEL_W * s, r[3] - 2.0 * SEC_PAD * s];
        self.c.draw_rrect(RRect::new_rect_xy(rect(lr), 4.0 * s, 4.0 * s), &paint(soft(col, 0x2C)));
        self.c.draw_rrect(RRect::new_rect_xy(rect(lr).with_inset((0.5 * s, 0.5 * s)), 4.0 * s, 4.0 * s), &stroke(soft(col, 0x90), s));
        // The title, turned a quarter to the left (read from the bottom up), centred in the box.
        let f = font(&["Segoe UI Variable Text", "Segoe UI"], FontStyle::bold(), 10.0 * s);
        let shown = fit(&f, title, lr[3] - 4.0 * s);
        let (_, b) = f.measure_str(&shown, None);
        self.c.save();
        self.c.translate((lr[0] + lr[2] / 2.0, lr[1] + lr[3] / 2.0));
        self.c.rotate(-90.0, None);
        self.c.draw_str(&shown, (-(b.left + b.right) / 2.0, -(b.top + b.bottom) / 2.0), &f, &paint(col));
        self.c.restore();
    }
}

/// The frame around a project/branch pair, in the colour of the fields' own edges.
fn pair_frame(c: &skia_safe::Canvas, r: [f32; 4], s: f32) {
    c.draw_rrect(RRect::new_rect_xy(rect(r), 7.0 * s, 7.0 * s), &paint(soft(MUTED, 0x12)));
    c.draw_rrect(RRect::new_rect_xy(rect(r).with_inset((0.5 * s, 0.5 * s)), 7.0 * s, 7.0 * s), &stroke(soft(MUTED, 0x60), s));
}

/// A project's icon (`Kind`), in the list and in its box.
fn kind_icon(c: &skia_safe::Canvas, kind: Kind, r: [f32; 4], tint: Color, s: f32) {
    match kind {
        Kind::Repo => repo_icon(c, r, tint, s),
        Kind::NoRepo => centred(c, &icon::FOLDER.to_string(), &icon_font(11.5 * s), FAINT, r),
        Kind::Auto => centred(c, &icon::ROBOT.to_string(), &icon_font(11.5 * s), MUTED, r),
    }
}

/// A repository: a closed book with a ribbon hanging out at the bottom, as GitHub marks one.
fn repo_icon(c: &skia_safe::Canvas, r: [f32; 4], col: Color, s: f32) {
    let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    let (l, t, rt, b) = (cx - 4.5 * s, cy - 5.5 * s, cx + 4.5 * s, cy + 4.5 * s);
    let line = stroke(col, 1.2 * s);
    let mut p = skia_safe::PathBuilder::new();
    // the cover: round at the spine (left), its lower edge open where the ribbon is
    p.move_to((cx - 2.0 * s, b));
    p.line_to((l + 1.5 * s, b));
    p.quad_to((l, b), (l, b - 1.5 * s));
    p.line_to((l, t + 1.5 * s));
    p.quad_to((l, t), (l + 1.5 * s, t));
    p.line_to((rt, t));
    p.line_to((rt, b));
    p.line_to((cx + 2.5 * s, b));
    c.draw_path(&p.detach(), &line);
    // the pages' edge
    c.draw_line((l, b - 3.0 * s), (rt, b - 3.0 * s), &line);
    // the ribbon
    let mut p = skia_safe::PathBuilder::new();
    let (x0, x1, y1) = (cx - 1.7 * s, cx + 1.7 * s, b + 2.2 * s);
    p.move_to((x0, b - 1.4 * s));
    p.line_to((x1, b - 1.4 * s));
    p.line_to((x1, y1));
    p.line_to((cx, y1 - 1.4 * s));
    p.line_to((x0, y1));
    p.close();
    c.draw_path(&p.detach(), &paint(col));
}

/// A small git branch: two commits on a line and one on a branch off it.
fn branch_icon(c: &skia_safe::Canvas, r: [f32; 4], col: Color, s: f32) {
    let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    let (x0, x1) = (cx - 3.0 * s, cx + 3.5 * s);
    let (y0, y1) = (cy - 4.5 * s, cy + 4.5 * s);
    let line = stroke(col, 1.1 * s);
    c.draw_line((x0, y0), (x0, y1), &line);
    let mut p = skia_safe::PathBuilder::new();
    p.move_to((x1, cy - 2.5 * s));
    p.cubic_to((x1, cy + 1.0 * s), (x0, cy + 0.5 * s), (x0, cy + 3.0 * s));
    c.draw_path(&p.detach(), &line);
    for (x, y) in [(x0, y0), (x0, y1), (x1, cy - 3.0 * s)] {
        c.draw_circle((x, y), 1.6 * s, &paint(col));
    }
}

/// Dual Stage: two stages, a rounded square each, the first one's arrow pointing at the second.
fn stages_icon(c: &skia_safe::Canvas, r: [f32; 4], col: Color, s: f32) {
    let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    let (side, half) = (6.5 * s, 12.0 * s);
    let line = stroke(col, 1.2 * s);
    for x in [cx - half, cx + half - side] {
        c.draw_rrect(RRect::new_rect_xy(Rect::from_xywh(x, cy - side / 2.0, side, side), 1.8 * s, 1.8 * s), &line);
    }
    let (x0, x1) = (cx - half + side + 2.0 * s, cx + half - side - 1.8 * s);
    let mut arrow = stroke(col, 1.2 * s);
    arrow.set_stroke_cap(skia_safe::paint::Cap::Round);
    c.draw_line((x0, cy), (x1, cy), &arrow);
    let mut p = skia_safe::PathBuilder::new();
    p.move_to((x1 - 2.2 * s, cy - 2.2 * s));
    p.line_to((x1, cy));
    p.line_to((x1 - 2.2 * s, cy + 2.2 * s));
    arrow.set_stroke_join(skia_safe::paint::Join::Round);
    c.draw_path(&p.detach(), &arrow);
}

/// Issues: GitHub's open-issue mark, a ring with a dot in its middle.
/// The Recording button's icon: a ring with a dot (a recorder's "record").
fn record_icon(c: &skia_safe::Canvas, r: [f32; 4], col: Color, s: f32) {
    let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    c.draw_circle((cx, cy), 6.5 * s, &stroke(col, 1.5 * s));
    c.draw_circle((cx, cy), 3.0 * s, &paint(col));
}

fn issue_icon(c: &skia_safe::Canvas, r: [f32; 4], col: Color, s: f32) {
    let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    c.draw_circle((cx, cy), 5.6 * s, &stroke(col, 1.3 * s));
    c.draw_circle((cx, cy), 1.5 * s, &paint(col));
}

fn capital(s: &str) -> String {
    if s == "xhigh" {
        return "xHigh".into();
    }
    let mut c = s.chars();
    match c.next() {
        Some(f) if s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') && s.len() > 3 && !s.contains('-') => {
            f.to_uppercase().collect::<String>() + c.as_str()
        }
        _ => s.to_string(),
    }
}

fn read_pixels(surface: &mut skia_safe::Surface, w: i32, h: i32) -> Vec<u8> {
    let info = ImageInfo::new_n32_premul((w, h), None);
    let row = w as usize * 4;
    let mut pixels = vec![0u8; row * h as usize];
    assert!(surface.read_pixels(&info, &mut pixels, row, (0, 0)), "the picture can be read");
    pixels
}

/// Lays the full menu out and draws it.
pub fn full(v: &View) -> Picture {
    let s = v.scale.max(0.5);
    let reco = v.reco_rows();
    let has_branch: Vec<bool> = v.pairs.iter().map(|p| p.kind == Kind::Repo).collect();
    let (pw, ph, m) = (PANEL_W * s, panel_h(reco, v.two(), v.filing(), &has_branch, !v.waiting.is_empty()) * s, MARGIN * s);
    // recodoo's recording pop-up hangs under its button (the row under the top one), below the panel if it must.
    let rec_top = m + (GAP + GRIP_H + GAP + TOP_H + GAP + GAP + ROW_H) * s + 2.0 * s;
    let rec_bottom = if reco && v.rec_open { rec_top + (rec_popup_h(&v.rec_items) + 6.0) * s } else { 0.0 };
    let (w, h) = ((pw + 2.0 * m).ceil() as i32, (ph + 2.0 * m).max(rec_bottom + m).ceil() as i32);
    let mut surface = surfaces::raster_n32_premul((w, h)).expect("a picture of this size can be made");
    let c = surface.canvas();
    c.clear(Color::TRANSPARENT);
    let panel = Rect::from_xywh(m, m, pw, ph);
    let round = 10.0 * s;
    // A soft shadow below, then the panel.
    let mut sh = paint(argb(0x80, 0x000000));
    sh.set_mask_filter(MaskFilter::blur(BlurStyle::Normal, 5.0 * s, None));
    c.draw_rrect(RRect::new_rect_xy(panel.with_offset((0.0, 4.0 * s)).with_inset((2.0 * s, 0.0)), round, round), &sh);
    let mut sh2 = paint(argb(0x50, 0x000000));
    sh2.set_mask_filter(MaskFilter::blur(BlurStyle::Normal, 1.5 * s, None));
    c.draw_rrect(RRect::new_rect_xy(panel.with_offset((0.0, 1.0 * s)), round, round), &sh2);
    c.draw_rrect(RRect::new_rect_xy(panel, round, round), &paint(PANEL));
    c.draw_rrect(RRect::new_rect_xy(panel.with_inset((0.5 * s, 0.5 * s)), round, round), &stroke(BORDER_STRONG, s));

    let mut x = Ctx { c, v, s, regions: vec![(Hit::Panel, [m, m, pw, ph])] };
    let tint = v.mode.map(mode_color).unwrap_or(ACCENT);
    let inner_x = m + PAD * s;
    let inner_w = pw - 2.0 * PAD * s;
    let mut y = m + GAP * s;

    // The bevelled bar on top: a free place to drag the menu by. The rows below are a gap apart, as the project
    // and branch boxes are; the line under the top row has a whole gap above and below it.
    x.grip([inner_x, y, inner_w, GRIP_H * s]);
    y += (GRIP_H + GAP) * s;

    // Top row: the three modes and the eye.
    let bw = (inner_w - 3.0 * GAP * s) / 4.0;
    for (i, mode) in [Mode::Tidy, Mode::Marko, Mode::Reco].into_iter().enumerate() {
        let r = [inner_x + i as f32 * (bw + GAP * s), y, bw, TOP_H * s];
        let on = v.mode == Some(mode);
        let enabled = !v.running || on;
        x.button(Hit::Mode(mode), r, mode_icon(mode), mode_color(mode), on, enabled);
    }
    let er = [inner_x + 3.0 * (bw + GAP * s), y, bw, TOP_H * s];
    x.button(Hit::Eye, er, icon::EYE, ACCENT, false, true);
    y += (TOP_H + GAP) * s;
    // A thin line under the top row, a gap above it and a gap below.
    x.c.draw_line((inner_x, y), (inner_x + inner_w, y), &stroke(BORDER, s));
    y += GAP * s;

    // Model and effort: the writer's (tidydoo, markodoo); recodoo: the row of on/off buttons (Dual Stage ... Recording), with
    // Issues on the row of its settings,
    // then AI1's and AI2's in two framed sections, or (Dual Stage off: one AI files the recodoo and carries it out)
    // only the AI2 section, as SOLO AI.
    let row = |y: f32| [inner_x, y, inner_w, ROW_H * s];
    let mut priority_box = None;
    if reco {
        let of = |n: usize, i: usize, y: f32| {
            let bw = (inner_w - (n - 1) as f32 * GAP * s) / n as f32;
            [inner_x + i as f32 * (bw + GAP * s), y, bw, ROW_H * s]
        };
        x.toggle(Hit::DualStage, of(4, 0, y), v.two(), !v.only_files());
        x.toggle(Hit::Ai2, of(4, 1, y), v.ai2, v.two());
        x.toggle(Hit::Issues, of(4, 2, y), v.issues, v.issues_enabled);
        x.toggle(Hit::Recording, of(4, 3, y), v.rec_open, true);
        y += (ROW_H + GAP) * s;
        if v.filing() {
            x.toggle(Hit::Screenshots, of(3, 0, y), v.screenshots, true);
            x.toggle(Hit::FileOnly, of(3, 1, y), v.file_only, true);
            x.toggle(Hit::Review, of(3, 2, y), v.review, true);
            y += (ROW_H + GAP) * s;
            let r = row(y);
            x.field(Hit::Priority, r, ' ', &format!("Priority: {}", PRIORITIES[v.priority.min(3)]), false, v.priority_open, priority_color(v.priority));
            priority_box = Some(r);
            y += (ROW_H + GAP) * s;
        }
        let (a1m, a1e) = (v.ai1_model.clone(), v.ai1_effort.clone());
        let (m2, e2) = (v.model.clone(), v.effort.clone());
        let mut secs = vec![("AI2: Task", AI2_COLOR, Slot::Main, &m2, &e2)];
        if v.dual || v.only_files() {
            secs.insert(0, ("AI1: Filter", AI1_COLOR, Slot::Ai1, &a1m, &a1e));
            // Nobody carries it out now.
            secs.truncate(if v.only_files() { 1 } else { 2 });
        } else {
            secs[0].0 = "SOLO AI";
        }
        for (title, col, slot, md, ef) in secs {
            let sr = [inner_x, y, inner_w, SEC_H * s];
            x.section(sr, title, col);
            let sx = sr[0] + (SEC_PAD + SEC_LABEL_W + GAP) * s;
            let sw = sr[0] + sr[2] - SEC_PAD * s - sx;
            let y0 = sr[1] + SEC_PAD * s;
            x.slider(Hit::ModelSlider(slot), Hit::ModelReset(slot), [sx, y0, sw, ROW_H * s], md, col);
            x.slider(Hit::EffortSlider(slot), Hit::EffortReset(slot), [sx, y0 + (ROW_H + GAP) * s, sw, ROW_H * s], ef, col);
            y += (SEC_H + GAP) * s;
        }
    } else {
        let model = v.model.clone();
        x.slider(Hit::ModelSlider(Slot::Main), Hit::ModelReset(Slot::Main), row(y), &model, tint);
        y += (ROW_H + GAP) * s;
        let effort = v.effort.clone();
        x.slider(Hit::EffortSlider(Slot::Main), Hit::EffortReset(Slot::Main), row(y), &effort, tint);
        y += (ROW_H + GAP) * s;
    }

    // recodoo: the project/branch pairs, each in its frame (the branch only for a project with a repository; a button
    // at the frame's right to take the pair out, when there is more than one), the plus button for one more, and the
    // name.
    let one = [PairView::default()];
    let pairs: &[PairView] = if v.pairs.is_empty() { &one } else { &v.pairs };
    let mut boxes = Vec::new();
    if reco {
        for (i, p) in pairs.iter().enumerate() {
            let repo = p.kind == Kind::Repo;
            let fr = [inner_x, y, inner_w, pair_h(repo) * s];
            pair_frame(x.c, fr, s);
            let mut fw = inner_w - 2.0 * SEC_PAD * s;
            if pairs.len() > 1 {
                let xr = [fr[0] + fr[2] - (SEC_PAD + SEC_LABEL_W) * s, fr[1] + SEC_PAD * s, SEC_LABEL_W * s, fr[3] - 2.0 * SEC_PAD * s];
                let hit = Hit::RemovePair(i);
                x.button_face(hit, xr, DANGER, false, true);
                centred(x.c, &icon::CLOSE.to_string(), &icon_font(8.0 * s), if v.hover == Some(hit) { DANGER } else { MUTED }, xr);
                fw -= (SEC_LABEL_W + SEC_PAD) * s;
            }
            let pr = [fr[0] + SEC_PAD * s, fr[1] + SEC_PAD * s, fw, ROW_H * s];
            let auto = p.kind == Kind::Auto;
            x.field(Hit::Project(i), pr, ' ', if auto { "AUTO" } else { &p.project }, auto, v.project_open == Some(i), tint);
            kind_icon(x.c, p.kind, [pr[0] + 2.0 * s, pr[1], pr[3], pr[3]], tint, s);
            let br = repo.then(|| [pr[0], pr[1] + (ROW_H + GAP) * s, fw, ROW_H * s]);
            if let Some(br) = br {
                let shown = p.branches.get(p.branch).map(|b| b.label.clone()).unwrap_or_else(|| "AUTO".into());
                x.field(Hit::Branch(i), br, ' ', &shown, p.branch == 0, v.branch_open == Some(i), tint);
            }
            boxes.push((pr, br));
            y += fr[3] + GAP * s;
        }
        let ar = [inner_x, y, inner_w, ADD_H * s];
        let col = x.button_face(Hit::AddPair, ar, tint, false, v.can_add);
        centred(x.c, &icon::ADD.to_string(), &icon_font(10.0 * s), col, ar);
        y += (ADD_H + GAP) * s;
        let nr = row(y);
        let empty = v.name.is_empty();
        let shown = if empty && !v.name_editing { "AI will choose".to_string() } else { v.name.clone() };
        x.field(Hit::Name, nr, icon::RENAME, &shown, empty && !v.name_editing, v.name_editing, tint);
        y += (ROW_H + GAP) * s;
    }

    // The timer and the microphone's level.
    let tr = row(y);
    let dot = match v.phase {
        Phase::Recording if v.dot_on => DANGER,
        Phase::Recording => soft(DANGER, 0x60),
        Phase::Paused => STAR,
        Phase::Starting => soft(STAR, if v.dot_on { 0xFF } else { 0x60 }),
        Phase::Idle => FAINT,
    };
    x.c.draw_circle((tr[0] + 7.0 * s, tr[1] + tr[3] / 2.0), 4.0 * s, &paint(dot));
    let tf = mono_font(14.0 * s);
    let time_col = if v.phase == Phase::Idle { MUTED } else { TEXT };
    text_left(x.c, &v.timer, &tf, time_col, tr[0] + 16.0 * s, tr);
    let timer_w = 62.0 * s;
    x.regions.push((Hit::Timer, [tr[0], tr[1], timer_w, tr[3]]));
    let mr = [tr[0] + timer_w + 4.0 * s, tr[1] + 2.0 * s, tr[2] - timer_w - 4.0 * s, tr[3] - 4.0 * s];
    x.c.draw_rrect(RRect::new_rect_xy(rect(mr), 5.0 * s, 5.0 * s), &paint(INSET));
    let bar_w = 2.0 * s;
    let step = 3.5 * s;
    let n = ((mr[2] - 6.0 * s) / step).floor().max(1.0) as usize;
    let cy = mr[1] + mr[3] / 2.0;
    let live = matches!(v.phase, Phase::Recording | Phase::Starting);
    for i in 0..n {
        let lv = v.levels.len().checked_sub(n - i).and_then(|k| v.levels.get(k)).copied().unwrap_or(0.0);
        let hh = ((mr[3] - 6.0 * s) * lv.clamp(0.0, 1.0)).max(1.2 * s) / 2.0;
        let bx = mr[0] + 3.0 * s + i as f32 * step;
        let col = if live { soft(MINOR, (0x70 as f32 + 0x8F as f32 * lv.clamp(0.0, 1.0)) as u8) } else { BORDER_STRONG };
        x.c.draw_rrect(RRect::new_rect_xy(Rect::from_ltrb(bx, cy - hh, bx + bar_w, cy + hh), 1.0 * s, 1.0 * s), &paint(col));
    }
    x.regions.push((Hit::Meter, mr));
    y += (ROW_H + GAP) * s;

    // recodoo: the recodoos that wait for AI2, when there are any.
    let mut wait_box = None;
    if reco && !v.waiting.is_empty() {
        let r = row(y);
        let col = x.button_face(Hit::Waiting, r, AI2_COLOR, v.wait_open, true);
        let f = ui_font(12.0 * s);
        let n = v.waiting.len();
        let text = if n == 1 { "1 recodoo waits for AI2".to_string() } else { format!("{n} recodoos wait for AI2") };
        centred(x.c, &icon::BOLT.to_string(), &icon_font(11.5 * s), AI2_COLOR, [r[0] + 3.0 * s, r[1], r[3], r[3]]);
        text_left(x.c, &text, &f, col, r[0] + r[3] + 4.0 * s, r);
        let chevron = if v.wait_open { icon::DOWN } else { icon::UP };
        centred(x.c, &chevron.to_string(), &icon_font(9.5 * s), col, [r[0] + r[2] - 22.0 * s, r[1], 16.0 * s, r[3]]);
        wait_box = Some(r);
        y += (ROW_H + GAP) * s;
    }

    // Cancel / Quit, Start / Pause / Continue, Send.
    let bw3 = (inner_w - 2.0 * GAP * s) / 3.0;
    let br = |i: usize| [inner_x + i as f32 * (bw3 + GAP * s), y, bw3, BTN_H * s];
    let active = v.phase != Phase::Idle;
    if active {
        let r = br(0);
        if v.cancel_armed {
            x.c.draw_rrect(RRect::new_rect_xy(rect(r), 7.0 * s, 7.0 * s), &paint(soft(DANGER, 0x40)));
            x.c.draw_rrect(RRect::new_rect_xy(rect(r).with_inset((0.5 * s, 0.5 * s)), 7.0 * s, 7.0 * s), &stroke(DANGER, s));
            centred(x.c, &icon::WARN.to_string(), &icon_font(15.0 * s), DANGER, r);
            x.regions.push((Hit::Cancel, r));
        } else {
            x.button(Hit::Cancel, r, icon::DELETE, DANGER, false, true);
            if v.hover == Some(Hit::Cancel) {
                centred(x.c, &icon::DELETE.to_string(), &icon_font(15.0 * s), DANGER, r);
            }
        }
    } else {
        x.button(Hit::Cancel, br(0), icon::CLOSE, DANGER, false, true);
    }
    let mid = br(1);
    match v.phase {
        Phase::Idle => {
            x.button(Hit::Middle, mid, ' ', tint, false, v.mode.is_some());
            // Start: a red recording dot.
            let col = if v.mode.is_some() { DANGER } else { FAINT };
            x.c.draw_circle((mid[0] + mid[2] / 2.0, mid[1] + mid[3] / 2.0), 6.5 * s, &paint(col));
        }
        Phase::Recording | Phase::Starting => x.button(Hit::Middle, mid, icon::PAUSE, tint, false, v.phase == Phase::Recording),
        Phase::Paused => x.button(Hit::Middle, mid, icon::PLAY, STAR, true, true),
    }
    let sr = br(2);
    x.button(Hit::Send, sr, icon::SEND, tint, active, active);

    // The open project or branch list, over the rows below (or above) its box.
    if let Some((i, (pb, _))) = v.project_open.and_then(|i| Some((i, *boxes.get(i)?))) {
        let chosen = v.projects.iter().position(|p| p.label == pairs[i].project).unwrap_or(0);
        x.list(pb, &v.projects, chosen, v.project_hover, Hit::ProjectItem, tint, m + ph, m);
    }
    if let Some((i, bb)) = v.branch_open.and_then(|i| Some((i, boxes.get(i)?.1?))) {
        x.list(bb, &pairs[i].branches, pairs[i].branch, v.branch_hover, Hit::BranchItem, tint, m + ph, m);
    }
    if let Some(r) = priority_box.filter(|_| v.priority_open) {
        let notes = ["before all else", "next", "soon", "when there is time"];
        let items: Vec<ListItem> = PRIORITIES.iter().zip(notes).map(|(p, n)| ListItem { label: p.to_string(), note: n.into(), ..Default::default() }).collect();
        x.list(r, &items, v.priority, v.priority_hover, Hit::PriorityItem, priority_color(v.priority), m + ph, m);
    }
    if reco && v.rec_open {
        let items = v.rec_items.clone();
        x.rec_popup(inner_x, rec_top, inner_w, &items, v.rec_hover);
    }
    if let Some(r) = wait_box.filter(|_| v.wait_open) {
        x.wait_popup(r, &v.waiting, v.wait_scroll, m + GAP * s);
    }

    let regions = std::mem::take(&mut x.regions);
    let pixels = read_pixels(&mut surface, w, h);
    Picture { width: w, height: h, pixels, regions, panel: [m, m, pw, ph] }
}

// --- the reduced widget -------------------------------------------------------------------------------------

pub const WIDGET: i32 = 45;
const WIDGET_BUTTON: f32 = 38.0;

/// The widget's bright border shows the state: mint while recording, amber while starting or paused, light purple
/// otherwise.
pub fn widget(phase: Phase, hover: bool, pressed: bool, pulse: f32, scale: f32) -> Picture {
    let s = scale.max(0.5);
    let size = (WIDGET as f32 * s).round() as i32;
    let mut surface = surfaces::raster_n32_premul((size, size)).expect("a picture of this size can be made");
    let c = surface.canvas();
    c.clear(Color::TRANSPARENT);
    let outer = Rect::from_xywh(0.5 * s, 0.5 * s, size as f32 - s, size as f32 - s);
    let round = 10.0 * s;
    // The semi-transparent dark purple square.
    c.draw_rrect(RRect::new_rect_xy(outer, round, round), &paint(argb(0xB8, 0x1d1236)));
    // Double border: bright outside, dark inside.
    let bright = match phase {
        Phase::Recording => soft(rgb(0x6ef5cc), (0xA0 as f32 + 0x5F as f32 * pulse) as u8),
        Phase::Starting | Phase::Paused => rgb(0xffc857),
        Phase::Idle => rgb(0xc9a8ff),
    };
    c.draw_rrect(RRect::new_rect_xy(outer, round, round), &stroke(bright, 1.2 * s));
    c.draw_rrect(RRect::new_rect_xy(outer.with_inset((1.4 * s, 1.4 * s)), round - 1.4 * s, round - 1.4 * s), &stroke(argb(0xF0, 0x0b0616), 1.2 * s));
    // The opaque lighter purple button, bevelled.
    let bs = WIDGET_BUTTON * s;
    let off = (size as f32 - bs) / 2.0;
    let br = Rect::from_xywh(off, off, bs, bs);
    let bround = 7.0 * s;
    let (top, bottom) = if pressed { (rgb(0x4f3592), rgb(0x6c4cc0)) } else if hover { (rgb(0x8566dc), rgb(0x5a3ca8)) } else { (rgb(0x7a5ad0), rgb(0x52369c)) };
    let mut fillp = paint(top);
    fillp.set_shader(gradient_shader::linear((Point::new(0.0, br.top), Point::new(0.0, br.bottom)), &[top, bottom][..], None, TileMode::Clamp, None, None));
    c.draw_rrect(RRect::new_rect_xy(br, bround, bround), &fillp);
    // Bevel: light top-left edge, dark bottom-right edge.
    let mut hi = stroke(argb(if pressed { 0x40 } else { 0xA0 }, 0xe2d6ff), 1.2 * s);
    hi.set_shader(gradient_shader::linear(
        (Point::new(br.left, br.top), Point::new(br.right, br.bottom)),
        &[argb(0xC0, 0xefe8ff), argb(0x00, 0xefe8ff), argb(0x00, 0x000000), argb(0xB0, 0x1a0d3a)][..],
        Some(&[0.0, 0.45, 0.55, 1.0][..]),
        TileMode::Clamp,
        None,
        None,
    ));
    c.draw_rrect(RRect::new_rect_xy(br.with_inset((0.7 * s, 0.7 * s)), bround - 0.7 * s, bround - 0.7 * s), &hi);
    // "MDO" over a wide, squeezed "U": together a square, MDO the upper 60 %, U the lower 40 %.
    let sq = 28.0 * s;
    let sx = br.left + (bs - sq) / 2.0;
    let sy = br.top + (bs - sq) / 2.0;
    let bold = font(&["Segoe UI Black", "Segoe UI"], FontStyle::bold(), 40.0);
    let squeeze = |c: &skia_safe::Canvas, text: &str, target: Rect, col: Color| {
        let (_, b) = bold.measure_str(text, None);
        c.save();
        c.translate((target.left, target.top));
        c.scale((target.width() / b.width(), target.height() / b.height()));
        c.translate((-b.left, -b.top));
        let mut p = paint(col);
        p.set_anti_alias(true);
        c.draw_str(text, (0.0, 0.0), &bold, &p);
        c.restore();
    };
    let gap = 1.6 * s;
    let mdo_h = sq * 0.6 - gap / 2.0;
    squeeze(c, "MDO", Rect::from_xywh(sx, sy, sq, mdo_h), rgb(0xfa8072));
    squeeze(c, "U", Rect::from_xywh(sx, sy + sq * 0.6 + gap / 2.0, sq, sq * 0.4 - gap / 2.0), rgb(0x6ef5cc));
    let pixels = read_pixels(&mut surface, size, size);
    let r = [br.left, br.top, br.width(), br.height()];
    Picture { width: size, height: size, pixels, regions: vec![(Hit::Panel, [0.0, 0.0, size as f32, size as f32]), (Hit::Widget, r)], panel: [0.0, 0.0, size as f32, size as f32] }
}

// --- the hover tooltip --------------------------------------------------------------------------------------

/// A small dark label (the controls' names on hover).
pub fn tip(text: &str, scale: f32) -> Picture {
    let s = scale.max(0.5);
    let f = ui_font(12.0 * s);
    let lines: Vec<&str> = text.lines().collect();
    let line_h = 16.0 * s;
    let tw = lines.iter().map(|l| f.measure_str(l, None).0).fold(0.0f32, f32::max);
    let m = 8.0 * s;
    let (pw, ph) = (tw + 16.0 * s, lines.len() as f32 * line_h + 9.0 * s);
    let (w, h) = ((pw + 2.0 * m).ceil() as i32, (ph + 2.0 * m).ceil() as i32);
    let mut surface = surfaces::raster_n32_premul((w, h)).expect("a picture of this size can be made");
    let c = surface.canvas();
    c.clear(Color::TRANSPARENT);
    let r = Rect::from_xywh(m, m, pw, ph);
    let mut sh = paint(argb(0x90, 0x000000));
    sh.set_mask_filter(MaskFilter::blur(BlurStyle::Normal, 3.5 * s, None));
    c.draw_rrect(RRect::new_rect_xy(r.with_offset((0.0, 2.0 * s)), 6.0 * s, 6.0 * s), &sh);
    c.draw_rrect(RRect::new_rect_xy(r, 6.0 * s, 6.0 * s), &paint(rgb(0x1e232d)));
    c.draw_rrect(RRect::new_rect_xy(r.with_inset((0.5 * s, 0.5 * s)), 6.0 * s, 6.0 * s), &stroke(BORDER_STRONG, s));
    for (i, l) in lines.iter().enumerate() {
        let lr = [m + 8.0 * s, m + 4.5 * s + i as f32 * line_h, tw, line_h];
        text_left(c, l, &f, if i == 0 { TEXT } else { TEXT2 }, lr[0], lr);
    }
    let pixels = read_pixels(&mut surface, w, h);
    Picture { width: w, height: h, pixels, regions: Vec::new(), panel: [m, m, pw, ph] }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> View {
        View {
            scale: 1.0,
            mode: Some(Mode::Reco),
            model: Steps { labels: vec!["haiku".into(), "sonnet".into(), "opus".into(), "fable".into()], pos: 2, default: 2 },
            effort: Steps { labels: vec!["low".into(), "medium".into(), "high".into(), "xhigh".into(), "max".into()], pos: 3, default: 3 },
            ai1_model: Steps { labels: vec!["haiku".into(), "sonnet".into(), "opus".into(), "fable".into()], pos: 2, default: 2 },
            ai1_effort: Steps { labels: vec!["low".into(), "medium".into(), "high".into(), "xhigh".into(), "max".into()], pos: 3, default: 3 },
            dual: true,
            projects: [("AUTO", Kind::Auto), ("UMOD", Kind::Repo), ("META", Kind::NoRepo)].map(|(l, k)| ListItem { label: l.into(), kind: Some(k), ..Default::default() }).to_vec(),
            pairs: vec![PairView::default()],
            can_add: true,
            timer: "0:00".into(),
            ..Default::default()
        }
    }

    #[test]
    fn the_full_menu_has_its_controls_where_they_are_found() {
        let v = view();
        let p = full(&v);
        assert!((p.panel[3] - 379.0).abs() < 0.01, "{}", p.panel[3]);
        for hit in [
            Hit::Grip,
            Hit::Mode(Mode::Tidy),
            Hit::Eye,
            Hit::DualStage,
            Hit::Ai2,
            Hit::Issues,
            Hit::Recording,
            Hit::AddPair,
            Hit::ModelSlider(Slot::Ai1),
            Hit::EffortReset(Slot::Ai1),
            Hit::ModelSlider(Slot::Main),
            Hit::EffortReset(Slot::Main),
            Hit::Project(0),
            Hit::Name,
            Hit::Cancel,
            Hit::Middle,
            Hit::Send,
        ] {
            let r = p.region(hit).unwrap_or_else(|| panic!("{hit:?} has a place"));
            assert_eq!(p.hit(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0), Some(hit));
        }
        // The grip is two thirds of a row, on top.
        let g = p.region(Hit::Grip).unwrap();
        assert!((g[3] - 2.0 * ROW_H / 3.0).abs() < 0.01 && g[1] < p.region(Hit::Eye).unwrap()[1]);
        // Dual Stage, AI2 at once, Issues and Recording: buttons a row high, side by side, a gap apart; the top row's
        // line has a gap above and below it.
        let (d, i, sc) = (p.region(Hit::DualStage).unwrap(), p.region(Hit::Issues).unwrap(), p.region(Hit::Recording).unwrap());
        let a2 = p.region(Hit::Ai2).unwrap();
        assert!(d[1] == i[1] && i[1] == sc[1] && a2[1] == d[1] && d[0] + d[2] < a2[0] && a2[0] + a2[2] < i[0] && i[0] + i[2] < sc[0]);
        assert!([d, i, sc].iter().all(|r| (r[3] - ROW_H).abs() < 0.01 && (r[2] - d[2]).abs() < 0.01));
        assert!((a2[0] - (d[0] + d[2]) - GAP).abs() < 0.01 && (i[0] - (a2[0] + a2[2]) - GAP).abs() < 0.01);
        let e = p.region(Hit::Eye).unwrap();
        assert!((d[1] - (e[1] + e[3]) - 2.0 * GAP).abs() < 0.01);
        // The fourth: the recording pop-up's button (2026-12-04); open, its switches can be clicked, greyed ones
        // can't, and the picture grows to hold it.
        let rb = sc;
        let rows = vec![
            RecItem { label: "Record Mindoo".into(), enabled: true, ..Default::default() },
            RecItem { label: "Recorded from Drawdoo".into(), level: 1, header: true, enabled: true, ..Default::default() },
            RecItem { label: "Objects".into(), level: 2, on: true, enabled: true, ..Default::default() },
            RecItem { label: "Widgets".into(), level: 2, enabled: false, note: "recorded".into(), ..Default::default() },
        ];
        let many: Vec<RecItem> = (0..16).map(|_| rows[2].clone()).collect();
        let open = full(&View { rec_open: true, rec_items: rows, ..v.clone() });
        let r = open.region(Hit::RecItem(2)).expect("a switch has a place");
        assert_eq!(open.hit(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0), Some(Hit::RecItem(2)));
        assert!(open.region(Hit::RecItem(1)).is_none() && open.region(Hit::RecItem(3)).is_none());
        assert!(r[1] > rb[1] + rb[3] && r[0] > rb[0] - 4.0 * (rb[2] + GAP));
        let tall = full(&View { rec_open: true, rec_items: many, ..v.clone() });
        assert!(tall.height > p.height);
        // The branch list opens under its box, its entries clickable.
        let items = vec![ListItem { label: "AUTO".into(), ..Default::default() }, ListItem { label: "main".into(), note: "default".into(), ..Default::default() }];
        let pair = PairView { project: "UMOD".into(), kind: Kind::Repo, branches: items, branch: 1 };
        let open = full(&View { pairs: vec![pair.clone()], branch_open: Some(0), ..v.clone() });
        let r = open.region(Hit::BranchItem(1)).expect("the second entry has a place");
        assert_eq!(open.hit(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0), Some(Hit::BranchItem(1)));
        // Only a project with a repository has the Branch box (29 px more), not AUTO, nor a project without one, also
        // when its list was left open.
        assert!((open.panel[3] - 379.0 - 29.0).abs() < 0.01, "{}", open.panel[3]);
        let none = full(&View { pairs: vec![PairView { project: "META".into(), kind: Kind::NoRepo, ..pair.clone() }], branch_open: Some(0), ..v.clone() });
        for q in [&p, &none] {
            assert!(q.region(Hit::Branch(0)).is_none() && q.region(Hit::BranchItem(0)).is_none() && q.region(Hit::Project(0)).is_some());
        }
        assert_eq!(none.panel[3], p.panel[3]);
        // One pair: no button to take it out. Three: each 35 px more (29 more with a Branch box), with one, and the
        // second one's list under its own box; the plus button under the last one, above the name.
        assert!(p.region(Hit::RemovePair(0)).is_none());
        let three = View { pairs: vec![PairView::default(), pair.clone(), pair], ..v.clone() };
        let p3 = full(&three);
        assert!((p3.panel[3] - 379.0 - 2.0 * 64.0).abs() < 0.01, "{}", p3.panel[3]);
        assert!(p3.region(Hit::Branch(0)).is_none());
        for hit in [Hit::RemovePair(0), Hit::Project(1), Hit::Branch(1), Hit::RemovePair(2), Hit::Branch(2), Hit::AddPair, Hit::Name] {
            let r = p3.region(hit).unwrap_or_else(|| panic!("{hit:?} has a place"));
            assert_eq!(p3.hit(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0), Some(hit));
        }
        let (b2, x2, add, name) = (p3.region(Hit::Branch(1)).unwrap(), p3.region(Hit::RemovePair(1)).unwrap(), p3.region(Hit::AddPair).unwrap(), p3.region(Hit::Name).unwrap());
        assert!(b2[0] + b2[2] < x2[0] && add[1] > p3.region(Hit::Branch(2)).unwrap()[1] + 24.0 && add[1] + add[3] < name[1]);
        let open = full(&View { branch_open: Some(1), ..three });
        let r = open.region(Hit::BranchItem(0)).unwrap();
        assert!(r[1] > b2[1] + b2[3] && r[1] < b2[1] + b2[3] + 10.0);
        // Dual Stage off: the AI2 section alone (SOLO AI), its sliders AI2's.
        let single = full(&View { dual: false, ..v.clone() });
        assert!(single.region(Hit::ModelSlider(Slot::Ai1)).is_none() && single.region(Hit::ModelSlider(Slot::Main)).is_some());
        assert!((single.panel[3] - 315.0).abs() < 0.01, "{}", single.panel[3]);
        // An on button shines orange, as the chosen mode's button does in its colour.
        let lit = |p: &Picture, h: Hit| {
            let r = p.region(h).unwrap();
            let (x, y) = ((r[0] + 3.0) as usize, (r[1] + r[3] / 2.0) as usize);
            let px = &p.pixels[(y * p.width as usize + x) * 4..][..3]; // B, G, R
            px[2] as i32 - px[0] as i32
        };
        let on = full(&View { issues: true, issues_enabled: true, screenshots: true, ..v.clone() });
        assert!(lit(&on, Hit::Issues) > 15 && lit(&on, Hit::Screenshots) > 15 && lit(&p, Hit::Issues) < 5, "{} {}", lit(&on, Hit::Issues), lit(&p, Hit::Issues));
        // The settings for issues: a row of their own under those buttons, and only while there can be issues.
        assert!(p.region(Hit::Screenshots).is_none() && full(&View { issues: true, ..v.clone() }).region(Hit::FileOnly).is_none());
        let row = [Hit::Screenshots, Hit::FileOnly, Hit::Review].map(|h| on.region(h).unwrap());
        assert!(row.iter().all(|r| r[1] == i[1] + ROW_H + GAP) && row[0][0] + row[0][2] < row[1][0] && row[1][0] + row[1][2] < row[2][0]);
        // The priority under them, over the whole width, and its list under that.
        let pr = on.region(Hit::Priority).unwrap();
        assert!(pr[1] == row[0][1] + ROW_H + GAP && pr[0] == row[0][0] && pr[0] + pr[2] == row[2][0] + row[2][2] && p.region(Hit::Priority).is_none());
        assert!((on.panel[3] - 379.0 - 2.0 * (ROW_H + GAP)).abs() < 0.01 && on.region(Hit::ModelSlider(Slot::Ai1)).unwrap()[1] > pr[1] + ROW_H);
        let list = full(&View { issues: true, issues_enabled: true, priority: 3, priority_open: true, ..v.clone() });
        for n in 0..4 {
            let r = list.region(Hit::PriorityItem(n)).unwrap();
            assert!(r[1] > pr[1] + pr[3] && list.hit(r[0] + 5.0, r[1] + 5.0) == Some(Hit::PriorityItem(n)));
        }
        assert!(on.region(Hit::PriorityItem(0)).is_none());
        // File only: no Dual Stage, whatever was chosen, and only AI1.
        let filed = full(&View { issues: true, issues_enabled: true, file_only: true, ..v.clone() });
        assert!(lit(&on, Hit::DualStage) > 15 && lit(&filed, Hit::DualStage) < 5 && lit(&filed, Hit::FileOnly) > 15);
        assert!(filed.region(Hit::ModelSlider(Slot::Ai1)).is_some() && filed.region(Hit::ModelSlider(Slot::Main)).is_none());
        // The corner is see-through (the shadow's margin), the panel is not.
        assert_eq!(p.pixels[3], 0);
        let (cx, cy) = ((p.panel[0] + 30.0) as usize, (p.panel[1] + p.panel[3] - 3.0) as usize);
        assert!(p.pixels[(cy * p.width as usize + cx) * 4 + 3] > 200);
        // Without the recodoo rows it is shorter.
        let mut t = v.clone();
        t.mode = Some(Mode::Tidy);
        assert!((full(&t).panel[3] - 195.0).abs() < 0.01);
    }

    /// The recodoos that wait for AI2: a button under the microphone's row only when there are any, and its list.
    #[test]
    fn recodoos_that_wait_for_ai2() {
        let none = full(&View { wait_open: true, ..view() });
        assert!(none.region(Hit::Waiting).is_none() && none.region(Hit::WaitPanel).is_none());
        let some = |n: usize| View { waiting: (0..n).map(|i| WaitItem { label: format!("task-{i}"), note: "CORE · 3 h".into() }).collect(), ..view() };
        let p = full(&some(2));
        assert!((p.panel[3] - none.panel[3] - 29.0).abs() < 0.01);
        let (b, mic, timer, send) = (p.region(Hit::Waiting).unwrap(), p.region(Hit::Meter).unwrap(), p.region(Hit::Timer).unwrap(), p.region(Hit::Send).unwrap());
        assert!(b[1] > mic[1] + mic[3] && b[1] + b[3] < send[1], "between the two rows");
        assert!((b[0] - timer[0]).abs() < 0.01 && (b[0] + b[2] - mic[0] - mic[2]).abs() < 0.01, "as wide as the row above");
        assert!(p.region(Hit::WaitRow(0)).is_none());
        let open = full(&View { wait_open: true, ..some(2) });
        for hit in [Hit::WaitCopy(0), Hit::WaitRun(0), Hit::WaitCopy(1), Hit::WaitRun(1)] {
            let r = open.region(hit).unwrap();
            assert_eq!(open.hit(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0), Some(hit));
        }
        let r = open.region(Hit::WaitRow(1)).unwrap();
        assert_eq!(open.hit(r[0] + 20.0, r[1] + 5.0), Some(Hit::WaitRow(1)));
        assert!(r[1] + r[3] < b[1] && (open.height, open.width) == (p.height, p.width), "over the rows above");
        // More than fit: the wheel brings the others, down to the last one.
        for (scroll, last) in [(0, false), (99, true)] {
            let p = full(&View { wait_open: true, wait_scroll: scroll, dual: false, ..some(40) });
            assert_eq!((p.region(Hit::WaitRow(0)).is_none(), p.region(Hit::WaitRow(39)).is_some()), (last, last));
            assert!(p.region(Hit::WaitPanel).unwrap()[1] >= p.panel[1]);
        }
        // Not for a dictation; and AI2 at once is dim without Dual Stage.
        assert!(full(&View { mode: Some(Mode::Tidy), ..some(2) }).region(Hit::Waiting).is_none());
    }

    /// The project list's icons: a repository's in the mode's colour, the others grey.
    #[test]
    fn projects_with_a_repository_stand_out() {
        let p = full(&View { project_open: Some(0), ..view() });
        // how much greener than red the icon's strongest pixel is
        let tinted = |r: [f32; 4], x0: f32| {
            let (l, t) = ((r[0] + x0) as usize, r[1] as usize);
            (t..t + r[3] as usize)
                .flat_map(|y| (l..l + 16).map(move |x| (x, y)))
                .map(|(x, y)| {
                    let px = &p.pixels[(y * p.width as usize + x) * 4..][..3]; // B, G, R
                    px[1] as i32 - px[2] as i32
                })
                .max()
                .unwrap()
        };
        let [auto, repo, none] = [0, 1, 2].map(|i| tinted(p.region(Hit::ProjectItem(i)).unwrap(), 15.0));
        assert!(repo > 80 && auto < 30 && none < 30, "{auto} {repo} {none}");
    }

    #[test]
    fn the_widget_is_45_pixels_with_a_38_pixel_button() {
        let p = widget(Phase::Idle, false, false, 0.0, 1.0);
        assert_eq!((p.width, p.height), (45, 45));
        let r = p.region(Hit::Widget).unwrap();
        assert!((r[2] - 38.0).abs() < 0.01);
        // The button is opaque, the corner see-through.
        assert_eq!(p.pixels[3], 0);
        let c = (22 * 45 + 22) * 4 + 3;
        assert_eq!(p.pixels[c], 255);
    }
}
