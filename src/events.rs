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
//! `outcome` is `accepted`, `partial` or `rejected`. There is at most one `verdict` event and it
//! is the last word on the submission; if submitter exits without one, the submission failed or
//! its verdict could not be read, and the exit status and the ordinary output say why. The
//! ordinary output on standard output is the same with and without the variable.

use crossterm::style::Color;
use serde_json::json;
use std::io::Write;
use std::sync::Mutex;

const PREFIX: &str = "##submitter ";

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

fn emit(value: serde_json::Value) {
    if !enabled() {
        return;
    }
    // Standard output may be in the middle of a status line that is redrawn in place.
    let _ = std::io::stdout().flush();
    let mut stderr = std::io::stderr().lock();
    let _ = writeln!(stderr, "{}{}", PREFIX, value);
    let _ = stderr.flush();
}

/// The judge has the submission: prints its address and reports it.
pub fn submitted(url: &str) {
    println!("Submission url: {}", url);
    emit(json!({"event": "submitted", "url": url}));
}

/// Reports what is shown to the user in the colour it is shown in: yellow is a submission still
/// being judged, the first line in another colour is the verdict (green accepted, dark yellow
/// partial, anything else rejected), and what follows the verdict is its breakdown, which is not
/// reported.
pub fn status(color: Color, text: impl AsRef<str>) {
    if !enabled() {
        return;
    }
    let event = {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        next_event(&mut state, color, text.as_ref())
    };
    if let Some(event) = event {
        emit(event);
    }
}

fn next_event(state: &mut State, color: Color, text: &str) -> Option<serde_json::Value> {
    let text = text.trim();
    if state.verdict_sent {
        return None;
    }
    if color == Color::Yellow {
        if state.last_progress == text {
            return None;
        }
        state.last_progress = text.to_string();
        return Some(json!({"event": "progress", "text": text}));
    }
    state.verdict_sent = true;
    let outcome = match color {
        Color::Green | Color::DarkGreen => "accepted",
        Color::DarkYellow => "partial",
        _ => "rejected",
    };
    Some(json!({"event": "verdict", "outcome": outcome, "text": text}))
}

#[cfg(test)]
mod tests {
    use super::{next_event, State};
    use crossterm::style::Color;

    fn state() -> State {
        State {
            last_progress: String::new(),
            verdict_sent: false,
        }
    }

    #[test]
    fn progress_then_verdict_then_silence() {
        let mut state = state();
        let first = next_event(&mut state, Color::Yellow, "Running on test 1").unwrap();
        assert_eq!(first["event"], "progress");
        assert_eq!(first["text"], "Running on test 1");
        assert!(next_event(&mut state, Color::Yellow, "Running on test 1").is_none());
        assert!(next_event(&mut state, Color::Yellow, "Running on test 2").is_some());
        let verdict = next_event(&mut state, Color::Red, "Wrong Answer on test 2\n").unwrap();
        assert_eq!(verdict["event"], "verdict");
        assert_eq!(verdict["outcome"], "rejected");
        assert_eq!(verdict["text"], "Wrong Answer on test 2");
        // the per-group breakdown printed after the verdict
        assert!(next_event(&mut state, Color::Green, "  Group 1: Accepted").is_none());
        assert!(next_event(&mut state, Color::Yellow, "Testing").is_none());
    }

    #[test]
    fn outcomes_follow_colours() {
        for (color, outcome) in [
            (Color::Green, "accepted"),
            (Color::DarkYellow, "partial"),
            (Color::Red, "rejected"),
        ] {
            let verdict = next_event(&mut state(), color, "x").unwrap();
            assert_eq!(verdict["outcome"], outcome);
        }
    }
}
