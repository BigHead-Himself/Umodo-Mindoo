//! What the user can still do with a recodoo that AI1 has finished (Umodo's app Mindoo starts both, from its right-click menu):
//!
//! mindoo file <recodoo folder>    files its issues, which waited until the user has read them ("Manual review" in the menu, or
//!                                 `"issues": "ask"` of a repository). They are made from the task's file as it is now. What was
//!                                 to come after that (`mindoo:then`) then comes: AI2, or nothing yet ("File only").
//! mindoo split <recodoo folder>   its skipped projects become a recodoo of their own, and AI2 starts on it.
//!
//! Skipped projects: the user selected some projects in the menu, and asked for something in others too. While "Selected projects
//! are suggestions." is off, the recodoo sticks to the selected ones, and AI1 writes the rest as if it were another recodoo, in
//! `skipped/` (prompts\recodoo-projects.md). That folder stays in the recodoo, with its pictures, so that it needs neither the
//! recording nor an AI later. `mindoo:skipped` names the projects; the original keeps it as it is.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::ai2::{self, Began};
use crate::process::{self, Written, notify};
use crate::{config, files, github, handover, targets, util, win};

/// The folder in a recodoo with what was asked for in its skipped projects.
pub const SKIPPED: &str = "skipped";
/// `mindoo:then`, what comes once the issues are filed: AI2 starts, or nobody works on them yet. Else the recodoo waits for AI2.
pub const AI2: &str = "ai2";
pub const NOTHING: &str = "nothing";

/// The projects that a recodoo skipped.
pub fn skipped(meta: &Value) -> Vec<String> {
    config::texts(&meta["skipped"]["projects"])
}

/// AI1 has kept something apart for projects that weren't selected: it goes into the recodoo's folder, with its pictures and
/// what the menu chose. Which projects it is for.
pub fn keep_skipped(w: &Written, folder: &Path, worked: &[String], known: &[String]) -> Vec<String> {
    let (src, to) = (w.src.join(SKIPPED), folder.join(SKIPPED));
    let Ok(text) = std::fs::read_to_string(src.join("recodoo.md")) else { return vec![] };
    let mut meta = files::recodoo(&src).unwrap_or_else(|| json!({}));
    let projects = targets::skipped(&targets::ai1_projects(&meta), worked, known);
    if projects.is_empty() || std::fs::create_dir_all(to.join("frames")).is_err() {
        return vec![];
    }
    for f in std::fs::read_dir(&src).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()) {
        let _ = std::fs::copy(&f, to.join(win::file_name(&f)));
    }
    process::relink_images(&text, |rel| {
        let name = rel.replace('\\', "/").rsplit_once("frames/")?.1.to_string();
        let _ = std::fs::copy(w.pictures.join("frames").join(&name), to.join("frames").join(&name));
        None
    });
    // The AI that carries it out: AI2, or the one that did both.
    let solo = w.info["dual_stage"] == false && !process::file_only(w.info);
    let pick = |k: &str| process::ai1_choice(w.info, k);
    let doer = |what: &str| pick(&format!("{}_{what}", if solo { "ai1" } else { "ai2" }));
    let off = |k: &str| w.info[k].as_bool().unwrap_or(false);
    meta["choices"] = json!({
        "issues": off("issues"), "screenshots": off("screenshots"), "manual_review": off("manual_review"), "priority": w.info["priority"], "start": w.info["start"], "ended": w.end, "account": w.account,
        "ai1_model": pick("ai1_model"), "ai1_effort": pick("ai1_effort"), "ai2_model": doer("model"), "ai2_effort": doer("effort"),
    });
    if files::set_recodoo(&to, &meta).is_ok() { projects } else { vec![] }
}

/// Its issues are filed once the user says so; `then` comes after that.
pub fn wait_for_review(folder: &Path, then: &str) {
    if let Some(mut m) = files::recodoo(folder) {
        m["then"] = then.into();
        let _ = files::set_recodoo(folder, &m);
    }
    handover::mark(folder, handover::REVIEW);
}

