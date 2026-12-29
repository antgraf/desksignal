# DeskSignal plugins

## Install or remove Google Messages

Download the Windows host and, if wanted, the separate `DeskSignal-google.messages-<version>-win-x64.zip` from a trusted publisher. Check both hashes against the publisher's values. Plugins execute as your Windows user and can access local files. Keep the app and its plugins in a local directory writable only by trusted users. Run as a standard user. Elevated launches skip plugins.

1. Quit DeskSignal from the tray. Extract the host zip. Remove any previous loose `desksignal-messages.exe`. Saved paths and environment overrides are ignored.
2. Extract the plugin zip into the folder containing `DeskSignal.exe`. Verify `plugins/google.messages/plugin.json` and `plugins/google.messages/desksignal-messages.exe` exist below that folder.
3. Restart. In **Live controls → Connections** choose **Open Google Messages**. Pair as directed, then list and open a conversation. The initial workspace is a synthetic preview. If a package is invalid, replace the whole plugin folder while the app is closed. Do the same to roll back.
4. To disconnect, sign out while ready and unpair on the phone. To remove the plugin, quit and remove its folder. Removing files alone keeps the browser profile and phone pairing.

History, rules and AI sharing are specific to a single ready session. Restarting, reconnecting or switching accounts hides older local rows, including legacy data. **Delete local plugin data** removes retained messages and rules for all providers, including legacy rows and queued text classifications. It also clears the shared classifier cache because older hashes carry no source label. Mail, Calendar, accounts and browser profiles remain. Open threads may mark messages read. Always check the thread before trying again after an uncertain send.

Chat and filtering each require a separate opt-in. Chat can read recent received messages, including earlier messages in the current session. Select a thread before asking for a reply proposal. Confirm the displayed recipient and text. Filtering applies to new messages. Sensitive content may survive redaction. Settings saves, imports, key changes and reset turn sharing off. Previously submitted data cannot be recalled.

## Build and test on Windows

Run from the repository root after normal host setup. The optional steps require .NET 10 and the page tests need Chrome.

```powershell
.\build.bat
.\scripts\package-windows.ps1 -HostDir target\x86_64-pc-windows-msvc\release
.\scripts\windows.ps1 plugin-setup
.\scripts\windows.ps1 plugin-build
.\scripts\windows.ps1 plugin-test
```

Both archives go to `dist`. To test locally, extract the plugin archive into the host release directory before running the app. The standalone [helper](../../sms-web-helper/README.md) still accepts `--stdio`. Close it before launching the installed plugin. [ADR 0001](../adr/0001-optional-integrations.md) explains the architecture.

## Implementation notes

The Rust [registry](../../crates/desksignal-core/src/plugins/mod.rs) owns discovery, transport and handles. [Desktop commands](../../src-tauri/src/plugins.rs) join that authority to storage and sharing. The [adapter](../../sms-web-helper/src/Helper/PluginSession.cs) negotiates before WebView2 starts. The design and matrix below remain release targets. Current differences include generic notification text, plugin-owned window tray controls, conservative grant reset on every preferences save, and per-row classification results and retry grants in `plugin_messages` instead of a separate text cache. The host retries authorized misses on incoming work or an idle interval. Unusable grants cannot be replayed and pending flags clear on database open. The host has no plugin directory watcher. Real-device pairing, offline recovery and overnight tests remain manual.

## What users get

* Launch the base Windows zip alone. Today, mail, Calendar, filtering, reminders and chat work. There is no Texts tab, empty text feed, pairing prompt, helper warning or SMS assistant tool.
* With DeskSignal closed, install the separate Messages zip under the app's `plugins` directory. Restart, open Connections, pair the phone and reply. No Gmail authorization changes. Removing the directory while closed reverses the feature change. Unpair before removal if the phone should forget this computer.
* A compatible older or newer plugin works. A provider that supports reading but cannot safely reply shows the inbox without a composer. A damaged plugin has one actionable entry in Settings → Connections. All other sources remain usable.

## Read in order

| Document | Authority |
| --- | --- |
| [Protocol](protocol.md) | Installation layout, lifecycle, version selection, operation semantics and extension rules |
| [Manifest](manifest.schema.json) and [frames](frames.schema.json) | Bundled JSON Schema 2020-12 structural contracts. [Examples](examples/) include a second provider and a full transcript. Semantic rules in the protocol also apply. |
| [Host and adapter](integration.md) | Component boundaries, migration, security, storage, UI and releases |
| [Acceptance matrix](acceptance.md) | Automated checks, compatibility cases, negative paths, manual Windows test and done criteria |

## Design and verification sequence

Each row can be a separate PR. Keep the existing app working until cutover. Use fakes in automated tests. Never dual-run two helpers against one browser profile.

| Slice | Deliverable and exit test |
| --- | --- |
| 1. Contract | Embed these two schemas locally in the Rust build. Add shared fixture tests in Rust and .NET, range selection and a synthetic second provider. Pass C1–C7 and F1–F3 in the matrix. |
| 2. Host | Add discovery, package checks, process supervision, typed registry and simulated providers behind test entry points. Pass L1–L5. No production helper change. |
| 3. Messages | Add negotiated process mode and account/session tagging at the event source. Preserve standalone clients. Test thread binding, status and one-attempt sends, including S1–S4. |
| 4. Cutover | Switch startup, DB, assistant, filtering, tray, preview and live UI together. Change developer builds and packaging in this slice so a default build runs alone. Pass D1–D5 and U1–U4. |
| 5. Release | Run the clean Windows matrix and both archive tests. Update README, [UX](../ux/README.md), [plan](../concept-and-plan.md), Google release checklist and Windows guides to describe the shipped behavior. Publish separately only with authorization. |

## How to add another integration

The [read-only example](examples/team-chat.json) uses the same host view and transport with a different provider ID. Implement the handshake, status, listing and thread reads. Return provider-local IDs. No .NET, WebView2 or Google-specific fields are required. Use the host test harness to prove that sending cannot be invoked. New domains such as calendars need a reviewed capability family, typed host adapter and tests before their features appear. A host that knows only messaging must leave those unknown features inert.

No plugin marketplace, online discovery, hot loading, automatic updates, credential exchange, model-selected installation, arbitrary Tauri calls, simultaneous accounts within one process or new number dialing in v1. Multiple independent plugin IDs can be active at once.
