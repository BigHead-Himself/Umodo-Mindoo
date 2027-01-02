//! A recodoo's project/branch pairs (2026-12-25): the menu has one or more of them, so that one recodoo can work on
//! several projects, or several branches, in one go. Either half of a pair can be AUTO: AI1 then chooses that half, and
//! what the user chose stays as it is.
//!
//! `targets` holds them (in files: `places`): in the session's _.recodoo the menu's pairs, in the finished recodoo's the same
//! with every AUTO project filled in, and `projects` the projects, each once. The folder is `<project1>_<project2>_...__<name>`.

use serde_json::{Value, json};

use crate::config;
use crate::github::{self, Pick};

/// At most this many pairs in the menu.
pub const MAX: usize = 6;
const UNKNOWN: &str = "UNKW";

/// One pair. `project`: "" = AUTO (AI1 chooses). `branch`: "" = AUTO, "+new" (AI1 names it), or
/// "<owner/name>:<branch>" (github::parse_pick).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Target {
    pub project: String,
    pub branch: String,
}

impl Target {
    pub fn new(project: &str, branch: &str) -> Target {
        let project = project.trim();
        Target { project: if project.eq_ignore_ascii_case("AUTO") { String::new() } else { project.into() }, branch: branch.trim().into() }
    }

    pub fn auto_project(&self) -> bool {
        self.project.is_empty()
    }

    pub fn pick(&self) -> Pick {
        github::parse_pick(&self.branch)
    }
}

/// The pairs of a session or a recodoo, never none.
pub fn of(info: &Value) -> Vec<Target> {
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    let v: Vec<Target> = info["targets"].as_array().map(|a| a.iter().map(|t| Target::new(&s(&t["project"]), &s(&t["branch"]))).collect()).unwrap_or_default();
    if v.is_empty() { vec![Target::default()] } else { v }
}

pub fn to_json(ts: &[Target]) -> Value {
    ts.iter().map(|t| json!({"project": t.project, "branch": t.branch})).collect::<Vec<_>>().into()
}

/// The projects that AI1 wrote into its _.recodoo.
pub fn ai1_projects(meta: &Value) -> Vec<String> {
    meta["projects"].as_array().into_iter().flatten().map(|p| p.as_str().unwrap_or("").trim().to_string()).collect()
}

/// The pairs with their AUTO projects filled in from AI1's: the ones the user chose stay; the others of AI1's list, in
/// its order, go into the AUTO ones in theirs. An AUTO pair AI1 has no project for (UNKW, or none left) is left out,
/// unless nothing would remain. `known`: the settings' projects, for the spelling (anything else is UNKW).
pub fn resolve(ts: &[Target], ai1: &[String], known: &[String]) -> Vec<Target> {
    let canon = |p: &str| known.iter().find(|k| k.eq_ignore_ascii_case(p.trim())).cloned().unwrap_or_else(|| UNKNOWN.into());
    let mut rest: Vec<String> = ai1.iter().map(|p| canon(p)).collect();
    for t in ts.iter().filter(|t| !t.auto_project()) {
        if let Some(i) = rest.iter().position(|p| p.eq_ignore_ascii_case(&t.project)) {
            rest.remove(i);
        }
    }
    let mut rest = rest.into_iter();
    let mut out = Vec::new();
    for t in ts {
        let project = if t.auto_project() { rest.next().filter(|p| p != UNKNOWN) } else { Some(canon(&t.project)) };
        if let Some(project) = project {
            out.push(Target { project, branch: t.branch.clone() });
        }
    }
    if out.is_empty() {
        out.push(Target { project: UNKNOWN.into(), branch: ts.first().map(|t| t.branch.clone()).unwrap_or_default() });
    }
    out
}

