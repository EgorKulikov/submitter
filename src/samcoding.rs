use crate::clear;
use crate::http::HttpClient;
use crossterm::execute;
use crossterm::style::{Color, ResetColor, SetForegroundColor};
use scraper::{Html, Selector};
use std::thread;
use std::time::Duration;

const BASE_URL: &str = "https://samcoding.uz";

/// How a status from the site starts while the judge is still working, e.g.
/// "Pending" or "Running (test 12)".
const PENDING_PREFIXES: &[&str] = &[
    "pending",
    "running",
    "compiling",
    "queued",
    "in queue",
    "waiting",
    "judging",
    "testing",
];

/// What the problem page tells us about its submit form.
#[derive(Debug, PartialEq)]
struct SubmitForm {
    csrf: String,
    /// (language_id, label) as in the page's language dropdown.
    languages: Vec<(String, String)>,
    /// IDs in the "my submissions" table under the form, newest first.
    submissions: Vec<i64>,
}

pub struct SamcodingClient {
    http: HttpClient,
    /// Result page of the last submission, set by `submit`.
    result_path: String,
    /// Sends no cookies. The status API is public, and without the session's
    /// language setting it answers in English, which the status names below
    /// rely on.
    anonymous: HttpClient,
}

impl SamcodingClient {
    pub fn new() -> Self {
        let mut anonymous = HttpClient::new(BASE_URL);
        anonymous.disable_cookie_sending();
        anonymous.set_header("accept-language", "en");
        SamcodingClient {
            http: HttpClient::new(BASE_URL),
            anonymous,
            result_path: String::new(),
        }
    }

    pub fn login(&mut self) -> Result<(), String> {
        if self.is_logged_in() {
            println!("Already logged in");
            return Ok(());
        }
        self.prompt_for_cookies()?;
        if self.is_logged_in() {
            println!("Login successful");
            Ok(())
        } else {
            Err("Login failed: pasted cookies did not authenticate".to_string())
        }
    }

    fn is_logged_in(&mut self) -> bool {
        match self.http.get_text("/") {
            Ok(page) => is_logged_in_page(&page),
            Err(_) => false,
        }
    }

    fn prompt_for_cookies(&mut self) -> Result<(), String> {
        println!("Export your SamCoding cookies using the EditThisCookie browser extension on a logged-in samcoding.uz tab");
        println!("Paste the JSON cookies array:");
        let input = crate::read_pasted_json(std::io::stdin().lock(), "samcoding")?;
        let cookies: Vec<serde_json::Value> = serde_json::from_str(input.trim())
            .map_err(|e| format!("Failed to parse cookies JSON: {}", e))?;
        let mut saved = 0;
        for c in &cookies {
            let name = c.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let value = c.get("value").and_then(|v| v.as_str()).unwrap_or("");
            if name.is_empty() {
                continue;
            }
            self.http.set_cookie(name, value);
            saved += 1;
        }
        if saved == 0 {
            return Err("No cookies found in pasted JSON.".to_string());
        }
        Ok(())
    }

