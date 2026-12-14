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

### A) Pair via Google-account emoji flow (**primary — use this**)

On current Google Messages, **Device pairing has no QR scanner** (only “go to messages.google.com” + paired devices). That matches [mautrix](https://docs.mau.fi/bridges/go/gmessages/authentication.html): QR login appears killed. Visiting `messages.google.com` after removing a paired Chrome session correctly shows **emoji** pairing — the spike must use the same Gaia path.

Gaia needs a **full Google login cookie set**. A Cookie-Editor dump of only `messages.google.com` is **not enough** (missing `SID` / `HSID` / `APISID` → Google `HTTP 401` on `SignInGaia`).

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

5. Watch `/events` for `emoji` — confirm the **same emoji** on the phone (same UX as the official website).
6. Expect `paired` / `ready`, then test an incoming SMS.

Supported cookie body shapes for `POST /cookies`:

- Flat map JSON: `{ "SID":"...", "HSID":"...", "SSID":"...", "OSID":"...", "APISID":"...", "SAPISID":"..." }`
- Chrome-extension array (extensions often **cannot see HttpOnly** cookies — incomplete)
- Browser **Copy as cURL** command containing a `Cookie:` header
- **Chrome DevTools → Application → Cookies** table paste (tab-separated Name / Value / Domain / …). Select cookies under both `.google.com` and `messages.google.com`. Duplicate names prefer `messages.google.com` for `OSID`.

**Tip:** If Chrome is already paired, either unpair it in Messages first or capture cookies from a **separate private profile** via the AccountChooser URL above so you don’t fight an existing web session. Confirm the upload response lists **no missing** cookies — especially `SSID`. DevTools only copies **visible** cookie rows: scroll the cookies table (and check both `.google.com` and `messages.google.com`) before Select-all / copy.

**If you get `HTTP 403: The caller does not have permission`:** cookies were accepted locally (`gaia_ok: true`) and `/web/config` works, but Google refused `SignInGaia`. After a Firefox private capture this is **not** just Chrome DBSC. Check in order:

1. On the phone: Messages → profile → **Device pairing** → if you see **Switch to Google Account pairing**, switch to that (QR-only mode blocks Gaia).
2. Watch `/events` for `gaia_config` — `email` must match the Google account signed into Messages on the phone.
3. Unpair **all** web/tablet devices, keep Messages open on Wi‑Fi, then recapture cookies and pair immediately.
4. If first-party `messages.google.com` emoji still works but the sidecar keeps 403-ing, treat **S0 Gaia as blocked for this account/client** and decide companion-fallback vs pause SMS.

### B) Pair via QR (legacy — likely unavailable)

`POST /pair/qr` still talks to libgm, but **current Messages builds show no in-app QR scanner**. Opening `qr_url` in a browser only shows Google’s support page. Keep this path only for archaeology; do not expect it to work for S0.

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
[ ] Device pairing UI has no QR scanner (confirm Google killed QR on this phone)
[ ] POST /cookies with AccountChooser cURL → gaia_ok true (SID/HSID/APISID present)
[ ] Gaia emoji pair → event "emoji" then "paired"
[ ] Incoming SMS → event "message_in" with correct text (real-time)
[ ] Restart exe → session restores without re-pair; SMS still arrives
[ ] Unpair on phone → event "needs_reauth"
[ ] Any errors / SmartScreen / phone Messages weirdness: _______________
```

**Amended S0 gate:** Gaia + receive + restore + needs_reauth (QR documented unavailable).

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
