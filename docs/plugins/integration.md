# Host and Google Messages implementation

Target behavior for [ADR 0001](../adr/0001-optional-integrations.md). Use [the protocol](protocol.md) for exact fields and errors. Paths start at the repository root. Proposed type and file names below guide implementation. Keep domain behavior outside the transport.

## Ownership and call flow

```text
React / Windows tray / assistant
    → typed Tauri commands and host tools
    → Rust registry (provider, generation, selection, connection, gates)
    → per-provider client → child stdin
child stdout → bounded reader → envelope + operation validation
    → pending request OR ordered provider events
    → scoped storage, rules, notifications and redacted host snapshots
```

Introduce `crates/desksignal-core/src/plugins/`. Export the registry and domain interfaces through `src/lib.rs` in that crate. Keep the Rust core free of Tauri and Windows UI dependencies. Inject discovery root, launcher, clock, generation source and event sink for tests. Use the existing mail and calendar providers unchanged.

| Component | Responsibilities and existing code |
| --- | --- |
| `manifest.rs`, `versions.rs` | Static schema validation, filesystem checks and pure selection. Bundle schemas from this directory at build time with explicit rebuild inputs. Fail tests if Rust or .NET codecs drift from fixtures. |
| `transport.rs` | Extract the private pipe, pending map and reader from [helper.rs](../../crates/desksignal-core/src/sms/helper.rs). Use strict plugin decoders. [protocol.rs](../../crates/desksignal-core/src/sms/protocol.rs) currently substitutes empty fields and accepts unscoped events. Do not use that fallback for v1. |
| `registry.rs` | Own provider records, launch and shutdown, generation, authority checks, restart policy and projection. Replace the global `HelperSupervisor` and unconditional event loop in [Tauri startup](../../src-tauri/src/lib.rs). |
| `messaging.rs` | Translate negotiated operations to typed list, read, reply, receive and connection control. Adapt the existing `SmsBridge` at this boundary. Other hosts or integrations must never need Google account paths. |
| Tauri | Expose a read-only projection in `get_snapshot` and emit `plugins-changed` with a monotonic revision. Both windows request a fresh snapshot on launch, focus and change. Ignore stale revisions and stale async completions, including after navigation. Keep existing domain commands where practical. Never expose a generic plugin invocation command. |

A registry record contains immutable validated package identity and selected versions, plus process generation, state revision, phase, current connection, bounded diagnostic code and a client handle. Generate a fresh random 128-bit generation per launch, including across app restarts. A connection key is `(pluginId, generation, session, accountId)`. A thread adds `conversationId`. No fallback to the first active provider, a slot alone or the most recent thread.

Expose `plugins: [{id, name, release, phase, state?, features, connectionHandle?, issue?}]` and `pluginsRevision`. Map handles to keys only in Rust. Display sanitized names and host-owned issue text. No executable paths, session secrets, raw helper errors or message bodies in metadata. A new handle is required after invalidation. Every content command takes the handle and operation-specific arguments. Show/hide/sign-out and retry use a provider ID with current generation or diagnostic revision. A stale handle fails locally without a provider call.

## Lifecycle and authority

| Phase | Entry and behavior |
| --- | --- |
| Absent | No registry entry. No worker, timer, log warning, tray item, helper path prompt, database read of texts, queue retry or network activity for that source. |
| Invalid / incompatible | Manifest, trust or version failure. No process if detected statically. Settings only, with provider name or safe directory label, cause and reinstall/update action. No retry loop. |
| Starting | Launch once and perform handshake in a worker. Host UI remains responsive. No content until ready. |
| Connected, non-ready | Valid process. Display setup, pairing, offline or unavailable status only for that provider. Enable applicable control operations. Signed out is normal. No reading, sending or event ingestion. |
| Ready | Enable the subset below. Readiness applies to one connection key. |
| Failed | On crash or transport timeout, invalidate immediately. Retry at most twice after 1 and 5 seconds. Reset budget after 60 seconds continuously ready. Explicit fatal, malformed input and negotiation failure stop immediately. Offer Retry for transient faults and reinstall/update for permanent faults. Retry revalidates the package. Never replay user commands. |
| Stopping | Refuse new work, revoke handles, stop retries, resolve pending operations, close stdin, reap. An intentional stop cannot restart. Re-evaluate installation only on the next launch. |

