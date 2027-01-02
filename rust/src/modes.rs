//! Mindoo's modes and the choices the menu makes for a run (model, effort, project, name).

use crate::config;
use crate::targets::Target;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Tidy,
    Marko,
    Reco,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Tidy => "tidydoo",
            Mode::Marko => "markodoo",
            Mode::Reco => "recodoo",
        }
    }

    pub fn emoji(self) -> &'static str {
        match self {
            Mode::Tidy => "🎙",
            Mode::Marko => "📝",
            Mode::Reco => "🧠",
        }
    }

    pub fn index(self) -> usize {
        match self {
            Mode::Tidy => 0,
            Mode::Marko => 1,
            Mode::Reco => 2,
        }
    }

    /// The model and effort of the settings, where the menu's sliders start: of the model that writes the result
    /// (tidydoo, markodoo) or of AI2 (recodoo).
    pub fn default_model(self) -> String {
        match self {
            Mode::Reco => config::setting("recodoo/ai2-model"),
            m => config::setting(&format!("{}/model", m.name())),
        }
    }

    pub fn default_effort(self) -> String {
        match self {
            Mode::Reco => config::setting("recodoo/ai2-effort"),
            m => config::setting(&format!("{}/effort", m.name())),
        }
    }
}

/// recodoo's AI1 (the filter; with Dual Stage off it also carries the task out): the model and effort of the settings.
pub fn ai1_default_model() -> String {
    config::setting("recodoo/ai1-model")
}

pub fn ai1_default_effort() -> String {
    config::setting("recodoo/ai1-effort")
}

/// recodoo's Dual Stage switch at first (the menu keeps the user's last choice in state\menu.json).
pub fn dual_default() -> bool {
    config::setting_on("recodoo/dual-stage")
}

/// recodoo's "AI2 at once" button at first (the menu keeps the user's last choice in state\menu.json).
pub fn ai2_default() -> bool {
    config::setting_on("recodoo/ai2-at-once")
}

/// recodoo's Issues button at first (`github/issues`; the menu keeps the user's last choice in state\menu.json).
pub fn issues_default() -> bool {
    config::setting_on("github/issues")
}

/// recodoo's Screenshots button at first (`github/screenshots`: the recodoo's screenshots go to GitHub with its
/// issues; the menu keeps the user's last choice in state\menu.json).
pub fn screenshots_default() -> bool {
    config::setting_on("github/screenshots")
}

/// "File only" among the menu's settings for issues, at first (`github/file-only`; then the user's last choice).
pub fn file_only_default() -> bool {
    config::setting_on("github/file-only")
}

/// "Manual review" among them, at first (`github/manual-review`; then the user's last choice).
pub fn review_default() -> bool {
    config::setting_on("github/manual-review")
}

/// "Selected projects are suggestions." (`recodoo/projects-are-suggestions`; then what Umodo's settings say).
pub fn suggestions_default() -> bool {
    config::setting_on("recodoo/projects-are-suggestions")
}

/// What the menu set for a run; empty strings = the defaults. model / effort: the writer's (tidydoo, markodoo) or
/// AI2's (recodoo); ai1_model / ai1_effort and dual: recodoo only.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    pub model: String,
    pub effort: String,
    /// recodoo: the project/branch pairs (either half may be AUTO; none = one AUTO pair).
    pub targets: Vec<Target>,
    /// recodoo: "" = AI1 chooses.
    pub name: String,
    /// recodoo: AI1's model and effort ("" = those of the settings).
    pub ai1_model: String,
    pub ai1_effort: String,
    /// recodoo: Dual Stage (AI1 filters, AI2 carries out); false: one AI (SOLO AI in the menu, AI1 in the
    /// processing) does both, in a visible chat, with the model and effort in ai1_model / ai1_effort.
    pub dual: bool,
    /// recodoo: with Dual Stage, whether AI2 starts by itself once AI1 is done (else the recodoo waits: handover.rs).
    pub ai2: bool,
    /// recodoo: the Issues switch (requests worth tracking become GitHub issues; github.rs), when the project has a
    /// repository that files them.
    pub issues: bool,
    /// recodoo: the Screenshots button, with Issues on: the issues carry the recodoo's screenshots (off: Mindoo takes
    /// them out of what it files).
    pub screenshots: bool,
    /// recodoo, with Issues on: the issues are filed and nobody works on them yet. `dual` is off then, and AI1 only writes.
    pub file_only: bool,
    /// recodoo, with Issues on: they are filed once the user has read them and says so.
    pub review: bool,
    /// recodoo, with Issues on: how important they are (triage.rs), where nothing else was said about one.
    pub priority: String,
    /// recodoo: the chosen projects are only the main ones; AI may also work on others that the user asks to change.
    pub suggestions: bool,
}

/// The slider's steps: the setting `menu/models` or `menu/efforts`, with the default added when it isn't one of them.
pub fn steps(list: &str, default: &str) -> (Vec<String>, usize) {
    let mut v = config::setting_list(list);
    let d = default.trim().to_ascii_lowercase();
    let pos = match v.iter().position(|x| x.eq_ignore_ascii_case(&d)) {
        Some(p) => p,
        None if d.is_empty() => v.len() / 2,
        None => {
            v.push(d);
            v.len() - 1
        }
    };
    (v, pos)
}

pub fn projects() -> Vec<String> {
    let mut v = vec!["AUTO".to_string()];
    v.extend(crate::process::projects());
    v
}
