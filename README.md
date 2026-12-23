# DeskSignal

Desktop **communications control plane** for Gmail and Android SMS/RCS: triage noise, copy OTPs, propose calendar events, surface important messages, and talk to a tool-calling assistant.

**v0 target:** Windows tray · Gmail · Google Calendar · SMS/RCS through the official Google Messages web client · rules + Jev (TypeSafe cloud default) · OpenAI-compatible chat (cloud default; local optional).

**Stack:** Tauri 2 + React/TS + Rust core + SQLite + TS Jev helper + **`desksignal-messages.exe`**, a WebView2 helper that runs messages.google.com. The desktop app talks to the helper with JSON lines over stdin/stdout.

## Status

The SMS path is chosen. On a Windows PC with a paired phone, the helper signed in, listed conversations, read a thread, and sent a reply. The earlier libgm sidecar spike is removed.

Still open for SMS: a day-long run, including PC sleep and the phone going offline. The desktop app itself is not built yet.

See:

- [`docs/concept-and-plan.md`](docs/concept-and-plan.md) — product concept and phased plan
- [`docs/desktop-assistant.plan.md`](docs/desktop-assistant.plan.md) — implementation plan
- [`docs/s0-sms-spike-report.md`](docs/s0-sms-spike-report.md) — SMS gate result
- [`sms-web-helper/`](sms-web-helper/) — the Messages helper, its JSON interface, and how to try it

## License

The repository is under AGPL-3.0. See [`LICENSE`](LICENSE). That license was adopted when the plan depended on libgm. The helper does not use libgm. Whether to keep AGPL is still open.