The host derives effective features from validated selection **and** live state. `connection.ui` enables controls when connected, including while signed out. `threads.read` enables browsing. `threads.reply` also requires read and a current verified thread. `inbox.receive` enables history, triage, sender rules, SMS codes and alerts. All except controls require ready. A receive-only plugin exposes an incoming feed without thread controls. A read-only plugin exposes conversations without incoming storage or replies. For multiple providers group under Texts with an explicit provider selector and source labels. Show one navigation item per domain. Never merge thread IDs across providers.

Use one ordered state/event reducer per provider. Capture keys on submission, check again before dispatch, commit, notification, model submission and delivery to the UI. On sign-out intent, loss of ready, changed identity, fatal, restart or exit, atomically revoke the connection first. Cancel queued work, remove handles, clear selections, drafts, pending sends, codes and notifications still under host control. In-flight sends may complete as unknown. Invalidate prior event and read results. New work waits for fresh authority. Do not hold registry or SQLite locks over IPC, backoff, human confirmation, model calls or network I/O. Serialize final state checks with local mutations using a per-provider gate, then DB lock in that order. Never acquire the gate while holding the DB lock.

## Google Messages adapter

Keep [standalone clients](../../sms-web-helper/README.md) on their current interface. In `sms-web-helper/src/Helper/Program.cs` select the plugin path before creating WebView2. Perform hello via `StdioChannel.cs` before initializing the browser. Keep `HelperWindow.cs` in charge of UI, profile and browser events and `RequestBroker.cs` in charge of page calls. Start from the [example manifest](examples/google-messages.json) with actual release metadata, wire 1.0, only the four implemented features at 1.0, and no `vendor.typing`. Require connection control and thread reading.

* Preserve the existing Messages profile location and single-instance guard. Never start standalone and plugin copies together. Sign-out clears the browser profile. Removal alone leaves it and the phone pairing intact. Offer unpair instructions in plugin help.
* In [bridge.js](../../sms-web-helper/page/bridge.js) capture `basePath()` at observation, not later in the host. Include the document epoch, path and event identity in internal messages. Tie page callbacks to the current top-level Messages origin and epoch. Ignore stale documents and frames. Keep existing origin checks, navigation policy and recipient safeguards.
* In plugin mode map the active slot to an opaque `accountId` within the current session. A web path is a reusable slot, never durable proof of identity. Rotate session on navigation replacing the document, sign-out, pairing changes, slot changes, readiness loss or uncertain identity. Invalidate before announcing replacement. Require fresh state and thread selection. If the adapter cannot establish the current context, withhold content and sending.
* Map `status` and state transitions to core state frames, including both identities when ready. Convert stored path plus conversation ID back into the existing `accountPath` and `conversationId` request immediately before a page operation. Verify the page still matches before input and in the response. Never infer the current account for an old request. Preserve read side effects, draft protection and recipient verification. The plugin supports replies to selected threads only. Exclude standalone `to` and confirmation-token flows.
* Normalize list fields to the schema, omit optional nulls, preserve display times. Drop unidentifiable items with a bounded warning. For an incoming notification without a trustworthy thread, wait for the existing list observation or skip with a warning. Assign an event ID once per accepted observation after the existing notification/list duplicate suppression. Reuse it on duplicate forwarding. Do not hash text as identity. Distinct equal messages must survive.
* No Google OAuth access tokens, Gmail content, chat keys or other plugins' data cross these pipes. The helper manages its own web session. Do not embed DeskSignal OAuth in WebView2.

## Data and privacy migration

Implement an idempotent transactional migration in [db.rs](../../crates/desksignal-core/src/db.rs). Keep legacy unscoped `sms_events` and `sms_rules` untouched and inaccessible in plugin mode. Do not guess their owner. Use new tables, with non-null scope columns and bounded input sizes:

| Table | Fields and keys |
| --- | --- |
| `plugin_connections` | `id` integer primary key, unique `(plugin_id, generation, session, account_id)`. Create on ready. An old DB row never authorizes a connection. |
| `plugin_messages` | Integer primary key, `connection_id` foreign key, `event_id`, `conversation_id`, sender, text, source, received time, OTP, action, classified action and filter source. Unique `(connection_id,event_id)`. Index recent rows per connection. |
| `plugin_rules` | Integer primary key, `connection_id` foreign key, normalized sender and action. Unique `(connection_id,sender)`. Validate action with existing rule enum. |
| Classifier queue and cache | Namespace plugin keys by connection and message row. Persist enough scope to authorize retries. Ignore legacy unscoped SMS queue rows and exclude them from pending counts. Keep Gmail and other queue work moving. |

