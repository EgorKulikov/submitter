use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const SERVER_LIFETIME_SECS: u64 = 600; // 10 minutes

/// The longest refusal message kept, in characters: a judge's refusal is a sentence.
const MAX_REFUSAL_CHARS: usize = 500;

#[derive(Debug, Clone)]
pub struct Job {
    pub site: &'static str,
    pub url: String,
    pub language: String,
    pub source: String,
}

pub struct Handoff {
    pub port: u16,
    pub token: String,
    close_flag: Arc<AtomicBool>,
    refusal: Arc<Mutex<Option<String>>>,
}

impl Handoff {
    pub fn signal_close(&self) {
        self.close_flag.store(true, Ordering::SeqCst);
    }

    /// What the judge answered when it refused the submission the extension made, as the
    /// extension read it off the page (`GET /refused/<token>?message=...`). No submission
    /// will appear, so a caller waiting for one should stop and report this instead.
    pub fn refusal(&self) -> Option<String> {
        self.refusal.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// The value of `name` in a request path's query string, percent-decoded.
fn query_param(path: &str, name: &str) -> Option<String> {
    let query = path.split_once('?')?.1;
    query.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        (key == name).then(|| percent_decode(value))
    })
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    (Some(h), Some(l)) => {
                        out.push((h * 16 + l) as u8);
                        i += 3;
                        continue;
                    }
                    _ => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A refusal message fit to print in a terminal: control characters (an escape sequence
/// would be run by the terminal) and runs of whitespace become single spaces, and it is
/// clamped to `MAX_REFUSAL_CHARS`.
fn clean_refusal(message: &str) -> String {
    let flat: String = message.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let words: Vec<&str> = flat.split_whitespace().collect();
    words.join(" ").chars().take(MAX_REFUSAL_CHARS).collect()
}

fn gen_token() -> String {
    let bytes: [u8; 16] = rand::random();
    let mut s = String::with_capacity(32);
    for b in bytes {
        s.push(hex_nibble(b >> 4));
        s.push(hex_nibble(b & 0x0f));
    }
    s
}

fn hex_nibble(n: u8) -> char {
    match n {
        0..=9 => (b'0' + n) as char,
        10..=15 => (b'a' + n - 10) as char,
        _ => unreachable!(),
    }
}

struct Entry {
    job: Job,
    expires_at: Instant,
}

pub(crate) struct Store {
    entries: Mutex<HashMap<String, Entry>>,
}

impl Store {
    pub(crate) fn new() -> Self {
        Store { entries: Mutex::new(HashMap::new()) }
    }

    pub(crate) fn insert(&self, job: Job, ttl: Duration) -> String {
        let token = gen_token();
        let entry = Entry { job, expires_at: Instant::now() + ttl };
        self.entries.lock().unwrap().insert(token.clone(), entry);
        token
    }

    pub(crate) fn take(&self, token: &str) -> Option<Job> {
        let mut guard = self.entries.lock().unwrap();
        let entry = guard.remove(token)?;
        if Instant::now() > entry.expires_at {
            return None;
        }
        Some(entry.job)
    }
}

pub fn publish(job: Job, ttl: Duration) -> Result<Handoff, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("bind 127.0.0.1:0 failed: {}", e))?;
    let port = listener.local_addr()
        .map_err(|e| format!("local_addr failed: {}", e))?.port();

    let store = Arc::new(Store::new());
    let token = store.insert(job, ttl);

    let store_t = Arc::clone(&store);
    let close_flag = Arc::new(AtomicBool::new(false));
    let close_flag_t = Arc::clone(&close_flag);
    let refusal = Arc::new(Mutex::new(None));
    let refused = Refused { token: token.clone(), message: Arc::clone(&refusal) };
    let deadline = Instant::now() + Duration::from_secs(SERVER_LIFETIME_SECS);

    thread::spawn(move || {
        listener.set_nonblocking(true).ok();
        loop {
            if Instant::now() > deadline {
                return; // Overall cap: 10 minutes.
            }
            match listener.accept() {
                Ok((stream, _)) => {
                    handle(stream, &store_t, &*close_flag_t, &refused);
                    // Keep the server running — /close/<token> may follow.
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(50));
                }
                Err(_) => return,
            }
        }
    });

    Ok(Handoff { port, token, close_flag, refusal })
}

