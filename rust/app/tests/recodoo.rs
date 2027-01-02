//! A recodoo is found, played back, changed and marked.

use serde_json::json;
use umodo_try::{Quiet, World, rest, run, until};

#[test]
fn a_recodoo() {
    umodo_mindoo::daemon::OFF.store(true, std::sync::atomic::Ordering::Relaxed);
    let w = World::with("mindoo", vec![umodo_mindoo::app]);
    let folder = w.home.join("your-stuff/Base/Mindoos/Recodoos/Field-Guide__a-page-for-each-plate");
    // Whoever looks for recodoos finds them, also before Mindoo has ever run.
    let mut e = w.window("explorer", "contents", json!({"seek": {}, "find": "@recodoo"}));
    until(&mut e, "both of them", |q| q.says("A page for each plate") && q.says("Check the Latin names"));
    let find = |e: &mut Quiet, text: &str| {
        e.hot("Ctrl+F").hot("Ctrl+A").write(text);
        rest(e);
    };
    find(&mut e, "@recodoo status:waits");
    until(&mut e, "the one that waits", |q| q.says("A page for each plate") && !q.says("Check the Latin names"));

    let mut q = w.window("mindoo", "explore", json!({"seek": "Waiting"}));
    q.size(1500.0, 950.0);
    until(&mut q, "only those that wait are there", |q| q.says("A page for each plate") && !q.says("Check the Latin names"));
    until(&mut q, "it is known everywhere", |_| w.held("mindoo:waiting/").contains(&"mindoo:waiting/1".to_string()));
    // The menu has its place beside them.
    assert!(q.says("Dual stage") && q.says("AI1: Filter") && q.says("Another project"));

    q.double_click("A page for each plate");
    until(&mut q, "its recording is there", |q| q.says("Voice") && q.says("Screenshots") && q.says("Its files"));
    assert!(q.says("Waits for AI2") && q.says("0:00 of 0:50"));

    // A sentence of the task goes to its moment, and lights up while that is played.
    q.click("Below it come the names");
    rest(&mut q);
    let at = |q: &umodo_shell::quiet::Quiet| q.stage.texts.iter().find_map(|t| t.0.split_once(" of 0:50").map(|x| x.0.to_string())).unwrap();
    assert_ne!(at(&q), "0:00");
    let first = at(&q);
    run(&mut q, "mindoo", "play", json!({}));
    until(&mut q, "it goes on", |q| at(q) != first);
    until(&mut q, "it is known that it plays", |_| w.held("mindoo:playing").len() == 1);
    run(&mut q, "mindoo", "play", json!({}));
    run(&mut q, "mindoo", "start", json!({}));
    until(&mut q, "it is at its start", |q| at(q) == "0:00");
    run(&mut q, "mindoo", "next", json!({}));
    until(&mut q, "the first sentence", |q| at(q) == "0:01");

    // The task can be changed as long as nobody works on it.
    run(&mut q, "mindoo", "edit", json!({}));
    rest(&mut q);
    q.click("## What stays");
    q.hot("Ctrl+Home");
    q.write("Please! ");
    let task = folder.join("recodoo-00005.md");
    until(&mut q, "it is written down", |_| std::fs::read_to_string(&task).is_ok_and(|t| t.starts_with("Please! # A page")));
    run(&mut q, "mindoo", "edit", json!({}));

    // Somebody says that it is done.
    q.click("Done");
    until(&mut q, "it is done", |q| q.says("Not done"));
    assert!(std::fs::read_to_string(folder.join("_.recodoo")).unwrap().contains("Said by hand"));
    until(&mut q, "nothing waits any more", |_| w.held("mindoo:waiting").is_empty());

    // Said elsewhere, it is the same.
    let mut e = w.window("explorer", "contents", json!({"seek": {}, "find": "@recodoo status:done"}));
    until(&mut e, "both are done", |q| q.says("A page for each plate") && q.says("Check the Latin names"));
    let c = e.stage.texts.iter().find(|t| t.0 == "A page for each plate").unwrap().1.center();
    e.right_click_at(c.x, c.y);
    rest(&mut e);
    let c = e.stage.texts.iter().rfind(|t| t.0 == "Done").unwrap().1.center();
    e.click_at(c.x, c.y);
    // It is no longer among the results, only in the preview beside them.
    until(&mut e, "it waits again", |q| {
        let t = &q.stage.texts;
        t.iter().filter(|t| t.0 == "A page for each plate").count() == 1 && t.iter().any(|t| t.0.starts_with("Status: Waits")) && w.held("mindoo:waiting/1").len() == 1
    });
}
