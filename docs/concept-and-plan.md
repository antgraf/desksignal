# DeskSignal — Concept & Plan

> Text messaging ships as an [optional native plugin](plugins/README.md). The base app skips text features. Plugin pairing is independent of Gmail and Calendar OAuth.

**Audience:** Anton (product owner)  
**Name:** **DeskSignal**

### Clarifications & decisions (Anton)

| Topic | Decision |
|-------|----------|
| **Jev** | Direct [TypeSafe System One API](https://api.typesafe.ai/docs) (`jev-latest`) for classification and routing. **Default = TypeSafe cloud.** Local classifiers optional behind the same interface. |
| **Chat / extraction LLM** | **Default = OpenAI-compatible cloud** (configurable **base URL + API key**). **Local (e.g. Ollama)** supported behind the same provider interface. |
| **Distribution** | Non-commercial; Anton, friends, anyone who wants it. **No stores.** **GitHub releases** for the desktop app. |
| **Email v0** | **Gmail only**; general **IMAP/`MailConnector`** for later providers. [Shared Google desktop client for friends](google-pilot.md) with read-only Gmail API. Custom OAuth for advanced setup. |
| **Calendar v0** | **Google Calendar**; **`CalendarProvider`** for CalDAV/ICS later. |
| **Platform v0** | **Windows** ship; **OS-agnostic core**. |
| **SMS v0** | Use the official [Google Messages web client](https://messages.google.com/web/conversations) inside `desksignal-messages.exe`. Sign in with the phone's Google account and confirm on the phone. Receive and send SMS/RCS. **No Android companion in v0** (companion kept only as a documented fallback if this path dies). |

---

> **Proposed change.** [ADR 0001](adr/0001-optional-integrations.md) describes optional, independently distributed process plugins. The [design](plugins/README.md) covers migration from the bundled Messages helper. The following plan still describes the existing distribution.

## Summary (read this first)

**DeskSignal** triages Gmail + Android SMS/RCS, copies OTPs, proposes calendar events, surfaces important messages, and offers a tool-calling assistant.

**v0:** Windows tray · Gmail · Google Calendar · **SMS/RCS via the official Google Messages web client** · rules + **Jev (TypeSafe cloud default)** · assistant (**OpenAI-compatible cloud default**, local optional).

**Stack:** Tauri 2 + React/TS + Rust core + SQLite + **`desksignal-messages.exe`**. The app talks to the helper with JSON lines over stdin/stdout.

**SMS gate: passed** on December 22, 2026. On Anton's Windows PC and phone, the helper signed in, paired, listed conversations, read a thread, and sent a reply. Pairing survived closing the helper. The earlier libgm sidecar is removed.

**Top risks:** Google can change the Messages page or restrict unofficial use; BYO Gmail OAuth friction; Jev body privacy / OTP redaction.

---

## 1. Product vision

A tray **communications control plane**: filter noise, act on OTPs/appointments/importance, ask an assistant with tools. Not a full mail/SMS client.

One-line: *“Your inbox and texts, filtered and actionable, without opening another browser tab.”*

---

## 2. Personas & key flows (v0)

1. Install from GitHub → tray → Connect Google → choose Gmail and/or Calendar → **sign in to Google Messages in the helper and confirm on the phone** → rules → TypeSafe API key (Jev) + OpenAI-compatible chat endpoint → done.
2. SMS/email OTP → local regex → toast + Copy; redact before Jev.
3. Marketing → rules or Jev → silence.
4. Appointment → Google Calendar propose/create.
5. Important → persistent notify.
6. Hotkey assistant (OpenAI-compatible or local) → tools.

---

## 3. Feature list

### v0

- Windows tray (OS-abstracted core).
- Gmail via the [Google pilot](google-pilot.md) or advanced IMAP / BYO OAuth (+ app-password fallback).
- Google Calendar via `CalendarProvider`.
- **SMS/RCS:** sign in like the official web client; receive texts into rules/Jev/OTP/appointments; send a reply.
- Rules + **Jev** (cloud default) + OpenAI-compatible **chat** (cloud default; Ollama optional).
- GitHub release of the desktop app plus `desksignal-messages.exe`.

### Explicitly not v0

- Android companion APK (document as **fallback design** only).
- Linux/macOS binaries; Outlook; CalDAV (interfaces only).
- Store listings.
- Attachments, reactions, and group management.

### Later / fallback

- Sideloaded companion if the official web client becomes unusable for this.
- Linux tray builds.

---

## 4. Architecture

```
┌─────────────────────────────────────────────────────────┐
│  UI (React/TS) — Google Messages sign-in, assistant, …   │
└───────────────────────────┬─────────────────────────────┘
                            │ Tauri IPC
┌───────────────────────────▼─────────────────────────────┐
│  Rust core                                                │
│  • MailConnector (Gmail IMAP)                             │
│  • SmsBridge  ──────────────────────────────────────────┐ │
│  • CalendarProvider (Google)                              │ │
│  • Rules → Jev hook → extractors → actions                │ │
│  • Chat provider (OpenAI-compatible / Ollama)             │ │
│  • Secrets + SQLite + notifications port                  │ │
└───────────────────────────────────────────────────────────┼─┘
                                                            │
                         JSON lines on stdin/stdout          │
                                                            ▼
┌─────────────────────────────────────────────────────────────┐
│  desksignal-messages.exe                                     │
│  • WebView2 window with its own browser profile              │
│  • Official messages.google.com client                       │
│  • Emits: state, message                                     │
│  • Accepts: list, read, send, show, sign out                 │
└─────────────────────────────────────────────────────────────┘
```

**Process model**

- Tauri/Rust **owns lifecycle**: start the helper with `--stdio`, restart it if it exits, and let it stop when stdin closes.
- There is no local port and no auth token. The pipe is private to the parent process.
- Rust `SmsBridge` hides the helper so a future companion fallback can implement the same trait.
- Sign-in happens in the helper window. The user confirms on the phone, same as the website.
- The Google session stays in `%LOCALAPPDATA%\DeskSignal\MessagesProfile`.

The Rust core sends redacted message state directly to `https://api.typesafe.ai/v1/systemone`. Jev answers a choice question about the action and a yes/no question about noise. DeskSignal applies local probability thresholds. Chat uses a separately configured OpenAI-compatible endpoint and key.

---

## 5. Tech stack

| Layer | Choice |
|-------|--------|
| Shell / UI | Tauri 2 + React/TS |
| Core | Rust + SQLite + keyring/notification ports |
| Jev | Rust → TypeSafe System One API (cloud default) |
| Chat | OpenAI-compatible HTTP; **default cloud**; Ollama optional |
| **SMS** | **`sms-web-helper`**: WebView2 host around the official Google Messages web client |

### Licensing

The repository is under the **MIT License**. AGPL-3.0 was used only while the plan depended on libgm. The current tree does not link libgm and does not copy that code.

---

## 6. Email

See [Google pilot](google-pilot.md) for current onboarding and verification. IMAP with custom credentials remains available.

---

## 7. SMS — official Google Messages web client

### Goal

Behave like [Google Messages for web](https://messages.google.com/web/conversations): sign in, pair the phone, receive and send the SMS/RCS the web client would see, and stay signed in across restarts.

### Implementation

1. **Gate, passed:** `sms-web-helper` signed in, paired, listed, read, and sent on Anton's phone. See [`s0-sms-spike-report.md`](s0-sms-spike-report.md).
2. **v0 build:** the desktop app starts the helper and uses its JSON interface. Details are in [`../sms-web-helper/README.md`](../sms-web-helper/README.md).
3. **Companion APK:** not built in v0. Keep a short break-glass note if Google makes the web client unusable.

QR pairing is no longer offered. The live site uses Google sign-in.

### Resilience

| Concern | Plan |
|---------|------|
| **Signed out / revoked** | Helper reports `signed_out`. UI asks the user to sign in again. `sign_out` clears the helper profile |
| **Phone offline** | Helper reports `phone_offline`. Tray shows SMS offline |
| **Paused or taken over** | `paused` or `in_use_elsewhere`. A pause is reloaded at most once every 10 minutes; otherwise the user opens the helper window |
| **Page changes** | Selectors live in one script. An unrecognized page reports `layout_changed` instead of silently missing messages |
| **Send** | Never retry automatically. `unknown` means the message may have left; check the conversation first |
| **Phone sleep / network** | Same as the official web client. The phone must stay online with Messages |

### Account-risk mitigations

- **In-app / README warning:** this drives the official web client from another program. Google offers no API for that. Personal use.
- Sends stay user-initiated. No bulk sending.
- Easy sign-out, plus instructions to remove the session on the phone and in the Google Account.
- Non-commercial GitHub distribution only.

### Companion fallback (docs only in v0)

If the official web client becomes unusable: a sideloaded Notification Listener / `READ_SMS` app implementing the same `SmsBridge` events. Not scheduled unless this path breaks.

---

## 8. Filtering (rules → Jev → extract)

Unchanged pipeline. **Jev default = TypeSafe cloud**; optional local classifier later behind the same interface. Chat/extraction **default = OpenAI-compatible cloud**; Ollama optional. OTP redaction before any cloud call.

---

## 9. Calendar

`CalendarProvider` + Google Calendar v0; local reminder store; CalDAV/ICS later.

---

## 10. Assistant

OpenAI-compatible streaming chat (base URL + key); tools over mail/SMS/calendar/rules. Local OpenAI-compatible endpoint (Ollama) selectable in settings.

---

## 11. Security & privacy

- Helper traffic stays on stdin/stdout of the parent process.
- The helper browser profile is a signed-in Google session. Navigation is limited to Google sign-in and Messages pages. Message text is not logged.
- The OS keyring stores Gmail credentials and the TypeSafe and chat API keys.
- Redact detected OTPs before classification. Data retention depends on the [TypeSafe plan](https://typesafe.ai/pricing).

---

## 12. Risks

1. **Unofficial use of the Messages web client** — Google could restrict it or act against the account.
2. **Page breakage** — Google changes the web client; the helper reports `layout_changed` and the script has to be updated.
3. **One active web session** — opening Messages in another browser takes the session from the helper.
4. **BYO Gmail OAuth** setup friction.
5. **Jev/chat cloud privacy** + redaction bugs.

---

## 13. Remaining open questions (defaults)

1. **SMS soak** — day-long run, including PC sleep and phone offline. Postponed until the first prototype is ready.
2. **Jev offline behavior** — rules-only + queue for Jev when TypeSafe is down.
3. **Chat model id default** — user-configurable; suggest a cheap OpenAI-compatible model in docs.

SMS send is no longer open: the phone test sent a reply, so v0 includes send.

---

## 14. Phased milestones (v0)

| Phase | Outcome |
|-------|---------|
| **S0 — SMS gate** | **Done.** Official web client helper: sign-in, pair, list, read, send, session restore on Anton's phone |
| **M1 — Skeleton** | Tauri tray, SQLite, ports, settings; start the helper and read its status |
| **M2 — SMS in the app** | Sign-in, receive into the bus, list, read, send, sign out, tray state |
| **M3 — Gmail** | MailConnector + BYO OAuth + rules + OTP |
| **M4 — Google Calendar** | CalendarProvider + reminders |
| **M5 — Jev** | Cloud Jev default; redaction; cache; thresholds |
| **M6 — Assistant** | OpenAI-compatible default + Ollama option; tools |
| **M7 — Polish** | GitHub release (app + helper), license notices, sign-in docs, account-risk blurb |

**Critical path:** **S0 (done) → M1 → M2 → (M3 ∥ M4) → M5 → M6 → M7.**

---

## 15. v0 cut

**Ship when:** Windows DeskSignal signs in to Google Messages like the website, receives SMS into rules/Jev/OTP flows, can send a reply, connects Gmail + Google Calendar, the assistant works via an OpenAI-compatible endpoint, and the app plus helper are released on GitHub.

Plan: [`desktop-assistant.plan.md`](desktop-assistant.plan.md).

### Sources

- [TypeSafe quick start](https://docs.typesafe.ai/introduction/quickstart), [System One API](https://api.typesafe.ai/docs)
- [Google Messages for web](https://messages.google.com/web/conversations)
- [`sms-web-helper/README.md`](../sms-web-helper/README.md)
