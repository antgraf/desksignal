# S0 — SMS gate

**Updated:** December 22, 2026 (America/New_York)

## Verdict

**Passed.** DeskSignal SMS uses the official Google Messages web client, hosted by `sms-web-helper`. The libgm sidecar spike did not become the product path, and its source has been removed from this repository.

## Phone test

On a Windows PC with the phone's Google account:

| Check | Result |
|---|---|
| Sign in and pair in the helper | Passed |
| List conversations | Passed |
| Read a conversation | Passed. The first build was slow because it waited for older history; the current build returns the newest messages promptly |
| Send a reply | Passed on the second build. The first build's send did not leave the PC |
| Pairing after the helper closed | Passed. The later browser session still worked |

Postponed until the first prototype is ready: a day-long run, PC sleep, and the phone going offline.

## What this replaces

The first spike spoke Google's private Messages protocol through libgm. QR pairing was already gone, and Gaia sign-in from that client returned HTTP 403. The helper instead runs the same web client a person uses, so pairing is the normal Google sign-in and phone confirmation.

## Next

Wire the helper into the desktop app (M1, then M2). Run the day-long check after the first prototype is ready.
