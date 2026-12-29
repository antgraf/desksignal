# ADR 0001 · Optional integrations run as separate processes

**Proposed for approval.** This record describes a target architecture. The current implementation at `7660ab2` still bundles Google Messages. No runtime change is included in this decision.

## Context

A user who wants only Gmail and Calendar should never encounter a broken Messages connection or a prompt to install one. A user who adds Messages should get the same read, reply, pairing, rule and code features. Future integrations may provide only a subset, ship on another schedule or use another language.

Today [the helper](../../sms-web-helper/README.md) already exchanges JSON lines with Rust. The host always starts its supervisor, searches multiple paths, retries absence and exposes text features throughout the app. [Packaging](../../scripts/package-m6-win.sh) requires the helper. A helper version string cannot answer whether a particular operation is safe. Old SMS rows can still reach the assistant through the latest-code tool even when the UI hides the inbox.

## Decision

1. Ship a working host and independently installable native process packages. Keep the first two builds in this repository, with separate artifacts and version numbers. Leave Gmail, Calendar, filtering and chat in the host.
2. Discover manifests at startup in one installation root. Installed, trusted, compatible packages run automatically. Missing is normal. A present but broken package gets a scoped diagnostic. Trust comes from the installation procedure, never from self-declared JSON. No downloads, in-process libraries, arbitrary web content or plugin-defined assistant tools.
3. Use a host-owned JSON Schema contract for manifests and transport. Negotiate wire and capability versions independently before activating any operation. A plugin supplies data for known capabilities. DeskSignal owns navigation, settings presentation, data access, notifications, tool definitions and confirmation. A second messaging provider can reuse these unchanged.
4. Bind every resource and action to provider and active connection. Removal or loss of authority cuts off UI, background work and model access together. Retain isolated local history unless explicitly deleted. Never replay an uncertain send.
5. Make Google Messages the first adapter. Preserve its standalone `--stdio` clients by adding a distinct plugin mode. Avoid a silent downgrade to the original protocol. Keep the Google OAuth client and access tokens outside the adapter interface.

## Alternatives considered

| Option | Reason for declining |
| --- | --- |
| Hide the Messages panel when its executable is missing | Leaves the supervisor, tray, old data, tools, packaging and coupling in place. |
| Load a DLL or WebView extension | Ties plugins to host lifetime or ABI and expands the impact of faults. |
| Match releases exactly | Breaks compatible upgrades. It also couples unrelated capabilities. |
| Install arbitrary schemas that generate commands and model tools | A new schema cannot teach an old host consent, retry or data handling semantics. New behaviors require reviewed host support. |
| Create a second repository now | Adds release coordination while the contract is changing. Independent archives and compatibility tests provide the required separation first. |

## Consequences and boundaries

The host must maintain adapters, negotiate versions, isolate data and test partial availability. Users may need to install a new package or pair again. A separate process limits crash propagation but runs with the user's OS rights. It provides no security sandbox. Only install trusted native code.

Separate packaging does not settle whether automating Google Messages is permitted, exempt the host from Google verification or change Gmail data obligations. Keep the [pilot release review](../google-pilot.md#before-public-distribution) and disclose the integration when applicable.

## Adoption

Start with the [design and delivery sequence](../plugins/README.md). The [contract](../plugins/protocol.md), [host integration plan](../plugins/integration.md) and [acceptance matrix](../plugins/acceptance.md) define the proposed v1. Approval adopts the compatibility, trust and migration choices there. Record any incompatible revision in a successor ADR. Promote this record to Accepted only after the owner approves the decision.
