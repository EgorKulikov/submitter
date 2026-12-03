#!/usr/bin/env python3
"""Publish the browser extension to the Chrome Web Store and Firefox Add-ons.

The version in extension/manifest.json decides what happens: a store that
already has that version (live or waiting for review) is left alone, so
this is safe to run again. The release workflow sets the manifest version
to the release's version before calling it.

Credentials come from the environment; a store whose credentials are
missing is skipped.

  Chrome:  CWS_PUBLISHER_ID, CWS_CLIENT_ID, CWS_CLIENT_SECRET, CWS_REFRESH_TOKEN
  Firefox: AMO_JWT_ISSUER, AMO_JWT_SECRET  (needs `npx`, for web-ext)

Pass --dry-run to see what would be uploaded without uploading anything.
See docs/publishing-extension.md for where the credentials come from.
"""

import base64
import hashlib
import hmac
import io
import json
import os
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
import zipfile
from pathlib import Path

EXTENSION_DIR = Path(__file__).resolve().parent.parent / "extension"
CHROME_ITEM_ID = "emkfgacnhdaojdnmehbdnpcjnjgkhhji"
# Left out of the package, as in the release zip.
EXCLUDED = {"README.md"}

CWS = "https://chromewebstore.googleapis.com"
AMO = "https://addons.mozilla.org/api/v5"


def request(url, method="GET", headers=None, data=None):
    """Return the parsed JSON response; an HTTP error becomes a RuntimeError."""
    req = urllib.request.Request(url, method=method, headers=headers or {}, data=data)
    try:
        with urllib.request.urlopen(req, timeout=120) as resp:
            body = resp.read().decode()
    except urllib.error.HTTPError as e:
        detail = e.read().decode(errors="replace")[:500]
        raise RuntimeError(f"{method} {url.split('?')[0]} failed ({e.code}): {detail}")
    return json.loads(body) if body.strip() else {}


def build_zip():
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w", zipfile.ZIP_DEFLATED) as archive:
        for path in sorted(EXTENSION_DIR.rglob("*")):
            if path.is_file() and path.name not in EXCLUDED:
                archive.write(path, path.relative_to(EXTENSION_DIR).as_posix())
    return buffer.getvalue()


# ── Chrome Web Store ────────────────────────────────────────────────


def chrome_versions(status):
    """Versions the store has: the published one and the one in review."""
    versions = set()
    for key in ("publishedItemRevisionStatus", "submittedItemRevisionStatus"):
        for channel in status.get(key, {}).get("distributionChannels", []):
            if channel.get("crxVersion"):
                versions.add(channel["crxVersion"])
    return versions


def publish_chrome(version, dry_run):
    names = ("CWS_PUBLISHER_ID", "CWS_CLIENT_ID", "CWS_CLIENT_SECRET", "CWS_REFRESH_TOKEN")
    missing = [name for name in names if not os.environ.get(name)]
    if missing:
        print(f"Chrome: skipped, {', '.join(missing)} not set")
        return

    token = request(
        "https://oauth2.googleapis.com/token",
        method="POST",
        data=urllib.parse.urlencode(
            {
                "client_id": os.environ["CWS_CLIENT_ID"],
                "client_secret": os.environ["CWS_CLIENT_SECRET"],
                "refresh_token": os.environ["CWS_REFRESH_TOKEN"],
                "grant_type": "refresh_token",
            }
        ).encode(),
    )["access_token"]
    auth = {"Authorization": f"Bearer {token}"}
    item = f"publishers/{os.environ['CWS_PUBLISHER_ID']}/items/{CHROME_ITEM_ID}"

    existing = chrome_versions(request(f"{CWS}/v2/{item}:fetchStatus", headers=auth))
    if version in existing:
        print(f"Chrome: {version} is already in the store, nothing to do")
        return
    if dry_run:
        print(f"Chrome: would upload {version} (store has {sorted(existing) or 'nothing'})")
        return

    upload = request(
        f"{CWS}/upload/v2/{item}:upload",
        method="POST",
        headers={**auth, "Content-Type": "application/zip"},
        data=build_zip(),
    )
    state = upload.get("uploadState")
    deadline = time.time() + 300
    while state in ("IN_PROGRESS", "UPLOAD_IN_PROGRESS"):
        if time.time() > deadline:
            raise RuntimeError("Chrome: upload is still being processed after 5 minutes")
        time.sleep(5)
        state = request(f"{CWS}/v2/{item}:fetchStatus", headers=auth).get("lastAsyncUploadState")
    if state != "SUCCEEDED":
        raise RuntimeError(f"Chrome: upload did not succeed: {state} {json.dumps(upload)}")

    published = request(
        f"{CWS}/v2/{item}:publish",
        method="POST",
        headers={**auth, "Content-Type": "application/json"},
        data=b"{}",
    )
    print(f"Chrome: uploaded {version} and submitted it for review ({published.get('state')})")
    for warning in published.get("warningInfo", {}).get("warnings", []):
        print(f"Chrome: warning: {warning.get('reason')}: {warning.get('description')}")


