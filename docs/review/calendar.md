# Calendar and reminders

Reviewed DeskSignal `7dfaeaa`. Traces and line numbers refer to that baseline. CAL-1 and CAL-2 have implementation notes below. CAL-3 through CAL-7 remain open. Tests use synthetic accounts, the fake Google server in `crates/desksignal-core/tests/calendar_google.rs` and a temporary database. Run `cargo test -p desksignal-core` for core changes and repeat [M4](../m4-windows-test.md) on Windows for the desktop flow. Core file references below are relative to `crates/desksignal-core/src/calendar/`.

## CAL-1 · P1 · A failed submission can already have created an event

[PR #11](https://github.com/antgraf/desksignal/pull/11) · [Tested code 0327888](https://github.com/antgraf/desksignal/commit/03278885495862c5e4265681fbe49d8e6adb029c) · [Results and remaining checks](README.md#regression-checks-for-the-p1-fixes)

**Implemented.** `reminders.rs` validates before sending and returns the confirmed event with a scheduling flag. The view retains one failed reminder until retry, dismissal or app reload. Retry checks the provider and event ID in a local write transaction, even for already-fired rows. For uncertain replies, check Google Calendar before resubmitting. See `creation_validates_before_post_and_retries_only_the_reminder`.

- **Trace.** Submit a valid event with `-1` reminder minutes. `ui/src/CalendarView.tsx:141–154,275–290` forwards it. `src-tauri/src/lib.rs:283–317` (`create_calendar_event`) creates the remote event before `reminders.rs:29–38` rejects the value. A database failure after creation also returns a plain error. Correcting and resubmitting can create a second event. A lost POST reply at `google.rs:164–188` leaves the outcome uncertain.
- **Proposed change.** Validate all local inputs before the POST, including integral minutes from 0 through 10080. Separate rejection, unknown outcome and confirmed creation with reminder failure. Preserve the confirmed event ID for a local-only retry. Prevent duplicate reminder inserts for the same operation. Prompt the user to check Calendar before resubmitting an uncertain create.
- **Acceptance.** Exercise the command orchestration against a counting fake. Invalid minutes cause zero POSTs. Inject a failed reminder insert, then retry twice and observe one POST and one reminder. Drop the reply after the fake commits and verify that the UI reports uncertainty and never retries automatically.

## CAL-2 · P1 · Reconnection can combine credentials from different sessions

[PR #11](https://github.com/antgraf/desksignal/pull/11) · [Tested code 0327888](https://github.com/antgraf/desksignal/commit/03278885495862c5e4265681fbe49d8e6adb029c) · [Results and remaining checks](README.md#regression-checks-for-the-p1-fixes)

**Implemented.** Fresh authorization requires a refresh token. A missing token leaves the previous account intact. If reconnection reports an error but Calendar remains connected, the view asks the user to verify the active account. A status read can fail after a successful switch. Replacing a client ID clears credentials first. Partial token writes leave the connection disabled until sign-in. Session changes and refreshes serialize within the desktop provider, and stale browser callbacks cannot overwrite newer settings. See `reconnect_never_mixes_accounts_or_clients`, `failed_client_change_never_inherits_secrets` and `failed_session_write_disables_old_refresh`.

- **Trace.** Connect account A, then connect B using the same client. Have the second authorization return an access token without a refresh token. `oauth.rs:383–400` (`finish_loopback`) accepts the cached refresh token and `store_tokens` at lines 360–368 leaves A's token in place. After B's access expires, `google.rs:73–87,126–138` can resume A and create events there. Separately, saving a different client ID with a blank secret in `src-tauri/src/lib.rs:240–254` retains the previous secret and tokens. `GoogleCalendar::is_connected` at `google.rs:64–66` still reports connected.
- **Proposed change.** Require a fresh refresh token for a new authorization unless account and client continuity can be established. Keep the fallback for ordinary refresh of the same session. Invalidate the old session when replacing the client ID and only reuse a blank field's saved secret for the same ID. On partial secret-store failure, prevent use of mixed credentials.
- **Acceptance.** Extend `loopback_connect_exchanges_the_code` to switch fake accounts and omit B's refresh token. Verify a clear failed reconnect and no mixed session before or after expiry. Replace the client ID and confirm disconnected status, no inherited secret and no event access until sign-in. Test a successful same-session refresh with no rotated token and a failed token write.

## CAL-3 · P2 · Local reminder status stays stale and depends on Google

- **Trace.** Keep the window open through a reminder as in M4. `src-tauri/src/lib.rs:328–348` (`start_reminder_loop`) checks every five seconds and records deliveries in SQLite, without notifying the view. `ui/src/CalendarView.tsx:79–94,114–155,312–325` calls `loadStatus` on mount and after actions only. The row can keep saying “Fires at” after notification. When connected but offline, a rejected event listing also skips the local query.
- **Proposed change.** Load reminders independently and refresh on delivery or a bounded local timer with cleanup. Keep remote failures separate from local state.
- **Acceptance.** Mock a failing event list and a successful local query. Verify that reminders render. Simulate delivery while mounted and check “Notified at” without another action, repeated Google calls or leaked subscriptions after unmount.

## CAL-4 · P2 · Old notifications displace pending reminders

- **Trace.** `reminders.rs:68–79` (`list_reminders`) sorts all rows earliest first. `src-tauri/src/lib.rs:320–326` limits the result to 30. Running the repository schema and query in SQLite with 30 fired January 1–30 rows and one pending January 31 row returned 30 fired rows and zero pending rows. The worker uses a separate query, so the hidden reminder can still fire.
- **Proposed change.** Show pending reminders first in time order and recent history newest first. Offer a way to see additional pending rows.
- **Acceptance.** Add a database test for the 31-row case, tied times and more than 30 pending entries. Verify the next reminder stays visible, remaining pending rows are reachable and the latest delivery appears in history.

## CAL-5 · P2 · One failed notification can stall all subsequent reminders

- **Trace.** Queue two due rows and make the notifier always fail on the earlier one. `reminders.rs:102–119` (`fire_due_reminders`) returns immediately on the error. `src-tauri/src/lib.rs:343–346` discards the result and the next tick starts with the same pending row. Later rows never get an attempt.
- **Proposed change.** Isolate delivery failures per row, mark successful notifications, bound retries for failures and surface a diagnostic without event content. Distinguish a successful notification followed by a failed database update to avoid repeated toasts.
- **Acceptance.** Use a selective failing notifier across multiple ticks. Verify the second row fires once, the first recovers after the failure clears and disabled notifications leave both pending. Inject a failed mark and verify there is no five-second toast loop.

## CAL-6 · P2 · Calendar network waits run in synchronous desktop commands

- **Trace.** `src-tauri/src/lib.rs:275–317` (`list_calendar_events`, `create_calendar_event`) invokes the blocking client directly. `google.rs:43–48,174–188,198–216` allows 30 seconds per request plus refresh and retry. A slow service can tie up desktop command handling even on initial load.
- **Proposed change.** Use async commands and a blocking worker as in `connect_google_calendar` at `src-tauri/src/lib.rs:257–266`. Keep database locks outside network waits. Serialize session changes against in-flight refreshes so disconnect cannot be undone by a late response.
- **Acceptance.** Delay the fake list and create endpoints independently. Verify unrelated local commands and tray interactions stay responsive, errors reach the view, a late refresh cannot restore a disconnected session and one submission generates one create request on success.

## CAL-7 · P2 · Browser sign-in can terminate early or claim success prematurely

- **Trace.** `oauth.rs:134–180` (`accept_redirect`, `read_redirect`) returns on the first accepted loopback connection and parses one TCP read. An empty connection or split request line can end sign-in before a complete callback arrives. Lines 193–218 claim connection before `finish_loopback` exchanges the code and stores tokens at lines 392–399. A failed exchange can leave contradictory browser and app messages.
- **Proposed change.** Read a complete bounded request line within the overall deadline. Reject unrelated callbacks without consuming the pending login, validate state before treating cancellation as final and direct the user back to the app for final status.
- **Acceptance.** Extend the loopback test with an empty connection followed by a valid callback split across writes. Check mismatched state never exchanges a code, matched cancellation ends promptly, timeout remains bounded and rejected token exchange never displays a connected message.
