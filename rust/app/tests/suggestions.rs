//! "Selected projects are suggestions." is only on once somebody has read the warning.

use serde_json::json;
use umodo_try::{World, rest, until};

#[test]
fn suggestions_are_confirmed() {
    umodo_mindoo::daemon::OFF.store(true, std::sync::atomic::Ordering::Relaxed);
    let w = World::with("mindoo-suggestions", vec![umodo_mindoo::app]);
    let mut q = w.window("mindoo", "explore", json!({}));
    rest(&mut q);
    let is = || w.call("mindoo", "setting", json!({"name": "suggestions"})) == true;
    // In the settings, by hand: the app isn't told of what it changes itself.
    let set = |on: bool| w.core.settings.set("mindoo", "suggestions", Some(json!(on))).unwrap();
    let warning = "You must trust the AI's judgement.";
    assert!(!is());

    // Switched on, it is off again until somebody has read the warning, which is a window of its own.
    let first = q.win;
    let asked = |q: &umodo_shell::quiet::Quiet| q.shell.windows.len() == 2;
    for (answer, on) in [("Leave it off", false), ("Turn it on", true)] {
        set(true);
        until(&mut q, "a window opens", asked);
        assert!(!is());
        q.newest(380.0, 190.0);
        until(&mut q, "the warning is there", |q| q.says(warning) && q.says("Selected projects are suggestions."));
        q.click(answer);
        q.win = first;
        until(&mut q, "the window is gone", |q| !asked(q));
        for _ in 0..3 {
            rest(&mut q);
        }
        assert_eq!((is(), asked(&q)), (on, false));
    }
    // Off and on again: it asks again.
    set(false);
    let marker = || ["local/apps", "local/apps/mindoo"].iter().any(|p| w.home.join(p).join("suggestions-confirmed").exists());
    until(&mut q, "it is off", |_| !marker());
    set(true);
    until(&mut q, "it asks once more", asked);
    assert!(!is());
}
