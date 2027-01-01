//! What Umodo shows in place of the program that records: its tooltips, the small widget, and what is dictated into a field.

use serde_json::{Value, json};
use umodo_mindoo::daemon::{MODES, OFF, RECODOO, SAYS};
use umodo_shell::quiet::Quiet;
use umodo_try::{World, icon, rest, run, shot, until};

/// What the program answers is one for all of them.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// What the program answers: what runs, its phase (1 starts, 2 records, 3 is paused), how loud it is, and since how many seconds.
fn says(mode: usize, phase: usize, level: usize, seconds: usize) {
    *SAYS.lock().unwrap() = Some(1 | (mode + 1) << 1 | phase << 3 | level << 8 | seconds << 24);
}

fn tell(q: &mut Quiet, what: Value) {
    umodo_try::tell(q, "mindoo", "told", what);
}

/// The window over the screen.
fn over(q: &Quiet) -> Option<u64> {
    q.shell.windows.iter().map(|w| w.id).find(|w| q.shell.is_over(*w).is_some())
}

#[test]
fn what_the_program_would_show() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    OFF.store(true, std::sync::atomic::Ordering::Relaxed);
    let w = World::with("mindoo-shows", vec![umodo_mindoo::app]);
    let mut q = w.window("mindoo", "explore", json!({}));
    rest(&mut q);
    let main = q.win;

    // Tooltips and messages. In this window without a screen around it, they are toasts.
    tell(&mut q, json!([{"kind": "flash", "text": "It is on the clipboard", "seconds": 2.0}, {"kind": "corner", "text": "AI1 works on it"}]));
    until(&mut q, "both are said", |q| q.says("It is on the clipboard") && q.says("AI1 works on it"));
    q.shell.has_notes = true;
    tell(&mut q, json!([{"kind": "flash", "text": "By the mouse", "seconds": 2.0}, {"kind": "corner", "text": "In the corner"}]));
    until(&mut q, "both float", |q| q.shell.notes.len() == 2);
    let notes: Vec<_> = q.shell.notes.iter().map(|n| (n.note.text.clone(), n.note.seconds, n.note.corner)).collect();
    assert_eq!(notes, [("By the mouse".into(), Some(2.0), false), ("In the corner".to_string(), None, true)]);
    tell(&mut q, json!([{"kind": "corner", "text": null}]));
    until(&mut q, "nothing is worked on any more", |q| q.shell.notes.len() == 1);

    // The widget is there while something is recorded, in the corner of the screen.
    assert!(over(&q).is_none());
    says(RECODOO, 2, 150, 75);
    tell(&mut q, json!([]));
    until(&mut q, "the widget", |q| over(q).is_some());
    let widget = over(&q).unwrap();
    let o = q.shell.is_over(widget).unwrap().clone();
    assert!(o.kind == "widget" && o.shows && o.moves && o.takes == [[1792, 1028, 1904, 1064]], "{o:?}");
    q.win = widget;
    q.size((o.at[2] - o.at[0]) as f32, (o.at[3] - o.at[1]) as f32);
    until(&mut q, "what it records", |q| q.says("1:15"));
    let mid = ((o.takes[0][0] + o.takes[0][2]) / 2 - o.at[0], (o.takes[0][1] + o.takes[0][3]) / 2 - o.at[1]);
    assert!(q.shell.taken(widget).iter().any(|r| r.contains(umodo_sdk::emath::pos2(mid.0 as f32, mid.1 as f32))));
    q.at(mid.0 as f32, mid.1 as f32);
    until(&mut q, "its tooltip", |q| q.says("brings the menu back"));
    shot(&q, "mindoo-widget");

    // Dragged somewhere else, it comes there the next time.
    q.shell.over_moved(widget, [o.at[0] - 500, o.at[1] - 300, o.at[2] - 500, o.at[3] - 300]);
    let file = w.home.join("local/apps/mindoo/widget.json");
    until(&mut q, "its place is kept", |_| std::fs::read_to_string(&file).is_ok_and(|s| s.contains("1292") && s.contains("728")));
    *SAYS.lock().unwrap() = Some(1);
    tell(&mut q, json!([]));
    until(&mut q, "it goes", |q| over(q).is_none());
    q.win = main;
    says(0, 3, 0, 5);
    tell(&mut q, json!([]));
    until(&mut q, "it is back", |q| over(q).is_some());
    let widget = over(&q).unwrap();
    assert_eq!(q.shell.is_over(widget).unwrap().takes, [[1292, 728, 1404, 764]]);

    // A right click brings the menu, and then it isn't needed.
    q.win = widget;
    q.size(340.0, 160.0);
    until(&mut q, "it is paused", |q| q.says("0:05"));
    let c = q.need("0:05").center();
    q.right_click_at(c.x, c.y);
    until(&mut q, "the menu is there", |q| over(q).is_none() && q.shell.windows.iter().any(|w| w.popup));
    q.win = main;
    *SAYS.lock().unwrap() = Some(1);
    assert!(MODES.len() == 3);
}

#[test]
fn a_field_of_umodo_gets_what_is_said() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    OFF.store(true, std::sync::atomic::Ordering::Relaxed);
    let w = World::with("mindoo-dictates", vec![umodo_mindoo::app]);
    let mut q = w.window("explorer", "contents", json!({}));
    w.core.window(|s| s.apps.wake());
    run(&mut q, "explorer", "ask-ai", json!({}));
    until(&mut q, "the prompt", |q| q.says("Your prompt here"));
    let mic = icon(&q, "mic").center();
    q.click_at(mic.x, mic.y);
    until(&mut q, "it is being dictated", |_| w.call("explorer", "dictation", Value::Null)["phase"] == "starts");
    tell(&mut q, json!([{"kind": "dictated", "text": "The largest pictures of this year"}]));
    until(&mut q, "it is in the box", |q| q.says("The largest pictures of this year"));
}
