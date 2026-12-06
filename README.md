# submitter

Tool to submit solutions to online judges directly from the command line.

## Installation

### Pre-built binaries

Download the latest binary for your platform from the
[releases page](https://github.com/EgorKulikov/submitter/releases/latest):

- **Linux (Debian/Ubuntu)**: `submitter_<version>_amd64.deb` — install with `sudo dpkg -i submitter_*.deb`
- **macOS (Apple Silicon)**: `submitter-<version>-aarch64-macos.dmg` — open the disk image and copy
  `submitter` to a directory on your `PATH` (e.g. `/usr/local/bin`). The binary is unsigned; on
  first launch, right-click → Open to bypass Gatekeeper.
- **Windows**: `submitter-<version>-x86_64-windows.exe` — place anywhere on your `PATH`.

### From source

You need [Rust](https://www.rust-lang.org/tools/install).

```
cargo install --git https://github.com/EgorKulikov/submitter
```

## Browser extension (optional, AtCoder / Codeforces / Luogu)

The three judges above don't have a usable submit API for normal users,
so `submitter` opens a browser tab and copies the source to the
clipboard. The optional [Submitter Helper extension](extension/README.md)
automates the paste-and-submit step in Chrome and Firefox.

Without the extension, nothing changes — the page opens, you paste, you
submit. The extension is purely additive.

Install it from the
[Chrome Web Store](https://chromewebstore.google.com/detail/submitter-helper/emkfgacnhdaojdnmehbdnpcjnjgkhhji)
(Chrome, Edge, Brave) or from
[Firefox Add-ons](https://addons.mozilla.org/firefox/addon/submitter-helper/).

## Usage

```
submitter <task url> <language> <path to solution>
submitter login <site>
```

Credentials are prompted on first use and saved for subsequent runs in `.submitter_cookies.json`.

### Pre-contest login

Use `submitter login <site>` to authenticate before a contest starts, so you don't waste time during the contest:

```bash
submitter login ucup
submitter login atcoder
submitter login codeforces
submitter login eolymp
submitter login yandex
```

Accepted short names: `ac`, `atcoder`, `cf`, `codeforces`, `cc`, `codechef`, `ucup`, `uoj`, `yandex`, `ya`,
`toph`, `kattis`, `eolymp`, `eol`, `luogu`, `lg`, `coderun`, `cr`, `kep`, `kepuz`, `repovive`, `rv`, `doj`,
`samcoding`, `sam`. Full URLs
also work.

### Driving submitter from another tool

Set the `SUBMITTER_EVENTS` environment variable and each step is also reported on standard error as a line
`##submitter <json>`, with the ordinary output unchanged:

```
##submitter {"event":"submitted","url":"https://codeforces.com/contest/1/submission/2"}
##submitter {"event":"progress","text":"Running on test 5"}
##submitter {"event":"verdict","outcome":"rejected","text":"Wrong Answer on test 7"}
```

- `submitted`: the judge has the submission. It carries `url` where the judge has a page for a submission
  and `id` where it only has a number (Eolymp).
- `progress`: the status line while the submission is judged, sent when it changes.
- `verdict`: sent once and last. `outcome` is `accepted` (full marks), `partial` (not accepted, but it scored
  points) or `rejected`; `text` is the verdict line as printed.

If submitter exits without a `verdict`, the submission failed or its verdict could not be read; the exit
status is then non-zero.

## Supported sites

| Site                                                    | Submit                                        | Verdict      | Auth                            |
|---------------------------------------------------------|-----------------------------------------------|--------------|---------------------------------|
| [AtCoder](https://atcoder.jp)                           | via browser (opens page, copies to clipboard) | HTTP polling | browser cookie (EditThisCookie) |
| [Codeforces](https://codeforces.com)                    | via browser (opens page, copies to clipboard) | API polling  | API key + secret                |
| [CodeChef](https://codechef.com)                        | API                                           | API          | username + password             |
| [Yandex Contest](https://contest.yandex.com)            | API                                           | API          | OAuth (device code flow)        |
| [UOJ](https://uoj.ac) / [UCup](https://contest.ucup.ac) | HTTP                                          | HTTP         | username + password             |
| [Toph](https://toph.co)                                 | API                                           | API          | username + password             |
| [Kattis](https://open.kattis.com)                       | API                                           | API          | username + token (.kattisrc)    |
| [Eolymp](https://eolymp.com)                            | API                                           | API          | API key                         |
| [Luogu](https://www.luogu.com.cn)                       | via browser (opens page, copies to clipboard) | HTTP polling | browser cookie (EditThisCookie) |
| [CodeRun](https://coderun.yandex.ru)                    | API                                           | API          | browser cookie (EditThisCookie) |
| [KEP.uz](https://kep.uz)                                | API                                           | API          | browser cookie (EditThisCookie) |
| [Repovive](https://repovive.com)                        | API                                           | API          | browser cookie (EditThisCookie) |
| [DOJ](https://doj.kr)                                   | HTTP                                          | API + HTTP   | browser cookie (EditThisCookie) |
| [SamCoding](https://samcoding.uz)                       | HTTP                                          | API          | browser cookie (EditThisCookie) |

### Notes

- **AtCoder**: on first use, export cookies from browser using [EditThisCookie](https://www.editthiscookie.com/)
  extension and paste the JSON when prompted
- **Codeforces**: requires API key and secret from https://codeforces.com/settings/api
- **Yandex Contest**: on first use, opens browser to authorize via Yandex account
- **Kattis**: download your `.kattisrc` from https://open.kattis.com/download/kattisrc and place it in your project or
  home directory
- **Eolymp**: requires API key from https://eolymp.com/developer with scopes: `atlas:problem:read`,
  `atlas:submission:read`, `atlas:submission:write`, `judge:contest:read`, `judge:contest:participate`
- **Luogu**: on first use, export cookies from browser using [EditThisCookie](https://www.editthiscookie.com/) extension
  and paste the JSON when prompted
- **CodeRun**: on first use, export cookies from any logged-in yandex.ru tab using
  [EditThisCookie](https://www.editthiscookie.com/) extension and paste the JSON when prompted
- **KEP.uz**: on first use, export cookies from a logged-in kep.uz tab using
  [EditThisCookie](https://www.editthiscookie.com/) extension and paste the JSON when prompted
- **Repovive**: on first use, export cookies from a logged-in repovive.com tab using
  [EditThisCookie](https://www.editthiscookie.com/) extension and paste the JSON when prompted
- **DOJ**: on first use, export cookies from a logged-in doj.kr tab using
  [EditThisCookie](https://www.editthiscookie.com/) extension and paste the JSON when prompted
  - Rejected submissions show each subtask's score and verdict, and the first failing test
    (e.g. `Subtask 1 (0/100): Wrong Answer on test 6/29`)
- **SamCoding**: on first use, export cookies from a logged-in samcoding.uz tab using
  [EditThisCookie](https://www.editthiscookie.com/) extension and paste the JSON when prompted
  - On a compilation error the compiler output is printed (long lines are cut)

## Examples

```bash
# AtCoder
submitter "https://atcoder.jp/contests/abc388/tasks/abc388_a" "Rust" solution.rs

# Codeforces
submitter "https://codeforces.com/contest/1/problem/A" "C++" solution.cpp

# CodeChef
submitter "https://www.codechef.com/problems/TEST" "C++" solution.cpp

# Yandex Contest
submitter "https://contest.yandex.com/contest/3/problems/B/" "C++" solution.cpp

# UOJ
submitter "https://uoj.ac/problem/1" "C++14" solution.cpp

# UCup
submitter "https://contest.ucup.ac/contest/1106/problem/A" "C++17" solution.cpp

# Toph
submitter "https://toph.co/p/add-them-up" "C++" solution.cpp

# Kattis
submitter "https://open.kattis.com/problems/hello" "C++" solution.cpp

# Eolymp (archive)
submitter "https://eolymp.com/en/problems/1" "C++" solution.cpp

# Eolymp (contest)
submitter "https://eolymp.com/en/contests/CONTEST_ID/problems/A" "C++" solution.cpp

# Luogu
submitter "https://www.luogu.com.cn/problem/P1001" "C++" solution.cpp

# CodeRun
submitter "https://coderun.yandex.ru/problem/thermal-panels" "Rust" solution.rs

# KEP.uz (archive problem)
submitter "https://kep.uz/problems/1" "Rust" solution.rs

# KEP.uz (contest problem)
submitter "https://kep.uz/contests/487/problem/A" "Rust" solution.rs

# Repovive
submitter "https://repovive.com/contests/10/problems/A" "Rust" solution.rs

# DOJ
submitter "https://doj.kr/en/problems/5" "Rust" solution.rs

# SamCoding
submitter "https://samcoding.uz/problems/1/A" "Rust" solution.rs
```
