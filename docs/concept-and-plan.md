# DeskSignal — Concept & Draft Plan

**Audience:** Anton (product owner)  
**Scope:** Concept, stack choice, feature agreement, and phased plan. Research and writing only — no code.  
**Name:** **DeskSignal** *(confirmed)*.

### Clarifications & decisions (Anton)

| Topic | Decision |
|-------|----------|
| **Jev** | TypeSafe System One (`typesafe-ai/jev` on [Vercel AI Gateway](https://vercel.com/ai-gateway/models/typesafe-ai/jev)) — classify/route only. **Default = TypeSafe cloud via Gateway.** Local classifiers optional behind the same interface. |
| **Chat / extraction LLM** | **Default = OpenAI-compatible cloud** (configurable **base URL + API key**). **Local (e.g. Ollama)** supported behind the same provider interface. |
| **Distribution** | Non-commercial; Anton, friends, anyone who wants it. **No stores.** **GitHub releases** for the desktop app. |
| **Email v0** | **Gmail only**; general **IMAP/`MailConnector`** for later providers. BYO Google OAuth client for friends. |
| **Calendar v0** | **Google Calendar**; **`CalendarProvider`** for CalDAV/ICS later. |
| **Platform v0** | **Windows** ship; **OS-agnostic core**. |
| **SMS v0** | Must work like [messages.google.com](https://messages.google.com/web/conversations): **QR / emoji pairing** with the phone’s **Google Messages** app. **No Android companion in v0** (companion kept only as a **documented fallback** if the web protocol dies). |

---

## Summary (read this first)

**DeskSignal** triages Gmail + Android SMS (via Google Messages web protocol), copies OTPs, proposes calendar events, surfaces important messages, and offers a tool-calling assistant.

**v0:** Windows tray · Gmail · Google Calendar · **Messages-web SMS (QR/emoji pair)** · rules + **Jev (TypeSafe cloud default)** · assistant (**OpenAI-compatible cloud default**, local optional).

**Stack:** Tauri 2 + React/TS + Rust core + SQLite + TS Jev helper + **Go SMS sidecar** (libgm-based). Sidecar ↔ core over **localhost RPC**.

**Critical path starts with an SMS de-risking spike** — pairing + receive must work on Anton’s phone before building the rest around it.

**Top risks:** Google Messages protocol/ToS/account-ban; AGPL if shipping libgm; BYO Gmail OAuth friction; Jev body privacy / OTP redaction.

---

## 1. Product vision

A tray **communications control plane**: filter noise, act on OTPs/appointments/importance, ask an assistant with tools. Not a full mail/SMS client.

One-line: *“Your inbox and texts, filtered and actionable, without opening another browser tab.”*

---

## 2. Personas & key flows (v0)

1. Install from GitHub → tray → BYO Gmail OAuth → Google Calendar → **pair Google Messages (QR or emoji)** → rules → Gateway key (Jev) + OpenAI-compatible chat endpoint → done.
2. SMS/email OTP → local regex → toast + Copy; redact before Jev.
3. Marketing → rules or Jev → silence.
4. Appointment → Google Calendar propose/create.
5. Important → persistent notify.
6. Hotkey assistant (OpenAI-compatible or local) → tools.

---

## 3. Feature list

### v0

- Windows tray (OS-abstracted core).
- Gmail via `MailConnector` + IMAP / BYO OAuth (+ app-password fallback).
- Google Calendar via `CalendarProvider`.
- **Messages-web SMS:** pair like the official web client (QR and/or Gaia **emoji** confirm); receive texts; feed rules/Jev/OTP/appointments. Send optional if easy; receive is mandatory.
- Rules + **Jev** (cloud default) + OpenAI-compatible **chat** (cloud default; Ollama optional).
- GitHub release of desktop + **managed Go sidecar** binary.

### Explicitly not v0

- Android companion APK (document as **fallback design** only).
- Linux/macOS binaries; Outlook; CalDAV (interfaces only).
- Store listings.

### Later / fallback

- Sideloaded companion if Messages-web becomes unmaintainable.
- Reimplement protocol without AGPL libgm if licensing or upstream drift demands it.
- Linux tray builds.

---

## 4. Architecture & SMS sidecar

```
┌─────────────────────────────────────────────────────────┐
│  UI (React/TS) — pair wizard (QR/emoji), assistant, …    │
└───────────────────────────┬─────────────────────────────┘
                            │ Tauri IPC
┌───────────────────────────▼─────────────────────────────┐
│  Rust core                                                │
│  • MailConnector (Gmail IMAP)                             │
│  • SmsBridge client  ───────────────────────────────────┐ │
│  • CalendarProvider (Google)                              │ │
│  • Rules → Jev hook → extractors → actions                │ │
│  • Chat provider (OpenAI-compatible / Ollama)             │ │
│  • Secrets + SQLite + notifications port                  │ │
└───────────────────────────────────────────────────────────┼─┘
                                                            │
                         localhost RPC (JSON over HTTP       │
                         127.0.0.1 + auth token, or named     │
                         pipe / UDS later on Linux)           │
                                                            ▼
┌─────────────────────────────────────────────────────────────┐
│  Go SMS sidecar (AGPL if using libgm)                       │
│  • libgm Client: StartLogin / DoGaiaPairing / long-poll     │
│  • Session persistence; refresh; reconnect                  │
│  • Emits: paired, message_in, revoked, needs_reauth, …      │
│  • Accepts: start_pair_qr, start_pair_emoji, disconnect     │
└─────────────────────────────────────────────────────────────┘
```

**Process model**

- Tauri/Rust **owns lifecycle**: spawn sidecar on demand (or at login), pass a random **loopback auth token** + data-dir path via env/args, kill/restart on crash with backoff.
- **IPC (v0 default):** `http://127.0.0.1:<ephemeral-port>` JSON REST or NDJSON event stream (`GET /events`, `POST /pair/qr`, `POST /pair/gaia`, `GET /status`). Token required on every call. No LAN bind.
- Rust `SmsBridge` trait hides the sidecar so a future companion fallback can implement the same trait.
- UI shows QR image / emoji from sidecar events; user confirms on phone’s Google Messages app (same UX as the website).

**Jev helper:** remains a small TS process or in-process AI SDK call path for `experimental_evaluate` (unchanged). Chat uses HTTP OpenAI-compatible APIs from Rust (or TS) with user base URL + key.

---

## 5. Tech stack

| Layer | Choice |
|-------|--------|
| Shell / UI | Tauri 2 + React/TS |
| Core | Rust + SQLite + keyring/notification ports |
| Jev | TS AI SDK → Gateway; **default cloud** |
| Chat | OpenAI-compatible HTTP; **default cloud**; Ollama optional |
| **SMS** | **Go sidecar** wrapping **`go.mau.fi/mautrix-gmessages/pkg/libgm`** |
| Protocol refs | libgm (primary); [dh-messages-api](https://github.com/danhol86/dh-messages-api) historical only |

### Licensing (libgm is AGPL-3.0)

`pkg/libgm` is **AGPL-3.0**. Importing it into a Go sidecar means that **sidecar is AGPL**. Shipping it tightly integrated with DeskSignal in one GitHub release is simplest if **the whole DeskSignal project is AGPL-3.0** (fits non-commercial + source-available).  

**Alternatives (worse for v0 speed):**

- Dual-license theater (“core MIT + AGPL sidecar”) — legally fragile if the binary is one product; still must ship sidecar Corresponding Source.
- Clean-room **reimplement** in Rust/Go under Apache-2.0 after studying libgm + dh-messages-api — months of risk; only if AGPL is unacceptable.

**Recommendation:** **License DeskSignal AGPL-3.0** for v0 and wrap libgm in the sidecar. Revisit clean-room only if AGPL becomes a problem for friends/contributors.

---

## 6. Email (unchanged gist)

Gmail IMAP + **BYO OAuth desktop client** for friends; app-password fallback; `MailConnector` abstraction. No store verification.

---

## 7. SMS — Messages web as v0 path

### Goal

Behave like [Google Messages for web](https://messages.google.com/web/conversations): pair phone ↔ desktop, receive SMS/RCS the web client would see, survive refresh.

### Implementation approach *(opinionated)*

1. **Spike (gate):** Drive libgm (or mautrix-gmessages tooling) on Anton’s phone — QR **and** Gaia emoji pairing, receive OTP SMS, session restore after restart. Fail spike → reconsider companion fallback or pause SMS.
2. **v0 build:** Thin **Go sidecar** around libgm (`StartLogin` / `GenerateQRCodeData`, `DoGaiaPairing` + emoji callback, long-poll receive, refresh/reconnect). Map events into DeskSignal’s `SmsBridge` schema.
3. **dh-messages-api:** Apache-2.0 but **stale (2023)** — use only as archaeology for Tachyon endpoint names; **do not depend**.
4. **Companion APK:** Not built in v0; keep a short “break-glass” design note (Notification Listener) if Google kills unofficial clients.

### Resilience

| Concern | Plan |
|---------|------|
| **Session expiry / revoke** | Persist libgm auth material encrypted via OS keyring/app data; on `Revoked` / auth errors → UI “Re-pair”; do not silent-loop forever |
| **Stream drops** | Exponential backoff reconnect; watchdog; surface “SMS offline” in tray |
| **Re-pair** | One-click: wipe local session, new QR/emoji flow; warn that old web sessions may need unlink in phone Messages settings |
| **Protocol drift** | Pin libgm module version; CI/smoke “pair+receive”; changelog watch on mautrix/gmessages; sidecar versioned independently so core can ship a hotfix sidecar |
| **Phone sleep / network** | Same as official web — document that phone must stay online with Messages; no DeskSignal-side magic |

### Account-risk mitigations

- **In-app / README warning:** unofficial client; possible Google ToS / account / pairing bans; personal use.
- Mimic browser-ish behavior via libgm defaults; **no** multi-account spam, scraping farms, or aggressive send automation in v0.
- Prefer **receive-heavy** triage; treat send as secondary.
- Rate-limit pair attempts; don’t thrash `RegisterRefresh`.
- Easy disconnect / unlink instructions.
- Non-commercial GitHub distribution only (already decided).

### Companion fallback (docs only in v0)

If Messages-web breaks industry-wide: sideloaded Kotlin Notification Listener / `READ_SMS` implementing the same `SmsBridge` events. Not scheduled unless spike or production breakage demands it.

---

## 8. Filtering (rules → Jev → extract)

Unchanged pipeline. **Jev default = TypeSafe cloud**; optional local classifier later behind same interface. Chat/extraction **default = OpenAI-compatible cloud**; Ollama optional. OTP redaction before any cloud call.

---

## 9. Calendar

`CalendarProvider` + Google Calendar v0; local reminder store; CalDAV/ICS later.

---

## 10. Assistant

OpenAI-compatible streaming chat (base URL + key); tools over mail/SMS/calendar/rules. Local OpenAI-compatible endpoint (Ollama) selectable in settings.

---

## 11. Security & privacy

- Loopback-only sidecar + per-session token.
- Encrypt Messages session material at rest.
- Keyring: Gmail, Gateway, chat API key, SMS session secrets.
- Jev ZDR when available; redact OTPs.
- AGPL source availability for GitHub releases (Corresponding Source = the repo).

---

## 12. Risks

1. **Messages-web ToS / account / pairing ban.**
2. **Protocol breakage** — Google changes pairing (emoji sets, key derivation); libgm lag.
3. **AGPL** — whole-project copyleft; friends must accept AGPL.
4. **Sidecar ops** — zombie processes, port conflicts, Windows SmartScreen on two binaries.
5. **BYO Gmail OAuth** setup friction.
6. **Jev/chat cloud privacy** + redaction bugs.
7. **Scope creep** back into companion-before-spike.

---

## 13. Remaining open questions (defaults)

Most product choices are locked. Still open:

1. **Project license packaging**  
   - **Default:** **Entire DeskSignal repo AGPL-3.0** (honest + simple with libgm).  
   - Alt: AGPL sidecar only + permissive core (not recommended without counsel).

2. **Pairing UX priority**  
   - **Default:** Support **both QR and Gaia emoji** (libgm has both); wizard offers QR first, emoji as alternate (matches web).

3. **SMS send in v0**  
   - **Default:** **Receive-only** for triage; add send later if spike shows it is cheap/stable.

4. **Jev offline behavior**  
   - **Default:** Rules-only + queue for Jev when Gateway returns.

5. **Chat model id default**  
   - **Default:** User-configurable; suggest a cheap OpenAI-compatible model in docs (no vendor lock in code beyond the API shape).

---

## 14. Phased milestones (v0) — spike first

| Phase | Outcome | Rough effort |
|-------|---------|--------------|
| **S0 — SMS spike** *(gate)* | libgm: QR + emoji pair, receive SMS, restart session restore on Anton’s phone; go/no-go | ~3–5 days |
| **M1 — Skeleton** | Tauri tray, SQLite, ports, settings; sidecar spawn stub + localhost hello | ~1–1.5 weeks |
| **M2 — SMS sidecar v0** | Productionize spike: IPC schema, pair UI, receive → bus, re-pair, persistence | ~2–3 weeks |
| **M3 — Gmail** | MailConnector + BYO OAuth + rules + OTP | ~2–3 weeks |
| **M4 — Google Calendar** | CalendarProvider + reminders | ~1–1.5 weeks |
| **M5 — Jev** | Cloud Jev default; redaction; cache; thresholds | ~1.5–2 weeks |
| **M6 — Assistant** | OpenAI-compatible default + Ollama option; tools | ~1.5–2 weeks |
| **M7 — Polish** | GitHub release (app + sidecar), AGPL notices, pair docs, ToS risk blurb | ~1–2 weeks |

**Critical path:** **S0 → M1 → M2 → (M3 ∥ M4) → M5 → M6 → M7.**

If **S0 fails**, stop and decide companion fallback vs delay SMS — do not pretend Messages-web works.

---

## 15. v0 cut

**Ship when:** Windows DeskSignal pairs Google Messages like the website, receives SMS into rules/Jev/OTP flows, connects Gmail + Google Calendar, assistant works via OpenAI-compatible endpoint, released on GitHub under AGPL with sidecar.

Plan: [`../plans/desktop-assistant.plan.md`](../plans/desktop-assistant.plan.md).

### Sources

- [Jev / AI Gateway](https://vercel.com/ai-gateway/models/typesafe-ai/jev), [Jev + AI SDK guide](https://vercel.com/kb/guide/typesafe-jev-and-ai-sdk)
- [mautrix/gmessages libgm](https://pkg.go.dev/go.mau.fi/mautrix-gmessages/pkg/libgm) (AGPL-3.0; QR + `DoGaiaPairing`)
- [dh-messages-api](https://github.com/danhol86/dh-messages-api) (Apache-2.0, stale reference)
