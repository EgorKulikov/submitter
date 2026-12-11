//! How questions reach the user when submitter is not run in a terminal: asked of the tool that
//! drives it (`SUBMITTER_EVENTS=ask`), or refused. Nothing here goes to the network: each login
//! is run in an empty directory and stops at, or right after, its questions.

use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// A run that takes longer has stopped to wait for something: it is killed and the test fails.
const DEADLINE: Duration = Duration::from_secs(60);

/// What the run finds on its standard input.
enum Input<'a> {
    /// The answers of a tool, a line each: one is written only once its question was asked, and
    /// the input is closed after the last.
    Answers(&'a [&'a str]),
    /// This text, there from the start, and then the end of the input.
    Piped(&'a str),
    /// Nothing, and no end: a pipe that stays open for as long as the run lasts.
    Open,
}

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
    /// The cookie store the run left behind, if any.
    saved: Option<Value>,
}

impl Run {
    fn events(&self, name: &str) -> Vec<Value> {
        self.stderr
            .lines()
            .filter_map(|line| line.strip_prefix("##submitter "))
            .map(|json| serde_json::from_str::<Value>(json).expect("an event is JSON"))
            .filter(|event| event["event"] == name)
            .collect()
    }

    /// The `ask` events, in the order they were sent.
    fn asks(&self) -> Vec<Value> {
        self.events("ask")
    }

    /// `(kind, site, field)` of each question.
    fn asked(&self) -> Vec<(String, String, String)> {
        let part = |ask: &Value, key: &str| ask[key].as_str().unwrap().to_string();
        self.asks().iter().map(|ask| (part(ask, "kind"), part(ask, "site"), part(ask, "field"))).collect()
    }

    /// The `reason` of the one `error` event.
    fn error_reason(&self) -> String {
        let errors = self.events("error");
        assert_eq!(errors.len(), 1, "{}", self.stderr);
        errors[0]["reason"].as_str().unwrap().to_string()
    }

    /// A saved value, whatever site it is saved under.
    fn saved_value(&self, name: &str) -> Option<String> {
        let domains = self.saved.as_ref()?["domains"].as_object()?;
        domains.values().find_map(|site| site[name].as_str().map(str::to_string))
    }

    fn says(&self, text: &str) -> bool {
        self.stdout.contains(text) || self.stderr.contains(text)
    }
}

fn q(kind: &str, site: &str, field: &str) -> (String, String, String) {
    (kind.to_string(), site.to_string(), field.to_string())
}

/// Runs `submitter login <site>` in a new directory of its own, which is also its home, with
/// standard output not a terminal.
fn login(site: &str, events: Option<&str>, input: Input) -> Run {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir: PathBuf = std::env::temp_dir().join(format!("submitter-prompt-{}-{}", std::process::id(), number));
    // Not a directory that is already there: it could hold a saved login.
    std::fs::create_dir(&dir).expect("a new directory for the run");
    let mut command = Command::new(env!("CARGO_BIN_EXE_submitter"));
    command
        .args(["login", site])
        .current_dir(&dir)
        // Kattis looks for a .kattisrc at home.
        .env("HOME", &dir)
        .env_remove("SUBMITTER_EVENTS")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(events) = events {
        command.env("SUBMITTER_EVENTS", events);
    }
    let mut child = command.spawn().unwrap();
    let mut stdin = child.stdin.take();
    let mut child_stdout = child.stdout.take().unwrap();
    let child_stderr = child.stderr.take().unwrap();

    let stdout = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = child_stdout.read_to_string(&mut text);
        text
    });
    // Each question is announced as it is read, so that its answer can follow it.
    let (asked, questions) = mpsc::channel();
    let stderr = std::thread::spawn(move || {
        let mut text = String::new();
        for line in BufReader::new(child_stderr).lines() {
            let Ok(line) = line else { break };
            if line.starts_with("##submitter ") && line.contains("\"event\":\"ask\"") {
                let _ = asked.send(());
            }
            text.push_str(&line);
            text.push('\n');
        }
        text
    });

    let start = Instant::now();
    let mut timed_out = false;
    match input {
        Input::Answers(answers) => {
            for answer in answers {
                // No question in time, or the run is over: the checks of the test say which.
                if questions.recv_timeout(DEADLINE).is_err() {
                    break;
                }
                let _ = writeln!(stdin.as_mut().unwrap(), "{}", answer);
            }
            stdin = None;
        }
        Input::Piped(text) => {
            let _ = stdin.as_mut().unwrap().write_all(text.as_bytes());
            stdin = None;
        }
        Input::Open => {}
    }
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() > DEADLINE {
            timed_out = true;
            let _ = child.kill();
            break child.wait().unwrap();
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    drop(stdin);
    let run = Run {
        code: status.code(),
        stdout: stdout.join().unwrap(),
        stderr: stderr.join().unwrap(),
        saved: std::fs::read_to_string(dir.join(".submitter_cookies.json"))
            .ok()
            .map(|text| serde_json::from_str(&text).expect("the cookie store is JSON")),
    };
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!timed_out, "the run was still waiting after {:?}\n{}\n{}", DEADLINE, run.stdout, run.stderr);
    run
}

