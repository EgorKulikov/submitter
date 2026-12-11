//! Asking the user for something: a login, a key, cookies to paste.
//!
//! In a terminal the question is asked there. When a tool drives submitter (`SUBMITTER_EVENTS` is
//! set, see [`crate::events`]), the question is an `ask` event on standard error and the answer is
//! read from standard input, so that an editor can show a dialog of its own:
//!
//! ```text
//! ##submitter {"event":"ask","kind":"text","text":"Enter your codeforces login"}
//! ##submitter {"event":"ask","kind":"secret","text":"Password"}
//! ##submitter {"event":"ask","kind":"choice","text":"How to submit","options":["Log in","Anonymously"]}
//! ##submitter {"event":"ask","kind":"paste","text":"Paste the JSON cookies array"}
//! ```
//!
//! The answer to `text` and `secret` is one line; to `choice` a line with the number of the option,
//! counted from 0; to `paste` the pasted JSON, which may take several lines and ends where its
//! brackets balance. Standard input closed in the place of an answer means that the user gave
//! none: submitter says so and exits with a failure. What is printed before a question (where to
//! get a key, say) is part of it for the user.
//!
//! With no terminal and no tool there is nobody to ask, which is an error and not a wait.

use dialoguer::console::Term;
use dialoguer::theme::ColorfulTheme;
use dialoguer::{Input, Password, Select};
use std::io::{BufRead, IsTerminal};

const NOBODY: &str = "This needs an answer and there is no terminal to ask in: log in from a terminal with `submitter login <url>`";
const CLOSED: &str = "No answer was given: the input is closed";

fn in_terminal() -> bool {
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

fn line() -> Result<String, String> {
    let mut answer = String::new();
    let read = std::io::stdin().lock().read_line(&mut answer).map_err(|e| format!("Failed to read input: {}", e))?;
    if read == 0 {
        return Err(CLOSED.to_string());
    }
    Ok(answer.trim_end_matches(['\r', '\n']).to_string())
}

/// A line of text.
pub fn text(prompt: &str) -> Result<String, String> {
    if crate::events::enabled() {
        crate::events::ask("text", prompt, &[]);
        return line();
    }
    if !in_terminal() {
        return Err(NOBODY.to_string());
    }
    Input::with_theme(&ColorfulTheme::default())
        .with_prompt(prompt)
        .interact_on(&Term::stdout())
        .map_err(|e| e.to_string())
}

/// A line of text that is not shown while it is typed.
pub fn secret(prompt: &str) -> Result<String, String> {
    if crate::events::enabled() {
        crate::events::ask("secret", prompt, &[]);
        return line();
    }
    if !in_terminal() {
        return Err(NOBODY.to_string());
    }
    Password::with_theme(&ColorfulTheme::default())
        .with_prompt(prompt)
        .interact_on(&Term::stdout())
        .map_err(|e| e.to_string())
}

/// One of the options: its index.
pub fn choice(prompt: &str, options: &[&str]) -> Result<usize, String> {
    if crate::events::enabled() {
        crate::events::ask("choice", prompt, options);
        let answer = line()?;
        return match answer.trim().parse::<usize>() {
            Ok(index) if index < options.len() => Ok(index),
            _ => Err(format!("Not one of the options: {}", answer)),
        };
    }
    if !in_terminal() {
        return Err(NOBODY.to_string());
    }
    Select::with_theme(&ColorfulTheme::default())
        .with_prompt(prompt)
        .items(options)
        .default(0)
        .interact_on(&Term::stdout())
        .map_err(|e| format!("prompt cancelled: {}", e))
}

/// The cookies of a site, pasted as JSON; `site` is the short name `submitter login` takes.
pub fn pasted_json(site: &str) -> Result<String, String> {
    if crate::events::enabled() {
        crate::events::ask("paste", "Paste the JSON cookies array", &[]);
    }
    crate::read_pasted_json(std::io::stdin().lock(), site)
}

/// For the places that cannot go on without an answer: says why there is none and exits.
pub fn or_exit<T>(answer: Result<T, String>) -> T {
    match answer {
        Ok(answer) => answer,
        Err(error) => {
            eprintln!("{}", error);
            std::process::exit(1);
        }
    }
}
