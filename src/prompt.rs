//! Asking the user for something: a login, a key, cookies to paste.
//!
//! In a terminal the question is asked there. A tool that drives submitter and can show a dialog
//! of its own sets `SUBMITTER_EVENTS=ask` (see [`crate::events`]): the question is then an `ask`
//! event on standard error and the answer is read from standard input.
//!
//! ```text
//! ##submitter {"event":"ask","field":"login","kind":"text","site":"codeforces","text":"Enter your codeforces login"}
//! ##submitter {"event":"ask","field":"auth","kind":"choice","options":["Log in with judge.yosupo.jp username + password","Submit anonymously (remembered for 7 days)"],"site":"yosupo","text":"How to submit to judge.yosupo.jp"}
//! ##submitter {"detail":"Export your AtCoder cookies using the EditThisCookie browser extension on a logged-in atcoder.jp tab","event":"ask","field":"cookies","kind":"paste","site":"atcoder","text":"Paste the JSON cookies array"}
//! ##submitter {"event":"error","reason":"no_answer","text":"No answer was given"}
//! ```
//!
//! The kinds are `text`, `secret`, `choice` and `paste`. `site` is the name `submitter login`
//! takes, `field` says what is asked (`login`, `password`, `api_key`, `api_secret`, `token`,
//! `cookies`, `auth`), and `detail`, where there is one, is what the user has to know to answer
//! (where to get a key, say). `secret` is asked for whatever should not be shown or logged; the
//! answer to `paste` is as sensitive.
//!
//! The answer is one line holding one JSON value: a string for `text` and `secret`, the number of
//! the option counted from 0 for `choice`, the array of cookies for `paste`. `null` says that the
//! user gave no answer, and so does standard input closed in the place of an answer; a string
//! with nothing but spaces in it and anything that is not such a value are refused. In each of
//! these cases an `error` event says which it was (`"reason":"no_answer"` or `"bad_answer"`) and
//! submitter exits with a failure: a question is asked once. Questions come one at a time, each
//! after the answer to the one before.
//!
//! Without `ask` in the variable and with no terminal there is nobody to ask, which is an error
//! and not a wait. With the variable not set at all, cookies are the exception: they are read
//! from standard input wherever it comes from, so that they can be piped in
//! (`submitter login atcoder < cookies.json`).

use dialoguer::theme::ColorfulTheme;
use dialoguer::{Input, Select};
#[cfg(not(windows))]
use dialoguer::Password;
use dialoguer::console::Term;
use serde_json::Value;
use std::io::{BufRead, IsTerminal};

const PASTE: &str = "Paste the JSON cookies array";

/// A question about `field` of `site` (the name `submitter login` takes), asked as `text`.
pub(crate) fn question<'a>(site: &'a str, field: &'a str, text: &'a str) -> Question<'a> {
    Question {
        site,
        field,
        text,
        detail: None,
    }
}

/// The cookies of a site, pasted as JSON: the text of an array. `detail` says how to get them.
pub(crate) fn cookies(site: &str, detail: &str) -> Result<String, String> {
    if crate::events::asks() {
        println!("{}", detail);
        println!("{}:", PASTE);
        crate::events::ask("paste", site, "cookies", PASTE, Some(detail), &[])?;
        return from_tool(cookies_answer);
    }
    // A tool that follows the events and does not answer has nothing to paste; what it leaves
    // on standard input is not for submitter, and waiting for it would be waiting for ever.
    if crate::events::enabled() && !std::io::stdin().is_terminal() {
        return Err(nobody(site));
    }
    println!("{}", detail);
    println!("{}:", PASTE);
    crate::read_pasted_json(std::io::stdin().lock(), site)
}

pub(crate) struct Question<'a> {
    site: &'a str,
    field: &'a str,
    text: &'a str,
    detail: Option<String>,
}

enum Asked {
    /// The tool was asked: the answer is on standard input.
    Tool,
    /// The user is to be asked in the terminal.
    Terminal,
}

