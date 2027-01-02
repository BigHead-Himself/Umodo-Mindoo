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

#[test]
#[ignore = "needs a mindoo.exe --test that runs"]
fn umodo_is_told_what_it_would_show() {
    assert!(std::env::var_os("MINDOO_TEST").is_some(), "only with one that was started for tests");
    daemon::SHOWS.store(true, std::sync::atomic::Ordering::Relaxed);
    let (rings, rang) = std::sync::mpsc::channel();
    daemon::listen(move || {
        let _ = rings.send(());
    });
    assert!(daemon::now().there);
    daemon::told();
    while rang.try_recv().is_ok() {}
    daemon::ask(cmd::MENU).unwrap();
    rang.recv_timeout(std::time::Duration::from_secs(3)).expect("it rings");
    let all = wait("what it told", || Some(daemon::told()).filter(|l| !l.is_empty()));
    assert!(all.iter().any(|v| v["kind"] == "menu"), "{all:?}");
    assert!(!daemon::now().menu, "its own menu stays away");
}

/// One that runs already is told where Umodo is, and says by itself what is different. It ends at the end: start another one for
/// the other tests.
#[test]
#[ignore = "needs a mindoo.exe --test that runs, and ends it"]
fn it_comes_to_the_door_of_umodo() {
    use serde_json::{Value, json};
    use std::io::{BufRead, BufReader, Write};
    assert!(std::env::var_os("MINDOO_TEST").is_some(), "only with one that was started for tests");
    assert!(daemon::now().there);
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let door = std::env::temp_dir().join(format!("mindoo-door-{}.json", std::process::id()));
    std::fs::write(&door, json!({"port": l.local_addr().unwrap().port(), "word": "sesame"}).to_string()).unwrap();
    let words = daemon::words();
    assert!(words[1..] == ["--test", "--umodo", "{door}"], "{words:?}");
    let ok = std::process::Command::new(&words[0]).args(["--test", "--umodo", &door.to_string_lossy()]).status().unwrap();
    assert!(ok.success(), "the one that runs has taken it");

    let mut s = l.accept().unwrap().0;
    s.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
    let mut r = BufReader::new(s.try_clone().unwrap());
    let mut hears = || {
        let mut l = String::new();
        r.read_line(&mut l).unwrap();
        println!("{}", l.trim_end());
        serde_json::from_str::<Value>(&l).unwrap_or_default()
    };
    assert_eq!((hears()["helper"].clone(), hears()["call"].clone()), (json!("mindoo"), json!("folder")));
    let mut until = |f: &dyn Fn(&Value) -> bool| loop {
        let v = hears();
        assert!(!v.is_null(), "it is gone");
        if f(&v) {
            return v;
        }
    };
    until(&|v| v["contexts"].is_array());
    assert_eq!(until(&|v| v["event"] == "now")["with"]["phase"], "idle");

    // A command from there, and back again.
    let was = daemon::chosen().map(|c| c.1.ai2);
    for n in 0..2 {
        writeln!(s, "{}", json!({"run": "ai2", "with": {}})).unwrap();
        let on = until(&|v| v["event"] == "chosen")["with"]["ai2"].as_bool().unwrap();
        assert!(was.is_none_or(|w| on == (w == (n == 1))));
        assert!(until(&|v| v["call"] == "note")["with"]["text"].as_str().unwrap().contains(if on { "at once" } else { "waits" }));
    }
    // Its menu is Umodo's now.
    daemon::ask(cmd::MENU).unwrap();
    until(&|v| v["run"] == "menu");
    assert!(!daemon::now().menu);

    daemon::ask(cmd::QUIT).unwrap();
    until(&|v| v["ends"] == true);
    let _ = std::fs::remove_file(&door);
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