/// Where the server keeps a refusal reported for the handoff's token.
struct Refused {
    token: String,
    message: Arc<Mutex<Option<String>>>,
}

fn handle(mut stream: TcpStream, store: &Store, close_flag: &AtomicBool, refused: &Refused) -> bool {
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
    let reader_stream = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => { write_404(&mut stream); return false; }
    };
    let mut reader = BufReader::new(reader_stream);

    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() {
        write_404(&mut stream);
        return false;
    }
    // Drain headers (we don't need them, but the client expects us to read them).
    let mut header = String::new();
    loop {
        header.clear();
        if reader.read_line(&mut header).is_err() { break; }
        if header == "\r\n" || header == "\n" || header.is_empty() { break; }
    }

    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        write_404(&mut stream);
        return false;
    }
    let method = parts[0];
    let path = parts[1];

    match method {
        "OPTIONS" => {
            // Chrome's Private Network Access preflight: respond with PNA + CORS
            // headers but do NOT consume the token — the actual GET follows.
            if path.strip_prefix("/job/").is_some()
                || path.strip_prefix("/close/").is_some()
                || path.strip_prefix("/refused/").is_some()
            {
                let _ = stream.write_all(
                    b"HTTP/1.1 204 No Content\r\n\
                      Access-Control-Allow-Origin: *\r\n\
                      Access-Control-Allow-Methods: GET\r\n\
                      Access-Control-Allow-Headers: *\r\n\
                      Access-Control-Allow-Private-Network: true\r\n\
                      Access-Control-Max-Age: 60\r\n\
                      Connection: close\r\n\r\n",
                );
                false // keep the server thread alive for the real GET
            } else {
                write_404(&mut stream);
                false
            }
        }
        "GET" => {
            if let Some(token) = path.strip_prefix("/job/") {
                match store.take(token) {
                    Some(job) => {
                        let body = serde_json::json!({
                            "site": job.site,
                            "url": job.url,
                            "language": job.language,
                            "source": job.source,
                        }).to_string();
                        let response = format!(
                            "HTTP/1.1 200 OK\r\n\
                             Content-Type: application/json\r\n\
                             Content-Length: {}\r\n\
                             Access-Control-Allow-Origin: *\r\n\
                             Access-Control-Allow-Private-Network: true\r\n\
                             Connection: close\r\n\r\n{}",
                            body.len(), body
                        );
                        let _ = stream.write_all(response.as_bytes());
                        false // Keep running for the /close endpoint.
                    }
                    None => { write_404(&mut stream); false }
                }
            } else if path.strip_prefix("/close/").is_some() {
                if close_flag.load(Ordering::SeqCst) {
                    let _ = stream.write_all(
                        b"HTTP/1.1 204 No Content\r\n\
                          Access-Control-Allow-Origin: *\r\n\
                          Access-Control-Allow-Private-Network: true\r\n\
                          Connection: close\r\n\r\n",
                    );
                } else {
                    write_404(&mut stream);
                }
                false // server keeps running
            } else if let Some(rest) = path.strip_prefix("/refused/") {
                // The judge refused the submission the extension made. The token keeps
                // another page from reporting one; the job was taken by now, so it is
                // checked against the handoff's own token rather than the store.
                let token = rest.split('?').next().unwrap_or("");
                let message = query_param(path, "message").map(|m| clean_refusal(&m));
                match message {
                    Some(message) if token == refused.token && !message.is_empty() => {
                        *refused.message.lock().unwrap_or_else(|e| e.into_inner()) = Some(message);
                        let _ = stream.write_all(
                            b"HTTP/1.1 204 No Content\r\n\
                              Access-Control-Allow-Origin: *\r\n\
                              Access-Control-Allow-Private-Network: true\r\n\
                              Connection: close\r\n\r\n",
                        );
                    }
                    _ => write_404(&mut stream),
                }
                false
            } else {
                write_404(&mut stream);
                false
            }
        }
        _ => { write_404(&mut stream); false }
    }
}

