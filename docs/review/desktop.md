# Desktop UI and Windows integration

Findings on `7dfaeaa`. APP-2 through APP-6 remain open. Paths start at the repository root.
Run `npm ci --prefix ui` then `npm test --prefix ui` with Chrome. Extend
[`desktop.test.js`](../../ui/test/desktop.test.js) for UI regressions. It serves the built UI
from an intercepted origin with synthetic desktop responses. Never forward test actions to a real account.

## APP-1 · P1 · A failed thread switch can send a draft to the wrong person

[PR #11](https://github.com/antgraf/desksignal/pull/11) · [Tested code 0327888](https://github.com/antgraf/desksignal/commit/03278885495862c5e4265681fbe49d8e6adb029c) · [Results and remaining checks](README.md#regression-checks-for-the-p1-fixes)

**Implemented.** The composer now belongs to a successfully loaded conversation. Switching
clears it immediately. Sign-out and loss of ready status invalidate outstanding reads.
The four original APP-1 regressions failed on the previous build and passed after the change.
Additional checks cover account path changes with reused IDs and session loss mid-send.
The latter preserves a generic uncertainty warning without restoring the draft.
The tests use mocked desktop commands. Live device checks remain in [M2](../m2-windows-test.md).

**Reproduced in Chrome.** Return a ready helper and two conversations, Alpha and Beta. Open Alpha, type “Alpha draft”, then reject Beta's `list_messages` with a timeout. Alpha's messages remain visible. Clicking Send passed `{conversationId: "Beta", text: "Alpha draft"}` to the fake `send_reply`. In `ui/src/App.tsx:140–182,265–289`, selection changes before the read succeeds. The draft is shared even on successful switches and survives sign-out. The command at `src-tauri/src/lib.rs:158–168` trusts the supplied ID.

**Proposed change.** Track the loaded thread, messages, draft and send outcome together. Clear or isolate drafts on switch. Disable sending until the selected thread loads successfully, show its recipient beside the composer and reset sensitive state on session loss.

**Acceptance.** Automate both rejected and successful switches. Beta never displays or sends Alpha's draft, including after an unknown send. Sign out and back in and verify no draft survives. An explicit new reply to Beta generates exactly one call with Beta's ID.

## APP-2 · P2 · Sign-out leaves incoming history visible across sessions

**Source trace.** Store an incoming message, sign out, reopen the window and pair another account under the same Windows profile. `ui/src/App.tsx:93–107,140–148,292–307` continues rendering Incoming. `src-tauri/src/lib.rs:83–102` always requests the latest 30 rows. `crates/desksignal-core/src/events.rs:18–61` has no account or session filter. The limit only bounds display. Older bodies remain in SQLite.

**Proposed change.** Decide and document local history retention separately from removing the web session. Hide history while signed out, scope new rows and queries to a verified account or pairing, and keep legacy rows separate until ownership is known. Offer a deliberate clear-history action. Avoid silently deleting existing records.

**Acceptance.** Seed two synthetic sessions with the same conversation ID and distinct messages. Check snapshots and rendered history after sign-out, restart, re-pairing and late events from the previous session. No previous body appears. Verify explicit clearing affects only the chosen history and preserves settings.

## APP-3 · P2 · Notification previews expose full message contents by default

**Source trace.** `crates/desksignal-core/src/settings.rs:19` defaults notifications on. A stored text goes to `src-tauri/src/lib.rs:376–384` and `src-tauri/src/platform.rs` (`TauriNotifier::notify`) with sender and body intact. A nearby observer can see sensitive text wherever Windows displays previews. The only app control also disables calendar reminders. This is a privacy design decision for review.

**Proposed change.** Add a separate SMS preview preference, defaulting to a generic notification. Explain the tradeoff at setup and preserve the global off switch.

**Acceptance.** Use a recording notifier with synthetic sender and code. Neither appears in the default title or body. Opt-in shows the preview, disabling previews preserves calendar notifications, global off emits nothing and preferences survive restart.

## APP-4 · P2 · Helper delays block desktop handlers

**Source trace.** `src-tauri/src/lib.rs:113–168,444–451` waits synchronously in commands and the tray menu. `crates/desksignal-core/src/sms/helper.rs` sets 15-second status and 130-second page timeouts and blocks in `call` at line 219. A slow helper can hold up opening the window from the tray or handling other desktop actions.

**Proposed change.** Dispatch blocking IPC to workers from async commands and tray callbacks. Surface failures and keep per-thread operations ordered. Coordinate with CORE-3 for finite shutdown and CAL-6 for other desktop waits.

**Acceptance.** Delay fake helper show and list replies independently. Verify the tray still opens the app, a snapshot completes before the delayed reply and quit remains bounded. A stalled send must never be replayed.

## APP-5 · P2 · Calendar silently moves nonexistent local times

**Reproduced in Chrome.** Set the browser timezone to `America/New_York`, return connected status and empty lists, then create an event for 2027-03-14 from 02:30 to 04:30. The fake command received `03:30:00-04:00` as the start. `ui/src/CalendarView.tsx:53–62,141–150` constructs a JavaScript Date and serializes the normalized time without checking the entered fields. The reminder follows the shifted start.

**Proposed change.** Compare parsed local fields with the input and reject nonexistent times before invoking create. Show the selected offset for ambiguous fall-back times.

**Acceptance.** The spring gap shows a validation message with zero calls. Test both sides of the gap, the repeated fall hour and a zone with a half-hour offset. The submitted instant must agree with the displayed choice.

## APP-6 · P3 · A long message widens the whole window layout

**Reproduced in Chrome.** Return one Incoming body of 200 consecutive x characters at 480 × 560, the configured minimum in `src-tauri/tauri.conf.json`. The document measured 1,527 CSS pixels wide. In `ui/src/styles.css`, the nested grids in `main`, `.card` and `.list` allow message content to force unrelated controls off screen.

**Proposed change.** Allow grid items to shrink and wrap long text in messages, paths and event titles without truncating the underlying content.

**Acceptance.** At the minimum and default widths, load long messages, links, paths and calendar titles. Verify document width fits the viewport, full text remains selectable and all actions are reachable by keyboard without horizontal scrolling.
