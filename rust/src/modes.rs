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

/// What the menu set for a run; empty strings = the defaults.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    pub model: String,
    pub effort: String,
    /// recodoo: "" = AUTO (AI1 chooses).
    pub project: String,
    /// recodoo: "" = AI1 chooses.
    pub name: String,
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