    /// Submit through the form on the problem page and return the new
    /// submission's ID.
    pub fn submit(&mut self, url: &str, language: &str, source: &str) -> Result<i64, String> {
        let page = self.http.get_text(url)?;
        let form = parse_submit_form(&page)?;
        let (language_id, label) = find_language(language, &form.languages).ok_or_else(|| {
            format!(
                "Language '{}' not found. Available: {}",
                language,
                form.languages
                    .iter()
                    .map(|(_, label)| label.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })?;
        println!("Language: {}", label);

        // A problem in the archive lists your submissions on its own page;
        // a contest problem lists them on the contest's "my" page.
        let contest = contest_id(url);
        let list_page = match &contest {
            Some(contest) => format!("/contests/{}/my", contest),
            None => url.to_string(),
        };
        let mut known = form.submissions.clone();
        if contest.is_some() {
            known.extend(parse_submissions(&self.http.get_text(&list_page)?));
        }

        // Django checks the Referer of an HTTPS form post against the site.
        self.http.set_header("referer", url);
        self.http.set_header("origin", BASE_URL);
        // A successful post redirects, normally back to the problem page,
        // whose submissions table then starts with the new submission.
        let resp = self.http.post_form_raw(
            url,
            &[
                ("language_id", language_id.as_str()),
                ("csrfmiddlewaretoken", form.csrf.as_str()),
                ("code", source),
            ],
        )?;
        let status = resp.status();
        let location = resp
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .map(|v| v.to_string());
        let body = resp
            .text()
            .map_err(|e| format!("Failed to read submit response: {}", e))?;
        if !status.is_success() && !status.is_redirection() {
            return Err(format!("Submit failed ({})", status));
        }
        let is_new = |id: &i64| !known.contains(id);
        let mut id = parse_submissions(&body).into_iter().filter(is_new).max();
        let mut pages = Vec::new();
        if let Some(location) = &location {
            pages.push(location.clone());
        }
        pages.push(list_page);
        for page in pages {
            if id.is_some() {
                break;
            }
            if let Ok(text) = self.http.get_text(&page) {
                id = parse_submissions(&text).into_iter().filter(is_new).max();
            }
        }
        let id = id.ok_or_else(|| {
            format!(
                "Could not find the new submission (response {}, redirect to {}). Check the site before submitting again",
                status,
                location.as_deref().unwrap_or("nowhere")
            )
        })?;
        self.result_path = match &contest {
            Some(contest) => format!("/contests/{}/submissions/{}/result", contest, id),
            None => format!("/submissions/results/{}", id),
        };
        crate::events::submitted(&format!("{}{}", BASE_URL, self.result_path));
        Ok(id)
    }

    fn status(&mut self, id: i64) -> Result<serde_json::Value, String> {
        let path = format!("/api/submissions/status/?ids={}", id);
        let key = id.to_string();
        if let Ok(json) = self.anonymous.get_json(&path) {
            if let Some(entry) = json.get(&key) {
                return Ok(entry.clone());
            }
        }
        // Not visible to the public, e.g. during a contest.
        let json = self.http.get_json(&path)?;
        json.get(&key)
            .cloned()
            .ok_or_else(|| format!("Submission {} is not in the status response", id))
    }

    pub fn poll_verdict(&mut self, id: i64) -> Result<String, String> {
        let mut stdout = std::io::stdout();
        let mut last_len = 0;
        loop {
            let entry = self.status(id)?;
            clear(last_len);
            let (display, state) = describe(&entry);
            let color = match state {
                State::Pending => Color::Yellow,
                State::Accepted => Color::Green,
                State::Rejected => Color::Red,
            };
            let _ = execute!(stdout, SetForegroundColor(color));
            if state == State::Pending {
                print!("{}", display);
                crate::events::progress(&display);
                let _ = execute!(stdout, ResetColor);
                let _ = std::io::Write::flush(&mut stdout);
                last_len = display.len();
                thread::sleep(Duration::from_secs(1));
                continue;
            }
            println!("{}", display);
            let has_points = entry
                .get("score")
                .and_then(|v| v.as_f64())
                .is_some_and(|score| score > 0.0);
            crate::events::verdict(crate::events::Outcome::of(state == State::Accepted, has_points), &display);
            let _ = execute!(stdout, ResetColor);
            if display.to_lowercase().starts_with("compilation error") {
                // The result page is only shown to the submission's owner.
                let message = self
                    .http
                    .get_text(&self.result_path.clone())
                    .ok()
                    .and_then(|page| parse_error_message(&page));
                if let Some(message) = message {
                    println!("{}", shorten(&message));
                }
            }
            return Ok(display);
        }
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum State {
    Pending,
    Accepted,
    Rejected,
}

/// Turn one entry of the status API,
/// `{"status":"Running (test 1)","time":"0 ms","memory":"0 kb","score":0}`,
/// into the text to show. Final statuses already name the failing test,
/// e.g. "Wrong Answer #5".
fn describe(entry: &serde_json::Value) -> (String, State) {
    let status = entry
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let lower = status.to_lowercase();
    if status.is_empty() || PENDING_PREFIXES.iter().any(|p| lower.starts_with(p)) {
        let display = if status.is_empty() { "Pending" } else { status };
        return (display.to_string(), State::Pending);
    }
    if lower == "accepted" {
        return ("Accepted".to_string(), State::Accepted);
    }
    let mut display = status.to_string();
    // Only worth showing for partial credit.
    if let Some(score) = entry.get("score").and_then(|v| v.as_f64()) {
        if score > 0.0 {
            display.push_str(&format!(" (score {})", score));
        }
    }
    (display, State::Rejected)
}

fn is_logged_in_page(page: &str) -> bool {
    page.contains("href=\"/sign-out\"")
}

/// Read the submit form of a problem page:
///
/// ```html
/// <select name="language_id" form="solution-form"><option value="9">Rust 1.68.2</option>...
/// <form method="post" id="solution-form">
///   <input type="hidden" name="csrfmiddlewaretoken" value="...">
/// <tbody id="submissions-body"><tr data-submission="7571">...
/// ```
///
/// Anonymous visitors get the page without the form.
fn parse_submit_form(page: &str) -> Result<SubmitForm, String> {
    let document = Html::parse_document(page);
    let select = |css: &str| Selector::parse(css).map_err(|e| e.to_string());
    let csrf = document
        .select(&select("form#solution-form input[name=csrfmiddlewaretoken]")?)
        .next()
        .and_then(|input| input.value().attr("value"))
        .ok_or(
            "No submit form on this page. Check the URL, and that you are logged in (submitter login samcoding)",
        )?
        .to_string();
    let languages: Vec<(String, String)> = document
        .select(&select("select[name=language_id] option")?)
        .filter_map(|option| {
            let id = option.value().attr("value")?.trim();
            let label = option.text().collect::<String>().trim().to_string();
            if id.is_empty() || label.is_empty() {
                None
            } else {
                Some((id.to_string(), label))
            }
        })
        .collect();
    if languages.is_empty() {
        return Err("No languages in the submit form".to_string());
    }
    let submissions = parse_submissions(page);
    Ok(SubmitForm {
        csrf,
        languages,
        submissions,
    })
}

/// The contest of a contest problem URL, `/contests/60/problems/A`.
fn contest_id(url: &str) -> Option<String> {
    let rest = url.split("/contests/").nth(1)?;
    let id = rest.split('/').next()?;
    if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) {
        Some(id.to_string())
    } else {
        None
    }
}

/// IDs of the submissions listed on a page, `<tr data-submission="7571">`.
fn parse_submissions(page: &str) -> Vec<i64> {
    let document = Html::parse_document(page);
    let selector = Selector::parse("tr[data-submission]").unwrap();
    document
        .select(&selector)
        .filter_map(|row| row.value().attr("data-submission")?.trim().parse().ok())
        .collect()
}

/// The compiler output on a submission's result page: the `<pre>` in the
/// card that follows the submitted code.
fn parse_error_message(page: &str) -> Option<String> {
    let document = Html::parse_document(page);
    let selector = Selector::parse("div.card-body > pre").ok()?;
    let text: String = document.select(&selector).next()?.text().collect();
    let text = text.trim_end().to_string();
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

/// Keep compiler output readable: single-line (minified) sources make rustc
/// quote lines that are thousands of characters long.
fn shorten(message: &str) -> String {
    const MAX_LINES: usize = 40;
    const MAX_WIDTH: usize = 200;
    let mut lines: Vec<String> = message
        .lines()
        .take(MAX_LINES)
        .map(|line| {
            if line.chars().count() > MAX_WIDTH {
                let cut: String = line.chars().take(MAX_WIDTH).collect();
                format!("{}...", cut)
            } else {
                line.to_string()
            }
        })
        .collect();
    if message.lines().count() > MAX_LINES {
        lines.push("...".to_string());
    }
    lines.join("\n")
}

/// Whether `label` ("C++20 (GCC 15)") starts with `needle` ("c++"), comparing
/// case-insensitively and ignoring spaces, and the match ends at a sensible
/// boundary, so that "C" is not "C++" or "C#", and "Java" is not
/// "Javascript". A version may follow directly ("c++" matches "C++20"), but
/// a version in the needle has to match whole numbers ("Python 3.1" is not
/// "Python 3.12").
fn label_matches(label: &str, needle: &str) -> bool {
    let needle: Vec<char> = needle
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let Some(&last) = needle.last() else {
        return false;
    };
    let mut rest = label.chars().flat_map(|c| c.to_lowercase()).peekable();
    for expected in &needle {
        while rest.peek().map_or(false, |c| c.is_whitespace()) {
            rest.next();
        }
        if rest.next() != Some(*expected) {
            return false;
        }
    }
    match rest.next() {
        None => true,
        Some(c) if c.is_whitespace() || c == '(' || c == ',' => true,
        Some('.') => true,
        Some(c) if c.is_ascii_digit() => !last.is_ascii_digit() && last != '.',
        Some(_) => false,
    }
}

/// Map a user-supplied language to an entry of the page's dropdown. Accepts
/// a label or the start of one ("Rust", "C++20", "Python 3"), and the usual
/// short names. The first match in the dropdown's order wins.
fn find_language(input: &str, languages: &[(String, String)]) -> Option<(String, String)> {
    let needle = input.trim().to_lowercase();
    if needle.is_empty() {
        return None;
    }
    let find = |needle: &str| {
        languages
            .iter()
            .find(|(_, label)| label_matches(label, needle))
            .cloned()
    };
    if let Some(found) = find(&needle) {
        return Some(found);
    }
    let compact: String = needle.chars().filter(|c| !c.is_whitespace()).collect();
    // Longest prefixes first, so "cpp20" becomes "c++20".
    const ALIASES: &[(&str, &str)] = &[
        ("javascript", "javascript"),
        ("node.js", "javascript"),
        ("nodejs", "javascript"),
        ("node", "javascript"),
        ("js", "javascript"),
        ("csharp", "c#"),
        ("cs", "c#"),
        ("cpp", "c++"),
        ("g++", "c++"),
        ("gcc", "c"),
        ("python3", "python 3"),
        ("python2", "python 2"),
        ("py3", "python 3"),
        ("py2", "python 2"),
        ("pypy3", "pypy"),
        ("py", "python"),
        ("golang", "go"),
        ("rs", "rust"),
        ("kt", "kotlin"),
        ("rb", "ruby"),
        ("pas", "pascal"),
        ("fpc", "pascal"),
    ];
    for (alias, canonical) in ALIASES {
        if let Some(version) = compact.strip_prefix(alias) {
            // Only a version may follow the alias: "rs" is Rust, "rsx" is not.
            if version.chars().all(|c| c.is_ascii_digit() || c == '.') {
                if let Some(found) = find(&format!("{}{}", canonical, version)) {
                    return Some(found);
                }
            }
        }
    }
    None
}

fn is_samcoding_url(url: &str) -> bool {
    regex::Regex::new(r"^https://(?:www\.)?samcoding\.uz/")
        .map(|re| re.is_match(url))
        .unwrap_or(false)
}

pub fn login() {
    let mut client = SamcodingClient::new();
    if let Err(e) = client.login() {
        eprintln!("Login failed: {}", e);
        std::process::exit(1);
    }
}

pub fn submit(url: String, language: String, source: String) {
    // The query and fragment are not part of the form's address.
    let url = url
        .split(|c| c == '#' || c == '?')
        .next()
        .unwrap_or(&url)
        .to_string();
    if !is_samcoding_url(&url) {
        eprintln!("Could not parse URL: {}", url);
        std::process::exit(1);
    }

    let mut client = SamcodingClient::new();

    println!("Logging in");
    if let Err(e) = client.login() {
        eprintln!("Login failed: {}", e);
        std::process::exit(1);
    }

    println!("Submitting");
    let id = match client.submit(&url, &language, &source) {
        Ok(id) => id,
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    };

    if let Err(e) = client.poll_verdict(id) {
        eprintln!("Verdict polling failed: {}", e);
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_contest_in_url() {
        assert_eq!(
            contest_id("https://samcoding.uz/contests/60/problems/A"),
            Some("60".to_string())
        );
        assert_eq!(contest_id("https://samcoding.uz/problems/1/A"), None);
    }

    // Cut down from a real logged-in problem page.
    const PAGE: &str = r#"<html><body>
<a href="/sign-out" class="dropdown-item">Log out</a>
<form action="/i18n/setlang/" method="post">
  <input type="hidden" name="csrfmiddlewaretoken" value="langtoken">
</form>
<select name="language_id" id="code-languages" form="solution-form" required>
  <option value="2" data-mime="text/x-python" >Python 3.12</option>
  <option value="1" data-mime="text/x-python" >Python 2.7</option>
  <option value="3" data-mime="text/x-csrc" >C 15.2.0</option>
  <option value="4" data-mime="text/x-c++src" >C++20 (GCC 15)</option>
  <option value="18" >C# 9, .NET 5</option>
  <option value="19" >C# (Mono)</option>
  <option value="7" >Java 21.0.2</option>
  <option value="8" >Javascript 20</option>
  <option value="9" selected>Rust 1.68.2</option>
  <option value="10" >Pypy 7.3.12</option>
  <option value="17" >Kotlin 2.2.0</option>
</select>
<form method="post" id="solution-form">
  <input type="hidden" name="csrfmiddlewaretoken" value="formtoken">
  <textarea name="code" id="editor">fn main() { let a = 1 &lt; 2; }</textarea>
</form>
<table><tbody id="submissions-body">
  <tr data-submission="7571"><td><a href="/submissions/results/7571">7571</a></td>
    <td class="text-center status text-success">Accepted</td></tr>
  <tr data-submission="7570"><td><a href="/submissions/results/7570">7570</a></td>
    <td class="text-center status text-danger">Compilation Error #1</td></tr>
</tbody></table>
</body></html>"#;

    fn languages() -> Vec<(String, String)> {
        parse_submit_form(PAGE).unwrap().languages
    }

    #[test]
    fn parses_submit_form() {
        let form = parse_submit_form(PAGE).unwrap();
        assert_eq!(form.csrf, "formtoken");
        assert_eq!(form.languages.len(), 11);
        assert_eq!(form.languages[8], ("9".to_string(), "Rust 1.68.2".to_string()));
        assert_eq!(form.submissions, vec![7571, 7570]);
    }

    #[test]
    fn anonymous_page_has_no_form() {
        let page = "<html><body><form action=\"/i18n/setlang/\" method=\"post\"><input type=\"hidden\" name=\"csrfmiddlewaretoken\" value=\"x\"></form></body></html>";
        assert!(parse_submit_form(page).unwrap_err().contains("logged in"));
        assert!(!is_logged_in_page(page));
        assert!(is_logged_in_page(PAGE));
    }

    #[test]
    fn finds_languages() {
        let languages = languages();
        let find = |s: &str| find_language(s, &languages).map(|(id, _)| id);
        assert_eq!(find("Rust"), Some("9".to_string()));
        assert_eq!(find("rust 1.68.2"), Some("9".to_string()));
        assert_eq!(find("rs"), Some("9".to_string()));
        assert_eq!(find("C++"), Some("4".to_string()));
        assert_eq!(find("C++20"), Some("4".to_string()));
        assert_eq!(find("cpp"), Some("4".to_string()));
        assert_eq!(find("cpp20"), Some("4".to_string()));
        assert_eq!(find("C++17"), None);
        assert_eq!(find("C"), Some("3".to_string()));
        assert_eq!(find("C#"), Some("18".to_string()));
        assert_eq!(find("C# (Mono)"), Some("19".to_string()));
        assert_eq!(find("Python"), Some("2".to_string()));
        assert_eq!(find("Python 3"), Some("2".to_string()));
        assert_eq!(find("python3"), Some("2".to_string()));
        assert_eq!(find("Python 2"), Some("1".to_string()));
        assert_eq!(find("Python 3.1"), None);
        assert_eq!(find("pypy"), Some("10".to_string()));
        assert_eq!(find("pypy3"), Some("10".to_string()));
        assert_eq!(find("Java"), Some("7".to_string()));
        assert_eq!(find("js"), Some("8".to_string()));
        assert_eq!(find("kotlin"), Some("17".to_string()));
        assert_eq!(find("haskell"), None);
        assert_eq!(find("  "), None);
    }

    #[test]
    fn describes_statuses() {
        let pending = serde_json::json!({"status":"Pending","time":"0 ms","memory":"0 kb","score":0});
        assert_eq!(describe(&pending), ("Pending".to_string(), State::Pending));
        let running = serde_json::json!({"status":"Running (test 12)","score":null});
        assert_eq!(
            describe(&running),
            ("Running (test 12)".to_string(), State::Pending)
        );
        let accepted = serde_json::json!({"status":"Accepted","time":"111 ms","memory":"1184 kb","score":100});
        assert_eq!(describe(&accepted), ("Accepted".to_string(), State::Accepted));
        let compile = serde_json::json!({"status":"Compilation Error #1","score":0});
        assert_eq!(
            describe(&compile),
            ("Compilation Error #1".to_string(), State::Rejected)
        );
        let partial = serde_json::json!({"status":"Wrong Answer #7","score":40});
        assert_eq!(
            describe(&partial),
            ("Wrong Answer #7 (score 40)".to_string(), State::Rejected)
        );
    }

    #[test]
    fn reads_error_message() {
        let page = r#"<div class="card"><div class="card-body"><textarea id="editor" readonly>fn main(){}</textarea></div></div>
<div class="card rounded-1"><div class="card-header"><h3 class="card-title">Error Message</h3></div>
<div class="card-body"><pre class="mb-0">error[E0599]: no function named `try_from`
  --&gt; main.rs:60:9448
</pre></div></div>"#;
        assert_eq!(
            parse_error_message(page).unwrap(),
            "error[E0599]: no function named `try_from`\n  --> main.rs:60:9448"
        );
        assert_eq!(parse_error_message("<html><body></body></html>"), None);
    }

    #[test]
    fn shortens_long_output() {
        let long = "x".repeat(500);
        assert_eq!(shorten(&long), format!("{}...", "x".repeat(200)));
        let many = vec!["line"; 50].join("\n");
        let shortened = shorten(&many);
        assert_eq!(shortened.lines().count(), 41);
        assert!(shortened.ends_with("\n..."));
        assert_eq!(shorten("short\nmessage"), "short\nmessage");
    }

    #[test]
    fn recognises_samcoding_urls() {
        assert!(is_samcoding_url("https://samcoding.uz/problems/1/A"));
        assert!(!is_samcoding_url("https://example.com/samcoding.uz/"));
    }
}