#[test]
fn nobody_to_ask_is_an_error() {
    let run = login("codeforces", None, Input::Piped(""));
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert!(run.stderr.contains("`submitter login codeforces`"), "{}", run.stderr);
    assert!(!run.stderr.contains("panicked"), "{}", run.stderr);
    assert!(run.saved.is_none());
}

#[test]
fn events_alone_do_not_ask() {
    // A tool that only follows the progress is not asked, and what it has on its standard input
    // is not taken for answers.
    let run = login("codeforces", Some("1"), Input::Piped("\"user\"\n\"key\"\n\"secret\"\n"));
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert!(run.asks().is_empty(), "{}", run.stderr);
    assert!(run.stderr.contains("`submitter login codeforces`"), "{}", run.stderr);
    assert!(run.saved.is_none());
}

#[test]
fn events_alone_do_not_wait_for_cookies() {
    // Neither read ...
    let cookies = "[{\"name\":\"REVEL_SESSION\",\"value\":\"hunter2\"}]\n";
    let run = login("atcoder", Some("1"), Input::Piped(cookies));
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert!(run.asks().is_empty(), "{}", run.stderr);
    assert!(run.stderr.contains("`submitter login atcoder`"), "{}", run.stderr);
    // ... nor waited for, when the tool keeps the input open.
    let run = login("atcoder", Some(""), Input::Open);
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert!(run.stderr.contains("`submitter login atcoder`"), "{}", run.stderr);
}

#[test]
fn tool_is_asked_and_answers() {
    let answers = ["\"user\"", "\"the key\"", "\"the secret\""];
    let run = login("codeforces", Some("ask"), Input::Answers(&answers));
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(
        run.asked(),
        [
            q("text", "codeforces", "login"),
            q("secret", "codeforces", "api_key"),
            q("secret", "codeforces", "api_secret"),
        ]
    );
    let asks = run.asks();
    assert_eq!(asks[0]["text"], "Enter your codeforces login");
    assert!(asks[1]["detail"].as_str().unwrap().contains("codeforces.com/settings/api"));
    assert!(asks[0].get("detail").is_none() && asks[0].get("options").is_none());
    // What the user has to know is in the ordinary output too.
    assert!(run.stdout.contains("codeforces.com/settings/api"), "{}", run.stdout);
    assert_eq!(run.saved_value("cf_user").as_deref(), Some("user"));
    assert_eq!(run.saved_value("cf_api_key").as_deref(), Some("the key"));
    assert_eq!(run.saved_value("cf_api_secret").as_deref(), Some("the secret"));
    // An answer is never repeated in the output.
    assert!(!run.says("the key") && !run.says("the secret"));
    assert!(run.events("error").is_empty());
}

#[test]
fn asking_is_one_word_of_the_variable() {
    let run = login("codeforces", Some("1, ask"), Input::Answers(&["null"]));
    assert_eq!(run.asks().len(), 1, "{}", run.stderr);
    let run = login("codeforces", Some("ASK"), Input::Piped("null\n"));
    assert!(run.asks().is_empty(), "{}", run.stderr);
}

#[test]
fn closed_input_is_no_answer() {
    let run = login("codeforces", Some("ask"), Input::Answers(&["\"user\""]));
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert_eq!(run.asks().len(), 2, "{}", run.stderr);
    assert!(run.stderr.contains("the input is closed"), "{}", run.stderr);
    assert_eq!(run.error_reason(), "no_answer");
    assert!(run.saved.is_none());
}

#[test]
fn null_and_empty_are_no_answer() {
    let run = login("codeforces", Some("ask"), Input::Answers(&["null", "\"key\"", "\"secret\""]));
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert_eq!(run.asks().len(), 1, "{}", run.stderr);
    assert!(run.stderr.contains("No answer was given"), "{}", run.stderr);
    assert_eq!(run.error_reason(), "no_answer");

    for empty in ["\"\"", "\"  \""] {
        let run = login("codeforces", Some("ask"), Input::Answers(&[empty, "\"key\"", "\"secret\""]));
        assert_eq!(run.code, Some(1), "{}", run.stderr);
        // asked once, not again
        assert_eq!(run.asks().len(), 1, "{}", run.stderr);
        assert!(run.stderr.contains("The answer is empty"), "{}", run.stderr);
        assert_eq!(run.error_reason(), "bad_answer");
        assert!(run.saved.is_none());
    }
}

