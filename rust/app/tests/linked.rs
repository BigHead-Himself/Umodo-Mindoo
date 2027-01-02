//! The program that records and Umodo are linked: it says by itself how it is, and the app only runs while there is something to
//! be seen of it. The program is played here.

use serde_json::{Value, json};
use umodo_mindoo::daemon::{OFF, SAYS};
use umodo_shell::quiet::Quiet;
use umodo_try::{Helper, World, rest, run, until};

/// What the program would say of itself.
fn now(mode: &str, phase: &str, seconds: u64, shows: bool) -> Value {
    json!({"mode": mode, "phase": phase, "seconds": seconds, "level": 0.5, "waits": 2, "recorded": false, "shows": shows})
}

fn over(q: &Quiet) -> Option<u64> {
    q.shell.windows.iter().map(|w| w.id).find(|w| q.shell.is_over(*w).is_some())
}

fn runs(q: &Quiet) -> bool {
    q.shell.apps.running.contains_key("mindoo")
}

#[test]
fn the_app_runs_only_while_there_is_something_to_see() {
    OFF.store(true, std::sync::atomic::Ordering::Relaxed);
    let w = World::with("mindoo-linked", vec![umodo_mindoo::app]);
    let door = w.door();
    let mut q = w.window("launcher", "main", json!({}));
    let main = q.win;
    w.second(&mut q);
    // Recodoos wait, and nobody is there who would say how many. The app leaves it to the core.
    until(&mut q, "it has said what holds", |_| w.call("", "meanwhile", json!({}))["mindoo"]["holds"].is_array());
    w.ends(&mut q, "mindoo");
    let waits = w.held("mindoo:");
    assert!(waits.len() == 1 && waits[0].starts_with("mindoo:waiting/"), "{waits:?}");

    let mut h = Helper::of("mindoo", &["tidydoo", "markodoo", "recodoo", "send", "cancel", "pause", "ai2"], &door);
    h.say(json!({"contexts": []}));
    h.say(json!({"event": "now", "with": now("", "idle", 0, true), "wakes": false}));
    h.say(json!({"id": 1, "call": "helper"}));
    assert_eq!(h.hears()["gives"]["there"], true);
    rest(&mut q);
    assert!(!runs(&q));

    // Whatever would be asked of it is wrong: it has said everything itself.
    *SAYS.lock().unwrap() = Some(1 | 1 << 1 | 3 << 3 | 99 << 24);
    h.say(json!({"contexts": ["recording/recodoo"]}));
    h.say(json!({"event": "now", "with": now("recodoo", "recording", 75, true)}));
    until(&mut q, "the widget", |q| over(q).is_some());
    let widget = over(&q).unwrap();
    assert!(q.shell.is_over(widget).unwrap().hidden, "recordings leave it out");
    q.win = widget;
    q.size(340.0, 160.0);
    until(&mut q, "what it records", |q| q.says("1:15"));
    h.say(json!({"event": "now", "with": now("recodoo", "recording", 76, true), "wakes": false}));
    until(&mut q, "a second more", |q| q.says("1:16"));
    for _ in 0..4 {
        w.second(&mut q);
    }
    assert!(runs(&q) && over(&q).is_some(), "it stays as long as something is recorded");
    assert!(w.held("mindoo:").contains(&"mindoo:recording/recodoo".to_string()));
    // Another Umodo was used last, and shows it.
    h.say(json!({"event": "now", "with": now("recodoo", "recording", 77, false), "wakes": false}));
    until(&mut q, "it is shown elsewhere", |q| over(q).is_none());
    h.say(json!({"event": "now", "with": now("recodoo", "paused", 77, true)}));
    until(&mut q, "it is shown here again", |q| over(q).is_some());

    // The hotkeys don't need the app.
    q.win = main;
    run(&mut q, "mindoo", "send", json!({}));
    assert_eq!(h.hears(), json!({"run": "send", "with": {}}));
    h.say(json!({"contexts": ["waiting/3"]}));
    h.say(json!({"event": "now", "with": now("", "idle", 0, true), "wakes": false}));
    until(&mut q, "the widget goes", |q| over(q).is_none());
    w.ends(&mut q, "mindoo");
    assert_eq!(w.held("mindoo:"), ["mindoo:waiting/3"]);
    run(&mut q, "mindoo", "recodoo", json!({}));
    assert_eq!(h.hears()["run"], "recodoo");
    assert!(!runs(&q));

    // Its menu does: an app that was just started asks once how it is. What was chosen elsewhere is to be seen in it at once.
    *SAYS.lock().unwrap() = Some(1);
    h.say(json!({"run": "menu"}));
    until(&mut q, "the menu", |q| q.shell.windows.iter().any(|w| w.popup));
    q.win = q.shell.windows.iter().find(|w| w.popup).unwrap().id;
    q.size(360.0, 560.0);
    until(&mut q, "what is chosen", |q| q.says("Dual stage") && q.says("AI2: Task"));
    assert_eq!(w.held("mindoo:"), ["mindoo:menu", "mindoo:waiting/3"]);
    h.say(json!({"event": "chosen", "with": {"mode": "recodoo", "dual": false, "name": "round-corners"}, "wakes": false}));
    until(&mut q, "one AI does it", |q| q.says("Solo AI") && q.says("round-corners") && !q.says("AI2: Task"));
    h.say(json!({"run": "menu"}));
    until(&mut q, "the menu is gone", |q| !q.shell.windows.iter().any(|w| w.popup));
    q.win = main;

    // What is dictated into a field comes through the app, which stays for as long as that takes.
    run(&mut q, "mindoo", "dictate", json!({"for": "a field"}));
    let phase = || w.call("explorer", "dictation", Value::Null)["phase"].clone();
    until(&mut q, "it is being dictated", |_| phase() == "starts");
    h.say(json!({"event": "now", "with": now("tidydoo", "recording", 2, true)}));
    until(&mut q, "it records", |_| phase() == "records");
    assert!(over(&q).is_none(), "the field shows it");
    h.say(json!({"event": "now", "with": now("", "idle", 0, true), "wakes": false}));
    until(&mut q, "an AI looks at it", |_| phase() == "writes");
    w.second(&mut q);
    w.second(&mut q);
    assert!(runs(&q));
    h.say(json!({"event": "told", "with": [{"kind": "dictated", "text": "all red pictures"}], "wakes": false}));
    until(&mut q, "it is there", |_| phase() == "done");
    assert_eq!(w.call("explorer", "dictation", Value::Null)["more"], "all red pictures");

    // The program is gone. Nothing of it holds any more, and the app asks again how it is.
    *SAYS.lock().unwrap() = Some(1 | 1 << 1 | 3 << 3 | 99 << 24);
    drop(h);
    until(&mut q, "it is asked again", |_| w.held("mindoo:").contains(&"mindoo:paused".to_string()));
    assert!(w.held("mindoo:").contains(&"mindoo:recording/tidydoo".to_string()) && !w.held("mindoo:").contains(&"mindoo:waiting/3".to_string()));
    *SAYS.lock().unwrap() = None;
}
