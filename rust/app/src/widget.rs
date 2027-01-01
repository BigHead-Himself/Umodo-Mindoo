//! The small widget: what is recorded, for how long, and how loud it is. It lies above the windows of all programs for as long as
//! something is recorded and the menu isn't open. A click pauses and goes on, and a right click brings the menu back.

use crate::daemon::{MODES, Now, Phase};
use serde_json::{Value, json};
use std::path::PathBuf;
use umodo_formats::words::watch;
use umodo_sdk::color::{Color, mix, theme};
use umodo_sdk::emath::{Align2, Rect, pos2, vec2};
use umodo_sdk::ui::{Sense, Stroke, Ui};
use umodo_sdk::{Cx, Over, Say};

/// How large it is, in points.
const SIZE: [f32; 2] = [112.0, 36.0];
/// And the window around it, where its tooltip has room.
const ROOM: [f32; 2] = [340.0, 160.0];
/// From the edges of the screen, where nobody has put it anywhere yet.
const GAP: f32 = 16.0;

#[derive(Default)]
pub struct Widget {
    /// Its left upper corner, in pixels of the desktop, where somebody has put it.
    at: Option<[i32; 2]>,
    file: PathBuf,
    /// What Umodo was told of it last.
    told: Option<Over>,
    /// It is at the right end of its window, and at the lower one.
    ends: [bool; 2],
    /// Umodo has no place for it.
    missing: bool,
}

/// What was clicked.
pub enum Did {
    Pause,
    Menu,
}

impl Widget {
    pub fn start(&mut self, cx: &Cx) {
        self.file = cx.own().join("widget.json");
        let v = crate::store::read_file(&self.file).unwrap_or_default();
        self.at = serde_json::from_value(v["set"]["at"].clone()).ok();
        // An Umodo that can't say where the screens are can't show it either.
        self.missing = cx.call("screen", Value::Null).is_err();
    }

    /// Umodo shows what the program that records would show.
    pub fn can(&self) -> bool {
        !self.missing
    }

    /// Shows it, or takes it away. `hidden`: recordings of the screen leave it out.
    pub fn show(&mut self, cx: &mut Cx, on: bool, hidden: bool) {
        let want = if on && self.can() { self.place(cx, hidden) } else { None };
        if want != self.told {
            cx.say(Say::Over(want.clone()));
            self.told = want;
        }
    }

    fn place(&mut self, cx: &Cx, hidden: bool) -> Option<Over> {
        if let Some(o) = &self.told {
            // It stays where it is while it is there.
            return Some(Over { hidden, ..o.clone() });
        }
        let v = cx.call("screen", self.at.map_or(Value::Null, |at| json!({"at": at}))).ok()?;
        let [l, t, r, b]: [i32; 4] = serde_json::from_value(v["work"].clone()).ok()?;
        let k = v["scale"].as_f64().unwrap_or(1.0) as f32;
        let px = |p: f32| (p * k).round() as i32;
        let [w, h] = SIZE.map(px);
        let at = self.at.unwrap_or([r - w - px(GAP), b - h - px(GAP)]);
        let at = [at[0].clamp(l, (r - w).max(l)), at[1].clamp(t, (b - h).max(t))];
        self.ends = [at[0] + w / 2 > (l + r) / 2, at[1] + h / 2 > (t + b) / 2];
        let room = ROOM.map(px);
        let from = [0, 1].map(|n| if self.ends[n] { at[n] + [w, h][n] - room[n] } else { at[n] });
        Some(Over {
            kind: "widget".into(),
            at: [from[0], from[1], from[0] + room[0], from[1] + room[1]],
            scale: k,
            hidden,
            shows: true,
            moves: true,
            takes: vec![[at[0], at[1], at[0] + w, at[1] + h]],
            ..Default::default()
        })
    }

    /// Somebody has dragged it there.
    pub fn moved(&mut self, with: &Value) {
        let (Some(o), Ok(to)) = (&mut self.told, serde_json::from_value::<[i32; 4]>(with["at"].clone())) else { return };
        let by = [to[0] - o.at[0], to[1] - o.at[1]];
        let t = o.takes[0];
        o.takes = vec![[t[0] + by[0], t[1] + by[1], t[2] + by[0], t[3] + by[1]]];
        o.at = to;
        self.at = Some([t[0] + by[0], t[1] + by[1]]);
        let v = json!({"umodo": "settings/1", "of": "mindoo/widget", "set": {"at": self.at}});
        if let Err(e) = umodo_formats::disk::write(&self.file, &umodo_formats::json::print(&v)) {
            eprintln!("the place of the widget: {e}");
        }
    }

    /// Where it is, in pixels of the desktop.
    pub fn is_at(&self) -> Option<[i32; 4]> {
        self.told.as_ref().map(|o| o.takes[0])
    }

    pub fn view(&self, ui: &mut Ui, now: &Now) -> Option<Did> {
        let t = theme();
        let all = ui.available_size();
        let (whole, _) = ui.allocate_exact_size(all, Sense::hover());
        let size = vec2(SIZE[0], SIZE[1]);
        let end = |n: usize, lo: f32, hi: f32, long: f32| if self.ends[n] { hi - long } else { lo };
        let r = Rect::from_min_size(pos2(end(0, whole.min.x, whole.max.x, size.x), end(1, whole.min.y, whole.max.y, size.y)), size);
        let mode = now.mode.and_then(|m| MODES.get(m)).unwrap_or(&MODES[0]);
        let (does, edge): (&str, Color) = match now.phase {
            Phase::Recording => ("A click pauses it", t.hue(160.0)),
            Phase::Paused => ("It is paused, and a click goes on", t.hue(45.0)),
            _ => ("It starts", t.hue(45.0)),
        };
        let all = ui.painter();
        let (got, lit) = all.zone(r, "widget", Sense::click());
        let got = got.tip(format!("{}: {}. A right click brings the menu back, and it can be dragged.\nEsc+Space sends it, CapsLock+Delete throws it away", mode.1, does.to_lowercase()));
        // How loud it is: five bars, the later ones for what is louder.
        let level = if now.phase == Phase::Recording { now.level } else { 0.0 };
        // Once as it is, and once as it is under the mouse.
        for (p, ground) in [(&all, t.c.panel), (&lit, mix(t.c.panel, t.c.text, 0.08))] {
            p.rect(r.shrink(1.0), 10.0, ground, Stroke::new(1.5, edge));
            p.icon(pos2(r.min.x + 18.0, r.center().y), if now.phase == Phase::Paused { "pause" } else { mode.2 }, 17.0, edge);
            p.text(pos2(r.min.x + 34.0, r.center().y), Align2::LEFT_CENTER, watch(now.seconds as i64), t.strong(), t.c.text);
            for n in 0..5 {
                let x = r.max.x - 14.0 - (4 - n) as f32 * 5.0;
                let high = 5.0 + n as f32 * 3.0;
                let on = level * 5.0 > n as f32 + 0.15;
                p.rect_filled(Rect::from_center_size(pos2(x, r.center().y), vec2(3.0, high)), 1.5, if on { edge } else { mix(t.c.panel, t.c.text, 0.18) });
            }
        }
        if got.secondary_clicked() {
            Some(Did::Menu)
        } else if got.clicked() {
            Some(Did::Pause)
        } else {
            None
        }
    }
}
