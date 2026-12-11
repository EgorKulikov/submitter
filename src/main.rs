use regex::Regex;
use std::env;
use std::fs::read_to_string;
use submitter::{
    atcoder, codechef, coderun, codeforces, doj, eolymp, kattis, kep, luogu, new_yandex, repovive,
    samcoding, toph, ucup, yandex, yosupo,
};

fn site_key_from_url(url: &str) -> Option<String> {
    let url_regex = Regex::new(r"https?://(?:www\.)?([^/]+).*").unwrap();
    let domain = url_regex.captures(url)?[1].to_string();
    // CodeRun and the new Contest UI live on Yandex subdomains but are separate
    // sites, so keep the full hostname instead of collapsing to yandex.ru.
    if domain == "coderun.yandex.ru"
        || domain == "new.contest.yandex.ru"
        || domain == "judge.yosupo.jp"
    {
        return Some(domain);
    }
    let domain_parts: Vec<&str> = domain.split('.').collect();
    // Handle multi-suffix TLDs like .com.cn, .co.uk
    let suffix_len = if domain_parts.len() >= 3 {
        let last_two = format!("{}.{}", domain_parts[domain_parts.len() - 2], domain_parts[domain_parts.len() - 1]);
        if matches!(last_two.as_str(), "com.cn" | "co.uk" | "co.jp" | "com.au" | "com.br") {
            3
        } else {
            2
        }
    } else {
        2
    };
    if domain_parts.len() >= suffix_len {
        Some(domain_parts[domain_parts.len() - suffix_len..].join("."))
    } else {
        Some(domain)
    }
}

fn short_name_to_site_key(name: &str) -> Option<String> {
    let key = match name.to_lowercase().as_str() {
        "cf" | "codeforces" => "codeforces.com",
        "cc" | "codechef" => "codechef.com",
        "ucup" => "ucup.ac",
        "uoj" => "uoj.ac",
        // "qoj" => disabled, Cloudflare protected
        "yandex" | "ya" => "yandex.ru",
        "toph" => "toph.co",
        "kattis" => "kattis.com",
        "atcoder" | "ac" => "atcoder.jp",
        "luogu" | "lg" => "luogu.com.cn",
        "eolymp" | "eol" => "eolymp.com",
        "coderun" | "cr" => "coderun.yandex.ru",
        "ncy" | "newyandex" => "new.contest.yandex.ru",
        "yosupo" | "yj" => "judge.yosupo.jp",
        "kep" | "kepuz" => "kep.uz",
        "repovive" | "rv" => "repovive.com",
        "doj" => "doj.kr",
        "samcoding" | "sam" => "samcoding.uz",
        _ => return None,
    };
    Some(key.to_string())
}

fn do_login(site_key: &str) {
    match site_key {
        "codeforces.com" => codeforces::login(),
        "ucup.ac" => ucup::login(),
        "uoj.ac" => {
            let mut client = submitter::uoj::UojClient::new("https://uoj.ac", "UOJ");
            if let Err(e) = client.login() {
                eprintln!("Login failed: {}", e);
                std::process::exit(1);
            }
        }
        "yandex.com" | "yandex.ru" => yandex::login(),
        "codechef.com" => codechef::login(),
        "toph.co" => toph::login(),
        "kattis.com" => kattis::login(),
        "atcoder.jp" => atcoder::login(),
        "luogu.com.cn" => luogu::login(),
        "eolymp.com" => eolymp::login(),
        "coderun.yandex.ru" => coderun::login(),
        "new.contest.yandex.ru" => new_yandex::login(),
        "judge.yosupo.jp" => yosupo::login(),
        "kep.uz" => kep::login(),
        "repovive.com" => repovive::login(),
        "doj.kr" => doj::login(),
        "samcoding.uz" => samcoding::login(),
        _ => {
            eprintln!("Unsupported site: {}", site_key);
            std::process::exit(1);
        }
    }
}

fn main() {
    let args: Vec<_> = env::args().collect();

    if args.len() == 3 && args[1] == "login" {
        let site = &args[2];
        let key = short_name_to_site_key(site)
            .or_else(|| site_key_from_url(site));
        match key {
            Some(key) => do_login(&key),
            None => {
                eprintln!("Unknown site: {}", site);
                std::process::exit(1);
            }
        }
        return;
    }

    if args.len() != 4 {
        println!("Usage: submitter <url> <language> <file>");
        println!("       submitter login <site>");
        std::process::exit(1);
    }

    let url = &args[1];
    let language = &args[2];
    let file = &args[3];
    let source = read_to_string(file).unwrap();

    let site_key = match site_key_from_url(url) {
        Some(key) => key,
        None => {
            eprintln!("Unexpected URL");
            std::process::exit(1);
        }
    };

    match site_key.as_str() {
        "codeforces.com" => codeforces::submit(url.clone(), language.clone(), source),
        "ucup.ac" => ucup::submit(url.clone(), language.clone(), source),
        "uoj.ac" => {
            let mut client = submitter::uoj::UojClient::new("https://uoj.ac", "UOJ");
            println!("Logging in");
            if let Err(e) = client.login() {
                eprintln!("Login failed: {}", e);
                std::process::exit(1);
            }
            let path = url.find("uoj.ac").map(|p| &url[p + 6..]).unwrap_or("/");
            println!("Submitting");
            if let Err(e) = client.submit(path, &language, &source) {
                eprintln!("Submit failed: {}", e);
                std::process::exit(1);
            }
        }
        "yandex.com" | "yandex.ru" => yandex::submit(url.clone(), language.clone(), source),
        "codechef.com" => codechef::submit(url.clone(), language.clone(), source),
        "toph.co" => toph::submit(url.clone(), language.clone(), source),
        "kattis.com" => kattis::submit(url.clone(), language.clone(), source, file.clone()),
        "atcoder.jp" => atcoder::submit(url.clone(), language.clone(), source),
        "luogu.com.cn" => luogu::submit(url.clone(), language.clone(), source),
        "eolymp.com" => eolymp::submit(url.clone(), language.clone(), source),
        "coderun.yandex.ru" => coderun::submit(url.clone(), language.clone(), source),
        "new.contest.yandex.ru" => new_yandex::submit(url.clone(), language.clone(), source),
        "judge.yosupo.jp" => yosupo::submit(url.clone(), language.clone(), source),
        "kep.uz" => kep::submit(url.clone(), language.clone(), source),
        "repovive.com" => repovive::submit(url.clone(), language.clone(), source),
        "doj.kr" => doj::submit(url.clone(), language.clone(), source),
        "samcoding.uz" => samcoding::submit(url.clone(), language.clone(), source),
        _ => {
            eprintln!("Unsupported domain: {}", site_key);
            std::process::exit(1);
        }
    }
}