/// "recodoo-00012: its title".
fn called(meta: &Value) -> String {
    format!("recodoo-{:05}: {}", meta["recodoo"].as_u64().unwrap_or(0), util::cut(meta["title"].as_str().unwrap_or(""), 120))
}

fn say(t: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout(), "{t}");
}

/// The folder that was asked for. Two clicks must not do it twice, so only one at a time does something to a recodoo: the second
/// one ends. (The name is free again once this program has ended.)
fn only_one(args: &[String]) -> Result<PathBuf, i32> {
    let Some(f) = args.first() else { return Err(2) };
    let folder = std::path::absolute(f).unwrap_or_else(|_| PathBuf::from(f));
    win::dpi_aware();
    let name: String = folder.display().to_string().to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
    let name = win::wide(&format!("Local\\Mindoo_{name}"));
    // SAFETY: a name that ends with 0, and no other arguments.
    let taken = unsafe {
        windows_sys::Win32::System::Threading::CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        windows_sys::Win32::Foundation::GetLastError() == windows_sys::Win32::Foundation::ERROR_ALREADY_EXISTS
    };
    if taken {
        say("error: it is being done already");
        return Err(4);
    }
    Ok(folder)
}

pub fn file_main(args: &[String]) -> i32 {
    let folder = match only_one(args) {
        Ok(f) => f,
        Err(code) => return code,
    };
    let log = |t: &str| util::log_to("after.log", &format!("{}: {t}", win::file_name(&folder)));
    let before = files::recodoo(&folder).unwrap_or_default();
    let filed = github::post_recodoo(&folder);
    log(&format!("file: {filed:?}"));
    match filed {
        Err(why) => {
            say(&format!("error: {why}"));
            notify(&format!("Its issues could not be filed: {}", win::file_name(&folder)), &format!("{} — {}", called(&before), util::cut(&why, 200)), Some(&folder));
            1
        }
        Ok(lines) => {
            lines.iter().for_each(|l| say(l));
            // A chat that has it already goes on with it.
            let next = if before["ai2"] != handover::REVIEW {
                String::new()
            } else if before["then"] == NOTHING {
                handover::mark(&folder, handover::LATER);
                String::new()
            } else if before["then"] == AI2 {
                match ai2::start(&folder, &log, false) {
                    Began::At(at) => format!(", and AI2 runs in {at}"),
                    Began::Waits(why) => format!(", and AI2 waits: {why}"),
                    Began::No => ", but AI2 did not start".into(),
                }
            } else {
                handover::mark(&folder, handover::WAITS);
                ", and it waits for AI2".into()
            };
            notify(&format!("{} issue(s) filed{next}", lines.len()), &called(&before), Some(&folder));
            0
        }
    }
}

/// Makes the recodoo of the skipped projects. Ok(its folder).
fn split(folder: &Path, log: &dyn Fn(&str)) -> Result<PathBuf, String> {
    let mut meta = files::recodoo(folder).ok_or("it has no _.recodoo")?;
    let (projects, src) = (skipped(&meta), folder.join(SKIPPED));
    if projects.is_empty() || !src.join("recodoo.md").is_file() {
        return Err("it has no skipped projects".into());
    }
    if let Some(was) = meta["split"].as_str().map(|n| folder.with_file_name(n)).filter(|p| p.is_dir()) {
        return Err(format!("that was done already: {}", win::file_name(&was)));
    }
    let own = files::recodoo(&src).unwrap_or_else(|| json!({}));
    let mut info = own["choices"].clone();
    if !info.is_object() {
        info = json!({});
    }
    // The skipped projects are what is selected now, each with a branch that AI chose.
    info["targets"] = targets::to_json(&projects.iter().map(|p| targets::Target::new(p, "")).collect::<Vec<_>>());
    info["dual_stage"] = true.into();
    let raw = PathBuf::from(meta["raw"].as_str().unwrap_or(""));
    let w = Written {
        info: &info,
        src: &src,
        pictures: &src,
        raw: &raw,
        id: meta["session"].as_str().unwrap_or("").into(),
        end: info["ended"].as_f64().or(meta["end"].as_f64()).unwrap_or_else(util::now_s),
        account: info["account"].as_str().unwrap_or(""),
    };
    let new = process::make_folder(&w)?;
    meta["split"] = win::file_name(&new).into();
    let _ = files::set_recodoo(folder, &meta);
    let (lines, _) = github::after_folder(&info, &raw, &new, &own, log);
    lines.iter().for_each(|l| say(l));
    Ok(new)
}

