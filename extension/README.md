# Submitter Helper (browser extension)

Optional companion to the `submitter` CLI. Automates paste + language
select + click on the AtCoder, Codeforces, and Luogu submit pages.

## Install

- **Chrome / Edge / Brave:** [Chrome Web Store](https://chromewebstore.google.com/detail/submitter-helper/emkfgacnhdaojdnmehbdnpcjnjgkhhji)
- **Firefox:** [Firefox Add-ons](https://addons.mozilla.org/firefox/addon/submitter-helper/)

In Firefox, check in `about:addons` → Submitter Helper → **Permissions**
that every site is allowed, `127.0.0.1` included.

### From source

To run a modified copy, download `submitter-extension-<version>.zip` from
the latest [submitter release](https://github.com/EgorKulikov/submitter/releases)
(or use the `extension/` folder of this repository).

- **Chrome / Edge / Brave:** open `chrome://extensions`, enable
  **Developer mode**, click **Load unpacked**, select the folder.
- **Firefox:** open `about:debugging#/runtime/this-firefox`, click **Load
  Temporary Add-on**, select the folder's `manifest.json`. Temporary
  add-ons disappear on browser restart.

## How it works

When `submitter` opens the submit page, it appends a one-shot URL
fragment like `#submitter=PORT:TOKEN`. The extension reads it, fetches
the source from a short-lived loopback server in `submitter`, then
pastes + picks the language + clicks Submit. If anything goes wrong, a
yellow banner explains and the source is still on your clipboard.

On Codeforces it also reads the page that answers the click: if Codeforces
refuses the submission (a contest you are not registered for, the same code
sent before), it reports the reason to `submitter`, which prints it and
exits instead of waiting for a submission that will not appear.

The extension is purely additive — uninstall it and `submitter` works
exactly as before.

## Privacy

- No network requests except to `http://127.0.0.1:<port>` (your own
  machine) and the three site domains the extension is permitted on.
- No tracking, no analytics, no remote config.

## Languages

The map of language names lives in `shared/languages.js`. If your
language isn't matched, the extension pastes the code and leaves
language picking to you. PRs to extend the map are welcome.