impl Question<'_> {
    /// What the user has to know to answer; it is printed before the question.
    pub(crate) fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// A line of text.
    pub(crate) fn text(self) -> Result<String, String> {
        match self.ask("text", &[])? {
            Asked::Tool => from_tool(text_answer),
            Asked::Terminal => Input::with_theme(&ColorfulTheme::default())
                .with_prompt(self.text)
                .interact_on(&Term::stdout())
                .map_err(|e| e.to_string()),
        }
    }

    /// A line of text that is not shown while it is typed.
    pub(crate) fn secret(self) -> Result<String, String> {
        match self.ask("secret", &[])? {
            Asked::Tool => from_tool(text_answer),
            Asked::Terminal => hidden(self.text).map_err(|e| e.to_string()),
        }
    }

    /// One of the options: its index.
    pub(crate) fn choice(self, options: &[&str]) -> Result<usize, String> {
        match self.ask("choice", options)? {
            Asked::Tool => from_tool(|answer| choice_answer(answer, options.len())),
            Asked::Terminal => Select::with_theme(&ColorfulTheme::default())
                .with_prompt(self.text)
                .items(options)
                .default(0)
                .interact_on(&Term::stdout())
                .map_err(|e| format!("prompt cancelled: {}", e)),
        }
    }

    fn ask(&self, kind: &str, options: &[&str]) -> Result<Asked, String> {
        let tool = crate::events::asks();
        // The terminal prompts are drawn on standard output and read the keys from the terminal
        // itself, so standard input may come from anywhere.
        if !tool && !std::io::stdout().is_terminal() {
            return Err(nobody(self.site));
        }
        if let Some(detail) = &self.detail {
            println!("{}", detail);
        }
        if !tool {
            return Ok(Asked::Terminal);
        }
        crate::events::ask(kind, self.site, self.field, self.text, self.detail.as_deref(), options)?;
        Ok(Asked::Tool)
    }
}

/// Asks in the terminal for a line that is not shown while it is typed.
#[cfg(not(windows))]
fn hidden(prompt: &str) -> std::io::Result<String> {
    Password::with_theme(&ColorfulTheme::default())
        .with_prompt(prompt)
        .interact_on(&Term::stdout())
        .map_err(|dialoguer::Error::IO(e)| e)
}

/// Asks in the terminal for a line that is not shown while it is typed. The keys are read here
/// one by one: the reader `dialoguer` uses on Windows takes no notice of Backspace.
#[cfg(windows)]
fn hidden(prompt: &str) -> std::io::Result<String> {
    use dialoguer::console::Key;
    let term = Term::stdout();
    loop {
        term.write_str(&format!("{}: ", prompt))?;
        let mut typed = String::new();
        loop {
            match term.read_key()? {
                Key::Enter => break,
                Key::Backspace => {
                    typed.pop();
                }
                Key::Char(c) if !c.is_control() => typed.push(c),
                _ => {}
            }
        }
        term.write_line("")?;
        // Asked again on an empty line, as a line that is shown is.
        if !typed.is_empty() {
            return Ok(typed);
        }
    }
}

fn nobody(site: &str) -> String {
    format!(
        "This needs an answer and there is no terminal to ask in: run it in a terminal, \
         or log in there first with `submitter login {}`",
        site
    )
}

