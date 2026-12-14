# DeskSignal S0 — Messages-web SMS spike

Thin Go sidecar around **libgm** (`go.mau.fi/mautrix-gmessages` **v0.2611.0**, AGPL-3.0) that proves QR + Gaia emoji pairing, live SMS receive, encrypted session restore, and revocation → `needs_reauth`.

Exposes **loopback-only** HTTP + SSE with a random auth token (the IPC shape planned for the Tauri core).

## Build

Needs Go **1.26+** (toolchain auto-downloads via `go.mod`).

```bash
./scripts/build.sh
# or
go test ./...
GOOS=windows GOARCH=amd64 go build -o dist/desksignal-sms.exe ./cmd/desksignal-sms
# native:
go build -o dist/desksignal-sms ./cmd/desksignal-sms
```

`dist/` is gitignored — build locally. Unsigned Windows binaries may trigger SmartScreen; Unblock via Properties if needed.

## Quick start (Windows / PowerShell)

```powershell
# 1. Build (from this folder), then:
cd path\to\sidecar-spike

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
2. Export cookies for `messages.google.com` into `.\data\cookies.json` as a flat JSON object, e.g.:

```json
{
  "SID": "...",
  "HSID": "...",
  "SSID": "...",
  "APISID": "...",
  "SAPISID": "...",
  "__Secure-1PSID": "...",
  "__Secure-3PSID": "..."
}
```

   (A cookie-export extension that can dump name→value for the site is fine for this spike.)

3. Then:

```powershell
Invoke-RestMethod -Method POST "$base/pair/gaia" -Headers @{ Authorization = "Bearer $token" }
```

4. Watch `/events` for `emoji` — confirm the **same emoji** on the phone.
5. Expect `paired` / `ready`, then test an incoming SMS as above.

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
| POST | `/pair/gaia` | yes | needs `data/cookies.json`; emits `emoji` |
| POST | `/connect` | yes | restore session long-poll |
| POST | `/disconnect` | yes | stop client, keep session file |
| POST | `/unpair` | yes | wipe session + disconnect |

Auth: `Authorization: Bearer <token>` or `X-DeskSignal-Token: <token>`.

Events of interest: `qr`, `emoji`, `paired`, `ready`, `message_in`, `needs_reauth`, `auth_token_refreshed`, `status`, `error`.

## Warning

Unofficial Google Messages web client protocol. Personal / non-commercial spike only. Possible ToS / account / pairing risk — same class of risk as other libgm-based tools.
