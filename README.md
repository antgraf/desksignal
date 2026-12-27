# DeskSignal

Desktop **communications control plane** for Gmail and Android SMS/RCS: triage noise, copy OTPs, propose calendar events, surface important messages, and talk to a tool-calling assistant.

**v0 target:** Windows tray · Gmail · Google Calendar · SMS/RCS through the official Google Messages web client · rules + Jev (TypeSafe cloud default) · OpenAI-compatible chat (cloud default; local optional).

**Stack:** Tauri 2 + React/TS + Rust core + SQLite + TS Jev helper + **`desksignal-messages.exe`**, a WebView2 helper that runs messages.google.com. The desktop app talks to the helper with JSON lines over stdin/stdout.

## Status

The SMS path is chosen. On a Windows PC with a paired phone, the helper signed in, listed conversations, read a thread, and sent a reply. The earlier libgm sidecar spike is removed.

The desktop app can sign in to Google Messages, store incoming texts, list and read conversations, send a reply, and sign out. The tray shows the helper state.

The desktop app can also connect Google Calendar, create an event on the primary calendar, and raise a local reminder notification. Calendar tokens stay in the OS secret store.

Gmail connects with a bring-your-own Google OAuth client, or an app password. DeskSignal reads mail over IMAP, applies one-click rules, and copies one-time codes. Tokens stay in the OS secret store. Message bodies are not logged.

After one-click rules, unmatched Gmail and SMS can be classified with TypeSafe Jev through Vercel AI Gateway. Codes and secrets are redacted first. The Gateway key stays in the OS secret store. If Jev is unavailable, DeskSignal uses rules only and queues the miss.

The assistant window chats through an OpenAI-compatible endpoint. The user sets the base URL, model id, and API key. Ollama is optional. Tools list mail, SMS, and calendar events, surface a one-time code locally, and propose a calendar event or SMS reply. Create and send wait for confirmation. Codes are redacted before chat context is sent to the model. The chat key stays in the OS secret store.

A friend can install the Windows zip from a GitHub release: `DeskSignal.exe` and `desksignal-messages.exe` together, then follow the install guide for Gmail, Calendar, Messages pairing, the optional Gateway key, and the optional chat key. The first launch asks you to acknowledge that Google Messages web automation carries Terms of Service and account risk. Sends stay user-initiated.

The day-long run, including PC sleep and the phone going offline, is postponed until the first prototype is ready.

See:

- [`docs/install.md`](docs/install.md) — install from GitHub and sign in
- [`docs/v0.1.0-release-notes.md`](docs/v0.1.0-release-notes.md) — 0.1.0 release notes
- [`docs/github-release.md`](docs/github-release.md) — tag and publish steps, for after sign-off
- [Project review and follow-up work](docs/review/README.md) — prioritized findings, evidence, and acceptance tests
- [`docs/concept-and-plan.md`](docs/concept-and-plan.md) — product concept and phased plan
- [`docs/desktop-assistant.plan.md`](docs/desktop-assistant.plan.md) — implementation plan
- [`docs/s0-sms-spike-report.md`](docs/s0-sms-spike-report.md) — SMS gate result
- [`sms-web-helper/`](sms-web-helper/) — the Messages helper, its JSON interface, and how to try it
- [`docs/m1-windows-test.md`](docs/m1-windows-test.md) — how to try the Windows tray skeleton
- [`docs/m2-windows-test.md`](docs/m2-windows-test.md) — how to try SMS in the Windows app
- [`docs/m3-windows-test.md`](docs/m3-windows-test.md) — how to try Gmail, rules, and OTP in the Windows app
- [`docs/m4-windows-test.md`](docs/m4-windows-test.md) — how to try Google Calendar events and local reminders
- [`docs/m5-windows-test.md`](docs/m5-windows-test.md) — how to try Jev filtering for Gmail and SMS
- [`docs/m6-windows-test.md`](docs/m6-windows-test.md) — how to try the assistant window and chat tools
- [`docs/m7-windows-test.md`](docs/m7-windows-test.md) — how to check the friend-install zip and the account-risk warning

## Desktop app

The core is the `desksignal-core` crate. It owns SQLite, settings, and the ports for tray, autostart, notifications, and secrets. `src-tauri` is the Windows tray shell.

```bash
cargo test -p desksignal-core
npm install
npm install --prefix ui
npm run build --prefix ui
npx tauri build
```

On Linux, `cargo test -p desksignal-core` covers the database, settings, ports, incoming-message storage, a fake helper that speaks the same JSON lines, Gmail rules plus OTP against a fake IMAP server, calendar create/reminders against a fake Google server, Jev filtering against a fake evaluator, and assistant tools against a fake chat provider. A Windows zip is produced with `scripts/package-win.sh` after the Messages helper has been published and `scripts/collect-licenses.py` has written the notices. A send that returns `unknown` is not retried. Tests do not call the live Gateway or a live chat model.

## License

DeskSignal is under the MIT License. See [`LICENSE`](LICENSE).

The Windows zip also ships [`NOTICE`](NOTICE), [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md), and [`licenses/`](licenses/) for bundled libraries, including the WebView2 SDK, the .NET runtime inside `desksignal-messages.exe`, SQLite, and the Rust and UI libraries linked into `DeskSignal.exe`.