# ── Firefox Add-ons ─────────────────────────────────────────────────


def amo_jwt(issuer, secret):
    def encode(value):
        raw = json.dumps(value, separators=(",", ":")).encode()
        return base64.urlsafe_b64encode(raw).rstrip(b"=")

    now = int(time.time())
    signed = encode({"alg": "HS256", "typ": "JWT"}) + b"." + encode(
        {"iss": issuer, "jti": str(uuid.uuid4()), "iat": now, "exp": now + 60}
    )
    signature = hmac.new(secret.encode(), signed, hashlib.sha256).digest()
    return (signed + b"." + base64.urlsafe_b64encode(signature).rstrip(b"=")).decode()


def publish_firefox(version, addon_id, dry_run):
    issuer = os.environ.get("AMO_JWT_ISSUER")
    secret = os.environ.get("AMO_JWT_SECRET")
    if not issuer or not secret:
        print("Firefox: skipped, AMO_JWT_ISSUER / AMO_JWT_SECRET not set")
        return

    # Includes versions still waiting for review, which the public API hides.
    listing = request(
        f"{AMO}/addons/addon/{urllib.parse.quote(addon_id)}/versions/"
        "?filter=all_with_unlisted&page_size=50",
        headers={"Authorization": f"JWT {amo_jwt(issuer, secret)}"},
    )
    existing = {entry.get("version") for entry in listing.get("results", [])}
    if version in existing:
        print(f"Firefox: {version} is already in the store, nothing to do")
        return
    if dry_run:
        print(f"Firefox: would upload {version} (store has {len(existing)} other version(s))")
        return

    with tempfile.TemporaryDirectory() as artifacts:
        command = [
            "npx", "--yes", "web-ext@10", "sign",
            "--channel", "listed",
            "--source-dir", str(EXTENSION_DIR),
            "--artifacts-dir", artifacts,
            # Submit and return; review can take days.
            "--approval-timeout", "0",
            "--ignore-files", *sorted(EXCLUDED),
        ]
        env = {**os.environ, "WEB_EXT_API_KEY": issuer, "WEB_EXT_API_SECRET": secret}
        result = subprocess.run(command, env=env, shell=os.name == "nt")
    if result.returncode != 0:
        raise RuntimeError(f"Firefox: web-ext sign failed (exit {result.returncode})")
    print(f"Firefox: uploaded {version} and submitted it for review")


def main():
    dry_run = "--dry-run" in sys.argv[1:]
    manifest = json.loads((EXTENSION_DIR / "manifest.json").read_text())
    version = manifest["version"]
    addon_id = manifest["browser_specific_settings"]["gecko"]["id"]
    print(f"Extension version in manifest: {version}")

    failed = False
    stores = (
        lambda: publish_chrome(version, dry_run),
        lambda: publish_firefox(version, addon_id, dry_run),
    )
    for publish in stores:
        try:
            publish()
        except Exception as e:  # one store failing must not stop the other
            print(f"error: {e}", file=sys.stderr)
            failed = True
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