fn write_404(stream: &mut TcpStream) {
    let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn gen_token_is_32_lowercase_hex_chars() {
        let t = gen_token();
        assert_eq!(t.len(), 32);
        assert!(t.chars().all(|c| c.is_ascii_hexdigit() && (c.is_ascii_digit() || c.is_ascii_lowercase())));
    }

    #[test]
    fn gen_token_is_unique_across_many_calls() {
        let mut seen = HashSet::new();
        for _ in 0..1000 {
            assert!(seen.insert(gen_token()));
        }
    }

    fn sample_job() -> Job {
        Job { site: "atcoder", url: "https://atcoder.jp/x".into(), language: "C++".into(), source: "int main(){}".into() }
    }

    #[test]
    fn store_take_returns_job_once_then_none() {
        let store = Store::new();
        let token = store.insert(sample_job(), Duration::from_secs(30));
        assert!(store.take(&token).is_some());
        assert!(store.take(&token).is_none());
    }

    #[test]
    fn store_take_returns_none_after_ttl_expires() {
        let store = Store::new();
        let token = store.insert(sample_job(), Duration::from_millis(50));
        std::thread::sleep(Duration::from_millis(120));
        assert!(store.take(&token).is_none());
    }

    #[test]
    fn store_take_with_unknown_token_returns_none() {
        let store = Store::new();
        assert!(store.take("nonexistent").is_none());
    }

    #[test]
    fn publish_serves_job_once_then_404s() {
        let job = Job {
            site: "atcoder",
            url: "https://atcoder.jp/test".into(),
            language: "C++".into(),
            source: "int main(){}".into(),
        };
        let handoff = publish(job.clone(), Duration::from_secs(5)).unwrap();
        let url = format!("http://127.0.0.1:{}/job/{}", handoff.port, handoff.token);

        let r1 = reqwest::blocking::get(&url).unwrap();
        assert_eq!(r1.status(), 200);
        let v: serde_json::Value = r1.json().unwrap();
        assert_eq!(v["site"], "atcoder");
        assert_eq!(v["url"], "https://atcoder.jp/test");
        assert_eq!(v["language"], "C++");
        assert_eq!(v["source"], "int main(){}");

        // Second request: 404 (token consumed; server stays alive for /close endpoint).
        let r2 = reqwest::blocking::get(&url);
        match r2 {
            Ok(resp) => assert_eq!(resp.status(), 404),
            Err(_) => {} // Connection refused is also acceptable.
        }
    }

    #[test]
    fn publish_returns_404_for_wrong_token() {
        let job = Job {
            site: "atcoder", url: "x".into(), language: "y".into(), source: "z".into(),
        };
        let handoff = publish(job, Duration::from_secs(5)).unwrap();
        let url = format!("http://127.0.0.1:{}/job/deadbeef", handoff.port);
        let r = reqwest::blocking::get(&url).unwrap();
        assert_eq!(r.status(), 404);
        // After the 404, the server thread must still be alive and serve the correct token.
        let correct_url = format!("http://127.0.0.1:{}/job/{}", handoff.port, handoff.token);
        let r2 = reqwest::blocking::get(&correct_url).unwrap();
        assert_eq!(r2.status(), 200);
        let v: serde_json::Value = r2.json().unwrap();
        assert_eq!(v["site"], "atcoder");
    }

    #[test]
    fn options_preflight_returns_pna_headers_and_preserves_token() {
        let job = Job {
            site: "atcoder",
            url: "https://atcoder.jp/x".into(),
            language: "C++".into(),
            source: "int main(){}".into(),
        };
        let handoff = publish(job, Duration::from_secs(5)).unwrap();
        let url = format!("http://127.0.0.1:{}/job/{}", handoff.port, handoff.token);

        let client = reqwest::blocking::Client::new();
        let r1 = client.request(reqwest::Method::OPTIONS, &url).send().unwrap();
        assert_eq!(r1.status(), 204);
        assert_eq!(
            r1.headers().get("access-control-allow-private-network").and_then(|v| v.to_str().ok()),
            Some("true")
        );
        assert_eq!(
            r1.headers().get("access-control-allow-origin").and_then(|v| v.to_str().ok()),
            Some("*")
        );

        // Token must still be valid for the actual GET after a preflight.
        let r2 = reqwest::blocking::get(&url).unwrap();
        assert_eq!(r2.status(), 200);
    }

    #[test]
    fn get_response_carries_pna_headers() {
        let job = Job {
            site: "luogu",
            url: "https://luogu/x".into(),
            language: "Rust".into(),
            source: "fn main(){}".into(),
        };
        let handoff = publish(job, Duration::from_secs(5)).unwrap();
        let url = format!("http://127.0.0.1:{}/job/{}", handoff.port, handoff.token);
        let r = reqwest::blocking::get(&url).unwrap();
        assert_eq!(r.status(), 200);
        assert_eq!(
            r.headers().get("access-control-allow-private-network").and_then(|v| v.to_str().ok()),
            Some("true")
        );
        assert_eq!(
            r.headers().get("access-control-allow-origin").and_then(|v| v.to_str().ok()),
            Some("*")
        );
    }

    #[test]
    fn close_endpoint_returns_404_until_signaled_then_204() {
        let job = Job {
            site: "atcoder", url: "x".into(), language: "y".into(), source: "z".into(),
        };
        let handoff = publish(job, Duration::from_secs(30)).unwrap();
        let close_url = format!("http://127.0.0.1:{}/close/{}", handoff.port, handoff.token);

        // Before signaling, /close returns 404
        let r1 = reqwest::blocking::get(&close_url).unwrap();
        assert_eq!(r1.status(), 404);

        handoff.signal_close();

        // After signaling, /close returns 204
        let r2 = reqwest::blocking::get(&close_url).unwrap();
        assert_eq!(r2.status(), 204);
    }

    #[test]
    fn refused_endpoint_records_the_message_for_its_token_only() {
        let job = Job {
            site: "codeforces", url: "x".into(), language: "y".into(), source: "z".into(),
        };
        let handoff = publish(job, Duration::from_secs(30)).unwrap();
        assert_eq!(handoff.refusal(), None);

        let wrong = format!("http://127.0.0.1:{}/refused/deadbeef?message=nope", handoff.port);
        assert_eq!(reqwest::blocking::get(&wrong).unwrap().status(), 404);
        let empty = format!("http://127.0.0.1:{}/refused/{}?message=", handoff.port, handoff.token);
        assert_eq!(reqwest::blocking::get(&empty).unwrap().status(), 404);
        assert_eq!(handoff.refusal(), None);

        let url = format!(
            "http://127.0.0.1:{}/refused/{}?message=Practice%20is%20only%20allowed%20for%20finished%20and%20unfrozen%20contests",
            handoff.port, handoff.token
        );
        let r = reqwest::blocking::get(&url).unwrap();
        assert_eq!(r.status(), 204);
        assert_eq!(
            r.headers().get("access-control-allow-private-network").and_then(|v| v.to_str().ok()),
            Some("true")
        );
        assert_eq!(
            handoff.refusal().as_deref(),
            Some("Practice is only allowed for finished and unfrozen contests")
        );
    }

    #[test]
    fn options_preflight_accepts_refused_path() {
        let job = Job {
            site: "codeforces", url: "x".into(), language: "y".into(), source: "z".into(),
        };
        let handoff = publish(job, Duration::from_secs(30)).unwrap();
        let url = format!("http://127.0.0.1:{}/refused/{}?message=x", handoff.port, handoff.token);
        let client = reqwest::blocking::Client::new();
        let r = client.request(reqwest::Method::OPTIONS, &url).send().unwrap();
        assert_eq!(r.status(), 204);
        assert_eq!(handoff.refusal(), None);
    }

    #[test]
    fn percent_decode_reads_utf8_and_keeps_a_malformed_escape() {
        assert_eq!(percent_decode("a%20b%2Bc+d"), "a b+c d");
        assert_eq!(percent_decode("%D0%9F%D1%80%D0%B0"), "Пра");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz%4"), "%zz%4");
    }

    #[test]
    fn clean_refusal_drops_control_characters_and_clamps() {
        assert_eq!(clean_refusal("  a\x1b[31m\n\tb  "), "a [31m b");
        assert_eq!(clean_refusal(&"x".repeat(2000)).chars().count(), MAX_REFUSAL_CHARS);
    }

    #[test]
    fn options_preflight_accepts_close_path() {
        let job = Job {
            site: "atcoder", url: "x".into(), language: "y".into(), source: "z".into(),
        };
        let handoff = publish(job, Duration::from_secs(30)).unwrap();
        let close_url = format!("http://127.0.0.1:{}/close/{}", handoff.port, handoff.token);

        let client = reqwest::blocking::Client::new();
        let r = client.request(reqwest::Method::OPTIONS, &close_url).send().unwrap();
        assert_eq!(r.status(), 204);
        assert_eq!(
            r.headers().get("access-control-allow-private-network").and_then(|v| v.to_str().ok()),
            Some("true")
        );
    }
}
