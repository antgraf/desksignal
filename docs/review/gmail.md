# Gmail supplement for PR #8

[PR #8](https://github.com/antgraf/desksignal/pull/8) addressed MAIL-1 through MAIL-5 in
[b958a77](https://github.com/antgraf/desksignal/commit/b958a7712a3e67624483c79f37b0357aa76d8d50).
Regression tests cover account switches and UID reuse, page rollback and retry,
database availability during a delayed fetch, rejected credentials and exact
sender rule replacement. All 43 Rust workspace tests and the UI build passed
on Windows. Live Gmail, Credential Manager and notifications still need the
[M3 checks](../m3-windows-test.md). Windows notification delivery is best
effort. A failed toast is not retried after a successful inbox write.

The five records below document [the original PR #8 commit](https://github.com/antgraf/desksignal/pull/8/commits/f79b9c289d973a12635001095d4c4cc911497167).
They are separate from the review of main at `7dfaeaa`. Bare Rust filenames refer to
`crates/desksignal-core/src/mail/` in that commit. Inspect with
`git show f79b9c2:crates/desksignal-core/src/mail/runtime.rs`, for example.

This was a static review. The acceptance cases below are proposed tests.
Extend `tests.rs` with `FakeImapServer`, `FakeTokenServer`, `MemoryPorts`
and temporary SQLite databases. Run `cargo test -p desksignal-core` on the
Gmail branch. Use synthetic messages and credentials.

## MAIL-1 · P1 · Disconnect leaves another account's inbox and rules visible

**Failure.** Store messages with UIDs 7 and 8 and a silence rule for account
A. Disconnect, then connect B with UID 7. `MailRuntime::disconnect` and
`snapshot` in `runtime.rs:120–126,171–180` clear credentials but still
return up to 40 stored messages and the rules without filtering by account.
`ui/src/MailView.tsx:178–249`
renders them even while disconnected, including copyable codes.
`store.rs:20–47,67–78` uses only UID for identity and global rules.
B overwrites A's UID 7, retains A's UID 8 and inherits A's rule.

**Proposed change.** Scope rows, rules and queries to the authenticated
account. Include mailbox and its UIDVALIDITY generation in message identity.
Quarantine unscoped legacy rows. Clear displayed data on disconnect and
ignore late results belonging to an old account.

**Acceptance.** Run the two-account sequence. Expect empty disconnected
snapshots, only B's mail and rules after switching, and no collision if
B's mailbox later resets UIDVALIDITY and reuses UID 7.

## MAIL-2 · P1 · Refresh and inbox bursts silently skip new-mail alerts

**Failure.** Complete an initial poll, add an OTP message and choose
Refresh mail before the next background tick. In `runtime.rs:129–161`,
`refresh` discards the fresh rows returned by `poll` after writing them.
The background notifier in `src-tauri/src/mail.rs:88–118` now sees an
already stored UID. Independently, `gmail.rs:39–53` and `poll` only take
the last 30 UIDs, skipping the earliest of 31 arrivals between polls.

**Proposed change.** Use one synchronization and notification path for
manual and scheduled refresh. After the initial silent baseline, fetch
all unseen UIDs in bounded pages using an account-specific persisted
cursor. Advance it with successful storage. Coordinate with MAIL-1.

**Acceptance.** Test manual refresh followed by a timer and the reverse.
With notifications enabled, expect one prompt per new eligible message,
none for silenced senders or the initial baseline. Insert 31 new messages
and verify all 31 are handled even after a mid-page retry.

## MAIL-3 · P1 · Gmail network waits block SMS and calendar storage

**Failure.** Delay a fake IMAP FETCH while the background poll runs.
`start_poll`, `mail_refresh` and `mail_snapshot` in
`src-tauri/src/mail.rs:8–15,45–53,88–99` hold the shared app database
mutex during calls that can perform network I/O. `runtime.rs:136–149,171–173`
can exchange OAuth credentials or reconnect and fetch up to 30 complete
messages sequentially (`gmail.rs:30–43,61–74`, `imap.rs:114–118`).
Other database users wait for the network, including incoming SMS storage
and the reminder loop.

**Proposed change.** Perform OAuth and IMAP work on a worker outside
the shared database lock. Keep snapshot reads local. Reacquire the lock
briefly to commit results for the still-active account. Avoid downloading
unchanged messages each poll.

**Acceptance.** Pause the fake server at a barrier during scheduled and
manual refresh. Before releasing it, verify a separate SMS insert, due
reminder check and snapshot all finish. An unchanged inbox should trigger
no repeated body fetches.

## MAIL-4 · P2 · Failed sign-in can still display Connected

**Failure.** Reject a fake app password. `oauth.rs:91–100` saves it before
`runtime.rs:107–117` verifies it. `snapshot` and `is_ready` at
`runtime.rs:171–189` infer connection from stored credentials. The next
UI poll hides sign-in fields and reports Connected. Disconnecting reveals
the retained password and client secret as plain text inputs
(`ui/src/MailView.tsx:30–35,50–54,89–93,121–159`).

**Proposed change.** Distinguish configured, authenticating, connected
and failed states. Validate before replacing working credentials, expose
a retry path, mask sensitive inputs and clear their state after submission
and disconnect.

**Acceptance.** Reject a password, reload the snapshot and restart the
runtime. No false Connected state or rejected password should persist.
Verify retry succeeds and disconnect leaves empty secret fields.

## MAIL-5 · P2 · Sender rules silence unrelated addresses and resist changes

**Failure.** Silence `shop@example.test`. `rules.rs:42–69` uses substring
matching, so `bookshop@example.test` also matches. Choose Always notify
for the original sender. `store.rs:76–78,100–112` appends another rule
and lists oldest first. `decide` still returns the earlier silence action.

**Proposed change.** Match normalized complete sender addresses for
one-click rules. Upsert one action per account and sender, reconcile
existing duplicates and reapply the resulting action to stored rows.

**Acceptance.** Verify only the exact address matches across display-name
changes. Switching Silence to Always notify should leave one effective
rule and update both prior and future mail. Removing it restores default
triage.