/// The same when the chosen projects are only suggestions ("Selected projects are suggestions."): AI1's projects count. The
/// chosen ones among them come first, with their branches; then its others, which fill the AUTO pairs and go on after them.
pub fn suggested(ts: &[Target], ai1: &[String], known: &[String]) -> Vec<Target> {
    let mut mine: Vec<&String> = vec![];
    for p in ai1.iter().filter_map(|p| known.iter().find(|k| k.eq_ignore_ascii_case(p.trim()))).filter(|p| *p != UNKNOWN) {
        if !mine.contains(&p) {
            mine.push(p);
        }
    }
    if mine.is_empty() {
        return resolve(ts, ai1, known);
    }
    let of = |t: &Target| mine.iter().find(|p| p.eq_ignore_ascii_case(&t.project)).map(|p| p.to_string());
    let mut out: Vec<Target> = ts.iter().filter_map(|t| Some(Target { project: of(t)?, branch: t.branch.clone() })).collect();
    let mut autos = ts.iter().filter(|t| t.auto_project()).map(|t| t.branch.clone());
    for p in mine.iter().filter(|p| !ts.iter().any(|t| t.project.eq_ignore_ascii_case(p))) {
        out.push(Target { project: p.to_string(), branch: autos.next().unwrap_or_default() });
    }
    out.truncate(MAX);
    out
}

/// The projects that AI1 kept apart (its skipped/_.recodoo): known ones that this recodoo doesn't work on.
pub fn skipped(ai1: &[String], worked: &[String], known: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for p in ai1.iter().filter_map(|p| known.iter().find(|k| k.eq_ignore_ascii_case(p.trim()))) {
        if p != UNKNOWN && !worked.contains(p) && !out.contains(p) {
            out.push(p.clone());
        }
    }
    out
}

/// The line at the end of the task that says which projects it may change. "" when nobody knows which project it is.
pub fn said(worked: &[String], skipped: &[String], suggestions: bool) -> String {
    if worked.is_empty() || worked.iter().any(|p| p == UNKNOWN) {
        return String::new();
    }
    let mut t = format!("Projects that this task works on: {}. ", worked.join(", "));
    if suggestions {
        t += "Change no others, unless one of its requests can't be done without that: then say so in the chat.";
    } else {
        t += "Change no others: no files, no commits, no branches and no issues of theirs.";
    }
    t += " (What stands under \"Other requests\" is part of the task all the same.)";
    if !skipped.is_empty() {
        t += &format!(" Left out, and kept for a recodoo of its own: what was asked for in {}.", skipped.join(", "));
    }
    t
}

/// The projects of the pairs, each once, in their order (UNKW only when there is no other).
pub fn projects(ts: &[Target]) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for t in ts {
        if !t.project.is_empty() && !v.contains(&t.project) {
            v.push(t.project.clone());
        }
    }
    if v.len() > 1 {
        v.retain(|p| p != UNKNOWN);
    }
    v
}

/// The folder's first part: the projects joined with "_" (UMOD-Core_UMOD-Drawdoo).
pub fn prefix(projects: &[String]) -> String {
    projects.join("_")
}

/// What AI1 is told about the `places` it writes ({{TARGETS}} in recodoo-ai1.md; the wording:
/// prompts\recodoo-projects.md).
pub fn ai1_text(ts: &[Target], suggestions: bool) -> String {
    let all = std::fs::read_to_string(config::prompts().join("recodoo-projects.md")).unwrap_or_default();
    let all = format!("\n{}", all.replace("\r\n", "\n"));
    match ts {
        _ if suggestions => github::tpl(&all, "suggestions", &[("PAIRS", pairs_text(ts).trim_start())]),
        [t] if t.auto_project() => github::tpl(&all, "one-auto", &[]),
        [t] => github::tpl(&all, "one-chosen", &[("PROJECT", &t.project)]),
        _ => github::tpl(&all, "several", &[("N", &ts.len().to_string()), ("PAIRS", pairs_text(ts).trim_start())]),
    }
}

/// The pairs, one in each line.
fn pairs_text(ts: &[Target]) -> String {
    let line = |(i, t): (usize, &Target)| {
        let project = if t.auto_project() { "AUTO (you choose it)".to_string() } else { format!("`{}`", t.project) };
        let branch = match t.pick() {
            Pick::Auto => String::new(),
            Pick::New => ", on a new branch".into(),
            Pick::Branch { repo, name } => format!(", on branch `{name}` of `{repo}`"),
        };
        format!("       {}. {project}{branch}", i + 1)
    };
    ts.iter().enumerate().map(line).collect::<Vec<_>>().join("\n")
}

