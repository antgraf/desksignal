# Plugin contract v1

This is a proposed specification. **Must** marks behavior required for interoperability. Both peers implement the same selection and validation rules. Schema paths below are relative to this directory. Names and IDs are case-sensitive. All examples are synthetic.

## 1. Package and trust

The only production discovery root is `<directory of running DeskSignal.exe>/plugins/`. Each immediate child is one package. There is no required root directory or global index. Example installed layout:

```text
DeskSignal.exe
plugins/
  google.messages/
    plugin.json
    desksignal-messages.exe
    WebView2Loader.dll        (only when required by this publish)
  example.team-chat/
    plugin.json
    team-chat.exe
```

Installing a complete package into this dedicated directory grants permission to run native code as the user. Require the same write protections and trust as the host directory. Instruct users to verify the source and release checksums before extracting with the app closed. Never run elevated or install from chat, settings import, URL or provider data. Keep credentials, logs, profiles and writable state outside the package. This is a trusted local deployment model. If untrusted writers can modify the installation, do not enable discovery there. Signing or a sandbox would require a separate design.

On start enumerate once in ordinal ID order. Ignore unrelated files. A missing root or zero packages means absent. Report unreadable root once in Connections. Treat incomplete child directories as invalid. Before spawning:

* Reject links, junctions, reparse points, device names, alternate streams, ambiguous case aliases and escapes at root, package, manifest and entry. Require canonical local paths, exact directory ID, regular files, a simple executable basename, and containment after resolution. Reject all colliding candidates, including case-folded duplicates. Recheck before each launch. Never search PATH or the current working directory.
* Parse `plugin.json` up to 64 KiB, strict UTF-8 without BOM, depth ≤ 16. Reject duplicate object keys at every level. Apply the host's bundled [manifest schema](manifest.schema.json). Require visible non-control display text, a nonblank release, integer bounds and well-formed ranges. No relative includes, runtime schema downloads or plugin-provided validators. Treat `entry` as a filename only, never a command. Resolve DLLs from trusted locations. Launch directly with fixed `--desksignal-plugin` and working directory set to the package, without shell expansion or inherited unrelated handles. Supply only essential OS environment variables, excluding host keys, build variables and helper overrides.
* A failed check prevents this package from executing. Never switch to a different binary for the same ID on failure. Other valid packages may still start. Record bounded host error codes by provider, never raw data.

## 2. Compatibility is negotiated by feature

[Google Messages](examples/google-messages.json) and [Team Chat](examples/team-chat.json) are illustrative test packages. Rename one to `plugin.json` for its package. The example versions model future releases. Publish only ranges the binary implements.

| Field | Semantics |
| --- | --- |
| `format` | Manifest reader major. Only 1 is understood. Unknown versions require a host update. |
| `id` | Stable namespaced provider identity. Immutable across updates. The host reserves `google.messages` for the Messages adapter. Never identify a provider by its label. |
| `release` | Opaque build label echoed for diagnostics and mismatch detection. No ordering or feature inference. |
| `wire` | Supported envelope ranges. A range is a single positive major and inclusive nonnegative minor bounds. |
| `capabilities` | Map of feature ID to `required` and supported `versions`. Required means the plugin cannot operate without this feature. The host must also enforce dependency and minimum-function rules. |
| `extensions` | Optional namespaced metadata, ignored by v1. Unknown fields never change permissions, settings or behavior. |

A single major appears at most once per range list. Require `minMinor ≤ maxMinor`. Offering a range promises support for every minor in it. Capabilities are independent of wire minor and must work on every advertised wire version. A provider unable to implement the cross product must narrow its offer. Release numbers need not match. V1 host offers wire 1.0 and exactly 1.0 for each capability below.

