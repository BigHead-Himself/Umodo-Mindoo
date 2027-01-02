//! Recodoos that wait for something else than AI2, projects that were selected, worked on and skipped, and the settings for them.

use serde_json::{Value, json};
use std::path::Path;
use umodo_mindoo::daemon::Choices;
use umodo_mindoo::store::{FILE, Reco, State, all};
use umodo_try::{World, until};

fn change(folder: &Path, f: impl FnOnce(&mut Value)) {
    Reco::read(folder).unwrap().change(f).unwrap();
}

#[test]
fn what_they_wait_for() {
    umodo_mindoo::daemon::OFF.store(true, std::sync::atomic::Ordering::Relaxed);
    let w = World::with("mindoo-waiting", vec![umodo_mindoo::app]);
    let home = w.home.join("your-stuff/Base/Mindoos/Recodoos");
    let one = home.join("Field-Guide__a-page-for-each-plate");
    let read = || Reco::read(&one).unwrap();
    assert_eq!((read().selected.as_str(), read().skipped.as_str(), read().has_to_file()), ("Auto", "", false));

    for (ai2, state) in [("queued", State::Queued), ("no-access", State::NoAccess), ("review", State::Review), ("later", State::Filed), ("waits", State::Waits), ("taken", State::AtWork)] {
        change(&one, |v| v["mindoo:ai2"] = json!(ai2));
        assert_eq!((read().state, read().is_open()), (state, ai2 != "taken"), "{ai2}");
        assert!(umodo_try::metalcore::icons::find(state.icon()).is_some(), "{state:?}");
    }
    for i in ["git-fork", "circle-slash", "scan-eye", "archive", "pause", "hourglass", "unplug"] {
        assert!(umodo_try::metalcore::icons::find(i).is_some(), "{i}");
    }
    change(&one, |v| {
        v["mindoo:ai2"] = json!("no-access");
        v["mindoo:chosen"] = json!({"places": [{"title": "Field-Guide"}, {"mindoo:new-branch": true}]});
        v["mindoo:skipped"] = json!({"projects": ["Shop", "Garden"]});
        v["mindoo:github"] = json!({"repos": [{"repo": "a/b", "status": "review"}]});
    });
    let r = read();
    assert_eq!((r.selected.as_str(), r.skipped.as_str(), r.has_to_file()), ("Field-Guide, Auto", "Shop, Garden", true));
    assert_eq!(r.about_state(), "No AI is currently available, so this recodoo is waiting for AI access.");

    // A recording that waits for the first AI.
    let raw = all(&home).into_iter().find(|r| r.state == State::Writing).unwrap().folder;
    change(&raw, |v| {
        v["mindoo:status"] = json!("queued");
        v["mindoo:starts-at"] = json!("2027-03-04T05:06:00Z");
    });
    let r = Reco::read(&raw).unwrap();
    assert!(r.state == State::Queued && !r.is_open() && r.worked.is_empty() && r.about_state().contains(" at 2027-03-04 "), "{}", r.about_state());

    let mut q = w.window("mindoo", "explore", json!({"seek": "Recodoos"}));
    q.size(1900.0, 950.0);
    until(&mut q, "the infos are there", |q| ["Selected Projects", "Worked Projects", "Skipped Projects", "Shop, Garden", "Queued", "Waiting AI access"].iter().all(|s| q.says(s)));
    // The tooltip says why, wherever the mouse is on its row.
    q.over("A page for each plate");
    until(&mut q, "why it waits", |q| q.says("No AI is currently available, so this recodoo is waiting for AI access."));
    q.over("Prices with two decimals");
    until(&mut q, "the others don't", |q| !q.says("No AI is currently available"));
    q.double_click("A page for each plate");
    until(&mut q, "its page is there", |q| q.says("Skipped: Shop, Garden") && q.says("Selected: Field-Guide, Auto") && q.says("Waiting AI access"));
    assert!(std::fs::read_to_string(one.join(FILE)).unwrap().contains("no-access"));

    // What can be done with it is in its right-click menu, and not in that of others.
    let mut q = w.window("mindoo", "explore", json!({"seek": "Recodoos"}));
    q.size(1900.0, 950.0);
    until(&mut q, "the list is there", |q| q.says("Shop, Garden"));
    q.right_click("A page for each plate");
    until(&mut q, "its menu", |q| q.says("Work on skipped projects.") && q.says("Don't start it by itself"));
    q.hot("Esc");
    q.right_click("Prices with two decimals");
    until(&mut q, "another menu", |q| q.says("Start AI2") && !q.says("Work on skipped projects.") && !q.says("File its issues"));
}

#[test]
fn settings_for_issues() {
    let mut c = Choices { filing: true, ..Default::default() };
    c.file_only = true;
    assert!(!c.files() && !c.only_files(), "without issues, they don't count");
    c.issues = true;
    assert!(c.files() && c.only_files() && c.dual, "what was chosen for Dual stage stays");
    c.review = true;
    c.suggestions = true;
    c.priority = 0;
    let mut v = c.write();
    v["issues-possible"] = json!(true);
    let again = Choices::read(&v);
    assert!(again.only_files() && again.review && again.suggestions && again.priority == 0);
    // One that is older than these settings.
    let old = Choices::read(&json!({"issues": true, "issues-possible": true}));
    assert!(old.files() && !old.only_files() && !old.review && !old.suggestions && old.priority == 3);
}
