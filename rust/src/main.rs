//! Mindoo: tidydoo, markodoo and recodoo (see ..\..\README.md and ..\PLAN.md).
//!
//! mindoo.exe [--test] [--ahk <AutoHotkey window>] [--cmd <command>] [--umodo <file>]
//!                                                                     the daemon (one instance; a second start hands
//!                                                                     its command, or the way to Umodo, to the first)
//! mindoo.exe hold <pid> <stop file> [max s]                           holds Space in a chat's console
//! mindoo.exe shot <folder>                                            the menu's pictures as PNGs (to check)
//! mindoo.exe capture <session folder>                                 a recodoo session's capture (until <folder>\stop)
//! mindoo.exe process <session folder> [--no-ai1] [--again]            a captured session -> AI1 -> the recodoo folder
//! mindoo.exe ai2 <recodoo folder> [--script <x.ps1>]                  AI2 on a recodoo (start-ai2.cmd)
//! mindoo.exe file <recodoo folder>                                    files its issues, which waited for a review
//! mindoo.exe split <recodoo folder>                                   its skipped projects become a recodoo of their own
//! mindoo.exe recodoo [<which>]                                       the recodoos that wait for AI2; a chat takes one over
//! mindoo.exe gh <command> ...                                         GitHub: the user's repos, issues (`mindoo gh` lists)

#![windows_subsystem = "windows"]

mod accounts;
mod after;
mod ai2;
mod behind;
mod capture;
mod chats;
mod config;
mod controller;
mod deliver;
mod drawdoo;
mod escspace;
mod explorer;
mod files;
mod github;
mod handover;
mod hold;
mod menu;
mod menuwin;
mod meter;
mod modes;
mod obsidian;
mod recorded;
mod process;
mod queue;
mod recodoo;
mod screen;
mod selection;
mod shared;
mod targets;
mod tooltip;
mod triage;
mod trust;
mod uia;
mod ui;
mod umodo;
mod util;
mod win;
mod words;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows_sys::Win32::Foundation as F;
use windows_sys::Win32::System::Console as C;
use windows_sys::Win32::System::Threading as T;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(|s| s.as_str()) {
        Some("hold") => hold::main(&args[1..]),
        Some("shot") => shot(&args[1..]),
        Some("capture") => capture::main(&args[1..]),
        Some("process") => process::main(&args[1..]),
        Some("ai2") => ai2::main(&args[1..]),
        Some("file") => after::file_main(&args[1..]),
        Some("split") => after::split_main(&args[1..]),
        Some("recodoo") => handover::main(&args[1..]),
        Some("gh") => github::main(&args[1..]),
        _ => daemon(&args),
    };
    std::process::exit(code);
}

