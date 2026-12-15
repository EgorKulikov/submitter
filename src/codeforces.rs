use crate::clear;
use clipboard::{ClipboardContext, ClipboardProvider};
use crossterm::execute;
use crossterm::style::{Color, ResetColor, SetForegroundColor};
use reqwest::blocking::Client;
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use rs_sha512::{HasherContext, Sha512State};
use serde::Deserialize;
use std::hash::{BuildHasher, Hasher};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Deserialize, Eq, PartialEq, Debug)]
pub enum Verdict {
    #[serde(rename = "FAILED")]
    Failed,
    #[serde(rename = "OK")]
    Accepted,
    #[serde(rename = "PARTIAL")]
    Partial,
    #[serde(rename = "COMPILATION_ERROR")]
    CompilationError,
    #[serde(rename = "RUNTIME_ERROR")]
    RuntimeError,
    #[serde(rename = "WRONG_ANSWER")]
    WrongAnswer,
    #[serde(rename = "TIME_LIMIT_EXCEEDED")]
    TimeLimitExceeded,
    #[serde(rename = "MEMORY_LIMIT_EXCEEDED")]
    MemoryLimitExceeded,
    #[serde(rename = "IDLENESS_LIMIT_EXCEEDED")]
    IdlenessLimitExceeded,
    #[serde(rename = "SECURITY_VIOLATED")]
    SecurityViolated,
    #[serde(rename = "CRASHED")]
    Crashed,
    #[serde(rename = "INPUT_PREPARATION_CRASHED")]
    InputPreparationCrashed,
    #[serde(rename = "CHALLENGED")]
    Challenged,
    #[serde(rename = "SKIPPED")]
    Skipped,
    #[serde(rename = "TESTING")]
    Testing,
    #[serde(rename = "REJECTED")]
    Rejected,
}

#[derive(Deserialize, Eq, PartialEq, Debug)]
pub struct Problem {
    pub name: String,
    #[serde(rename = "contestId")]
    pub contest_id: Option<i64>,
    pub index: String,
}

#[derive(Deserialize, Eq, PartialEq, Debug)]
pub enum TestSet {
    #[serde(rename = "SAMPLES")]
    Samples,
    #[serde(rename = "PRETESTS")]
    Pretests,
    #[serde(rename = "TESTS")]
    Tests,
    #[serde(rename = "CHALLENGES")]
    Challenges,
}

impl TestSet {
    pub(crate) fn test_name(&self) -> &'static str {
        match self {
            TestSet::Samples => "sample",
            TestSet::Pretests => "pretest",
            TestSet::Tests => "test",
            TestSet::Challenges => "challenge",
        }
    }
}

#[derive(Deserialize, PartialEq, Debug)]
pub struct Submission {
    pub id: i64,
    #[serde(rename = "contestId")]
    pub contest_id: Option<i64>,
    pub problem: Problem,
    pub verdict: Option<Verdict>,
    pub testset: TestSet,
    #[serde(rename = "passedTestCount")]
    pub passed_test_count: i32,
    pub points: Option<f64>,
}

impl Submission {
    pub(crate) fn result(&self) -> (Color, String) {
        let color = match self.verdict {
            Some(Verdict::Accepted) => Color::Green,
            Some(Verdict::Partial) => Color::DarkYellow,
            None | Some(Verdict::Testing) => Color::Yellow,
            _ => Color::Red,
        };
        let mut verdict = match self.verdict {
            Some(Verdict::Accepted) => "Accepted".to_string(),
            Some(Verdict::Failed) => "Failed".to_string(),
            Some(Verdict::Partial) => "Partial".to_string(),
            Some(Verdict::CompilationError) => "Compilation Error".to_string(),
            Some(Verdict::RuntimeError) => "Runtime Error".to_string(),
            Some(Verdict::WrongAnswer) => "Wrong Answer".to_string(),
            Some(Verdict::TimeLimitExceeded) => "Time Limit Exceeded".to_string(),
            Some(Verdict::MemoryLimitExceeded) => "Memory Limit Exceeded".to_string(),
            Some(Verdict::IdlenessLimitExceeded) => "Idleness Limit Exceeded".to_string(),
            Some(Verdict::SecurityViolated) => "Security Violated".to_string(),
            Some(Verdict::Crashed) => "Crashed".to_string(),
            Some(Verdict::InputPreparationCrashed) => "Input Preparation Crashed".to_string(),
            Some(Verdict::Challenged) => "Challenged".to_string(),
            Some(Verdict::Skipped) => "Skipped".to_string(),
            Some(Verdict::Testing) => "Testing".to_string(),
            Some(Verdict::Rejected) => "Rejected".to_string(),
            None => "Queued".to_string(),
        };
        match self.verdict {
            Some(Verdict::Accepted)
            | None
            | Some(Verdict::Partial)
            | Some(Verdict::CompilationError) => {}
            _ => {
                verdict.push_str(&format!(
                    " on {} {}",
                    self.testset.test_name(),
                    self.passed_test_count + 1
                ));
            }
        }
        if let Some(pts) = self.points {
            verdict.push_str(&format!(" ({:.4} pts)", pts));
        }
        (color, verdict)
    }

