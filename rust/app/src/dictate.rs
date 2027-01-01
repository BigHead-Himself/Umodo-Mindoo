//! Dictating into a field of Umodo, such as the one of "Ask AI". The program that records does it as a tidydoo, and its text comes
//! here. Umodo keeps how far it is (its service "dictation"), and the field looks there.

use crate::daemon::{Now, Phase};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use umodo_sdk::Cx;

/// For this long, nothing has to come of it: the program starts, and an AI looks at what was said.
const STARTS: Duration = Duration::from_secs(5);
const WRITES: Duration = Duration::from_secs(90);

pub struct Dictation {
    /// Who it is for. It is theirs, and says nothing here.
    of: Value,
    /// Since when it is as it is.
    since: Instant,
    /// It was seen to record.
    ran: bool,
    /// What it has come to: a text, or nothing.
    end: Option<Option<String>>,
}

impl Dictation {
    pub fn new(of: Value) -> Dictation {
        Dictation { of, since: Instant::now(), ran: false, end: None }
    }

    /// The program that records has said so.
    pub fn heard(&mut self, kind: &str, text: &str) {
        match kind {
            "dictated" => self.end = Some(Some(text.into())),
            "dropped" => self.end = Some(None),
            _ => {}
        }
    }

    /// Tells how far it is. False: it has ended.
    pub fn goes_on(&mut self, cx: &Cx, now: &Now) -> bool {
        let runs = now.phase != Phase::Idle;
        if runs {
            (self.ran, self.since) = (true, Instant::now());
        }
        let is = |phase: &str, more: Value| json!({"for": self.of, "phase": phase, "level": now.level, "seconds": now.seconds, "more": more});
        let (v, on) = match &self.end {
            Some(Some(t)) => (is("done", json!(t)), false),
            Some(None) => (is("gone", Value::Null), false),
            None if runs => (is(match now.phase { Phase::Recording => "records", Phase::Paused => "paused", _ => "starts" }, Value::Null), true),
            None if self.ran && self.since.elapsed() < WRITES => (is("writes", Value::Null), true),
            None if self.ran => (is("gone", json!("No text has come of it")), false),
            None if self.since.elapsed() < STARTS => (is("starts", Value::Null), true),
            None => (is("gone", json!(if now.old { "The program that records is older than this" } else { "The program that records doesn't answer" })), false),
        };
        on && cx.call("dictation", json!({"is": v})).is_ok()
            || { let _ = cx.call("dictation", json!({"is": v})); false }
    }
}
