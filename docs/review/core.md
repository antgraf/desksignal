# Rust core and SMS integration

Reviewed `7dfaeaa`. CORE-1 and CORE-2 have fixes based on `941ad00`.
CORE-3 through CORE-7 remain open. Paths beginning with `src/` or
`tests/` are relative to [desksignal-core](../../crates/desksignal-core/).
Other paths start at the repository root. Run `cargo test -p desksignal-core`
from the root after adding regression cases. Use temporary databases and
`src/bin/fake_messages_helper.rs` for the process tests in
`tests/helper_status.rs`. No phone or credentials are needed.

Evidence comes from code inspection except for the in-memory SQLite checks
identified below. The proposed tests describe acceptance criteria.

## CORE-1 · P1 · Preserve uncertainty after sending

[PR #11](https://github.com/antgraf/desksignal/pull/11) · [Tested code 0327888](https://github.com/antgraf/desksignal/commit/03278885495862c5e4265681fbe49d8e6adb029c) · [Results and remaining checks](README.md#regression-checks-for-the-p1-fixes)

**Failure.** Have the fake helper log a send and reply with its matching ID
and an empty result. In `src/sms/helper.rs:185–194,311–314,357–365`,
`HelperClient::send` propagates the missing-status decode error. Only two
error string prefixes become `unknown`. An `internal` exception from the
page after dispatch also escapes as a plain error. In `ui/src/App.tsx:166–182`
the user misses the warning to check the phone before resending. A manual
retry could duplicate a text. The existing test uses an explicit
`unknown` reply, which already works. Coordinate refusal classification
with [MSG-1](messages.md), which covers click acknowledgement in the page.

**Implemented.** `HelperClient::request` distinguishes failures before
writing from typed replies and uncertain outcomes. `send_with_timeout`
keeps explicit refusals as errors and returns `unknown` with the requested
conversation ID for malformed, mismatched or indeterminate replies. It
never retries. Pass the listed conversation's `account_path` before its ID to
the Rust read and send methods. A mismatched read result cannot open the composer.
Run `cargo test -p desksignal-core --test helper_status`.

**Acceptance.** Simulate an empty result, an internal error after logging,
an exit after reading and an unanswered request with a short test deadline.
Each returns `unknown` with one log entry. Explicit `not_sent` stays an error
and a valid `sent` reply succeeds.

## CORE-2 · P1 · Surface lost incoming messages

[PR #11](https://github.com/antgraf/desksignal/pull/11) · [Tested code 0327888](https://github.com/antgraf/desksignal/commit/03278885495862c5e4265681fbe49d8e6adb029c) · [Results and remaining checks](README.md#regression-checks-for-the-p1-fixes)

**Failure.** In `src-tauri/src/lib.rs:356–385,413–431,487`,
`handle_helper_event` drops events if setup takes longer than about one
second. It also folds failures from `record_sms_event` into the same
`false` as a duplicate. Force a failed insert into `sms_events` and the
message disappears from both Incoming and notifications without a warning.
The page consumes the original notification in
`sms-web-helper/page/bridge.js:87–104`.

**Implemented.** Startup events queue until the shell manages app state.
`SmsStorage` in `src/events.rs` retries failed inserts after 200 and 800 ms
outside the database lock. With M5, `SmsStorage::triage` in `src/filter/sms.rs`
applies sender rules and filtering once after a new insert. A duplicate or
silenced message does not notify. Run
`cargo test -p desksignal-core sms_retry_filters_once_and_preserves_sender_rules`
for the combined path and see the [M5 SMS checks](../m5-windows-test.md#sms).
`smsStorageWarning` reports retry or failure count for the current
session. The queue and count are in memory and do not survive process exit.
Run `cargo test -p desksignal-core events::tests` and the helper tests
above. The delayed-consumer fixture covers the channel and storage.
Live tray startup and Windows notifications still need manual verification.

**Acceptance.** Delay setup beyond one second with a queued fixture.
Use a temporary SQLite trigger aborting an insert, then remove it before
retry. Verify eventual single storage and at most one notification when
enabled. A permanent failure reports loss without exposing text or sender.

## CORE-3 · P2 · Bound helper writes and recover from a stalled process

**Failure.** In `src/sms/helper.rs:197–225,231–254,525–536`,
`HelperClient::call` starts the reply timeout only after writing to stdin.
If the child stops reading and the pipe fills, the writer holds the stdin
lock that shutdown needs before its five-second deadline even starts.
Separately, a child that reads but never answers startup status still
counts as alive while stdout remains open. The polling loop overwrites
the timeout detail and never probes again.

**Proposed change.** Use a deadline covering both write and reply.
Give the supervisor a way to terminate the child independently of the
writer lock. Preserve a failed health check in the snapshot and recover
after a bounded number of missed probes. Do not replay in-flight sends.

**Acceptance.** Add fake modes that hold stdout open while ignoring
status or never reading stdin. In the latter case write more than the
pipe buffer. Under a separate test watchdog verify bounded call and quit
times, reaping, a visible failure and recovery with a responsive replacement.

## CORE-4 · P2 · Save settings consistently across SQLite, memory and Windows

**Current implementation.** [Static preferences](../../README.md#preferences-on-windows)
now use a staged JSON replacement. The original SQLite finding below is historical.
Settings and transfer tests cover Windows startup failure and failed file publication.

**Failure.** `save_settings` in `src/settings.rs:53–63,81–88` issues three
independent writes. Replaying the schema and upsert SQL in Node's in-memory
SQLite with a `BEFORE INSERT` trigger raising `ABORT` on `helper_path` left
both boolean rows committed. In `src-tauri/src/lib.rs:171–187,407–411`,
`save_app_settings` also commits before setting autostart. If Windows
rejects that operation, memory stays old while a restart loads the failed
save and tries to apply it again.

**Proposed change.** Serialize saves, validate first and transact the
three writes. Coordinate the OS change with commit, restore the previous
OS value on commit failure and surface any failed reconciliation.
Publish the new in-memory settings only on success.

**Acceptance.** Test failure on the third write, a failing fake
`Autostart` and a commit failure after an OS change. Verify the old
values in memory, on reopen and in the fake OS, or an explicit discrepancy
if rollback itself fails. Retain a successful normalized round trip.

## CORE-5 · P2 · Keep distinct SMS events and avoid scanning all history

**Failure.** `record_sms_event` in `src/events.rs:18–47` checks conversation,
receipt timestamp, body and source, then inserts separately. Two senders
in one thread with identical text, source and millisecond timestamp compare
equal. Two connections can also both pass the check before inserting.
With the schema from `src/db.rs:7–33`, Node's in-memory SQLite returned
the existing ID regardless of sender and `EXPLAIN QUERY PLAN` reported
`SCAN sms_events` for the lookup. Each new event pays this cost while
the shell holds its shared database lock.

**Proposed change.** Prefer a stable message ID when available. The
current event in `sms-web-helper/page/bridge.js:74–77` provides only
observation time, so document a fallback identity including sender.
Migrate existing data without discarding rows, index the lookup and
make deduplication atomic. Avoid merging repeated texts by body alone.

**Acceptance.** Replay one fixture concurrently on two connections,
then vary sender and timestamp separately. Expect one row for the replay
and both distinct variants preserved. Verify the query plan uses the
index on an upgraded version 3 database containing historical duplicates.

## CORE-6 · P2 · Apply helper status in stream order

**Failure.** In `src/sms/helper.rs:149–154,345–366,431–439`, the reader
forwards a status reply to the waiting thread, then can apply a newer
state event before that thread resumes. The waiter writes the older
state back. A `ready` reply immediately followed by `phone_offline`
can leave the UI showing ready until another change or manual refresh.
The supervisor copies cached state every 400 ms.

**Proposed change.** Apply status replies and events in the reader
using one ordered state update, or guard status writes with a generation
counter. Refresh the supervisor from the latest state without forcing
older reply fields over it.

**Acceptance.** Use a barrier to defer the waiter until the later event
is applied. Verify the client, supervisor and tray label stay offline
across polling intervals. Cover startup status and manual refresh.

## CORE-7 · P3 · Check schema compatibility before writing

**Failure.** `open_database` in `src/db.rs:35–87` creates current tables
before reading the version, treats query and parse errors as version
zero, and accepts future versions. A database with a malformed version
and a pre-existing incompatible `sms_events` table can be stamped version
3 even though `CREATE TABLE IF NOT EXISTS` leaves the columns unchanged.
The first incoming insert then fails.

**Proposed change.** Distinguish first use from corrupt metadata, reject
unsupported versions before changing tables, and commit ordered schema
changes and their version markers together.

**Acceptance.** Open fresh, version 1, 2 and 3 fixtures twice and retain
all prior rows. Malformed and future versions should return an actionable
error with schema and metadata unchanged. Interrupt a migration and
verify reopening can safely complete it.
