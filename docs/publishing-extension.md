# Publishing the browser extension

The extension lives in two stores:

- Chrome Web Store: https://chromewebstore.google.com/detail/submitter-helper/emkfgacnhdaojdnmehbdnpcjnjgkhhji
- Firefox Add-ons: https://addons.mozilla.org/firefox/addon/submitter-helper/

## Releasing a new version

Run the **Release** workflow as usual. It sets `version` in
`extension/manifest.json` to the release's version (`1.2` becomes `1.2.0`),
so the extension always carries the same number as the CLI, and its last
job runs `scripts/publish_extension.py`.

For a release that does not change the extension, untick
**publish_extension** (`-f publish_extension=false`): the stores are then
left alone.

The script asks each store which versions it has and uploads only when
the version is new, so re-running a release uploads nothing twice. Each
upload is submitted for review; the store publishes it once the review
passes. The version committed in the manifest is not used by releases.

To publish without a release, set the manifest's version and run the
script yourself with the same variables in the environment, for example
from a git-ignored `.env` (`--dry-run` shows what it would do):

    python3 scripts/publish_extension.py --dry-run

A store whose credentials are missing is skipped.

## Credentials

Stored as repository secrets (Settings → Secrets and variables → Actions).

### Firefox: `AMO_JWT_ISSUER`, `AMO_JWT_SECRET`

Create them at https://addons.mozilla.org/developers/addon/api/key/ with
the account that owns the add-on. "JWT issuer" and "JWT secret" map to the
two secrets.

### Chrome: `CWS_PUBLISHER_ID`, `CWS_CLIENT_ID`, `CWS_CLIENT_SECRET`, `CWS_REFRESH_TOKEN`

Google's guide: https://developer.chrome.com/docs/webstore/using-api

1. `CWS_PUBLISHER_ID`: in the
   [Developer Dashboard](https://chrome.google.com/webstore/devconsole),
   under Publisher → Settings.
2. In a Google Cloud project, enable the **Chrome Web Store API**.
3. Configure the OAuth consent screen (External). Set its publishing
   status to **In production**: while it is "Testing", refresh tokens
   expire after 7 days.
4. Create an OAuth client of type **Web application** with the redirect
   URI `https://developers.google.com/oauthplayground`. Its ID and secret
   are `CWS_CLIENT_ID` and `CWS_CLIENT_SECRET`.
5. In the [OAuth Playground](https://developers.google.com/oauthplayground),
   open the settings, tick **Use your own OAuth credentials**, and enter
   the client ID and secret. Authorize the scope
   `https://www.googleapis.com/auth/chromewebstore` with the Google account
   that owns the extension, then exchange the code for tokens. The refresh
   token is `CWS_REFRESH_TOKEN`.
