# DeskSignal

Desktop **communications control plane** for Gmail and Android SMS/RCS: triage noise, copy OTPs, propose calendar events, surface important messages, and talk to a tool-calling assistant.

**v0 target:** Windows tray · Gmail · Google Calendar · SMS/RCS through the official Google Messages web client · rules + Jev (TypeSafe cloud default) · OpenAI-compatible chat (cloud default; local optional).

**Stack:** Tauri 2 + React/TS + Rust core + SQLite + optional **`desksignal-messages.exe`**, a WebView2 plugin that runs messages.google.com. The desktop app talks to the helper with JSON lines over stdin/stdout.

## Status

DeskSignal works without text messaging. To add it, [install the separate Google Messages plugin](docs/plugins/README.md). With the plugin ready you can read conversations, reply, manage sender rules and copy codes. Pairing and sign-out are available in Connections. The earlier standalone helper passed a paired-phone trial. The new plugin still needs the [Windows device checks](docs/m2-windows-test.md).

The desktop app can also connect Google Calendar, create an event on the primary calendar, and raise a local reminder notification. Calendar tokens stay in the OS secret store.

Local builds include the [Google pilot](docs/google-pilot.md) Desktop OAuth client ID by default. In **Connections → Connect Google**, save the matching client secret once on this PC, then connect Gmail and Calendar together or separately. Windows Credential Manager stores the secret and tokens outside settings backups. Gmail uses the read-only API with local rules and code detection by default. Enable mail sharing during sign-in to use AI filtering and assistant mail tools. The [public release zip](docs/install.md#google-sign-in) uses advanced setup with custom OAuth or a Gmail IMAP app password. Message bodies are not logged.

With sharing enabled, DeskSignal can send unmatched Gmail and SMS directly to [TypeSafe Jev](https://docs.typesafe.ai/introduction/quickstart). It redacts detected codes and secrets first. [Save a TypeSafe API key](docs/install.md#jev-filtering) in the OS secret store to enable cloud classification. When Jev is unavailable, rules still apply and eligible messages wait for retry.

The assistant window chats through an OpenAI-compatible endpoint. The user sets the base URL, model id, and API key. Ollama is optional. Tools list mail, SMS, and calendar events, surface a one-time code locally, and propose a calendar event or SMS reply. Create and send wait for confirmation. Codes are redacted before chat context is sent to the model. The chat key stays in the OS secret store.

The Windows host includes the [install guide](docs/install.md). Google Messages is a separate download. With that plugin installed, the first time you open **Connections**, DeskSignal asks you to acknowledge the account risk of automating Google Messages. This acknowledgment stays in the local database and is excluded from settings backups. Sending a text always requires your confirmation.

The day-long run, including PC sleep and the phone going offline, is postponed until the first prototype is ready.

See:

- [Optional plugin architecture](docs/adr/0001-optional-integrations.md) and [installation and developer guide](docs/plugins/README.md) — separate Messages distribution, version negotiation, schemas and test fixtures
- [Live workspace and feature gaps](docs/ux/live-workspace.md) — connected controls, data coverage and missing provider functionality
- [Desktop UX vision](docs/ux/README.md) — proposed navigation, screen designs, interaction rules and implementation sequence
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

### Use the workspace

Click the tray icon for **Today**. It shows today's loaded messages except
silenced ones. Use **Connections** for sign-in and pairing, **Mail** for inbox
snippets, **Texts** for supported conversations and **Schedule** for events
and reminders. Open **Rules & filtering** to manage sender rules and Jev.
**Ask assistant** opens the separate chat window. Press Ctrl+K to search
loaded items and Alt+Left to return from a reader. Use **Menu** and **Details**
on narrower windows. Hiding and reopening the window preserves the view.

See [what works and what is missing](docs/ux/live-workspace.md) for data limits,
unsupported features and recovery. **Settings → Preview workspace** opens
the separate sample scenario. Its counts, conflicts and suggested replies
are fictional. Copying is simulated and sending is disabled.

### Preferences on Windows

**Save settings** applies general and classifier preferences. **Save chat settings**
in the assistant applies chat preferences. Each window submits only edited fields.
The Rust settings manager validates and merges them, stages a file in the same
directory, then replaces `%LOCALAPPDATA%\DeskSignal\settings.json` after the
Windows changes succeed. Edit the file manually only while DeskSignal is closed.
The manager coordinates windows within one process.

**Settings → General → Theme** defaults to **System**, following Windows as its
app colors change. Choose **Light** or **Dark** for a fixed palette. Changes
preview in the main window. **Save settings** applies them to both windows.
**Discard** cancels all pending general and classifier edits. **Reset settings**
restores System along with the other defaults. Windows contrast themes take
precedence without changing the saved choice.

On first launch without the file, DeskSignal moves the seven legacy preferences
from SQLite and removes those rows only after writing JSON. Runtime data remains
in SQLite. The file contains a version and a `preferences` object with overrides only.
A previous export found at this path is preserved as `settings-backup-*.json`
for explicit import. Its contents are never applied automatically.
Missing values follow the bundled defaults. Invalid fields fall back individually.
Malformed JSON produces a warning and stays untouched until you save or replace
preferences. Recovery keeps Windows startup unchanged and uses local filtering.
An invalid classifier in the local file also falls back to local filtering.
Ordinary saves preserve unknown preference fields for newer versions.
Import and reset replace them.

To add a preference, edit [settings.schema.json](crates/desksignal-core/settings.schema.json)
and rebuild. Use a unique lower camel case `id`, a `label`, a `default` and a
`type` of `bool`, `text` or `choice`. Choices require `options` with unique
`value` strings and display labels. The `assistant` group appears in the assistant
window. All other groups appear under Settings in file order. The build generates
Rust fields and defaults, and React renders the bundled definitions. Add behavior
where the setting is consumed. Keep credentials in dedicated vault controls.

### Settings backups on Windows

**Export settings** saves the last saved preferences to a JSON file you choose.
Choose **Export without secrets** for a preferences-only copy. **Export with secrets**
includes saved chat and TypeSafe API keys **in plain text**. Protect the file
and delete it when finished. Keep credentials out of the chat base URL and other
preference fields. DeskSignal exports all known preferences, including defaults.
It stores keys in Windows Credential Manager. Google account credentials, tokens, Messages sessions, rules
and history are outside the backup.

In **Danger area**, **Import settings** replaces preferences from a trusted file
(up to 1 MiB). Version 1 contains a `settings` object and optional `secrets`
with `chat.api_key` and `typesafe.api_key`. Included keys go to Credential Manager.
DeskSignal skips legacy `gateway.api_key` entries on import and export.
Omitted keys stay unchanged. Other versions are read field by field. Warnings
identify missing or invalid preferences restored to defaults and skipped fields.
Files without any usable fields are rejected. Old helper paths have no effect. A changed chat URL clears the assistant session and requires a replacement
chat key if one is already saved.

**Reset settings** restores defaults, including notifications on, launch at login
off and cloud filtering enabled. It keeps saved keys, accounts, rules and history.

### Windows quick start

On x64 Windows 10 or 11, open a 64-bit terminal at the repo root. Setup needs internet access and WinGet (App Installer from the Microsoft Store) for missing packages. Accept installer elevation prompts. If Windows needs a restart, reboot and run setup again.

| Command | What it does |
| --- | --- |
| `.\setup.bat` | Installs missing tools and restores npm, Cargo and NuGet dependencies. Rerun after changing lockfiles. |
| `.\build.bat` | Builds the release UI and Tauri app. Places `desksignal.exe` in `target\x86_64-pc-windows-msvc\release` without an installer. |
| `.\update_and_build.bat` | Switches to `main`, fast-forwards it from `origin/main`, then calls `build.bat`. If the switch or update fails, the build stops. Source copies without `.git` build directly. |
| `.\test.bat` | Runs the build, then the Rust core and UI tests. |
| `.\run.bat` | Runs the build, then launches DeskSignal in the system tray. In Command Prompt, you can also type `run`. |

Setup checks for Git, Visual C++ build tools and the Windows SDK, stable MSVC Rust via rustup, WebView2 Runtime, Node 24 with npm and Chrome. Other installed SDKs can stay. If Node 24 is unavailable, the scripts use a private copy under `%LOCALAPPDATA%\DeskSignal\tools`. Set `CHROME_PATH` to use a custom Chrome executable. Finish setup before building.

`build.bat`, `test.bat` and `run.bat` stop this checkout's release app and Messages helper in the current Windows session before building. Save drafts first. The build terminates the tray process because closing its window only hides it. Only `run.bat` relaunches it after a successful build.

On repeat builds, Cargo checks Rust dependencies and the scripts reuse unchanged UI outputs. This avoids rewriting the UI files embedded in the app. To force a fresh UI build, remove `target\UI.inputs`.

### Manual build

```bash
cargo test -p desksignal-core
npm install
npm install --prefix ui
npm run build --prefix ui
npx tauri build
```

On Linux, `cargo test -p desksignal-core` covers the database, settings, ports, incoming-message storage, a fake helper that speaks the same JSON lines, Gmail rules plus OTP against a fake IMAP server, calendar create/reminders against a fake Google server, Jev filtering against a fake evaluator, and assistant tools against a fake chat provider. A Windows zip is produced with `scripts/package-win.sh` independently of the plugin. A send that returns `unknown` is not retried. Tests do not call the live TypeSafe API or a live chat model.

## Continuous integration

[GitHub Actions](.github/workflows/ci.yml) runs on pull requests targeting `main` and pushes to `main`.
Linux runs the Rust core tests and both Chrome suites (`ui` and `sms-web-helper/page`).
Windows builds the UI and Tauri app without packaging an installer, builds the Messages solution, and runs its .NET tests.

## License

DeskSignal is under the MIT License. See [`LICENSE`](LICENSE).

The Windows zip also ships [`NOTICE`](NOTICE), [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md), and [`licenses/`](licenses/) for bundled libraries, including the WebView2 SDK, the .NET runtime inside `desksignal-messages.exe`, SQLite, and the Rust and UI libraries linked into `DeskSignal.exe`.
