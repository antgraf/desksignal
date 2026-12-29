# Contract and release acceptance

This is the release matrix. Automated coverage includes real pipes with two synthetic providers, browser fixtures, storage isolation and .NET handshake tests. Passing CI alone does not establish every lifecycle and real-phone case. From the repository root on PowerShell 7.5+ run:

```powershell
pwsh -NoProfile -File docs/plugins/check-examples.ps1
```

The script checks both manifests, every [transcript](examples/session.jsonl) envelope, operation payloads and representative negative mutations with Test-Json. Its expected output is `40 structural checks passed.` It does not implement negotiation, ordering, identity or platform security checks. Port the cases below into normal CI as part of implementation. Reference the [selection algorithm](protocol.md#2-compatibility-is-negotiated-by-feature) and [authority rules](integration.md#lifecycle-and-authority).

## Test harness

Build on `crates/desksignal-core/src/bin/fake_messages_helper.rs` and `tests/helper_status.rs` in that crate. Make a scripted fake plugin with strict stdin assertions, deterministic clock, controlled replies, events, delays and exits. Collect method counts and sanitized states in memory. Never record live payloads. Use a temporary root, synthetic accounts, SQLite, fake model and notifier. In `ui/test/desktop.test.js` vary Tauri snapshots and capture calls. Exercise the real host supervisor and real JSON pipes separately from pure tests. Reuse the same fixture files from .NET and Rust tests.

### C · Selection

Default host supports wire and the four known features at 1.0. Mutate the Google example independently in each row unless stated otherwise.

| ID | Given | Required result |
| --- | --- | --- |
| C1 | Both unmodified examples loaded together | Two providers. Wire 1.0 for both. Google enables four features. Team Chat enables reading only. No collision on identical thread IDs. |
| C2 | Set release to `999.4` and add a descriptive field. Echo the new release. | Same selection. Unknown optional metadata and typing feature ignored. |
| C3 | Host wire 1.1–1.4 and 2.0, peer 1.0–1.2 and 2.1 | 1.2. Lower peer 2.x minimum to 0 and select 2.0 instead. |
| C4 | Only wire 2.0, or only 1.1–1.3 | No process. Incompatible wire. Changing only reply to 2.0 hides reply and keeps read. |
| C5 | Mark unknown typing required or make an unsupported reply required | Reject before spawn. Never silently treat required as optional. |
| C6 | Remove read, leave receive and optional reply | Receive only plus connection controls. Reply removed by dependency. Also remove receive and reject for no usable feature. |
| C7 | Repeat major, invert range, omit required flag, use format 2, duplicate key, case-colliding directory or invalid entry path | Reject affected packages before execution. Healthy providers unaffected. |

### F · Wire contract

| ID | Scenario | Required result |
| --- | --- | --- |
| F1 | Replay session with reads fragmented across bytes, CRLF, coalesced lines, optional fields and an unknown event after hello | Same selection, one incoming item, correct order and receipt. Offline state revokes content. |
| F2 | Wrong release, changed capability in hello reply, pre-hello content, mismatched reply ID, invalid UTF-8, oversized unterminated line, wrong type or result plus error | No unauthorized side effect. Close malformed generation. Late replies to completed calls are ignored. No fallback to old helper mode. |
| F3 | Interleave operations and events, reverse two replies, emit a fresh state before an older status reply, send unknown state or fatal code | Correlate by generation and ID. Drop stale status. Unknown state is unavailable, fatal ends the generation. |

### L · Installation and lifecycle

| ID | Scenario | Required result |
| --- | --- | --- |
| L1 | No root, empty root, stale override and executable in working directory | Zero launches, retries or missing-helper diagnostics, including after sleeping and waking. |
| L2 | Child symlink, junction, path traversal, missing file or invalid JSON alongside a healthy package | No launch of invalid target. One diagnostic each. No global warning or fallback. |
| L3 | Crash repeatedly or fail to answer hello | Bounded attempts and delay schedule. No duplicate processes. Manual retry validates again. |
| L4 | Stop during backoff, hello, read or send | No restart. EOF then bounded termination. No leaked profile lock. Unconfirmed sends resolve once as unknown. |
| L5 | Signed out → pairing → ready → offline → ready with new session | Pairing reachable. Inbox and tools appear only when authorized. Old handles remain invalid. Reusing the retired session fails. A stale control handle cannot sign out a replacement account. Switch after dispatch and verify the child refuses before clearing the profile. A delayed ready event during sign-out cannot restore access. |

### S · Messages adapter

| ID | Scenario | Required result |
| --- | --- | --- |
| S1 | Existing standalone .NET client and `--stdio` tests plus negotiated mode | Standalone stays compatible. Negotiated mode does not open the browser before hello. |
| S2 | Switch account, thread or page during read and just before dispatch, then reuse the same slot | No stale read displayed, recipient substitution or send to replacement. Drop late document callbacks. |
| S3 | Simulate an unsent refusal, timeout after write, partial write, malformed receipt, new send status and crash after click | Refusal is unsent. Others are unknown. One attempt at most. Reconfirming a consumed proposal or restarting never resends. |
| S4 | Existing page draft, two matching deliveries from notification and list, two distinct equal messages | Preserve draft. Deduplicate matching observations. Distinct events persist separately. Unbound events never get assigned to the latest account. |

### D · Storage, permissions and assistant

| ID | Scenario | Required result |
| --- | --- | --- |
| D1 | Upgrade an old DB with SMS, rules and queued classifier misses twice | No data loss, duplicates or inferred owners. Hidden rows never appear in history, rule lists, counts, OTP, model requests or retry processing. Gmail retries still run. |
| D2 | Same sender, thread and event ID on two providers | Scoped deduplication, rules and cache. A change to one cannot affect the other. |
| D3 | Directly invoke disabled commands, hidden model aliases or an old proposal after disconnect | Local rejection even if UI or model bypasses feature discovery. No provider write. Gmail-only OTP remains functional. |
| D4 | Withdraw sharing or lose authority mid-turn, during triage or queued retry | No further disclosure, notification, confirmation or cross-account history. Confirm with fake model requests and notification counts. No deadlock. With the same connection, import a new model endpoint and then restore the original. Neither may receive queued data or chat context without fresh consent. |
| D5 | Remove plugin and delete retained data | Local deletion works without running the plugin. No orphaned cache or queue data. Mail, Calendar and settings preserved. |

### U · Windows release gate

1. **U1 — Base only.** Build from a clean checkout without helper outputs or .NET SDK. Inspect the archive allowlist. Start on Windows 10/11 without plugins, including with legacy saved settings. Verify preview, Today counts, navigation, search, keyboard flow, settings, tray, assistant and live controls omit text features. Exercise mail and Calendar using [pilot instructions](../google-pilot.md). No SMS-related request, warning or polling.
2. **U2 — Add.** Close the host, extract the separately built plugin under its root and relaunch. Follow [M2](../m2-windows-test.md) for phone pairing and real read/reply with consenting test recipients. Verify SMS/RCS, local codes, rules, notification privacy, explicit AI opt-in, tray, offline recovery, restart and sign-out. Validate session-scoped history behavior. Document unrun device checks.
3. **U3 — Change.** Test a previous compatible package and a future minor using the fake if no prior release exists. Then try an incompatible package and a corrupted manifest. Confirm the scoped remediation, functioning Gmail and Calendar, and recovery after replacement.
4. **U4 — Remove.** Exit, remove the plugin directory, relaunch without clearing app data. Repeat U1. Verify no old text, code, tool or draft leaks and no assistant SMS confirmation. Reinstall and verify no stale authority returns.

Run `cargo test --locked -p desksignal-core`, `npm test --prefix ui`, `npm test --prefix sms-web-helper/page`, `dotnet test sms-web-helper/DeskSignal.Messages.slnx` and the Windows host build in the appropriate jobs. Include new package checks and record exact tested host and plugin releases, fixture versions, skipped live checks and remaining risks in the PR. Require independent review and owner sign-off per [AGENTS.md](../../AGENTS.md).
