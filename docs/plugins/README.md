# Optional plugin design · implementation handoff

**Proposal, no runtime implementation yet.** Start at [ADR 0001](../adr/0001-optional-integrations.md). The reference baseline is `7660ab2`. Reconcile paths with current `origin/main` and follow [AGENTS.md](../../AGENTS.md) before editing. These documents and fixtures supply the design without chat history or a live account.

## What users get

* Launch the base Windows zip alone. Today, mail, Calendar, filtering, reminders and chat work. There is no Texts tab, empty text feed, pairing prompt, helper warning or SMS assistant tool.
* With DeskSignal closed, install the separate Messages zip under the app's `plugins` directory. Restart, open Texts, pair the phone and reply. No Gmail authorization changes. Removing the directory while closed reverses the feature change. Unpair before removal if the phone should forget this computer.
* A compatible older or newer plugin works. A provider that supports reading but cannot safely reply shows the inbox without a composer. A damaged plugin has one actionable entry in Settings → Connections. All other sources remain usable.

## Read in order

| Document | Authority |
| --- | --- |
| [Protocol](protocol.md) | Installation layout, lifecycle, version selection, operation semantics and extension rules |
| [Manifest](manifest.schema.json) and [frames](frames.schema.json) | Proposed JSON Schema 2020-12 structural contracts. [Examples](examples/) include a second provider and a full transcript. Semantic rules in the protocol also apply. |
| [Host and adapter](integration.md) | Component boundaries, migration, security, storage, UI and releases |
| [Acceptance matrix](acceptance.md) | Automated checks, compatibility cases, negative paths, manual Windows test and done criteria |

When code and these proposed contracts disagree, the baseline describes existing behavior. Implement the target deliberately. Resolve contradictions between prose and fixtures in the same PR before shipping. The [current helper protocol](../../sms-web-helper/README.md) applies only to standalone mode.

## Delivery order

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
