---
name: DeskSignal desktop assistant
overview: >-
  DeskSignal v0: Windows tray (OS-agnostic core), Gmail IMAP + BYO OAuth,
  Google Calendar, Messages-web SMS via Go libgm sidecar (QR/emoji pairing;
  no Android companion in v0), rules + TypeSafe Jev cloud default, OpenAI-compatible
  chat default (Ollama optional). AGPL recommended due to libgm. Critical path
  starts with SMS de-risking spike S0.
todos:
  - id: s0-sms-spike
    content: "S0 — SMS spike (gate): libgm QR + Gaia emoji pair, receive SMS, session restore on Anton’s phone; go/no-go (~3–5 days)"
    status: in_progress
  - id: m1-skeleton
    content: "M1 — Skeleton: Tauri Windows tray, SQLite, OS ports, settings, sidecar spawn + localhost auth token hello (~1–1.5 weeks)"
    status: pending
  - id: m2-sms-sidecar
    content: "M2 — SMS sidecar: Go+libgm productionize; IPC events; pair UI; receive→bus; re-pair; encrypted session (~2–3 weeks)"
    status: pending
  - id: m3-gmail
    content: "M3 — Gmail: MailConnector + IMAP XOAUTH2, BYO OAuth wizard, rules, OTP (~2–3 weeks)"
    status: pending
  - id: m4-google-calendar
    content: "M4 — Google Calendar: CalendarProvider + Google impl, local reminders (~1–1.5 weeks)"
    status: pending
  - id: m5-jev
    content: "M5 — Jev: TypeSafe cloud default via Gateway evaluate; redaction; cache; thresholds; local classifier interface stub (~1.5–2 weeks)"
    status: pending
  - id: m6-assistant
    content: "M6 — Assistant: OpenAI-compatible default (base URL+key); Ollama option; tools (~1.5–2 weeks)"
    status: pending
  - id: m7-polish
    content: "M7 — Polish: GitHub release (app+sidecar), AGPL notices, pairing docs, ToS/account-risk warning (~1–2 weeks)"
    status: pending
---

# DeskSignal — implementation plan

Canonical concept: [`../docs/concept-and-plan.md`](../docs/concept-and-plan.md).

## Decided

- **Name:** DeskSignal; non-commercial; GitHub only (no stores)
- **v0 OS:** Windows ship; OS-agnostic core
- **Mail:** Gmail + `MailConnector`; BYO OAuth
- **Calendar:** Google + `CalendarProvider`
- **SMS:** Messages-web protocol (QR/emoji); **no companion APK in v0** (docs-only fallback)
- **Jev default:** TypeSafe cloud; local optional later via same interface
- **Chat default:** OpenAI-compatible cloud (base URL + key); Ollama optional
- **SMS impl:** Go sidecar + **libgm** → **AGPL for project (recommended)**
- **Refs:** libgm primary; dh-messages-api historical only

## Still open (defaults)

1. **License packaging** — whole repo **AGPL-3.0**
2. **Pairing UX** — **QR + emoji** both
3. **SMS send** — **receive-only** in v0
4. **Jev offline** — rules-only + queue
5. **Default chat model id** — documented suggestion only; fully user-configurable

## Stack / IPC

- Tauri + Rust core spawns **Go sidecar**, passes data-dir + random loopback token
- Sidecar listens on `127.0.0.1` only; JSON HTTP + event stream
- Rust `SmsBridge` consumes events (`message_in`, `needs_reauth`, …)
- Same trait reserved for future companion fallback

## Resilience & risk (SMS)

- Encrypted session persist; revoke → re-pair UI
- Backoff reconnect; pin libgm version; hotfixable sidecar
- ToS/account-risk warnings; receive-heavy; no aggressive automation

## Milestone notes

| ID | Depends on | Exit criteria |
|----|------------|---------------|
| s0-sms-spike | — | Pair (QR+emoji) + receive + restore works, or explicit no-go |
| m1-skeleton | s0 go | Tray + DB + sidecar hello RPC |
| m2-sms-sidecar | m1 | End-to-end Messages pair/receive in app |
| m3-gmail | m1 | Live Gmail rules + OTP |
| m4-google-calendar | m1 | Event create + reminder |
| m5-jev | m2 or m3 | Cloud Jev labels rule-misses |
| m6-assistant | m3–m5 | Chat tools against real data |
| m7-polish | m2–m6 | Friend can install from GitHub |

## Critical path

`s0 → m1 → m2 → (m3 ∥ m4) → m5 → m6 → m7`

## Out of scope for v0

- Android companion implementation (doc fallback only)
- Linux/macOS binaries
- Outlook / CalDAV
- Store listings
- Depending on dh-messages-api
- Shipping without AGPL compliance if libgm is linked
