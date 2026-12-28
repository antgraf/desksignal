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

The day-long run, including PC sleep and the phone going offline, is postponed until the first prototype is ready.

See:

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

## Desktop app

The core is the `desksignal-core` crate. It owns SQLite, settings, and the ports for tray, autostart, notifications, and secrets. `src-tauri` is the Windows tray shell.

### Windows quick start

On x64 Windows 10 or 11, open a 64-bit terminal at the repo root. Setup needs internet access and WinGet (App Installer from the Microsoft Store) for missing packages. Accept installer elevation prompts. If Windows needs a restart, reboot and run setup again.

| Command | What it does |
| --- | --- |
| `.\setup.bat` | Installs missing tools and restores npm, Cargo and NuGet dependencies. Rerun after changing lockfiles. |
| `.\build.bat` | Builds the release UI, Tauri app and Messages solution. Places `desksignal.exe` and the self-contained `desksignal-messages.exe` in `target\x86_64-pc-windows-msvc\release` without an installer. |
| `.\test.bat` | Runs the build, then the Rust core, .NET, UI and Messages page tests. |
| `.\run.bat` | Runs the build, then launches DeskSignal in the system tray. In Command Prompt, you can also type `run`. |

Setup checks for Git, Visual C++ build tools and the Windows SDK, stable MSVC Rust via rustup, .NET 10 SDK, WebView2 Runtime, Node 24 with npm and Chrome. Other installed SDKs can stay. If Node 24 is unavailable, the scripts use a private copy under `%LOCALAPPDATA%\DeskSignal\tools`. Set `CHROME_PATH` to use a custom Chrome executable. Finish setup before building.

`build.bat`, `test.bat` and `run.bat` stop this checkout's release app and Messages helper in the current Windows session before building. Save drafts first. The build terminates the tray process because closing its window only hides it. Only `run.bat` relaunches it after a successful build.

On repeat builds, Cargo checks Rust dependencies and the scripts reuse unchanged UI and Messages outputs. This avoids rewriting the UI files embedded in the app. To force a fresh UI or helper build, remove `target\UI.inputs` or `target\Messages.inputs`, respectively.

### Manual build

```bash
cargo test -p desksignal-core
npm install
npm install --prefix ui
npm run build --prefix ui
npx tauri build
```

On Linux, `cargo test -p desksignal-core` covers the database, settings, ports, incoming-message storage, a fake helper that speaks the same JSON lines, Gmail rules plus OTP against a fake IMAP server, calendar create/reminders against a fake Google server, Jev filtering against a fake evaluator, and assistant tools against a fake chat provider. A Windows zip is produced with `scripts/package-m6-win.sh` after the Messages helper has been published. A send that returns `unknown` is not retried. Tests do not call the live Gateway or a live chat model.

## Continuous integration

[GitHub Actions](.github/workflows/ci.yml) runs on pull requests targeting `main` and pushes to `main`.
Linux runs the Rust core tests and both Chrome suites (`ui` and `sms-web-helper/page`).
Windows builds the UI and Tauri app without packaging an installer, builds the Messages solution, and runs its .NET tests.

## License

MIT. See [`LICENSE`](LICENSE).