V1 deliberately scopes history and rules to a connection. **On restart, re-pairing or reconnect, previous texts and rules stay on disk but are hidden and inactive.** This is a tradeoff until a provider can prove stable ownership. Explain it in the user guide and rule editor. Never silently attach old data to a reused account path. Add a confirmed local deletion action for retained plugin data, including orphaned generations, queued work, caches and legacy rows. Make it reachable from general data management even after removal without showing a disabled Texts section. Keep unrelated data and the helper browser profile intact.

* In [events.rs](../../crates/desksignal-core/src/events.rs), deduplicate before side effects. Only one committed insert schedules triage and at most one notification. Keep existing bounded storage retries and scoped loss reporting. Reject revoked work. Preserve OTP redaction and notification preferences.
* Scope all paths in `src-tauri/src/filter.rs` and `crates/desksignal-core/src/filter/`, including rule reapplication, cache lookup and `retry_queue` triggered from mail polling. Default new connections to local rules. Use explicit host consent for sending texts to configured AI providers. No consent means no remote evaluation, queueing or assistant content. Consent is scoped to the active key. Recheck it at delivery, not just enqueue. AI consent and local user confirmation to send are independent.
* In Connections show the active provider and a sharing control, off by default. Explain which configured providers may receive message content. Consent lasts only for this connection. Disabling it clears affected queued work, tool results and proposals. Reconnect with sharing off. Local rules, reading and manually replying continue to work.
* Update `chat/tools.rs`, `chat/runtime.rs` and `src-tauri/src/chat.rs`. Filter system prompt, tool declarations **and execution**, including `send_sms` and `copy_otp` aliases. `list_recent_sms` requires receive and consent. `surface_otp` considers only authorized sources and never returns digits to the model. Gmail still works alone. `propose_sms_reply` requires reply, consent and a host-resolved current thread. Use an opaque target handle from the host selection. Do not let the model provide authoritative IDs.
* Bind proposals to the exact key, thread, visible recipient and text. Confirm once in the host and recheck at commit. Never send automatically. On revocation cancel further tool rounds for that key and clear affected history before another model request. Clear the entire assistant session if provenance is unknown, including the visible window. Invalidate immediately even if the chat configuration lock is busy. Already submitted requests cannot be recalled. Do not block the pipe reader on the assistant.

## Product surfaces and packaging

1. Replace unconditional helper startup, tray tooltip, Open Google Messages, history reads and SMS storage warnings in `src-tauri/src/lib.rs`. Build menus from the projection. A provider failure must never replace the general tray status for everyone.
2. Gate `ui/src/App.tsx`, `AssistantView.tsx`, `FilterView.tsx`, `Preview.tsx` and `previewModel.ts` from the same projection. Filter **before** deriving Today counts, navigation, Ctrl+K results, keyboard targets, samples, drafts, rule editors and empty states. Preview stays synthetic and must never invoke providers. On loss, move focus to Today, remove stale details and clear clipboard prompts. Host authorization is mandatory even if a stale webview submits a command.
3. Retire the `helperPath` control in [settings definitions](../../crates/desksignal-core/settings.schema.json). Preserve old JSON as an inert unknown field following settings compatibility rules. Never launch from saved paths, imported settings, `DESKSIGNAL_MESSAGES_HELPER`, a sibling loose exe or working directory. Use injected paths in tests. For users with an old installation, document installing the plugin separately and removing the old binary. Do not auto-copy or launch it.
4. Split `scripts/windows.ps1` and `scripts/setup-windows.ps1`. Default setup/build/run/test must work without .NET or the helper tree. Keep host WebView2 requirements. Provide explicit plugin build/test entry points for .NET 10 and page dependencies. Publish self-contained win-x64 output and the manifest into a clean independent staging directory. Avoid stale copied helpers in incremental outputs. Keep host and plugin caches independent.
5. Replace the mandatory helper check in the active `scripts/package-m6-win.sh` path. Produce allowlisted `DeskSignal-<hostRelease>-win-x64.zip` and `DeskSignal-google.messages-<pluginRelease>-win-x64.zip`. The latter contains `plugins/google.messages/` and required files. Include host runtime DLLs if needed separately from plugin files. Keep historical M1–M5 scripts documented as historical. Add CI jobs in `.github/workflows/ci.yml` for base-only and combined installs, plus standalone helper regressions. Roll back by closing the app and replacing the entire plugin directory with a compatible package. Never mix release files.
