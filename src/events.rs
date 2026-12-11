//! Machine-readable progress for tools that drive submitter (editor plugins, scripts).
//!
//! When the `SUBMITTER_EVENTS` environment variable is set, every step of a submission is also
//! reported on standard error as one line of the form `##submitter <json>`:
//!
//! ```text
//! ##submitter {"event":"submitted","url":"https://codeforces.com/contest/1/submission/2"}
//! ##submitter {"event":"progress","text":"Running on test 5"}
//! ##submitter {"event":"verdict","outcome":"rejected","text":"Wrong Answer on test 7"}
//! ```
//!
//! `submitted` says the judge has the submission; it carries `url` where the judge has a page
//! for a submission and `id` where it only has a number. `progress` repeats the status line
//! while the submission is judged. `verdict` comes once, after every `submitted` and `progress`
//! event, and is the last event: `outcome` is `accepted` (full marks), `partial` (some points)
//! or `rejected`. If submitter exits without a `verdict`, the submission failed or its verdict
//! could not be read, and the exit status is non-zero.
//!
//! An `ask` event is a question to the user, answered on standard input: see [`crate::prompt`].
//!
//! The ordinary output on standard output is the same with and without the variable. Each judge
//! module says what happened in so many words (`verdict(Outcome::..)`); nothing is inferred from
//! how a line is displayed.

use serde_json::json;
use std::io::Write;
use std::sync::Mutex;

const PREFIX: &str = "##submitter ";

/// How a judged submission went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Full marks.
    Accepted,
    /// Not accepted, but it scored points.
    Partial,
    Rejected,
}

impl Outcome {
    /// `has_points` only matters for a submission that is not accepted.
    pub fn of(accepted: bool, has_points: bool) -> Self {
        if accepted {
            Outcome::Accepted
        } else if has_points {
            Outcome::Partial
        } else {
            Outcome::Rejected
        }
    }

    /// The colour a verdict with this outcome is printed in, the same on every judge.
    pub fn color(self) -> crossterm::style::Color {
        use crossterm::style::Color;
        match self {
            Outcome::Accepted => Color::Green,
            Outcome::Partial => Color::DarkYellow,
            Outcome::Rejected => Color::Red,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Outcome::Accepted => "accepted",
            Outcome::Partial => "partial",
            Outcome::Rejected => "rejected",
        }
    }
}

struct State {
    last_progress: String,
    verdict_sent: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    last_progress: String::new(),
    verdict_sent: false,
});

pub fn enabled() -> bool {
    std::env::var_os("SUBMITTER_EVENTS").is_some()
}

fn emit(value: Option<serde_json::Value>) {
    let Some(value) = value else {
        return;
    };
    if !enabled() {
        return;
    }
    // Standard output may be in the middle of a status line that is redrawn in place.
    let _ = std::io::stdout().flush();
    let mut stderr = std::io::stderr().lock();
    let _ = writeln!(stderr, "{}{}", PREFIX, value);
    let _ = stderr.flush();
}

fn with_state<T>(action: impl FnOnce(&mut State) -> T) -> T {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    action(&mut state)
}

/// Something is asked of the user: see [`crate::prompt`] for the kinds and how the answer comes.
pub(crate) fn ask(kind: &str, text: &str, options: &[&str]) {
    let mut event = json!({"event": "ask", "kind": kind, "text": text});
    if !options.is_empty() {
        event["options"] = json!(options);
    }
    emit(Some(event));
}

/// The judge has the submission: prints the address of its page and reports it.
pub fn submitted(url: &str) {
    println!("Submission url: {}", url);
    report_submitted(url);
}

/// Reports the page of the submission without printing it, for judges whose module shows the
/// address elsewhere in its output.
pub fn report_submitted(url: &str) {
    emit(with_state(|state| submitted_event(state, Some(url), None)));
}

/// The judge has the submission but no page to show for it.
pub fn submitted_without_page(id: &str) {
    emit(with_state(|state| submitted_event(state, None, Some(id))));
}

/// The status line of a submission that is still being judged.
pub fn progress(text: impl AsRef<str>) {
    emit(with_state(|state| progress_event(state, text.as_ref())));
}

/// The verdict. Only the first call counts.
pub fn verdict(outcome: Outcome, text: impl AsRef<str>) {
    emit(with_state(|state| verdict_event(state, outcome, text.as_ref())));
}

fn submitted_event(state: &mut State, url: Option<&str>, id: Option<&str>) -> Option<serde_json::Value> {
    if state.verdict_sent {
        return None;
    }
    let mut event = json!({"event": "submitted"});
    if let Some(url) = url {
        event["url"] = json!(url);
    }
    if let Some(id) = id {
        event["id"] = json!(id);
    }
    Some(event)
}

fn progress_event(state: &mut State, text: &str) -> Option<serde_json::Value> {
    let text = text.trim();
    if state.verdict_sent || state.last_progress == text {
        return None;
    }
    state.last_progress = text.to_string();
    Some(json!({"event": "progress", "text": text}))
}

fn verdict_event(state: &mut State, outcome: Outcome, text: &str) -> Option<serde_json::Value> {
    if state.verdict_sent {
        return None;
    }
    state.verdict_sent = true;
    Some(json!({"event": "verdict", "outcome": outcome.name(), "text": text.trim()}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        State {
            last_progress: String::new(),
            verdict_sent: false,
        }
    }

    #[test]
    fn progress_then_verdict_then_silence() {
        let mut state = state();
        let submitted = submitted_event(&mut state, Some("https://judge/s/1"), None).unwrap();
        assert_eq!(submitted["url"], "https://judge/s/1");
        assert!(submitted.get("id").is_none());
        let first = progress_event(&mut state, "Running on test 1").unwrap();
        assert_eq!(first["event"], "progress");
        assert_eq!(first["text"], "Running on test 1");
        assert!(progress_event(&mut state, "Running on test 1").is_none());
        assert!(progress_event(&mut state, "Running on test 2").is_some());
        let verdict = verdict_event(&mut state, Outcome::Rejected, "Wrong Answer on test 2\n").unwrap();
        assert_eq!(verdict["event"], "verdict");
        assert_eq!(verdict["outcome"], "rejected");
        assert_eq!(verdict["text"], "Wrong Answer on test 2");
        // the verdict is the last event, whatever the module does afterwards
        assert!(verdict_event(&mut state, Outcome::Accepted, "Accepted").is_none());
        assert!(progress_event(&mut state, "Testing").is_none());
        assert!(submitted_event(&mut state, Some("https://judge/s/1"), None).is_none());
    }

    #[test]
    fn submission_without_a_page() {
        let event = submitted_event(&mut state(), None, Some("abc")).unwrap();
        assert_eq!(event["id"], "abc");
        assert!(event.get("url").is_none());
    }

    #[test]
    fn outcomes() {
        assert_eq!(Outcome::of(true, false), Outcome::Accepted);
        assert_eq!(Outcome::of(true, true), Outcome::Accepted);
        assert_eq!(Outcome::of(false, true), Outcome::Partial);
        assert_eq!(Outcome::of(false, false), Outcome::Rejected);
        assert_eq!(Outcome::Partial.name(), "partial");
    }
}