/// Why the answer of the tool cannot be used. The answer may be a secret, so it is never
/// repeated in what is said about it.
#[derive(Debug, PartialEq)]
enum Refusal {
    /// `null`, or the input is closed.
    NoAnswer(&'static str),
    /// Not what the question takes.
    BadAnswer(String),
}

impl Refusal {
    fn text(&self) -> &str {
        match self {
            Refusal::NoAnswer(text) => text,
            Refusal::BadAnswer(text) => text,
        }
    }
}

fn bad(text: impl Into<String>) -> Refusal {
    Refusal::BadAnswer(text.into())
}

/// Reads the answer of the tool to the question just asked. A refusal is reported to the tool,
/// which cannot tell it from any other failure by the exit status.
fn from_tool<T>(parse: impl FnOnce(Value) -> Result<T, Refusal>) -> Result<T, String> {
    answer(&mut std::io::stdin().lock()).and_then(parse).map_err(|refusal| {
        let reason = match refusal {
            Refusal::NoAnswer(_) => "no_answer",
            Refusal::BadAnswer(_) => "bad_answer",
        };
        crate::events::error(reason, refusal.text());
        refusal.text().to_string()
    })
}

/// The JSON value on the next line.
fn answer(reader: &mut impl BufRead) -> Result<Value, Refusal> {
    let mut line = String::new();
    let read = reader.read_line(&mut line).map_err(|e| bad(format!("Failed to read the answer: {}", e)))?;
    if read == 0 {
        return Err(Refusal::NoAnswer("No answer was given: the input is closed"));
    }
    // Some writers on Windows start what they write with a byte order mark.
    match serde_json::from_str(line.trim_start_matches('\u{feff}')) {
        Ok(Value::Null) => Err(Refusal::NoAnswer("No answer was given")),
        Ok(value) => Ok(value),
        Err(_) => Err(bad("The answer is not a JSON value on one line")),
    }
}

fn text_answer(answer: Value) -> Result<String, Refusal> {
    match answer {
        Value::String(text) if !text.trim().is_empty() => Ok(text),
        Value::String(_) => Err(bad("The answer is empty")),
        _ => Err(bad("The answer is not a JSON string")),
    }
}

fn choice_answer(answer: Value, options: usize) -> Result<usize, Refusal> {
    match answer.as_u64() {
        Some(index) if index < options as u64 => Ok(index as usize),
        _ => Err(bad(format!(
            "The answer is not the number of an option: a whole number from 0 to {} is expected",
            options.saturating_sub(1)
        ))),
    }
}

fn cookies_answer(answer: Value) -> Result<String, Refusal> {
    match answer {
        Value::Array(_) => Ok(answer.to_string()),
        _ => Err(bad("The answer is not a JSON array of cookies")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(input: &str) -> Result<Value, String> {
        answer(&mut input.as_bytes()).map_err(|refusal| refusal.text().to_string())
    }

    fn text(answer: Value) -> Result<String, String> {
        text_answer(answer).map_err(|refusal| refusal.text().to_string())
    }

    fn choice(answer: Value, options: usize) -> Result<usize, String> {
        choice_answer(answer, options).map_err(|refusal| refusal.text().to_string())
    }

    fn pasted(answer: Value) -> Result<String, String> {
        cookies_answer(answer).map_err(|refusal| refusal.text().to_string())
    }

    #[test]
    fn answer_is_one_line_of_json() {
        assert_eq!(read("\"egor\"\n\"next\"\n").unwrap(), json!("egor"));
        assert_eq!(read("\"egor\"\r\n").unwrap(), json!("egor"));
        assert_eq!(read("1").unwrap(), json!(1));
        assert_eq!(read("\u{feff} \"egor\" \n").unwrap(), json!("egor"));
        // a newline inside an answer is escaped, so that the answer stays on its line
        assert_eq!(read("\"a\\nb\"\n").unwrap(), json!("a\nb"));
    }

    #[test]
    fn answers_are_read_one_after_another() {
        let mut input = "0\n\"user\"\n\"[pass\"\n".as_bytes();
        assert_eq!(choice_answer(answer(&mut input).unwrap(), 2), Ok(0));
        assert_eq!(text_answer(answer(&mut input).unwrap()).unwrap(), "user");
        assert_eq!(text_answer(answer(&mut input).unwrap()).unwrap(), "[pass");
        assert_eq!(answer(&mut input), Err(Refusal::NoAnswer("No answer was given: the input is closed")));
    }

    #[test]
    fn no_answer() {
        assert!(read("").unwrap_err().contains("the input is closed"));
        assert_eq!(answer(&mut "null\n".as_bytes()), Err(Refusal::NoAnswer("No answer was given")));
    }

    #[test]
    fn refused_answer_is_not_repeated() {
        // the last two: a value that goes on on the next line, two values on a line
        for bad in ["hunter2\n", "\n", "\"hunter2\n", "[\"hunter2\"\n", "[\n\"hunter2\"]\n", "1 \"hunter2\"\n"] {
            let error = read(bad).unwrap_err();
            assert!(error.contains("not a JSON value"), "{}", error);
            assert!(!error.contains("hunter2"), "{}", error);
        }
        let error = choice(json!("hunter2"), 2).unwrap_err();
        assert!(!error.contains("hunter2"), "{}", error);
    }

    #[test]
    fn text_answers() {
        assert_eq!(text(json!(" spaces kept ")).unwrap(), " spaces kept ");
        assert_eq!(text(json!("")).unwrap_err(), "The answer is empty");
        assert_eq!(text(json!(" \t")).unwrap_err(), "The answer is empty");
        assert!(matches!(text_answer(json!(5)), Err(Refusal::BadAnswer(_))));
        assert!(text(json!(["a"])).is_err());
    }

    #[test]
    fn choice_answers() {
        assert_eq!(choice(json!(0), 2), Ok(0));
        assert_eq!(choice(json!(1), 2), Ok(1));
        for bad in [json!(2), json!(-1), json!(1.5), json!("1"), json!([1])] {
            let error = choice(bad, 2).unwrap_err();
            assert!(error.contains("from 0 to 1"), "{}", error);
        }
    }

    #[test]
    fn cookies_answers() {
        let cookies = json!([{"name": "a", "value": "]["}]);
        let text = pasted(read(&format!("{}\n", cookies)).unwrap()).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), cookies);
        assert!(pasted(json!("secret")).unwrap_err().contains("array"));
        assert!(pasted(json!({"name": "a"})).is_err());
    }

    #[test]
    fn nobody_names_the_site() {
        assert!(nobody("kattis").contains("`submitter login kattis`"));
    }
}
