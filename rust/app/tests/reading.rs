//! Recodoos as they lie in their folders, with what was recorded.

use umodo_mindoo::daemon::{Choices, Now, Phase};
use umodo_mindoo::store::{Session, State, all};
use umodo_try::World;

#[test]
fn from_their_folders() {
    umodo_mindoo::daemon::OFF.store(true, std::sync::atomic::Ordering::Relaxed);
    let w = World::with("mindoo-reading", vec![umodo_mindoo::app]);
    let l = all(&w.home.join("your-stuff/Base/Mindoos/Recodoos"));
    assert_eq!(l.len(), 5);
    let of = |s: State| l.iter().filter(|r| r.state == s).map(|r| r.title.as_str()).collect::<Vec<_>>();
    assert_eq!((of(State::Waits), of(State::AtWork), of(State::Writing)), (vec!["A page for each plate"], vec!["Prices with two decimals, everywhere"], vec!["opening hours in the footer"]));
    assert_eq!(of(State::Done).len(), 2);

    let r = l.iter().find(|r| r.state == State::Waits).unwrap();
    assert_eq!((r.word().as_str(), r.stages().as_str(), r.number), ("recodoo-Field-Guide__a-page-for-each-plate", "● Recorded  ● Task  ○ Done", 5));
    let s = Session::read(r.raw.as_ref().unwrap(), r.from, r.to);
    assert_eq!((s.said.len(), s.frames.len(), s.area), (7, 14, [0.0, 0.0, 1920.0, 1080.0]));
    assert!(s.streams.iter().any(|x| x.name == "Clipboard") && s.streams.iter().all(|x| x.l.iter().all(|m| m.at >= 0 && m.at + m.long <= s.long)));
    // A sentence of the task goes back to where it was said, and a picture to its moment.
    assert_eq!(s.moment_of("The website shows all plates in a grid, but a click on one does nothing."), Some(s.said[0].at));
    assert_eq!(s.moment_of("Two arrows at the bottom, to the plate before and to the next one."), Some(s.said[4].at));
    assert_eq!(s.moment_of("f0002"), Some(s.frames[1].0));
    assert_eq!(s.moment_of("Where to begin"), None);

    // One is said to be done, and what else is in its file stays.
    let mut r = r.clone();
    r.set_done(true, "Said by hand").unwrap();
    assert_eq!((r.state, r.v["mindoo:name"].as_str()), (State::Done, Some("a-page-for-each-plate")));
    r.set_done(false, "").unwrap();
    assert_eq!(r.state, State::Waits);
}

#[test]
fn what_the_program_says() {
    let n = Now::read(1 | 3 << 1 | 2 << 3 | 1 << 5 | 255 << 8 | 4 << 16 | 75 << 24);
    assert_eq!((n.mode, n.phase, n.menu, n.level, n.waits, n.seconds, n.old), (Some(2), Phase::Recording, true, 1.0, 4, 75, false));
    assert!(Now::read(0).old);

    let c = Choices::read(&serde_json::json!({
        "mode": "markodoo", "dual": true, "issues-possible": true, "models": ["a", "b", "c"], "efforts": ["low", "high"],
        "model": {"tidydoo": "a", "markodoo": "c", "recodoo": "b"}, "effort": {"tidydoo": "low", "markodoo": "high", "recodoo": "low"}, "ai1-model": "c", "ai1-effort": "high",
        "projects": [{"name": "GARDEN", "kind": "repo"}], "pairs": [{"project": "GARDEN", "kind": "repo", "branch": "+new", "branches": [{"name": "Auto", "is": "", "note": ""}, {"name": "New branch", "is": "+new", "note": ""}]}],
    }));
    assert_eq!((c.mode, c.model, c.effort, c.ai1, c.pairs[0].branches.len()), (1, [0, 2, 1], [0, 1, 0], [2, 1], 2));
    let v = c.write();
    assert_eq!((v["model"]["markodoo"].as_str(), v["pairs"][0]["branch"].as_str(), v["ai1-effort"].as_str()), (Some("c"), Some("+new"), Some("high")));
}
