---
name: DeskSignal desktop assistant
overview: >-
  DeskSignal v0: Windows tray (OS-agnostic core), Gmail API + advanced IMAP,
  Google Calendar, SMS/RCS through the official Google Messages web client
  in a WebView2 helper (no Android companion in v0), rules + TypeSafe Jev
  cloud default, OpenAI-compatible chat default (Ollama optional). The SMS
  gate passed on a real phone. The tray app integrates the Messages helper,
  Gmail and Google Calendar. See the Windows test guides for live checks.
todos:
  - id: s0-sms-spike
    content: "S0 — SMS gate: official Google Messages web client in the WebView2 helper; sign-in, pair, list, read, send, and session restore on Anton’s phone"
    status: completed
  - id: m1-skeleton
    content: "M1 — Skeleton: Tauri Windows tray, SQLite, OS ports, settings, start the Messages helper and exchange a status request over stdin/stdout"
    status: completed
  - id: m2-sms-helper
    content: "M2 — SMS in the app: sign-in window, receive into the event bus, list and read, send, sign out, show helper state in the tray"
    status: completed
  - id: m3-gmail
    content: "M3 — Gmail: MailConnector + IMAP XOAUTH2, BYO OAuth wizard, rules, OTP"
    status: completed
  - id: m4-google-calendar
    content: "M4 — Google Calendar: CalendarProvider + Google impl, local reminders"
    status: completed
  - id: m5-jev
    content: "M5 — Jev: direct TypeSafe System One API by default, redaction, cache, thresholds and local classifier interface stub"
    status: completed
  - id: m6-assistant
    content: "M6 — Assistant: OpenAI-compatible default (base URL+key); Ollama option; tools"
    status: completed
  - id: m7-polish
    content: "M7 — Polish: GitHub release (app + helper), license notices, sign-in docs, ToS/account-risk warning"
    status: in_progress
---

# DeskSignal — implementation plan

Canonical concept: [`concept-and-plan.md`](concept-and-plan.md). Helper details: [`../sms-web-helper/README.md`](../sms-web-helper/README.md).

## Decided

- **Name:** DeskSignal; non-commercial; GitHub only (no stores)
- **v0 OS:** Windows ship; OS-agnostic core
- **Mail:** [Google pilot](google-pilot.md) via Gmail API, advanced IMAP via `MailConnector` with BYO OAuth
- **Calendar:** Google + `CalendarProvider`
- **SMS:** official Google Messages web client, run by `sms-web-helper`. Sign in with the phone's Google account and confirm on the phone. **No companion APK in v0** (docs-only fallback)
- **SMS send:** included in v0. A reply from the helper reached the phone
- **Jev default:** TypeSafe cloud; local optional later via same interface
- **Chat default:** OpenAI-compatible cloud (base URL + key); Ollama optional
- **SMS impl:** separate helper process, JSON lines on stdin/stdout. No libgm, no local port
- **S0:** passed on December 22, 2026. The libgm sidecar was removed
- **License:** MIT

## Still open (defaults)

1. **SMS soak** — day-long run, PC sleep, phone offline. Postponed until the first prototype is ready
2. **Jev offline** — rules-only + queue
3. **Default chat model id** — documented suggestion only; fully user-configurable

## Stack / IPC

- Tauri + Rust core starts the installed optional plugin with `desksignal-messages.exe --desksignal-plugin`
- One JSON object per line on stdin/stdout. The helper exits when stdin closes
- Rust `SmsBridge` consumes `state` and `message` events and calls `conversations.list`, `messages.list`, `send`, `show`, `sign_out`
- A send that returns `unknown` is never retried automatically
- The same `SmsBridge` trait stays available for a future companion fallback
- The helper's Google session lives in `%LOCALAPPDATA%\DeskSignal\MessagesProfile`

## Resilience & risk (SMS)

- Helper states drive the tray: `signed_out`, `pairing`, `ready`, `phone_offline`, `paused`, `in_use_elsewhere`, `network_error`, `layout_changed`
- A paused session is reloaded at most once every 10 minutes. If it stays paused, the user opens the helper window
- Only one Google Messages web session can be active. Opening the site in another browser takes over; the helper reports `in_use_elsewhere`
- Google can change the page. Selectors live in one script, and an unrecognized page reports `layout_changed`
- ToS/account-risk warning. Sends stay user-initiated

## Milestone notes

| ID | Depends on | Exit criteria |
|----|------------|---------------|
| s0-sms-spike | — | Done: sign-in, pair, list, read, send, and session restore on Anton’s phone |
| m1-skeleton | s0 | Tray + DB + helper status over stdin/stdout |
| m2-sms-helper | m1 | Sign in, receive, read, and send from the app |
| m3-gmail | m1 | Live Gmail rules + OTP |
| m4-google-calendar | m1 | Event create + reminder |
| m5-jev | m2 or m3 | Cloud Jev labels rule-misses |
| m6-assistant | m3–m5 | Chat tools against real data |
| m7-polish | m2–m6 | Friend can install from GitHub |

## Critical path

`s0 (done) → m1 → m2 → (m3 ∥ m4) → m5 → m6 → m7`

## Out of scope for v0

- Android companion implementation (doc fallback only)
- Linux/macOS binaries
- Outlook / CalDAV
- Store listings
- libgm or any reimplementation of Google's private Messages protocol
- Attachments, reactions, and group management
