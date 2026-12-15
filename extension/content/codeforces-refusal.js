'use strict';
// Codeforces refuses a submission (a running contest the user is not registered for,
// practice in a contest not finished, the same code sent before) on a page alone: no
// submission is made, so submitter's polling would wait for one forever. This reads the
// refusal off the page and reports it to submitter, which stops and says it.
//
// It runs on every Codeforces page, because the refusal can be shown on any of them:
//   * a refused POST of the submit form either renders the form again with the reason
//     under a field (`.table-form .error`), or redirects to another page that shows it
//     as a message (`Codeforces.showMessage`, drawn by jGrowl);
//   * a submit page that cannot be opened at all redirects the same way, and the
//     `#submitter=PORT:TOKEN` fragment is carried along to a page scrub.js does not run
//     on, so it is read here.
// Only the first page after the click (or the redirect) is read: that is Codeforces'
// answer to it. Landing on the submission list means the submission was taken.
(function () {
  if (location.hostname !== 'codeforces.com') return;

  const SUBMITTED = '__submitterSubmitted';
  const MAX_AGE_MS = 60 * 1000;
  const MESSAGE_WAIT_MS = 5000;

  const handoff = pending();
  if (!handoff) return;
  if (/\/(my|status)(\/|$)/.test(location.pathname)) return;

  waitForReason(MESSAGE_WAIT_MS).then((reason) => {
    if (!reason) return;
    const url = `http://127.0.0.1:${handoff.port}/refused/${handoff.token}` +
      `?message=${encodeURIComponent(reason)}`;
    fetch(url).catch(() => {}); // submitter gone: nothing left to tell
  });

  // The handoff this page answers, or null.
  function pending() {
    let marker = null;
    try {
      marker = JSON.parse(sessionStorage.getItem(SUBMITTED) || 'null');
    } catch (_) {}
    // A marker set on this very page (the click has not happened yet when this runs
    // first) is for the next one.
    if (marker && marker.at < performance.timeOrigin) {
      try { sessionStorage.removeItem(SUBMITTED); } catch (_) {}
      if (marker.port && marker.token && Date.now() - marker.at < MAX_AGE_MS) {
        return { port: String(marker.port), token: String(marker.token) };
      }
      return null;
    }
    const m = location.hash.match(/(?:^|[#&])submitter=(\d{1,5}):([0-9a-f]{32})(?:&|$)/i);
    if (m) {
      history.replaceState(null, '', location.pathname + location.search);
      return { port: m[1], token: m[2].toLowerCase() };
    }
    return null;
  }

  // What the page says against the submission: a form field's error, else the message
  // shown on load. jGrowl draws that once the page's own scripts have run, which may be
  // after this one, so it is waited for.
  function waitForReason(timeoutMs) {
    return new Promise((resolve) => {
      const start = Date.now();
      const tick = () => {
        const reason = formError() || shownMessage();
        if (reason) return resolve(reason);
        if (Date.now() - start > timeoutMs) return resolve(null);
        setTimeout(tick, 100);
      };
      tick();
    });
  }

  function formError() {
    for (const el of document.querySelectorAll('.table-form .error')) {
      const text = el.textContent.trim();
      if (text) return text;
    }
    return null;
  }

  function shownMessage() {
    for (const el of document.querySelectorAll('.jGrowl-notification .message')) {
      const text = el.textContent.trim();
      if (text) return text;
    }
    return null;
  }
})();
