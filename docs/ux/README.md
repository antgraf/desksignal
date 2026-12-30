# DeskSignal desktop UX vision

> Text messaging ships as an [optional native plugin](../plugins/README.md). The base app skips text features. Plugin pairing is independent of Gmail and Calendar OAuth.

**Design proposal for Windows.** The [live workspace](live-workspace.md) connects the existing providers. See its feature table for implemented behavior and missing capabilities. The scenarios and illustrations below use fictional data and describe the broader proposal, including features beyond v0. See also the [current capabilities](../../README.md#status) and [product plan](../concept-and-plan.md).

A user opens DeskSignal between meetings. They want to know what needs a response, copy a login code and check whether a proposed call fits. They should be able to do all three without visiting settings, opening a separate calendar or asking an assistant.

The first shell supports [Light, Dark and System](#themes) across both DeskSignal windows.

## Start with the day

![Today with five priority items, thirteen total unread, a Copy code action and the next meeting at 09:30](today.png)

At 09:12, **Today** shows five items. The other eight unread messages are one click away. The next meeting starts in 18 minutes. The eye can follow the time column down to the action on each row.

- **Left** answers “Where am I?” The familiar folders remain visible even as their contents change. A badge counts items. A chevron reveals children.
- **Center** answers “What needs me?” Each row has a sender, source, one line of content, time and one visible action. Select the body to open it. Use **Copy code** directly, or **Reply** to open the conversation with the composer focused.
- **Right** answers “What else should I know?” With no item open, show the next appointment and up to three later events. **View event** opens its details in the center. **Open schedule** shows the agenda.
- **Header** keeps global search, Ask assistant and Settings accessible. Keep native Windows title controls above it. **Footer** reports connection health and the last successful check. Select it for per-source status and recovery.

## Open a conversation

![Maya’s text occupies the center. A conflicting design review and a 15:30 opening appear on the right. The suggested response is still a draft.](reply.png)

1. Open Maya’s text from Today. Replace the list in place. Keep the source tree, show the loaded recipient and number, and preserve a route back to Today. A fourth column would squeeze both the thread and the context.
2. Highlight the potential conflict. Here the example assumes the user has confirmed that “3 today” means 15:00 local time. For an ambiguous time, ask **03:00 or 15:00?** before suggesting an alternative. Show date, zone and source text when interpreting relative times. Anchor “today” to when the message was sent.
3. **Suggest 15:30** inserts “Would 15:30 work instead?” into an empty composer. Focus the draft. If text already exists, preview the suggestion with **Insert at cursor** and **Cancel**. Never overwrite a draft. The illustration shows the result after insertion.
4. **Send text** sends only to the displayed recipient. This exchange makes no calendar changes. A separate **Create event** flow requires its own review.
5. **Back** returns to the same scroll position. Today now has four items. **2 of 5** describes the original reading order, so the next arrow still leads to Northline.

Availability requires a fresh, complete calendar query covering the proposed interval. Show the calendar and duration used, defaulting to 30 minutes when unspecified. If coverage is missing, show **Availability unknown** with **Check calendar**. A missing event in a local list is insufficient evidence of free time. Without time detection, show the ordinary agenda.

## Navigation and counts

| Destination | Children and default behavior |
| --- | --- |
| Today | Default on first connected launch. Return here from any source in one selection. |
| All unread | Every unread communication, including silenced items. Filter by source. |
| Texts | Unread expanded, Read collapsed. One row per conversation. |
| Voicemail | Same grouping. One row per recording. Show only for a configured source or a clearly labeled preview. |
| Mail | Important expanded, Notifications, named custom categories such as Travel, then Other. Each has Unread expanded and Read collapsed when first opened. One row per email. |
| Schedule | Agenda for today, Upcoming, Invitations, Reminders. Only invitations have Unread and Read. Ordinary events use time and attendance state. |
| Assistant | New chat, Pending approvals, Recent chats. Count outstanding proposals separately from messages. |

Select a folder label to fill the center with all matches. Toggle its chevron independently. Under each read group show the five most recent items and **Show all** when needed. Disambiguate repeated senders with a subject or time. Remember expansion per account and folder. Scroll the tree independently. Restore the last view when reopening from the tray. A notification opens its target with Back to the previous view.

**Today membership.** Include unread important items, unread requests, unread messages with active codes, and due unacknowledged reminders. Exclude silenced communications. Carry unresolved items across midnight. Sort by newest arrival or reminder time, with oldest first available. Show dates for earlier days. **Why here?** names the matching rule, category or detected request. Provide a route to correct the classification. If classification is unavailable, rely on explicit rules and known codes and keep All unread prominent.

**Counting.** Deduplicate by account, source and stable item ID. Multiple reasons yield one Today row. Mail has one base category per item (Important, Notifications or Other). Custom views can overlap. Travel in the example also matches an existing base category. Compute parent counts from unique items. “Other unread” is All unread minus communications in Today. Reminders leave Today on acknowledgement or snooze and never inflate unread totals.

**Reading.** Focus, hover, expansion and copying a code leave read state alone. Mark read locally on successful open. Warn before first opening a text that Google Messages may also mark it read on the phone. **Mark unread** restores local attention only. A new incoming text makes the conversation unread again. Avoid claiming Gmail or phone read-state sync. On returning from a reader, focus the original row if present, otherwise the next surviving row, then the previous one, then the list heading. Skip deleted IDs during previous/next navigation. New arrivals update badges and a **Show new items** control without moving the focused row.

## Other workspaces

| Selection | Center | Right pane and quick actions |
| --- | --- | --- |
| Mail item | Sender address, subject, account, time and available snippet. Label partial content. Offer **Open in Gmail** only with a verified destination. | Mask codes. Show rule and classification reason. Offer **Silence sender**, **Always notify** or **Treat as code** for the exact sender. Confirm the affected address inline and offer Undo. |
| Custom category | **New category** from Mail opens a name, sender/domain and subject filter editor with a match preview. Match all supplied conditions. | Show sample matches and **Save category**. Editing or removing a view leaves messages and notification rules intact. |
| Voicemail | Caller, duration, explicit Play/Pause, seek control and transcript when available. No autoplay. | Contact details, **Reply by text** for a verified number, or **Copy number**. Label uncertain transcripts. |
| Schedule | Date-grouped local agenda with all-day items first. **New event** opens title, start, end, zone, account and reminder fields. | Show neighboring events, overlaps and reminder state. Review the exact destination calendar before **Create event**. |
| Assistant | Conversation and input. Open in the existing small window from the tray, or in the center from the tree. | Show attached sources and pending proposal details. **Ask assistant** offers the selected item as an optional attachment. Show what will be shared and the configured endpoint before submission. |
| Search | Ctrl+K searches available local content across connected sources. Offer source, date and unread filters. Label partial coverage. | Show the selected result’s context. Back restores query and position. Never include code values in result previews. |

A proposal to send or create shows the full message and recipient or event fields and calendar, with **Edit**, **Dismiss** and a specific **Send text** or **Create event** button. Edits return to review. Confirm once across both windows and invalidate stale proposals on account change. Never submit a proposal via the chat input’s Enter key. Keep codes local and redact secrets before any model call.

## Setup and recovery

On first run, put **Connect a source** in the center with Texts, Gmail and Calendar options. Explain phone pairing separately. Use [Connect Google](../google-pilot.md) for Gmail and Calendar, with manual credentials under Advanced. Let the user finish with one connection. Offer optional filtering and assistant setup later. Keep **Settings → Connections, Notifications, Rules & filtering, Assistant, General, Backup & restore** reachable throughout. Reuse the [schema-driven preferences and separate secret controls](../../README.md#preferences-on-windows). Keep helper diagnostics inside Connections.

| Situation | Visible behavior |
| --- | --- |
| Initial load or refresh | Show loading rows on first fetch. Keep existing data with a timestamp while refreshing. Distinguish zero results from an unavailable source. |
| Empty Today | “Nothing needs attention.” Include the other unread count and **View all unread**. If sources failed, name them before making any all-clear claim. |
| Phone offline or helper paused | Show the affected source and last check in the footer. Keep authorized cached history labeled. Disable sending with a reason. Offer **Open Google Messages** or **Reconnect** as appropriate. |
| Signed out or account switched | Immediately remove prior private content from all panes, search, drafts and pending actions. Reject late responses from the previous session. |
| Copy code | Use the local clipboard on explicit click. Announce “Code copied” without digits. On failure offer retry. Never expose digits in toasts, logs, search snippets or accessible names. Remove expired copy actions when expiry is known. |
| Sending | Lock submission while pending. Keep drafts in memory by account and loaded conversation. Disable the composer during a thread switch. Restore only on reloading the matching recipient. |
| Unknown send outcome | “Delivery uncertain. Check Google Messages before sending again.” Link to the helper. Never retry automatically or present an ordinary retry button. |
| Event saved, reminder failed | Keep the saved event visible. Offer **Retry local reminder** or **Continue without reminder**. Never resubmit the event. |
| Assistant or classifier offline | Preserve manual actions and rules. Show the fallback beside the affected feature and link to its settings. |

Closing hides the window. Provide **Open Today**, **Assistant**, **Connections** and **Quit** in the tray menu. Default notification previews to source and generic activity. Let users opt into sender and snippet previews with codes masked.

## Layout and visual system

The [main window](../../src-tauri/tauri.conf.json) starts at 1280 × 860, clamped to the work area, with a 480 × 560 minimum. The first tray click opens live Today. **Settings → Preview workspace** opens the separate sample scenario. Use available CSS width after scaling.

| Width | Layout |
| --- | --- |
| 1080 px and above | 244 px tree, flexible center, 300 px context. Use 28 px center insets. |
| 760–1079 px | 224 px tree and center. **Details** opens a right drawer. Surface conflicts inline even when closed. |
| Below 760 px | One workspace. **Menu** opens folders, search and assistant. **Details** opens a sheet. Keep Back, recipient, primary action and composer on screen. Stack row actions below previews when space runs out. |

![Compact conversation at 480 px with a persistent conflict button above the messages](compact.png)

Keep the header and status strip fixed. Scroll the conversation between recipient and composer. At short heights allow the composer to grow to one third of the workspace before scrolling internally. Collapse secondary header text first. Long addresses wrap on review screens. Preserve selection, draft and scroll anchor when resizing.

- Use Segoe UI, 14/20 px body, 13/18 metadata, 17/24 section titles and 26/34 page titles. Use tabular times, local date conventions and a full date with zone on demand.
- Use a 4 px grid, 32 px tree rows, 40 px initials, 86 px list rows and 8 px control corners. Prefer fine dividers between messages. Use a filled background for the next event, conflict and selected destination. Keep secondary actions outlined.
- Give every icon a name and tooltip. Use visible focus rings, 32 px minimum targets, 4.5:1 body contrast and 3:1 control contrast. Announce unread status and counts, new results and action outcomes. Honor reduced motion.
- F6 cycles regions. Arrow keys navigate the tree, Right expands, Left collapses or goes to parent, Enter opens. In lists use Up/Down to focus and Tab to reach row actions. Escape dismisses the top layer and restores focus. Alt+Left returns. Enter adds a newline in a text draft. Ctrl+Enter sends only from the active, verified manual composer.

### Themes

![Today in Dark with the same five items, selected folder and agenda as the Light example](today-dark.png)

Offer one **Theme** choice in **Settings → General**. Default to **System** and show the current result, for example “System (Dark)”. Follow the Windows app color preference at launch and whenever it changes, including while hidden in the tray. **Light** and **Dark** stay fixed until the user changes the setting. Switching back to System picks up the current Windows preference immediately.

Preview changes in Settings. On **Save settings**, apply the choice to the main and assistant windows together without reloading. Discard restores the saved choice. Define the choice (`system`, `light` or `dark`) in the [shared settings schema](../../crates/desksignal-core/settings.schema.json) and persist it with the other general preferences. Reset returns to System. Resolve the theme before showing either window to avoid a flash of the wrong background.

Define shared color tokens by role from the first component. Keep layout, typography and action placement identical. Use the same tokens for compact sheets, dialogs, menus, tooltips and the assistant. Match native form controls and scrollbars to the resolved theme.

| Role | Light | Dark |
| --- | --- | --- |
| Workspace | #FFFFFF | #171B26 |
| Navigation | #F5F7FB | #111521 |
| Context | #FBFCFE | #1C2230 |
| Main text | #1B2641 | #EDF0FA |
| Secondary text | #535F78 | #B2BED4 |
| Primary action fill, links and focus ring | #4148BD | #AEB7FF |
| Text on primary action | #FFFFFF | #11152E |
| Selected background / text | #E2E6FF / #383EB5 | #303962 / #E1E5FF |
| Conflict background / text | #FFF1DC / #804009 | #513623 / #FFD5A9 |

Define hover, pressed, disabled, unread, error and success states in both palettes. Pair status colors with words or symbols. Windows contrast themes take precedence over all three choices. Use system colors while active and restore the saved preference when contrast mode ends.

## Implementation handoff

1. **Shell with fixtures (implemented).** Start with the shared theme setting and both palettes. Build navigation, list/reader switch, context pane and compact sheets around one selection model. Store scope, filters, ordered item IDs, active ID and return focus together. Derive context from the active item and account. Exercise the illustrated five-row scenario locally in Light and Dark. Label mock content **Preview** and keep external actions inert.
2. **Connect existing surfaces ([current coverage](live-workspace.md)).** Adapt [texts](../../ui/src/App.tsx), [Gmail](../../ui/src/MailView.tsx), [Calendar](../../ui/src/CalendarView.tsx), [filtering](../../ui/src/FilterView.tsx) and [assistant](../../ui/src/AssistantView.tsx). Keep real provider capabilities explicit. Start with source lists, available snippets, Gmail code copying and rules, SMS replies, event creation and the existing assistant window. Preserve the [regression checks](../review/README.md#regression-checks-for-the-p1-fixes).
3. **Add shared behavior (proposed).** Define stable identities, local read overrides, category persistence, search coverage and reminder acknowledgement before enabling live cross-source counts. Add request detection, time disambiguation and availability checks before enabling suggestions. Voicemail, invitations, shared assistant history and proposal synchronization need separate provider or storage work. Hide unsupported actions outside preview mode.

### Acceptance scenarios for the future UI

- With both windows open, change Windows appearance in System mode, then repeat with each manual choice. Only System should follow Windows. Verify preview, discard, save and reset. Preserve drafts, focus and scroll position during live theme changes. Check the saved theme on tray restore and relaunch.
- Check text, focus rings, selection, unread markers and conflicts in both palettes and Windows contrast mode. Verify switching contrast mode off returns to the chosen theme.
- From the pictured Today list, copy the bank code in one click. Verify the count stays five, no digits appear and the list keeps focus.
- Open Maya, inspect the conflict and insert the suggestion. Verify no send or calendar write, four remaining Today items and twelve unread. Open Leo and verify an empty composer. Return to Maya and verify her draft survived.
- Disconnect Calendar and repeat. Verify no free slot is asserted. Switch accounts during a pending read and check every pane for stale content.
- Put Northline in Travel and Important. Verify Mail counts it once. Silence it and check it stays reachable in All unread while unread.
- Test keyboard-only use at 1280 × 860, 760 × 860 and 480 × 560, plus 200% scaling, high contrast, long names and a multiline draft. Verify no horizontal scrolling, hidden submit button or lost focus.
- Simulate unknown SMS delivery, reminder failure after creation and two windows viewing the same assistant proposal. Verify one external write at most per confirmed action.