fn daemon(args: &[String]) -> i32 {
    let mut cmd = 0u32;
    let mut ahk = 0isize;
    let mut door: Option<std::path::PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--test" => config::set_test(true),
            "--cmd" if i + 1 < args.len() => {
                cmd = args[i + 1].parse().unwrap_or(0);
                i += 1;
            }
            "--umodo" if i + 1 < args.len() => {
                door = Some(args[i + 1].clone().into());
                i += 1;
            }
            "--ahk" if i + 1 < args.len() => {
                let a = args[i + 1].trim_start_matches("0x");
                ahk = isize::from_str_radix(a, if args[i + 1].starts_with("0x") { 16 } else { 10 }).unwrap_or(0);
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    let name = win::wide(if config::test() { r"Local\S2T_Daemon_Test" } else { r"Local\S2T_Daemon" });
    let mutex = unsafe { T::CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if unsafe { F::GetLastError() } == F::ERROR_ALREADY_EXISTS {
        // Another one runs: hand it the command (it may still be making its window).
        for _ in 0..40 {
            let h = win::find_window(ui::class());
            if h != 0 {
                if let Some(d) = &door {
                    // One from before that takes nothing of the kind: Umodo's app goes on asking it how it is.
                    return !win::hand(h, ui::DOOR, &d.to_string_lossy()) as i32;
                }
                win::post(h, controller::WM_CMD, cmd as usize, ahk);
                return 0;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        return 1;
    }
    win::dpi_aware();
    // The chats' consoles take over what this one was started with, and end at once when that is a pipe or nothing at all.
    for h in [C::STD_INPUT_HANDLE, C::STD_OUTPUT_HANDLE, C::STD_ERROR_HANDLE] {
        unsafe { C::SetStdHandle(h, std::ptr::null_mut()) };
    }
    let _ = std::fs::create_dir_all(config::state());
    let _ = std::fs::create_dir_all(config::out());
    std::panic::set_hook(Box::new(|p| {
        util::log_to("daemon-crash.log", &format!("panic: {p}"));
        util::log(&format!("panic: {p}"));
    }));
    util::log(&format!("daemon started (pid {}, rust{})", std::process::id(), if config::test() { ", test" } else { "" }));
    let shared = Arc::new(Mutex::new(shared::Shared::default()));
    umodo::share(shared.clone());
    let (tx, rx) = std::sync::mpsc::channel();
    let hwnd = ui::create_window();
    escspace::start(hwnd);
    let ctl = controller::Controller::new(shared.clone(), hwnd, rx, ahk);
    let worker = std::thread::Builder::new().name("controller".into()).spawn(move || ctl.run()).expect("the controller thread starts");
    if cmd != 0 {
        win::post(hwnd, controller::WM_CMD, cmd as usize, ahk);
    }
    if let Some(d) = &door {
        umodo::join(d);
    }
    ui::run(hwnd, tx, shared);
    umodo::part();
    let _ = worker.join();
    util::log("daemon stopped");
    unsafe { F::CloseHandle(mutex) };
    0
}

/// The menu's pictures for a look without a window: full (tidydoo idle, recodoo recording with the list open,
/// paused, cancel armed) and the widget's states.
fn shot(args: &[String]) -> i32 {
    use menu::{Hit, Phase, Slot, Steps, View};
    use modes::Mode;
    let dir = std::path::PathBuf::from(args.first().cloned().unwrap_or_else(|| ".".into()));
    let _ = std::fs::create_dir_all(&dir);
    let scale: f32 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let models = Steps { labels: ["haiku", "sonnet", "opus", "fable"].map(String::from).to_vec(), pos: 1, default: 1 };
    let efforts = Steps { labels: ["low", "medium", "high", "xhigh", "max"].map(String::from).to_vec(), pos: 1, default: 1 };
    let base = View {
        scale,
        mode: Some(Mode::Tidy),
        model: models.clone(),
        effort: efforts.clone(),
        projects: menuwin::project_items(),
        timer: "0:00".into(),
        levels: (0..90).map(|i| ((i as f32 * 0.37).sin().abs() * 0.8 + 0.1) * if i % 7 == 0 { 0.3 } else { 1.0 }).collect(),
        ..Default::default()
    };
    let mut shots: Vec<(&str, menu::Picture)> = Vec::new();
    shots.push(("full-tidydoo-idle", menu::full(&View { hover: Some(Hit::Middle), ..base.clone() })));
    shots.push((
        "full-markodoo-recording",
        menu::full(&View {
            mode: Some(Mode::Marko),
            running: true,
            phase: Phase::Recording,
            timer: "1:07".into(),
            dot_on: true,
            model: Steps { pos: 2, ..models.clone() },
            hover: Some(Hit::ModelSlider(Slot::Main)),
            ..base.clone()
        }),
    ));
    let reco = View {
        mode: Some(Mode::Reco),
        running: true,
        phase: Phase::Recording,
        timer: "4:31".into(),
        dot_on: true,
        model: Steps { pos: 2, default: 2, ..models.clone() },
        effort: Steps { pos: 3, default: 3, ..efforts.clone() },
        ai1_model: Steps { pos: 2, default: 2, ..models.clone() },
        ai1_effort: Steps { pos: 4, default: 3, ..efforts.clone() },
        dual: true,
        ai2: true,
        can_add: true,
        ..base.clone()
    };
    shots.push(("full-recodoo-recording", menu::full(&reco)));
    shots.push(("full-recodoo-grip-hover", menu::full(&View { hover: Some(Hit::Grip), ..reco.clone() })));
    shots.push((
        "full-recodoo-single-stage",
        menu::full(&View { dual: false, phase: Phase::Idle, running: false, hover: Some(Hit::DualStage), timer: "0:00".into(), ..reco.clone() }),
    ));
    let branches: Vec<menu::ListItem> = [
        ("AUTO", "AI chooses", false),
        ("New branch", "AI names it", false),
        ("drawdoo-point-on-curve", "checked out", false),
        ("main", "default", false),
        ("drawdoo", "", false),
        ("theme-editor", "on GitHub only", true),
    ]
    .iter()
    .map(|(l, n, d)| menu::ListItem { label: l.to_string(), note: n.to_string(), dim: *d, kind: None })
    .collect();
    // A project with branches besides AUTO and New branch has a repository.
    let pair = |project: &str, n: usize, branch: usize| {
        let kind = if project.is_empty() { menu::Kind::Auto } else if n > 2 { menu::Kind::Repo } else { menu::Kind::NoRepo };
        menu::PairView { project: project.into(), kind, branches: branches[..n].to_vec(), branch }
    };
    let gh = View { issues: true, issues_enabled: true, screenshots: true, priority: 3, pairs: vec![pair("UMOD", 6, 2)], ..reco.clone() };
    shots.push(("full-recodoo-issues", menu::full(&View { hover: Some(Hit::Issues), ..gh.clone() })));
    shots.push(("full-recodoo-issues-no-screenshots", menu::full(&View { screenshots: false, hover: Some(Hit::Screenshots), ..gh.clone() })));
    shots.push(("full-recodoo-file-only", menu::full(&View { file_only: true, review: true, hover: Some(Hit::FileOnly), ..gh.clone() })));
    shots.push(("full-recodoo-priority", menu::full(&View { priority: 0, hover: Some(Hit::Priority), ..gh.clone() })));
    shots.push(("full-recodoo-priority-list", menu::full(&View { priority: 3, priority_open: true, priority_hover: Some(1), hover: Some(Hit::PriorityItem(1)), ..gh.clone() })));
    shots.push(("full-recodoo-branch-list", menu::full(&View { branch_open: Some(0), branch_hover: Some(3), ..gh.clone() })));
    // Several project/branch pairs (2026-12-25): the last one AUTO; a list open; the most there can be
    let two = View { pairs: vec![pair("UMOD-Core", 6, 2), pair("UMOD-Drawdoo", 6, 1)], hover: Some(Hit::AddPair), ..gh.clone() };
    shots.push(("full-recodoo-two-pairs", menu::full(&two)));
    let three = View { pairs: vec![pair("UMOD-Core", 6, 2), pair("UMOD-Drawdoo", 6, 1), pair("", 2, 0)], ..two.clone() };
    shots.push(("full-recodoo-three-pairs-list", menu::full(&View { branch_open: Some(1), branch_hover: Some(3), hover: None, ..three.clone() })));
    shots.push(("full-recodoo-three-pairs-remove", menu::full(&View { hover: Some(Hit::RemovePair(1)), dual: false, ..three })));
    shots.push(("full-recodoo-six-pairs", menu::full(&View { pairs: vec![pair("", 2, 0); targets::MAX], can_add: false, hover: None, ..two })));
    shots.push(("full-recodoo-no-repo", menu::full(&View { issues: true, issues_enabled: false, pairs: vec![pair("META", 2, 0)], ..reco.clone() })));
    shots.push(("full-recodoo-project-list", menu::full(&View { project_open: Some(0), project_hover: Some(2), pairs: vec![pair("HPPY", 6, 0)], ..reco.clone() })));
    shots.push((
        "full-recodoo-paused-name",
        menu::full(&View { phase: Phase::Paused, name: "fix-adhoc-markers".into(), name_editing: true, caret: 9, caret_on: true, ..reco.clone() }),
    ));
    // The recording options (2026-12-04): Drawdoo running with its defaults plus widgets recorded, the pointer on a
    // switch; and Drawdoo not running.
    let (rows, _) = menuwin::rec_rows_for(false, Some(0x17));
    shots.push(("full-recodoo-recording-options", menu::full(&View { rec_open: true, rec_items: rows, rec_hover: Some(4), hover: Some(Hit::RecItem(4)), ..gh.clone() })));
    let (rows, _) = menuwin::rec_rows_for(true, None);
    shots.push(("full-recodoo-recording-no-drawdoo", menu::full(&View { rec_open: true, rec_items: rows, dual: false, ..gh.clone() })));
    // Recodoos that wait for AI2 (2026-12-28): the button under the microphone's row, and its list; more than fit
    let wait = |n: usize| -> Vec<menu::WaitItem> {
        let all = [("tiling-demo-plus-bullets", "UMOD-Core · 5 min"), ("fix-drawdoo-pictures-add-snip-mode-and-more", "UMOD-General_UMOD-Drawdoo · 3 h"), ("umodo-vision", "META · 2 days")];
        (0..n).map(|i| all[i % 3]).map(|(l, n)| menu::WaitItem { label: l.into(), note: n.into() }).collect()
    };
    shots.push(("full-recodoo-waiting", menu::full(&View { waiting: wait(1), ai2: false, hover: Some(Hit::Ai2), ..gh.clone() })));
    shots.push(("full-recodoo-waiting-list", menu::full(&View { waiting: wait(3), wait_open: true, ai2: false, hover: Some(Hit::WaitRun(1)), ..gh.clone() })));
    shots.push(("full-recodoo-waiting-many", menu::full(&View { waiting: wait(20), wait_open: true, wait_scroll: 4, dual: false, hover: Some(Hit::WaitRow(6)), ..reco.clone() })));
    shots.push(("full-recodoo-cancel-armed", menu::full(&View { cancel_armed: true, hover: Some(Hit::Cancel), ..reco.clone() })));
    shots.push(("widget-idle", menu::widget(Phase::Idle, false, false, 0.0, scale)));
    shots.push(("widget-recording", menu::widget(Phase::Recording, true, false, 1.0, scale)));
    shots.push(("widget-paused", menu::widget(Phase::Paused, false, false, 0.0, scale)));
    shots.push(("tip", menu::tip("Send to AI1 (Esc+Space)\nAI2 starts by itself once AI1 is done", scale)));
    for (name, p) in shots {
        if let Some(png) = p.png() {
            let _ = std::fs::write(dir.join(format!("{name}.png")), png);
        }
    }
    0
}