#[test]
fn choice_is_answered_with_its_number() {
    let run = login("yosupo", Some("ask"), Input::Answers(&["1"]));
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(run.asked(), [q("choice", "yosupo", "auth")]);
    assert_eq!(run.asks()[0]["options"].as_array().unwrap().len(), 2);
    assert!(run.stdout.contains("anonymous"), "{}", run.stdout);

    // The other option goes on to the login, which is given up here.
    let run = login("yosupo", Some("ask"), Input::Answers(&["0", "\"user\"", "null"]));
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert_eq!(
        run.asked(),
        [q("choice", "yosupo", "auth"), q("text", "yosupo", "login"), q("secret", "yosupo", "password")]
    );
    assert_eq!(run.error_reason(), "no_answer");

    // A password sent to the wrong question is refused without being repeated.
    for wrong in ["\"hunter2\"", "2", "1.0"] {
        let run = login("yosupo", Some("ask"), Input::Answers(&[wrong]));
        assert_eq!(run.code, Some(1), "{}", run.stderr);
        assert!(run.stderr.contains("from 0 to 1"), "{}", run.stderr);
        assert_eq!(run.error_reason(), "bad_answer");
        assert!(!run.says("hunter2"), "{}", run.stderr);
    }

    let run = login("yosupo", Some("ask"), Input::Answers(&[]));
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert_eq!(run.error_reason(), "no_answer");
}

#[test]
fn keys_are_secrets_and_come_with_what_to_know() {
    let run = login("eolymp", Some("ask"), Input::Answers(&["null"]));
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert_eq!(run.asked(), [q("secret", "eolymp", "api_key")]);
    // Several lines of it, on the one line of the event.
    let detail = run.asks()[0]["detail"].as_str().unwrap().to_string();
    assert!(detail.contains("eolymp.com/developer") && detail.contains('\n'), "{}", detail);
    assert!(run.stdout.contains("atlas:submission:write"), "{}", run.stdout);
}

/// Unix only: elsewhere the home directory, where a real `.kattisrc` may lie, is not taken from
/// the environment, and with one the login would go to the judge.
#[cfg(unix)]
#[test]
fn kattis_token_is_a_secret() {
    let run = login("kattis", Some("ask"), Input::Answers(&["\"user\"", "null"]));
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert_eq!(run.asked(), [q("text", "kattis", "login"), q("secret", "kattis", "token")]);
    assert!(run.asks()[0]["detail"].as_str().unwrap().contains("open.kattis.com/download/kattisrc"));
    assert!(run.saved.is_none());
}

#[test]
fn cookies_are_one_line_of_json() {
    // A bracket in a value is not the end of the answer; the login then fails on the cookie
    // that is not there, before any request.
    let run = login("atcoder", Some("ask"), Input::Answers(&["[{\"name\":\"other\",\"value\":\"[[\"}]"]));
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert_eq!(run.asked(), [q("paste", "atcoder", "cookies")]);
    assert!(run.asks()[0]["detail"].as_str().unwrap().contains("EditThisCookie"));
    assert!(run.stderr.contains("REVEL_SESSION cookie not found"), "{}", run.stderr);
    assert!(run.events("error").is_empty());

    // Not a string, and not an array that goes on on the next line.
    for wrong in ["\"hunter2\"", "[\n{\"name\":\"REVEL_SESSION\",\"value\":\"hunter2\"}]"] {
        let run = login("atcoder", Some("ask"), Input::Answers(&[wrong]));
        assert_eq!(run.code, Some(1), "{}", run.stderr);
        assert_eq!(run.error_reason(), "bad_answer");
        assert!(!run.says("hunter2"), "{}", run.stderr);
    }
}

#[test]
fn cookies_can_be_piped_in_without_a_tool() {
    let run = login("atcoder", None, Input::Piped("[\n{\"name\": \"other\", \"value\": \"]\"}\n]\n"));
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert!(run.asks().is_empty());
    assert!(run.stderr.contains("REVEL_SESSION cookie not found"), "{}", run.stderr);

    let run = login("atcoder", None, Input::Piped(""));
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert!(run.stderr.contains("`submitter login atcoder`"), "{}", run.stderr);
}

#[test]
fn unknown_site_is_not_asked_about() {
    let run = login("nosuchsite", Some("ask"), Input::Open);
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert!(run.stderr.contains("Unknown site"), "{}", run.stderr);
    assert!(run.asks().is_empty());
}