```text
choose(local, remote):
    candidates = []
    for each pair with equal major:
        low = max(local.minMinor, remote.minMinor)
        high = min(local.maxMinor, remote.maxMinor)
        if low <= high: append (major, high)
    return numeric lexicographic maximum or none

select(host, manifest):
    choose wire or reject incompatible_wire
    for each advertised feature:
        choose against the host ranges (unknown = empty)
        retain only matches
    remove features with unmet dependencies until stable
    reject if any required feature is missing, including unknown ones
    reject if no threads.read or inbox.receive remains
    return wire and retained features with exact (major, minor) pairs
```

An optional missing feature hides only its functionality. Neither startup order nor map iteration can affect the result. Run selection before launch, then confirm it on the wire. Today the two examples both select wire 1.0. Google selects all four known features and skips `vendor.typing`. Team Chat selects only `threads.read`. For a future host offering wire 1.1–1.4 and a plugin offering 1.0–1.2, select 1.2. A 1.3 minimum would exclude a 1.2-only peer.

## 3. Transport and activation

Use two private pipes. UTF-8 JSON Lines, one object per line, LF terminated, allow CRLF, no BOM or blank lines. Flush after each frame. No stdout logs. Drain stderr without persisting content. Bound frames to 1 MiB excluding terminator, nesting to 32 and pending requests to 32 per process. Limit bytes **while reading**. Reject invalid UTF-8, duplicate keys, trailing JSON, ambiguous envelopes and truncated lines. Use a single serialized writer per process, a continuous reader and a bounded queue of 256 events. Overflow closes the session with a visible data-loss diagnostic. Never block the UI thread.

The [transcript](examples/session.jsonl) alternates requests and replies with unsolicited events. Only the host initiates calls. Only the child publishes events. No reverse RPC. Request IDs increase from 1 per process, never reused. Restart cleanly before exhaustion. Correlate by process generation plus ID. Replies may arrive out of order. Drop late or duplicate replies without updating state. Treat an unsolicited future ID as a protocol fault.

