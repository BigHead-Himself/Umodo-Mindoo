//! Mindoo's modes and the choices the menu makes for a run (model, effort, project, name).

use crate::config;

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

    /// config.ini's default model and effort for the menu's sliders: the model that writes the result
    /// (tidydoo, markodoo) or AI2's (recodoo).
    pub fn default_model(self) -> String {
        match self {
            Mode::Reco => config::setting("recodoo", "ai2_model"),
            m => config::setting(m.name(), "model"),
        }
    }

    pub fn default_effort(self) -> String {
        match self {
            Mode::Reco => config::setting("recodoo", "ai2_effort"),
            m => config::setting(m.name(), "effort"),
        }
    }
}

/// recodoo's AI1 (the filter; with Dual Stage off it also carries the task out): config.ini's model and effort.
pub fn ai1_default_model() -> String {
    config::setting("recodoo", "ai1_model")
}

pub fn ai1_default_effort() -> String {
    config::setting("recodoo", "ai1_effort")
}

/// recodoo's Dual Stage switch at first (the menu keeps the user's last choice in state\menu.json).
pub fn dual_default() -> bool {
    let v = config::setting("recodoo", "dual_stage");
    v.trim().is_empty() || config::setting_on("recodoo", "dual_stage")
}

/// recodoo's Issues button at first ([github] issues; the menu keeps the user's last choice in state\menu.json).
pub fn issues_default() -> bool {
    config::setting_on("github", "issues")
}

/// recodoo's Screenshots button at first ([github] screenshots: the recodoo's screenshots go to GitHub with its
/// issues; the menu keeps the user's last choice in state\menu.json).
pub fn screenshots_default() -> bool {
    config::setting_on("github", "screenshots")
}

/// What the menu set for a run; empty strings = the defaults. model / effort: the writer's (tidydoo, markodoo) or
/// AI2's (recodoo); ai1_model / ai1_effort and dual: recodoo only.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    pub model: String,
    pub effort: String,
    /// recodoo: "" = AUTO (AI1 chooses).
    pub project: String,
    /// recodoo: "" = AI1 chooses.
    pub name: String,
    /// recodoo: AI1's model and effort ("" = config.ini's).
    pub ai1_model: String,
    pub ai1_effort: String,
    /// recodoo: Dual Stage (AI1 filters, AI2 carries out); false: one AI (SOLO AI in the menu, AI1 in the
    /// processing) does both, in a visible chat, with the model and effort in ai1_model / ai1_effort.
    pub dual: bool,
    /// recodoo: the Issues switch (requests worth tracking become GitHub issues; github.rs), when the project has a
    /// repository that files them.
    pub issues: bool,
    /// recodoo: the Screenshots button, with Issues on: the issues carry the recodoo's screenshots (off: Mindoo takes
    /// them out of what it files).
    pub screenshots: bool,
    /// recodoo: the Branch list's choice: "" = AUTO (AI chooses), "+new", or "<owner/name>:<branch>".
    pub branch: String,
}

/// The slider's steps: `[menu] models` (or efforts), with the default added when it isn't one of them.
pub fn steps(list_key: &str, default: &str) -> (Vec<String>, usize) {
    let mut v = config::setting_list("menu", list_key);
    if v.is_empty() {
        v = if list_key == "models" { vec!["haiku", "sonnet", "opus", "fable"] } else { vec!["low", "medium", "high", "xhigh", "max"] }
            .into_iter()
            .map(String::from)
            .collect();
    }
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
    v.extend(config::setting_list("recodoo", "projects"));
    v
}
