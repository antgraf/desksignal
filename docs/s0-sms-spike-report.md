# S0 — Messages-web SMS spike report

**Owner:** worker `bc-43f698ce-6ec5-5779-9fba-7d06500846a0`  
**Updated:** 2026-12-14 evening (America/New_York)  
**Code / binary / runbook:** https://github.com/antgraf/desksignal/pull/1 (`sidecar-spike/`)  
**Store mirror:** `/cursor/stores/bc-978526fb-ea17-498d-8816-0cce67d31a0d/internal/s0-sms-spike/`

## Verdict (current)

**Partial / amend S0 criteria — QR pairing is dead on Anton’s phone; Gaia-only remains.**

| Path | Status |
|------|--------|
| **QR** | **Failed / unavailable.** Device pairing UI has **no QR scanner** — only “go to messages.google.com” + paired-device list. Matches mautrix: Google killed QR login. Opening libgm `qr_url` in a browser only shows a support article (expected). |
| **Gaia emoji** | **Still the live path.** Official web (`messages.google.com`) shows emoji pairing when unpaired. Spike can do the same via libgm **if** cookies include `SID,HSID,SSID,OSID,APISID,SAPISID`. Earlier Cookie-Editor dump lacked SID/HSID/APISID → Google `HTTP 401`. |
| Headless eng | Green (tests, vet, windows exe, netcheck, IPC mocks). |

**Recommended S0 exit (amended):** treat **Gaia + receive + session restore + needs_reauth** as the gate; document QR as removed by Google (do not block M1 on QR). Needs Anton’s product OK to amend the original “QR **and** emoji” plan line.

**S0 is still not passed** until Gaia pairing + live SMS + restore are green on the phone.

## Exact remaining test for Anton

1. **Unpair** the Chrome “paired device” in Messages (or use a fresh private browser profile) so the phone is ready to accept a new emoji pair.  
2. **Private/incognito window** (Firefox, or Chrome with Device Bound Session Credentials disabled): open  
   `https://accounts.google.com/AccountChooser?continue=https://messages.google.com/web/config`  
   Sign in. Do **not** finish pairing in that window.  
3. DevTools → Network → reload → `config` → **Copy as cURL (bash)**.  
4. Latest exe: https://github.com/antgraf/desksignal/raw/cursor/s0-sms-spike-46a0/sidecar-spike/dist/desksignal-sms.exe  
5. `POST /cookies` with that cURL → response must show **`gaia_ok: true`** / `missing: []`.  
6. Keep `GET /events` open → `POST /pair/gaia` → confirm **emoji** on phone → `paired`.  
7. Send yourself an SMS → `message_in`.  
8. Restart exe (same `-data-dir`) → still receives.  
9. Unpair this session on phone → `needs_reauth`.

If step 2–3 is painful: visiting `messages.google.com` after deleting the Chrome pair proves emoji UX still works officially — cookies must come from the AccountChooser→`/web/config` capture (not a Messages-only Cookie-Editor export).

## What was built

Go sidecar + libgm **v0.2611.0** (AGPL): loopback HTTP/SSE, `POST /pair/qr` (legacy), `POST /pair/gaia`, `POST /cookies` (map / extension array / cURL), encrypted session, `needs_reauth`.

## Risks (updated)

1. **QR removed by Google** — v0 pairing UX must be Gaia/emoji (cookie or future assisted capture), not QR-first.  
2. **Gaia cookie friction** — friends need AccountChooser cURL or equivalent; Cookie-Editor of `messages.google.com` alone is insufficient.  
3. Protocol / ToS / account risk; libgm pin/hotfix; 14-day inactivity unpair; SmartScreen; AGPL.

## Go / no-go

| Decision | When |
|----------|------|
| **GO → M1 (amended)** | Gaia + receive + restore + needs_reauth work; QR documented dead. |
| **NO-GO** | Gaia cannot pair even with full cookies, or receive/restore fail. |
| **Blocked now** | Waiting on Anton’s Gaia cookie capture + phone confirm. |

### Fix log (same day)

- Gaia `context canceled` — HTTP request ctx aborted `SignInGaia`; fixed via process `bgCtx`.  
- Cookie array format — Cookie-Editor arrays + cURL accepted; require SID/HSID/APISID.  
- QR support-page URL — browser open is not pairing; in-app QR UI gone on Anton’s Messages.

### DevTools TSV cookie export

Chrome extensions miss HttpOnly cookies. DevTools Application→Cookies paste (tab-separated) works; **only visible rows are copied** — scroll the table and include both `.google.com` and `messages.google.com`. Anton’s second export includes **SSID** and validates `gaia_ok`. Spike parses that TSV (preferring `messages.google.com` for `OSID`).

### Gaia HTTP 403 permission

With a complete cookie set (`gaia_ok: true`), Anton hit `HTTP 403: 7: The caller does not have permission` on `SignInGaia`. mautrix maps this to “account doesn’t seem to have permission to use Google Messages for Web”. Since first-party messages.google.com emoji works for him, the likely cause is **Chrome Device Bound Session Credentials** (cookies not replayable outside Chrome) or a non-AccountChooser cookie capture. Mitigation: **Firefox private-window** AccountChooser→`/web/config` fresh export; spike now surfaces that guidance in the error event and calls `FetchConfig` before Gaia.

### Gaia 403 persists on Firefox (2026-12-14 evening)

Firefox private-window cookies still yield `SignInGaia` **HTTP 403 permission**. So this is likely **not** Chrome DBSC alone. Next diagnostics in spike: emit `gaia_config.email`, ensure non-nil `SessionID` before Gaia, send only Gaia cookie subset. Phone must be in **Google Account pairing** mode. If that still 403s while first-party web emoji works, unofficial-client Gaia may be blocked for this account → S0 SMS path at serious risk.