/// What AI1 does with requests for other projects ({{OTHERS}} in recodoo-ai1.md): it keeps them apart. With "Selected
/// projects are suggestions." on, they are among its `places` already.
pub fn ai1_others(ts: &[Target], suggestions: bool, issues: bool) -> String {
    if suggestions {
        return String::new();
    }
    let all = std::fs::read_to_string(config::prompts().join("recodoo-projects.md")).unwrap_or_default();
    let all = format!("\n{}", all.replace("\r\n", "\n"));
    // Those of the chosen projects are listed elsewhere. With AUTO, any of them can be one of the others.
    let chosen = |p: &str| ts.iter().any(|t| t.project.eq_ignore_ascii_case(p));
    let repos: Vec<String> = github::repos()
        .iter()
        .filter(|r| !r.project.is_empty() && !chosen(&r.project))
        .map(|r| format!("- `{}` (project {}){}", r.slug, r.project, r.path.as_ref().map(|p| format!(", checked out in `{}`", p.display())).unwrap_or_default()))
        .collect();
    let repos = if repos.is_empty() { String::new() } else { format!("{}\n\n{}", github::tpl(&all, if issues { "others-repos-issues" } else { "others-repos" }, &[]), repos.join("\n")) };
    github::tpl(&all, "others", &[("REPOS", &repos)]).trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known() -> Vec<String> {
        ["UMOD-Core", "UMOD-Drawdoo", "UMOD-Web", "META", "UNKW"].map(String::from).to_vec()
    }

    fn names(ts: &[Target], ai1: &[&str]) -> Vec<String> {
        resolve(ts, &ai1.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &known()).into_iter().map(|t| if t.branch.is_empty() { t.project } else { format!("{} {}", t.project, t.branch) }).collect()
    }

    #[test]
    fn pairs_of_a_session() {
        let ts = vec![Target::new("UMOD-Core", "me/core:x"), Target::new("AUTO", "+new")];
        assert_eq!(of(&json!({"targets": to_json(&ts)})), ts);
        assert!(ts[1].auto_project() && ts[1].pick() == Pick::New);
        assert_eq!(of(&json!({})), vec![Target::default()]);
        assert_eq!(ai1_projects(&json!({"projects": ["A", " B "]})), ["A", "B"]);
        assert!(ai1_projects(&json!({})).is_empty());
    }

    #[test]
    fn auto_projects_filled_from_ai1() {
        let (core, auto) = (Target::new("UMOD-Core", ""), Target::default());
        // one pair, as before
        assert_eq!(names(&[auto.clone()], &["umod-web"]), ["UMOD-Web"]);
        assert_eq!(names(&[auto.clone()], &["UMOD-Web", "META"]), ["UMOD-Web"]);
        assert_eq!(names(&[auto.clone()], &["nonsense"]), ["UNKW"]);
        assert_eq!(names(&[auto.clone()], &[]), ["UNKW"]);
        assert_eq!(names(&[core.clone()], &["META"]), ["UMOD-Core"]);
        // the user's stay in their place, AI1's fill the AUTO ones
        assert_eq!(names(&[auto.clone(), core.clone()], &["UMOD-Drawdoo", "UMOD-Core"]), ["UMOD-Drawdoo", "UMOD-Core"]);
        assert_eq!(names(&[core.clone(), auto.clone()], &["UMOD-Drawdoo"]), ["UMOD-Core", "UMOD-Drawdoo"]);
        assert_eq!(names(&[core.clone(), auto.clone(), auto.clone()], &["UMOD-Core", "UNKW", "META"]), ["UMOD-Core", "META"]);
        // an AUTO project with a chosen kind of branch keeps it
        assert_eq!(names(&[core.clone(), Target::new("", "+new")], &["UMOD-Core", "META"]), ["UMOD-Core", "META +new"]);
        // nothing for the AUTO one: left out
        assert_eq!(names(&[core.clone(), auto.clone()], &["UMOD-Core"]), ["UMOD-Core"]);
        assert_eq!(names(&[auto.clone(), auto], &["UNKW", "UNKW"]), ["UNKW"]);
    }

    #[test]
    fn folder_prefix() {
        let p = |v: &[&str]| prefix(&projects(&v.iter().map(|p| Target::new(p, "")).collect::<Vec<_>>()));
        assert_eq!(p(&["UMOD-Core", "UMOD-Drawdoo"]), "UMOD-Core_UMOD-Drawdoo");
        assert_eq!(p(&["UMOD-Core", "UMOD-Core"]), "UMOD-Core"); // two branches of one project
        assert_eq!(p(&["UNKW", "META"]), "META");
        assert_eq!(p(&["UNKW"]), "UNKW");
    }

    #[test]
    fn what_ai1_is_told() {
        assert!(ai1_text(&[Target::default()], false).contains("exactly one"));
        assert!(ai1_text(&[Target::new("META", "")], false).contains("the title `META`"));
        let t = ai1_text(&[Target::new("UMOD-Core", "me/core:fix-x"), Target::new("", "+new"), Target::new("UMOD-Web", "")], false);
        assert!(t.contains("3 project/branch pairs") && !t.contains("{{"), "{t}");
        assert!(t.contains("1. `UMOD-Core`, on branch `fix-x` of `me/core`\n") && t.contains("2. AUTO (you choose it), on a new branch\n") && t.contains("3. `UMOD-Web`\n"), "{t}");
        // Only suggestions: others may come in, and none are kept apart.
        let t = ai1_text(&[Target::new("UMOD-Core", "")], true);
        assert!(t.contains("1. `UMOD-Core`\n") && t.contains("suggestion") && !t.contains("exactly one") && !t.contains("{{"), "{t}");
        assert_eq!(ai1_others(&[Target::default()], true, true), "");
        let t = ai1_others(&[Target::new("UMOD-Core", "")], false, true);
        assert!(t.contains("{{OUT}}/skipped/") && !t.contains("{{REPOS}}"), "{t}");
    }

    #[test]
    fn selected_projects_as_suggestions() {
        let n = |ts: &[Target], ai1: &[&str]| -> Vec<String> {
            let ai1: Vec<String> = ai1.iter().map(|s| s.to_string()).collect();
            suggested(ts, &ai1, &known()).into_iter().map(|t| if t.branch.is_empty() { t.project } else { format!("{} {}", t.project, t.branch) }).collect()
        };
        let (core, auto) = (Target::new("UMOD-Core", "me/core:x"), Target::new("", "+new"));
        // The chosen one keeps its branch and comes first; others follow.
        assert_eq!(n(&[core.clone()], &["umod-drawdoo", "UMOD-Core", "UNKW", "UMOD-Drawdoo"]), ["UMOD-Core me/core:x", "UMOD-Drawdoo"]);
        // Nothing was asked of it: it isn't worked on.
        assert_eq!(n(&[core.clone()], &["UMOD-Web"]), ["UMOD-Web"]);
        // AI1 named none: as it was chosen.
        assert_eq!(n(&[core.clone()], &["nonsense"]), ["UMOD-Core me/core:x"]);
        assert_eq!(n(&[auto.clone()], &[]), ["UNKW +new"]);
        assert_eq!(n(&[auto, core], &["UMOD-Web", "META", "UMOD-Core"]), ["UMOD-Core me/core:x", "UMOD-Web +new", "META"]);
    }

    #[test]
    fn projects_that_are_kept_apart() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(skipped(&s(&["umod-drawdoo", "UMOD-Core", "UNKW", "x", "UMOD-Drawdoo", "META"]), &s(&["UMOD-Core"]), &known()), ["UMOD-Drawdoo", "META"]);
        assert!(said(&s(&["UNKW"]), &[], false).is_empty());
        let t = said(&s(&["UMOD-Core"]), &s(&["META"]), false);
        assert!(t.starts_with("Projects that this task works on: UMOD-Core. Change no others: no files") && t.ends_with("in META."), "{t}");
        assert!(said(&s(&["UMOD-Core", "META"]), &[], true).contains("UMOD-Core, META. Change no others, unless"));
    }
}
