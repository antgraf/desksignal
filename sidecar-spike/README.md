# DeskSignal S0 — Messages-web SMS spike

Thin Go sidecar around **libgm** (`go.mau.fi/mautrix-gmessages` **v0.2611.0**, AGPL-3.0) that proves QR + Gaia emoji pairing, live SMS receive, encrypted session restore, and revocation → `needs_reauth`.

Exposes **loopback-only** HTTP + SSE with a random auth token (the IPC shape planned for the Tauri core).

## Prebuilt Windows binary

Download from GitHub (this branch):  
https://github.com/antgraf/desksignal/raw/cursor/s0-sms-spike-46a0/sidecar-spike/dist/desksignal-sms.exe

Or use the in-tree `dist/desksignal-sms.exe` — windows/amd64, built on this agent host.

If SmartScreen warns, that is expected for an unsigned spike binary. Unblock via Properties → Unblock, or run from an elevated PowerShell for the test only.

## Quick start (Windows / PowerShell)

```powershell
# 1. Copy the folder (or at least dist\desksignal-sms.exe) to a working directory
cd C:\Users\Anton\Desktop\s0-sms-spike

# 2. Create a data directory
mkdir data -Force

# 3. Start the sidecar (prints JSON boot info including base_url + token)
.\dist\desksignal-sms.exe -data-dir .\data -listen 127.0.0.1:18765 -token desksignal-s0-test

# Leave that window open. In a second PowerShell:
$token = "desksignal-s0-test"
$base  = "http://127.0.0.1:18765"

# Health / status
Invoke-RestMethod "$base/health"
Invoke-RestMethod "$base/status" -Headers @{ Authorization = "Bearer $token" }

# Open an event stream (keep this running while pairing / receiving SMS)
curl.exe -N -H "Authorization: Bearer $token" -H "Accept: text/event-stream" "$base/events"
```

### A) Pair via QR

**Do not open the `qr_url` in a desktop browser.** It is a `support.google.com/messages/?p=web_computer#?c=…` link; a normal browser only shows Google’s help article. The `#?c=…` payload is meant for the **Google Messages in-app QR scanner**.

