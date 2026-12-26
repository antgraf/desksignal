# DeskSignal project review

**All eight original P1 findings have implementations and regression tests.** The next step
is verification on a Windows test machine using the [SMS](../m2-windows-test.md) and
[Calendar](../m4-windows-test.md) guides. The original evidence below is retained for regression work.

The review covers the [main snapshot](https://github.com/antgraf/desksignal/tree/7dfaeaa5732789442db62325c6cf5e02d2b0c567) and a separate review of [Gmail PR #8](https://github.com/antgraf/desksignal/pull/8) at [f79b9c2](https://github.com/antgraf/desksignal/tree/f79b9c289d973a12635001095d4c4cc911497167). The 30 findings on main include **8 high priority**, 20 medium and 2 low. Gmail findings apply only to that branch. Planned Jev and assistant features have no implementation on this baseline. See the [milestone plan](../desktop-assistant.plan.md) for their scope.

## Work queue

| Record set | First work | Other coverage |
| --- | --- | --- |
| [Desktop](desktop.md) | APP-1 binds drafts to the loaded recipient | Sign-out history, toast previews, blocking commands, local times, narrow windows |
| [Messages helper](messages.md) | MSG-2 and MSG-3 verify the destination through dispatch | Ambiguous clicks, late notifications, .NET client shutdown |
| [Rust core](core.md) | CORE-1 preserves uncertain sends and CORE-2 prevents silent loss of incoming events | Process supervision, settings, deduplication, status ordering, schema upgrades |
| [Calendar](calendar.md) | CAL-2 keeps accounts separate and CAL-1 prevents duplicate creation after partial success | Reminder display, delivery failures, desktop responsiveness, browser callbacks |
| [Windows delivery](release.md) | REL-1 and REL-2 make helper packaging and discovery predictable | Concurrent instances, automated checks, phone soak |
| [Gmail review and resolution](gmail.md) | Run the live M3 Windows checks | Account isolation, inbox synchronization, authentication and rules |

### Regression checks for the P1 fixes

[PR #11](https://github.com/antgraf/desksignal/pull/11) covers APP-1, MSG-1 through MSG-3,
CORE-1 and CORE-2, and CAL-1 and CAL-2. Windows verification of the
[implementation](https://github.com/antgraf/desksignal/commit/03278885495862c5e4265681fbe49d8e6adb029c)
passed 50 Rust workspace tests, 10 desktop UI tests, 24 Chrome bridge tests and
20 .NET tests. The Rust debug workspace, UI and .NET solution built successfully.
The sample also refused a cached recipient after sign-out with the fake helper.
Live WebView2 and phone delivery, Google sign-in, Credential Manager, notification
delivery and packaged installation still need manual verification.

Run these from the repo root with Chrome, Node, .NET 10 and Rust on Windows. Use
`CHROME_PATH` if Chrome is installed outside its usual location. The tests use synthetic data.

| Command | What it verifies |
| --- | --- |
| `npm ci --prefix ui` then `npm test --prefix ui` | APP-1 thread loading, sign-out and delayed reads, CORE-2 warnings, CAL-1 reminder recovery and CAL-2 failed reconnect notice |
| `npm ci --prefix sms-web-helper/page` then `npm test --prefix sms-web-helper/page` | MSG-1 lost acknowledgement, MSG-2 thread switches and MSG-3 recipient checks |
| `dotnet test sms-web-helper/DeskSignal.Messages.slnx` | MSG-3 contact confirmation round trip and existing helper contracts |
| `cargo test --workspace --locked` | CORE-1 uncertain send outcomes, CORE-2 startup and storage errors, CAL-1 partial writes and CAL-2 account changes |

The [helper contract](../../sms-web-helper/README.md) changed for account paths and number-based sends.
Deploy the client and helper together. Avoid automatic resends. Local Calendar reminder
recovery and SMS failure counts last only for the current run.

The 20 P2 and two P3 records remain open. REL-4 can now build on the desktop tests.
Check MSG-4 before changing event identity in CORE-5. Coordinate schema changes in
CORE-7, CORE-5 and APP-2 before assigning migration versions.

### Taking a record

P1 means high impact such as a wrong recipient, wrong account, duplicate external action or silent loss. P2 means a material reliability, privacy or verification gap. P3 covers lower urgency compatibility and usability issues. Priorities and changes are recommendations. Privacy choices and release scope still need product decisions.

Use the ID to track a fix. Recheck the named function on the latest applicable branch, reproduce with synthetic data, add a regression test, then implement the smallest change that meets the acceptance criteria. Follow [AGENTS.md](../../AGENTS.md). When resolved, link the fixing PR, tested commit and results beside the record. Keep any outstanding manual checks visible.

## Verification at the reviewed main snapshot

| Check from repository root | Result |
| --- | --- |
| `npm ci --prefix ui` then `npm run build --prefix ui` | Passed TypeScript and Vite with Node 24 |
| `npm ci --prefix sms-web-helper/page` then `npm test --prefix sms-web-helper/page` | 15/15 passed with Chrome and the intercepted page |
| `dotnet test sms-web-helper/DeskSignal.Messages.slnx` | 20/20 passed with .NET 10 |
| `dotnet build sms-web-helper/DeskSignal.Messages.slnx --no-restore` after restore | All five projects built, zero warnings or errors |
| Targeted probes | APP-1, APP-5 and APP-6 reproduced in Chrome. Isolated bridge probes support MSG-1, MSG-3 and MSG-4. In-memory SQLite checks support CORE-4, CORE-5 and CAL-4 |
| `cargo test -p desksignal-core` and Tauri build | Unrun. Cargo unavailable on the review machine |
| Live Windows integration, package installation, Google accounts, phone and sleep recovery | Unrun. See [M1](../m1-windows-test.md), [M2](../m2-windows-test.md), [M4](../m4-windows-test.md) and REL-5 |

The probes were one-off checks. The records describe how to turn them into regression tests. Other findings follow from source inspection. Passing fixture tests establish behavior only for the cases they exercise. The review did not audit third-party dependency internals or exercise live services.
