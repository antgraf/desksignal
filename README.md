# DeskSignal

Desktop **communications control plane** for Gmail and Android SMS (Google Messages web protocol): triage noise, copy OTPs, propose calendar events, surface important messages, and talk to a tool-calling assistant.

**v0 target:** Windows tray · Gmail · Google Calendar · Messages-web SMS (QR / emoji pair) · rules + Jev (TypeSafe cloud default) · OpenAI-compatible chat (cloud default; local optional).

**Stack:** Tauri 2 + React/TS + Rust core + SQLite + TS Jev helper + **Go SMS sidecar** (libgm-based, AGPL-3.0). Sidecar ↔ core over localhost RPC.

## Status

Critical path starts with an **SMS de-risking spike** (pairing + receive on a real phone) before the rest of the desktop app.

See:

- [`docs/concept-and-plan.md`](docs/concept-and-plan.md) — product concept and phased plan
- [`docs/desktop-assistant.plan.md`](docs/desktop-assistant.plan.md) — implementation plan
- [`docs/s0-sms-spike-report.md`](docs/s0-sms-spike-report.md) — S0 spike report
- [`sms-web-helper/`](sms-web-helper/) — POC: SMS/RCS through the official Google Messages web client (WebView2, no libgm)
- [`sidecar-spike/`](sidecar-spike/) — Go Messages-web SMS spike source

## License

AGPL-3.0 (required while shipping/linking libgm). See [`LICENSE`](LICENSE) and [`sidecar-spike/NOTICE`](sidecar-spike/NOTICE).
