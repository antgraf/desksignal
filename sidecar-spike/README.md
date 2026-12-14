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

### A) Pair via QR (recommended first)

1. In a third PowerShell:

```powershell
Invoke-RestMethod -Method POST "$base/pair/qr" -Headers @{ Authorization = "Bearer $token" }
```

2. Open `.\data\pair-qr.png` **or** copy the `qr_url` from the `/events` stream / POST response into a QR viewer.
3. On your Android phone: **Google Messages → device pairing → QR code** (same flow as [messages.google.com/web](https://messages.google.com/web)).
4. Watch `/events` for `paired`, then `ready`.
5. From another phone or a contact, send yourself an SMS. Expect `message_in` with `text` / `from`.

### B) Pair via Google-account emoji flow

Gaia pairing needs browser cookies for an already-signed-in Messages web session.

1. In Chrome (while logged into Google), open `https://messages.google.com/web` once.
2. Export cookies with a Chrome extension (**Cookie-Editor / EditThisCookie** style JSON array is supported as-is). Prefer exporting cookies for `messages.google.com` **and** `.google.com` so `SAPISID` / `SSID` / `__Secure-*PSID` are included.
3. Either:
   - Save the export as `.\data\cookies.json`, **or**
   - Upload it:

```powershell
# Chrome-extension array OR flat {"NAME":"value"} map both work
Invoke-RestMethod -Method POST "$base/cookies" -Headers @{ Authorization = "Bearer $token" } -ContentType "application/json" -InFile ".\messages.google.com_cookies.json"
```

4. Start Gaia pairing:

```powershell
Invoke-RestMethod -Method POST "$base/pair/gaia" -Headers @{ Authorization = "Bearer $token" }
```

5. Watch `/events` for `emoji` — confirm the **same emoji** on the phone.
6. Expect `paired` / `ready`, then test an incoming SMS as above.

Supported `cookies.json` shapes:

- Flat map: `{ "SAPISID": "...", "SSID": "..." }`
- Extension array: `[ { "name": "SAPISID", "value": "...", "domain": ".google.com", ... }, ... ]`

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
