# Changelog

All notable changes to this project are documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Fixed
- Codeforces: a submission Codeforces refuses in the browser (practice in a
  contest that is not finished, a running contest the user is not registered
  for, the same code sent before) no longer leaves submitter polling for a
  submission that will never appear. The extension reads the refusal off the
  page and submitter prints it (`Codeforces says: ...`) and exits with a
  failure. The extension now runs on every Codeforces page, since the refusal
  can be shown on any of them.

## [1.3] - 2026-12-11

### Added
- `SUBMITTER_EVENTS`: when the variable is set, the submission address, the
  progress and the verdict (`accepted`, `partial` or `rejected`) are also
  reported as `##submitter <json>` lines on standard error, for tools that
  drive submitter. The ordinary output is unchanged.
- `SUBMITTER_EVENTS=ask`: the tool is also asked what the user would be asked
  in a terminal (a login, a password, a key, cookies to paste), as an `ask`
  event answered with a line of JSON on standard input, so that an editor can
  show a dialog of its own; an `error` event says when an answer could not
  be used. See "Answering questions" in the README.

### Changed
- A question that cannot be asked (no terminal, and no tool that answers) is
  an error that says to run `submitter login <site>`; it used to be a panic
  ("not a terminal") on Codeforces, CodeChef, Kattis, Toph, UOJ and Eolymp.
- API keys, secrets and tokens (Codeforces, Kattis, Eolymp) are no longer
  shown while they are typed.
- Windows: Backspace works in the questions whose answer is not shown
  (passwords, keys, tokens).
- Codeforces: the question for the API key says where to get one.
- `submitter login yosupo` exits with a failure when the login fails.
- Verdict colours are the same on every judge: green for accepted, dark
  yellow for a partial score, red for rejected. Partial scores used to be
  red on most judges.
- Eolymp: a submission accepted with less than the full score is shown
  as `Partial (score/max)` with the per-group breakdown, like a rejected
  one, instead of a bare `Accepted (score/max)`.

### Fixed
- Pasted cookies: a bracket inside a cookie value no longer cuts the paste
  short or keeps submitter waiting for more.
- With `SUBMITTER_EVENTS` set and no terminal, a site that needs cookies
  fails at once where it used to wait for a paste.

## [1.2] - 2026-12-03

### Added
- AtCoder verdict line now appends the score column for accepted
  submissions, with digits grouped by apostrophe (e.g.
  `Accepted (1'234'567)`).
- Optional browser extension (Chrome + Firefox, Manifest V3) that
  automates paste + language select + click Submit on AtCoder,
  Codeforces, and Luogu. Submitter opens the submit URL with a one-shot
  `#submitter=PORT:TOKEN` fragment that the extension uses to fetch the
  source from a short-lived loopback server. The CLI works unchanged
  when the extension is absent. Released as
  `submitter-extension-<version>.zip` alongside the existing binaries.
- DOJ (`doj.kr`) support: cookie-import login, submit through the
  problem page's own form action, verdict polling. Rejected submissions
  get a per-subtask breakdown (score, verdict, first failing test), like
  Eolymp. Short alias: `doj`.
- SamCoding (`samcoding.uz`) support: cookie-import login, submit through
  the problem page's form, verdict polling, and the compiler output on a
  compilation error. Short aliases: `samcoding`, `sam`.
- The browser extension is now in the
  [Chrome Web Store](https://chromewebstore.google.com/detail/submitter-helper/emkfgacnhdaojdnmehbdnpcjnjgkhhji)
  and on
  [Firefox Add-ons](https://addons.mozilla.org/firefox/addon/submitter-helper/).
  Each release publishes it to both stores under the release's version
  number.

### Fixed
- KEP.uz: submitting no longer fails with `CSRF Failed: Referer checking
  failed`; the request now carries the Referer, Origin and CSRF token
  the site checks.
- Codeforces: a network error while polling `user.status` no longer
  panics, which dropped the verdict of a submission already made in the
  browser and printed the `apiKey` and `apiSig` in the request URL. It
  now counts as a failed poll, polling gives up after about a minute of
  those in a row and exits non-zero, and a request that hangs times out
  after 60 seconds.
- Extension on Firefox: the background script now runs, so the submit
  tab closes once submitter sees the submission (Firefox runs
  `background.scripts`, not a `service_worker`). The manifest declares
  that no data is collected, which addons.mozilla.org requires to sign
  the extension, and asks for Firefox 140, where that declaration is
  supported. Its MAIN-world editor bridge already needed 128.
  `extension/README.md` explains how to sign a copy, so it survives a
  browser restart.
- AtCoder, Luogu, CodeRun, new Yandex Contest, KEP.uz, Repovive and
  DOJ: when no session is saved and there is no terminal to paste the
  cookies into (submitter run from an editor or a script), the login
  prompt no longer spins at full CPU forever. It stops with an error
  telling you to run `submitter login <site>`, and a submit whose login
  fails now exits non-zero.
- Every failure now exits non-zero, on all sites: a failed
  `submitter login <site>`, a failed login or submit, a URL or language
  that is not recognised, failed verdict polling, an unknown site, and
  wrong arguments. Before, most of these printed an error and exited 0.
  A rejected verdict is not a failure and still exits 0.

## [1.1] - 2026-06-09

### Added
- Repovive (`repovive.com`) support: cookie-import login, JSON submit
  API, polling, language-ID table. Short aliases: `repovive` / `rv`.
  Browser-mimicking headers added so requests get past Repovive's WAF.
- README install instructions for the pre-built `.deb` / `.dmg` / `.exe`
  binaries published to GitHub releases.

### Changed
- Daily integration test workflow now runs every judge regardless of
  earlier failures and reports a per-judge pass/fail summary, instead
  of stopping at the first failed step.
- Standardized user-facing messages across every judge module:
  uniform "Could not parse URL: …", "Language: …", and
  EditThisCookie paste prompts.

## [1.0] - 2026-05-19

First stable release.

### Added
- Submit + verdict-polling support for AtCoder, Codeforces, CodeChef,
  Yandex Contest, UOJ, Universal Cup, Toph, Kattis, Eolymp, Luogu,
  CodeRun, and KEP.uz.
- `submitter login <site>` for pre-contest authentication.
- Pre-built `.deb`, `.dmg` (aarch64), and `.exe` binaries published
  via a manual GitHub Actions release workflow.

[Unreleased]: https://github.com/EgorKulikov/submitter/compare/v1.2...HEAD
[1.2]: https://github.com/EgorKulikov/submitter/compare/v1.1...v1.2
[1.1]: https://github.com/EgorKulikov/submitter/compare/v1.0...v1.1
[1.0]: https://github.com/EgorKulikov/submitter/releases/tag/v1.0