    pub fn print_header(&self) {
        let url = if let Some(contest_id) = self.contest_id {
            format!(
                "https://codeforces.com/contest/{}/submission/{}",
                contest_id, self.id
            )
        } else {
            format!("https://codeforces.com/problemset/submission/{}", self.id)
        };
        crate::events::submitted(&url.to_string());
    }

    /// How a final verdict is reported to tools, see `events`.
    pub(crate) fn outcome(&self) -> crate::events::Outcome {
        match self.verdict {
            Some(Verdict::Accepted) => crate::events::Outcome::Accepted,
            Some(Verdict::Partial) => crate::events::Outcome::Partial,
            _ => crate::events::Outcome::Rejected,
        }
    }

    pub fn is_final_result(&self) -> bool {
        match self.verdict {
            None | Some(Verdict::Testing) => false,
            _ => true,
        }
    }
}

struct Data {
    user: String,
    api_key: String,
    api_secret: String,
}

fn read_data() -> Option<Data> {
    let http = crate::http::HttpClient::new("https://codeforces.com");
    Some(Data {
        user: http.get_cookie("cf_user")?,
        api_key: http.get_cookie("cf_api_key")?,
        api_secret: http.get_cookie("cf_api_secret")?,
    })
}

fn save_data(data: &Data) {
    let mut http = crate::http::HttpClient::new("https://codeforces.com");
    http.set_cookie("cf_user", &data.user);
    http.set_cookie("cf_api_key", &data.api_key);
    http.set_cookie("cf_api_secret", &data.api_secret);
}

fn get_data() -> Result<Data, String> {
    use crate::prompt::question;
    let user = question("codeforces", "login", "Enter your codeforces login").text()?;
    let api_key = question("codeforces", "api_key", "Enter your codeforces api key")
        .detail("Get an API key and secret at https://codeforces.com/settings/api")
        .secret()?;
    let api_secret = question("codeforces", "api_secret", "Enter your codeforces api secret").secret()?;
    let data = Data {
        user,
        api_key,
        api_secret,
    };
    save_data(&data);
    Ok(data)
}

fn get_data_or_exit() -> Data {
    get_data().unwrap_or_else(|e| {
        eprintln!("Login failed: {}", e);
        std::process::exit(1);
    })
}

