# S0 — Messages-web SMS spike report

**Owner:** worker `bc-43f698ce-6ec5-5779-9fba-7d06500846a0`  
**Date:** 2026-12-14 (America/New_York)  
**Code:** `/cursor/stores/bc-978526fb-ea17-498d-8816-0cce67d31a0d/internal/s0-sms-spike/`  
**Binary:** `sidecar-spike/dist/desksignal-sms.exe` on GitHub branch `cursor/s0-sms-spike-46a0` (also mirrored under the agent store path)  
**PR:** https://github.com/antgraf/desksignal/pull/1  
**Runbook:** `sidecar-spike/README.md` in that repo

## Verdict

**Conditional go — awaiting Anton’s phone test.**  
Headless work is green (build, vet, unit/IPC mocks, Google endpoint reachability, Windows cross-compile). **S0 is not passed** until QR + Gaia emoji pairing, live SMS receive, session restore, and revocation→`needs_reauth` are confirmed on Anton’s Android phone.

## What was built

Go sidecar wrapping **libgm** with the planned localhost IPC:

| Capability | Implementation |
|------------|----------------|
| QR pair | `POST /pair/qr` → `Client.StartLogin`; emits `qr` (+ `data/pair-qr.png`) |
| Gaia emoji pair | `POST /pair/gaia` → `Client.DoGaiaPairing`; cookies via `data/cookies.json` or `POST /cookies`; emits `emoji` |
| Cookie import | Accepts **flat map** or **Chrome-extension array** (`Cookie-Editor` / `EditThisCookie` style `[{name,value,domain,...}]`) |
| Live receive | libgm `WrappedMessage` → SSE/NDJSON `message_in` |
| Encrypted session | AES-256-GCM `session.enc` + `session.key` in data-dir |
| Restore | `-auto-connect` loads session and `Connect`s |
| Revocation | `RevokePairData` / `GaiaLoggedOut` / auth-like listen fatals → `needs_reauth` + wipe session |
| Auth | random (or `-token`) Bearer / `X-DeskSignal-Token`; bind `127.0.0.1` only |

Pinned dependency: **`go.mau.fi/mautrix-gmessages v0.2611.0`** (AGPL-3.0). Go toolchain **1.26** (required by that module).

## Verified headlessly (this agent)

| Check | Result |
|-------|--------|
| `go test ./...` | pass (session crypto, IPC fake event source, message extract, netcheck helpers) |
| `go vet ./...` | pass |
| Linux build | pass |
| `GOOS=windows GOARCH=amd64` → `dist/desksignal-sms.exe` | pass (PE32+ x86-64) |
| Localhost smoke (`/health`, `/status` with token) | pass |
| Network reachability to Messages/Tachyon hosts | **all OK** from agent egress (`messages.google.com` 200; IM PA hosts reachable with 404 on bare GET — expected without auth) |
| Chrome-extension cookie JSON parse | **OK** against Anton’s `messages.google.com_cookies.json` export (16 cookies incl. `SAPISID`/`SSID`; classic `SID`/`HSID`/`APISID` absent — may still work via `__Secure-*` + `SAPISID`) |

## Awaiting phone (Anton)

Exact remaining test — all required for S0 go:

1. Run `dist/desksignal-sms.exe` per README on Windows.  
2. **QR pair** with Google Messages on the phone → see `paired`.  
3. Receive a real SMS → see `message_in` in `/events` promptly.  
4. Restart the exe with the same `-data-dir` → restores without re-pair; SMS still flows.  
5. **Gaia emoji pair** (cookies.json) → confirm emoji on phone → `paired`.  
6. Unpair the device on the phone → see `needs_reauth`.

Checklist copy-paste lives in the README.

## Risks found

1. **Protocol / ToS / account risk** — unofficial client; unchanged product risk.  
2. **Gaia cookie friction** — emoji flow needs a browser cookie dump; more awkward than QR for friends. QR should be the default UX.  
3. **libgm drift** — pin is `v0.2611.0`; Google can break pairing; sidecar must stay hotfixable.  
4. **~14-day inactivity unpair** (upstream behavior) — must surface `needs_reauth`, not silent-loop.  
5. **Windows SmartScreen** on unsigned `.exe` — expected for spike; M7 signing/docs later.  
6. **AGPL** — spike (and likely whole DeskSignal) must stay AGPL if libgm stays linked.  
7. **Store FS quirks** — agent store may not preserve Unix `+x` on the Linux binary; Windows `.exe` is what Anton needs.

## Go / no-go recommendation

| Decision | When |
|----------|------|
| **GO → M1** | Anton’s checklist is all green (QR **and** emoji, receive, restore, needs_reauth). |
| **NO-GO / rethink SMS** | Pairing fails on current Messages, receive does not work, or session will not restore after a clean restart. Then stop and choose companion-fallback vs delay SMS — do not build M2 on hope. |
| **Partial** | If only one of QR/emoji works, document which and decide whether v0 can ship single-path before M2. Still not a full S0 pass per plan. |

**Current status:** headless **GO for engineering confidence**; product gate **BLOCKED on phone**. Do not mark S0 complete until Anton reports the checklist.

### Fix: Gaia `context canceled` (2026-12-14 evening ET)

`POST /pair/gaia` (and QR/connect) incorrectly used the HTTP request context. The handler returns 200 and cancels that context, which aborted `SignInGaia` with `context canceled`. Pairing/connect now use the process-lifetime `bgCtx`. Re-download `desksignal-sms.exe` from the PR branch.

### Gaia HTTP 401 (incomplete cookies)

Anton’s Cookie-Editor export lacked **SID / HSID / APISID**. libgm `SignInGaia` then returns Google `HTTP 401` invalid credentials. Spike now validates required cookies before pairing, accepts Copy-as-cURL, and documents the private-window AccountChooser capture. **QR pairing remains the no-cookie path.**

### QR URL opens Google support page

Expected if the `qr_url` is opened in a **browser**. The libgm URL is `support.google.com/messages/?p=web_computer#?c=…`; only the **Messages in-app QR scanner** consumes the fragment. mautrix docs also warn Google may have **killed QR login** — if in-app scan fails, S0 must rely on Gaia with a full SID/HSID/APISID cookie set.