1. Host sends `hello` as request 1 using the exact selection and manifest identity. No settings, account credentials or content. The bootstrap envelope remains fixed across supported wire versions.
2. Child compares its compiled identity, release, supported ranges and required features against the offer. Return the exact selection as `result`, or `{"id":1,"error":{"code":"incompatible"}}` and exit. The host checks equality of known fields and the exact capability set independent of key order. Reject extra or missing features, changed versions or wrong identity. A handshake checks consistency, not publisher authenticity.
3. Before success no provider activity, browser launch or other frames. Never retry with a weaker protocol. Host requests `status` immediately. A state event may interleave after hello. Until a valid status or state arrives no content operations are available. Do not let a late status overwrite a newer state event. Use a local state revision captured when issuing status, re-query on a race.
4. Allow 15 seconds for hello and control calls, 130 seconds for reads and sends, measured from dispatch. On timeout close the connection, resolve pending sends as described below, discard outstanding reads and invalidate the generation. Stop by closing stdin. Child exits on EOF, releases the profile and terminates its process tree. After five seconds terminate the owned process tree and reap it. See [lifecycle](integration.md#lifecycle-and-authority) for restart policy.

## 4. Typed operations

Validate the [frame schema](frames.schema.json) root first. Then validate against the indicated `$defs` using the **outstanding request**, never a method supplied in a response. For `params` or `result` definitions validate just that object. For hello and events validate the entire frame. `{}` means an object with no required fields. Reject calls outside the selected capabilities before writing. Ignorable unknown fields cannot satisfy required fields. No string coercion. Omit optional values when unavailable. Reject null for typed fields.

| Capability | Method or event | Input → success or event definition | Conditions |
| --- | --- | --- | --- |
| Core | `hello` | `hello` → `helloReply` | Once, first |
| Core | `status` | `{}` → `status` | Anytime after hello |
| Core | `state`, `warning`, `fatal` | `state` plus `status` constraints, `warning`, `fatal` | Events after hello. Fatal ends this generation. |
| `connection.ui` | `show`, `hide` | `{}` → `{}` | User-driven window controls. |
| `connection.ui` | `sign_out` | `target` → `{}` | Ready only. Child must check both identities against its active context immediately before clearing the profile and serialize against account changes. Refuse mismatch with `interrupted`. Confirm only after clearing. |
| `threads.read` | `conversations.list` | `list` → `conversations` | Ready. Newest activity first. |
| `threads.read` | `messages.list` | `read` → `messages` | Ready. Latest loaded records, oldest first. Opening may mark read. |
| `threads.reply` | `send` | `send` → `receipt` | Requires `threads.read` 1.x and ready. Existing verified thread only. |
| `inbox.receive` | `message` | `incoming` | Ready. One incoming item. No dependency on listing. |

All content calls carry the current `session` and `accountId`. Responses echo both and, for thread calls, `conversationId`. Reject mismatches. Treat identifiers as opaque, nonblank, control-free strings. UI labels and text are untrusted plain text. Lists contain at most the requested `limit` (1–100), with unique nonblank resource IDs within each list. No pagination promise. `time` is display text. `receivedAt` must parse as RFC 3339 with an offset. `eventId` is stable across duplicates of the same emission within the session. No exactly-once delivery or replay after an outage. Enforce size bounds before dispatch. Never truncate a send.

**State.** `ready` requires both identity fields. Other states grant no data access. Known non-ready values are `loading`, `signed_out`, `pairing`, `phone_offline`, `paused`, `in_use_elsewhere`, `network_error` and `layout_changed`. Show unknown states as unavailable. A plugin without `connection.ui` must manage its own connection. `session` is a new child-generated opaque nonce on each entry to ready and each account change. Emit a state transition before any new-account events. Retire old nonces permanently for this process. Reject unexpected reuse. Unknown events are ignored after envelope validation. Known but unnegotiated events are dropped and counted. Malformed known payloads end this generation.

**Replies.** Exactly one of `result` or `error`. Error codes `invalid`, `not_ready`, `not_found`, `read_only`, `draft_present`, `recipient_unverified`, `interrupted` and `not_sent` certify no dispatch. Use them only when certain. General `internal` and unknown errors carry no such assurance. Map codes to host-owned messages. Ignore arbitrary error text. Unknown warnings are nonfatal and unknown fatal codes are terminal.

**Sending.** Serialize sends per active connection. Consume the host confirmation once before the first write. Validate target and session again in the provider immediately before dispatch. A locally refused operation before writing is unsent. After writing begins, any partial write, lost connection, timeout, changed identity, malformed receipt, unknown status or error without a no-dispatch guarantee means `unknown`. Recognize `sent`, `accepted`, `delivered`, `read`, `failed` and `unknown`. Accepted does not imply delivery. Never automatically repeat a send, including after restart. On ambiguity tell the user to check the conversation. Require fresh explicit intent for another attempt.

## 5. Extending the contract

* Add optional, ignorable descriptive fields in a minor version. Readers tolerate extra properties. Writers use negotiated versions and must omit newer behavior. Never add meaning to an absent permission, repurpose an ID, weaken confirmation or turn an unknown enum into success.
* Use a new capability for an independent operation. Add a host registry entry with ranges, dependencies, schema references, state predicate, privacy and retry rules, UI and tests. Third-party names should use a publisher prefix. An unrecognized required capability blocks activation. Do not execute method names or UI supplied in metadata.
* A new required field or changed semantics needs a new major of the narrowest affected contract. Keep old and new codecs while advertising both. Manifest changes that old discovery must understand require a new `format`. If bootstrap itself changes, assign a new manifest format first.
* Like [settings](../../crates/desksignal-core/settings.schema.json), definitions are data checked into the host and shared by validation and presentation. Unlike preferences, these are JSON Schemas. Bundle at build time with local references. Keep semantic checks in typed code. V1 has no dynamic plugin settings. If later needed, negotiate a settings capability using existing bool/text/choice controls, per-provider namespacing, retained unknown values and separate vault handling. Never feed plugin schema into the Rust settings generator.
