//! With the program that records itself, a second one beside the one that somebody uses:
//!
//! ```text
//! MINDOO_ROOT=<target> MINDOO_SETTINGS=<some file> <target>/debug/mindoo.exe --test
//! MINDOO_TEST=1 cargo test --test live -- --ignored
//! ```

use umodo_mindoo::daemon::{self, Phase, cmd};

fn wait<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    for _ in 0..60 {
        if let Some(t) = f() {
            return t;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("{what} never came");
}

#[test]
#[ignore = "needs a mindoo.exe --test that runs"]
fn both_sides_show_the_same_choices() {
    assert!(std::env::var_os("MINDOO_TEST").is_some(), "only with one that was started for tests");
    let now = daemon::now();
    assert!(now.there && !now.old, "{now:?}");
    assert_eq!((now.mode, now.phase, now.menu), (None, Phase::Idle, false));

    daemon::ask(cmd::SAY).unwrap();
    let was = wait("what is chosen", daemon::chosen).1;
    println!("{was:?}");
    let mut c = was.clone();
    c.dual = !was.dual;
    c.mode = (was.mode + 1) % 3;
    c.model[c.mode] = (was.model[c.mode] + 1) % was.models.len();
    c.name = "a try".into();
    daemon::choose(&c).unwrap();
    let got = wait("the other choice", || daemon::chosen().filter(|g| g.1.dual == c.dual)).1;
    assert_eq!((got.mode, got.model, got.name.as_str()), (c.mode, c.model, "a try"));

    // The menu opens and closes, and says so.
    daemon::ask(cmd::MENU).unwrap();
    wait("the menu", || daemon::now().menu.then_some(()));
    daemon::ask(cmd::MENU).unwrap();
    wait("its end", || (!daemon::now().menu).then_some(()));
    daemon::choose(&was).unwrap();
    wait("the choice from before", || daemon::chosen().filter(|g| g.1.dual == was.dual && g.1.mode == was.mode));
}

/// Those for issues, and what Umodo's settings say about the projects. Nothing is shown.
#[test]
#[ignore = "needs a mindoo.exe --test that runs"]
fn settings_for_issues_reach_the_program() {
    assert!(std::env::var_os("MINDOO_TEST").is_some(), "only with one that was started for tests");
    daemon::ask(cmd::SAY).unwrap();
    let was = wait("what is chosen", daemon::chosen).1;
    let mut c = was.clone();
    (c.file_only, c.review, c.suggestions, c.screenshots) = (!was.file_only, !was.review, !was.suggestions, !was.screenshots);
    c.priority = (was.priority + 1) % 4;
    daemon::choose(&c).unwrap();
    let got = wait("the other choice", || daemon::chosen().filter(|g| g.1.file_only == c.file_only)).1;
    assert_eq!((got.review, got.suggestions, got.screenshots, got.dual, got.priority), (c.review, c.suggestions, c.screenshots, was.dual, c.priority));
    daemon::choose(&was).unwrap();
    wait("the choice from before", || daemon::chosen().filter(|g| g.1.file_only == was.file_only && g.1.suggestions == was.suggestions));
}