Upstream note: [mautrix docs](https://docs.mau.fi/bridges/go/gmessages/authentication.html) say Google may have **killed QR login**. If the phone scanner never pairs, skip to **Gaia (B)**.

1. Keep `/events` open, then:

```powershell
Invoke-RestMethod -Method POST "$base/pair/qr" -Headers @{ Authorization = "Bearer $token" }
```

2. On the PC, open the image file `.\data\pair-qr.png` (full screen helps).
3. On the phone: **Google Messages → ⋮ Menu → Device pairing → QR code scanner** → point at `pair-qr.png` (not the generic Camera app unless it hands off into Messages).
4. Watch `/events` for `paired`, then `ready`. QR codes expire ~30s — if nothing happens, `POST /pair/qr` again for a fresh code.
5. From another phone or a contact, send yourself an SMS. Expect `message_in` with `text` / `from`.

### B) Pair via Google-account emoji flow

Gaia needs a **full Google login cookie set**. A Cookie-Editor dump of only `messages.google.com` is usually **not enough** (missing `SID` / `HSID` / `APISID` → Google `HTTP 401` on `SignInGaia`). If QR is dead on your phone build, **Gaia is the path that still works** (per mautrix).

Required cookie names: `SID`, `HSID`, `SSID`, `OSID`, `APISID`, `SAPISID` (optional but sometimes needed: `__Secure-1PSIDTS`).  
Upstream guide: https://docs.mau.fi/bridges/go/gmessages/authentication.html

**Recommended cookie capture (fresh private window):**

1. Open a **private/incognito** window (Chrome with Device Bound Session Credentials disabled, or Firefox).
2. Visit exactly:  
   `https://accounts.google.com/AccountChooser?continue=https://messages.google.com/web/config`  
   and sign in. Do **not** complete device pairing in that window.
3. Open DevTools → Network → reload → select the `config` request → **Copy → Copy as cURL (bash)**.
4. Upload that cURL text (or a JSON object / Cookie-Editor array that includes the required names):

```powershell
# After saving the cURL to curl.txt (or a JSON export that includes SID+HSID+APISID)
Invoke-RestMethod -Method POST "$base/cookies" -Headers @{ Authorization = "Bearer $token" } -ContentType "text/plain" -InFile ".\curl.txt"
# Response must show gaia_ok=true and missing=[]
Invoke-RestMethod -Method POST "$base/pair/gaia" -Headers @{ Authorization = "Bearer $token" }
```

5. Watch `/events` for `emoji` — confirm the **same emoji** on the phone.
6. Expect `paired` / `ready`, then test an incoming SMS.

Supported cookie body shapes for `POST /cookies`:

- Flat map JSON: `{ "SID":"...", "HSID":"...", "SSID":"...", "OSID":"...", "APISID":"...", "SAPISID":"..." }`
- Chrome-extension array (must include the required names from `.google.com` **and** `messages.google.com`)
- Browser **Copy as cURL** command containing a `Cookie:` header

### C) Session restore after restart

1. After a successful pair, stop the exe (Ctrl+C). Confirm `.\data\session.enc` and `.\data\session.key` exist.
2. Start again with the **same** `-data-dir` (and preferably same `-token` for your curl scripts).
3. With `-auto-connect` (default), it should reconnect without re-pairing.
4. Confirm `/status` shows `paired: true` and a new SMS still produces `message_in`.

### D) Revocation / needs-reauth

1. On the phone: Google Messages → paired devices → **unpair / sign out** this computer session.
2. Expect `/events` → `needs_reauth` and `/status` → `needs_reauth: true`.
3. Re-pair with `/pair/qr` or `/pair/gaia`.

## Checklist for Anton (report back)

Copy this and fill in:

```
[ ] Binary starts; boot JSON shows base_url + token
[ ] GET /health → ok
[ ] GET /status → unpaired initially (or paired if session restored)
[ ] QR pair: pair-qr.png or qr_url works; phone confirms; event "paired"
[ ] Incoming SMS → event "message_in" with correct text (real-time)
[ ] Restart exe → session restores without re-pair; SMS still arrives
[ ] Gaia emoji pair works (optional if QR already green; still required for S0 go)
[ ] Unpair on phone → event "needs_reauth"
[ ] Any errors / SmartScreen / phone Messages weirdness: _______________
```

**S0 is not passed until QR + emoji + receive + restore are green on your phone.**

## Rebuild (optional)

Needs Go **1.26+** (toolchain auto-downloads via `go.mod`).

```bash
./scripts/build.sh
# or
go test ./...
GOOS=windows GOARCH=amd64 go build -o dist/desksignal-sms.exe ./cmd/desksignal-sms
```

Network-only probe (no pairing):

```bash
./dist/desksignal-sms -netcheck
```

## IPC summary

| Method | Path | Auth | Notes |
|--------|------|------|-------|
| GET | `/health` | no | liveness |
| GET | `/status` | yes | state snapshot |
| GET | `/events` | yes | SSE (`text/event-stream`) or NDJSON if `Accept: application/x-ndjson` |
| POST | `/pair/qr` | yes | starts QR login; emits `qr` |
| POST | `/pair/gaia` | yes | needs cookies on disk; emits `emoji` |
| POST | `/cookies` | yes | body = flat map or Chrome-extension cookie array |
| POST | `/connect` | yes | restore session long-poll |
| POST | `/disconnect` | yes | stop client, keep session file |
| POST | `/unpair` | yes | wipe session + disconnect |

Auth: `Authorization: Bearer <token>` or `X-DeskSignal-Token: <token>`.

Events of interest: `qr`, `emoji`, `paired`, `ready`, `message_in`, `needs_reauth`, `auth_token_refreshed`, `status`, `error`.

## Warning

Unofficial Google Messages web client protocol. Personal / non-commercial spike only. Possible ToS / account / pairing risk — same class of risk as other libgm-based tools.