fn url(method: String, mut params: Vec<(String, String)>, data: &Data) -> String {
    params.push(("apiKey".to_string(), data.api_key.clone()));
    params.push((
        "time".to_string(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            .to_string(),
    ));
    params.sort();
    let rand = format!("{:06}", rand::random::<u64>() % 1_000_000);
    let mut sig = format!("{}/{}?", rand, method);
    let mut first = true;
    for (key, value) in &params {
        if first {
            first = false;
        } else {
            sig.push('&');
        }
        sig.push_str(&format!("{}={}", key, value));
    }
    sig.push('#');
    sig.push_str(data.api_secret.as_str());
    let mut sha512hasher = Sha512State::default().build_hasher();
    sha512hasher.write(sig.as_bytes());
    let res = HasherContext::finish(&mut sha512hasher);
    let api_sig = format!("{}{:02x}", rand, res);
    params.push(("apiSig".to_string(), api_sig));
    let mut url = format!("https://codeforces.com/api/{}?", method);
    let mut first = true;
    for (key, value) in &params {
        if first {
            first = false;
        } else {
            url.push('&');
        }
        url.push_str(&format!("{}={}", key, value));
    }
    url
}

pub fn login() {
    if read_data().is_some() {
        println!("Already logged in");
    } else {
        let _ = get_data_or_exit();
        println!("Credentials saved");
    }
}

pub fn submit(task_url: String, language: String, source: String) {
    let data = if let Some(data) = read_data() {
        data
    } else {
        get_data_or_exit()
    };
    let mut ctx: ClipboardContext = ClipboardProvider::new().unwrap();
    ctx.set_contents(source.clone()).unwrap();
    let pos = match task_url.rfind("/problem/") {
        None => {
            eprintln!("Could not parse URL: {}", task_url);
            std::process::exit(1);
        }
        Some(pos) => pos,
    };
    let submit_url = if task_url.contains("problemset") {
        let slash = task_url[pos + 9..].find('/').unwrap();
        let end = task_url[pos + 10 + slash..]
            .find(|c: char| c == '/' || c == '?' || c == '#')
            .unwrap_or(task_url.len() - (pos + 10 + slash));
        let contest_id = task_url[pos + 9..pos + 9 + slash].parse::<i64>().unwrap();
        let problem_id = &task_url[pos + 10 + slash..pos + 10 + slash + end];
        format!(
            "https://codeforces.com/problemset/submit/{}/{}",
            contest_id, problem_id
        )
    } else {
        let end = task_url[pos + 9..]
            .find(|c: char| c == '/' || c == '?' || c == '#')
            .unwrap_or(task_url.len() - (pos + 9));
        let problem_id = &task_url[pos + 9..pos + 9 + end];
        format!(
            "{}/submit/{}",
            task_url[..pos].replace("https://codeforces.com", "https://codeforces.com"),
            problem_id
        )
    };
    let handoff = crate::extbridge::publish(
        crate::extbridge::Job {
            site: "codeforces",
            url: submit_url.clone(),
            language,
            source,
        },
        std::time::Duration::from_secs(60),
    ).ok();
    let url_to_open = match handoff.as_ref() {
        Some(h) => format!("{}#submitter={}:{}", submit_url, h.port, h.token),
        None => submit_url.clone(),
    };
    open::that_detached(&url_to_open).ok();
    let mut known_ids: std::collections::HashSet<i64> = std::collections::HashSet::new();
    let mut tracking_id: Option<i64> = None;
    let mut last_len = 0;
    let mut first = true;
    let mut stdout = std::io::stdout();
    let mut tries = 0;
    let mut stale_count = 0;
    let mut last_response = String::new();
    'outer: loop {
        clear(last_len);
        last_len = 0;
        // Codeforces answers a submission it does not take (a running contest the user is
        // not registered for, code sent before) on the page alone, and no submission
        // appears for the polling below to find. The extension reports what the page said.
        if tracking_id.is_none() {
            if let Some(message) = handoff.as_ref().and_then(|h| h.refusal()) {
                eprintln!("Codeforces says: {}", message);
                std::process::exit(1);
            }
        }
        let api_url = url(
            "user.status".to_string(),
            vec![
                ("handle".to_string(), data.user.clone()),
                ("from".to_string(), "1".to_string()),
                ("count".to_string(), "10".to_string()),
            ],
            &data,
        );
        let bytes = Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .unwrap()
            .get(api_url)
            .header(ACCEPT, "application/json")
            .header(CONTENT_TYPE, "application/json")
            .send()
            .and_then(|response| response.text())
            // A network error is one more unreadable response, retried below.
            .unwrap_or_default();
        // Detect stale/cached responses
        if !bytes.is_empty() && bytes == last_response {
            stale_count += 1;
            if stale_count >= 5 {
                // API is returning cached data, wait longer
                thread::sleep(Duration::from_secs(5));
                stale_count = 0;
                continue;
            }
        } else {
            stale_count = 0;
            last_response = bytes.clone();
        }
        #[derive(Deserialize, Debug)]
        struct RequestResult {
            result: Vec<Submission>,
        }
        let request_result: RequestResult = match serde_json::from_reader(bytes.as_bytes()) {
            Ok(res) => {
                tries = 0;
                res
            }
            Err(_) => {
                tries += 1;
                if tries >= 30 {
                    eprintln!("Failed to get submission status from codeforces");
                    std::process::exit(1);
                } else {
                    thread::sleep(Duration::from_secs(2));
                    continue;
                }
            }
        };
        for submission in request_result.result.into_iter() {
            if first {
                // Record all existing submission IDs
                known_ids.insert(submission.id);
            } else if let Some(tid) = tracking_id {
                // We're tracking a specific submission
                if submission.id != tid {
                    continue;
                }
                let (color, outcome) = submission.result();
                let _ = execute!(stdout, SetForegroundColor(color));
                print!("{}", outcome);
                if submission.is_final_result() {
                    crate::events::verdict(submission.outcome(), &outcome);
                } else {
                    crate::events::progress(&outcome);
                }
                let _ = execute!(stdout, ResetColor);
                if submission.is_final_result() {
                    println!();
                    break 'outer;
                } else {
                    last_len = outcome.len();
                }
            } else if !known_ids.contains(&submission.id) {
                // New submission appeared — start tracking it
                tracking_id = Some(submission.id);
                submission.print_header();
                if let Some(h) = handoff.as_ref() {
                    h.signal_close();
                }
                let (color, outcome) = submission.result();
                let _ = execute!(stdout, SetForegroundColor(color));
                print!("{}", outcome);
                if submission.is_final_result() {
                    crate::events::verdict(submission.outcome(), &outcome);
                } else {
                    crate::events::progress(&outcome);
                }
                let _ = execute!(stdout, ResetColor);
                if submission.is_final_result() {
                    println!();
                    break 'outer;
                } else {
                    last_len = outcome.len();
                }
            }
        }
        first = false;
        thread::sleep(Duration::from_secs(2));
    }
}