pub fn split_main(args: &[String]) -> i32 {
    let folder = match only_one(args) {
        Ok(f) => f,
        Err(code) => return code,
    };
    let log = |t: &str| util::log_to("after.log", &format!("{}: {t}", win::file_name(&folder)));
    match split(&folder, &log) {
        Err(why) => {
            log(&format!("split: {why}"));
            say(&format!("error: {why}"));
            notify("Its skipped projects were not started", &format!("{} — {}", win::file_name(&folder), util::cut(&why, 200)), Some(&folder));
            1
        }
        Ok(new) => {
            say(&format!("folder: {}", new.display()));
            let meta = files::recodoo(&new).unwrap_or_default();
            log(&format!("split: {}", new.display()));
            if github::waits_for_review(&meta) {
                wait_for_review(&new, AI2);
                notify(&format!("Its issues wait for your review: {}", win::file_name(&new)), &format!("{} — AI2 starts once they are filed", called(&meta)), Some(&new));
                return 0;
            }
            let (title, more) = match ai2::start(&new, &log, false) {
                Began::At(_) => ("AI2 started on the skipped projects", String::new()),
                Began::Waits(why) => ("Recodoo ready, AI2 waits", format!(" — {why}")),
                Began::No => ("Recodoo ready (AI2 did not start)", String::new()),
            };
            notify(&format!("{title}: {}", win::file_name(&new)), &(called(&meta) + &more), Some(&new));
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A session about CORE, in which something was asked for in DRAW too: it is kept apart, and becomes a recodoo of its own.
    /// With settings of the test's own, in a process of its own; its repositories ask first, so nothing goes to GitHub.
    #[test]
    fn skipped_projects_become_a_recodoo() {
        const KEY: &str = "MINDOO_TEST_SKIPPED";
        let Ok(dir) = std::env::var(KEY) else {
            let dir = std::env::temp_dir().join(format!("mindoo-skipped-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let settings = dir.join("settings.json");
            let set = json!({
                "recodoo/folder": dir.join("out").display().to_string(),
                "projects": [{"project": "CORE"}, {"project": "DRAW"}],
                "repositories": [{"repository": "me/Core", "project": "CORE", "folder": "C:/Fake/Core", "issues": "ask"}, {"repository": "me/Draw", "project": "DRAW", "folder": "C:/Fake/Draw", "issues": "ask"}],
            });
            files::set_settings(&settings, "mindoo", &set).unwrap();
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["skipped_projects_become_a_recodoo", "--nocapture"])
                .env(KEY, &dir)
                .env("MINDOO_SETTINGS", &settings)
                .output()
                .unwrap();
            let _ = std::fs::remove_dir_all(&dir);
            assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            return;
        };
        let raw = PathBuf::from(&dir).join("raw");
        let src = raw.join("recodoo");
        let apart = src.join(SKIPPED);
        for d in [&apart, &raw.join("frames")] {
            std::fs::create_dir_all(d).unwrap();
        }
        for f in ["f0001.jpg", "f0002.jpg"] {
            std::fs::write(raw.join("frames").join(f), f).unwrap();
        }
        let layout = |what: &str, frame: &str| format!("# Summary\n\n{what}.\n\n# Personal Setup\n\n## Notes\n- n\n\n# GitHub Content\n\n### Request 1: {what}\n\n![x](frames/{frame})\n\n{what}.\n");
        std::fs::write(src.join("recodoo.md"), layout("Serve it", "f0001.jpg")).unwrap();
        files::set_recodoo(&src, &json!({"title": "Serve it", "summary": "s", "name": "serve-it", "projects": ["CORE"], "github": {"repos": [{"repo": "me/Core", "issues": [{"request": 1, "title": "Serve it", "type": "Bug"}]}]}})).unwrap();
        std::fs::write(apart.join("recodoo.md"), layout("Draw it", "f0002.jpg")).unwrap();
        files::set_recodoo(&apart, &json!({"title": "Draw it", "summary": "s", "name": "draw-it", "projects": ["draw"], "github": {"repos": [{"repo": "me/Draw", "branch": "new:draw-it", "issues": [{"request": 1, "title": "Draw it", "type": "Feature"}]}]}})).unwrap();

        let chosen = targets::to_json(&[targets::Target::new("CORE", "")]);
        let info = json!({"targets": chosen, "issues": true, "screenshots": true, "dual_stage": false, "ai1_model": "opus", "ai1_effort": "max", "start": 1798276323.0, "suggestions": false});
        let w = Written { info: &info, src: &src, pictures: &raw, raw: &raw, id: "x".into(), end: 1798276383.0, account: "c" };
        let first = process::make_folder(&w).unwrap();
        let m = files::recodoo(&first).unwrap();
        assert_eq!((win::file_name(&first).as_str(), skipped(&m)), ("CORE__serve-it", vec!["DRAW".to_string()]));
        assert!(first.join("skipped/frames/f0002.jpg").is_file() && !first.join("skipped/frames/f0001.jpg").exists() && m["files"].as_array().is_none_or(|l| l.is_empty()), "{m:#}");
        let md = std::fs::read_to_string(first.join(m["file"].as_str().unwrap())).unwrap();
        assert!(md.contains("Projects that this task works on: CORE. Change no others: ") && md.contains("what was asked for in DRAW."), "{md}");

        // Work on skipped projects.
        let new = split(&first, &|_| {}).unwrap();
        let n = files::recodoo(&new).unwrap();
        assert_eq!((win::file_name(&new).as_str(), n["recodoo"].as_u64(), config::texts(&n["projects"])), ("DRAW__draw-it", Some(2), vec!["DRAW".to_string()]));
        assert_eq!((targets::of(&n["chosen"])[0].project.as_str(), n["ai2_model"].as_str(), n["ai2_effort"].as_str()), ("DRAW", Some("opus"), Some("max")));
        assert!(skipped(&n).is_empty() && !new.join(SKIPPED).exists() && n["screenshots"].as_array().unwrap().len() == 1, "{n:#}");
        assert!(github::waits_for_review(&n) && std::fs::read_to_string(new.join("issues.md")).unwrap().contains("Draw it"), "{n:#}");
        // The first one still says what it skipped, and it isn't done twice.
        let m = files::recodoo(&first).unwrap();
        assert_eq!((skipped(&m), m["split"].as_str()), (vec!["DRAW".to_string()], Some("DRAW__draw-it")));
        assert!(split(&first, &|_| {}).unwrap_err().contains("already"));

        // As suggestions, both are worked on, and nothing is skipped even if AI1 kept something apart for one of them.
        files::set_recodoo(&src, &json!({"title": "Both", "summary": "s", "name": "both", "projects": ["CORE", "DRAW"]})).unwrap();
        let mut info = info.clone();
        info["suggestions"] = true.into();
        let both = process::make_folder(&Written { info: &info, ..w }).unwrap();
        let m = files::recodoo(&both).unwrap();
        assert_eq!((config::texts(&m["projects"]).len(), skipped(&m).len()), (2, 0));

        wait_for_review(&new, AI2);
        let n = files::recodoo(&new).unwrap();
        assert_eq!((n["ai2"].as_str(), n["then"].as_str()), (Some("review"), Some("ai2")));
    }
}
