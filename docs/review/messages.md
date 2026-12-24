# Messages helper reliability review

Baseline `7dfaeaa`. All paths below start in [sms-web-helper](../../sms-web-helper/). The [helper contract](../../sms-web-helper/README.md) says a send error means nothing was sent. An uncertain send must return `unknown` and callers must never retry it automatically.

These are code observations and proposed fixes. Isolated Node probes of the bridge confirmed the timeout classification, number comparison and notification suppression below. They did not run WebView2 or contact a phone. Use the intercepted page in `page/test/bridge.test.js` and `page/test/fixture.html` for regression tests. From `sms-web-helper`, run `dotnet test` with .NET 10, then run `npm ci` and `npm test` under `page` with Node 22 and Chrome.

## MSG-1 · P1 · A lost click acknowledgement can invite a duplicate send

**Evidence and trigger.** In `page/bridge.js:267–285,349–374`, `hostInput` emits a click request and rejects with `not_sent` after five seconds. In `src/Helper/HelperWindow.cs:180–207`, `DeliverInputAsync` dispatches mouse release before posting the acknowledgement. If that acknowledgement is delayed after a successful click, `send` propagates a clean failure. Even with an acknowledgement, a slow page that keeps the draft visible for 2.5 seconds without a new outgoing bubble can produce the same claim. The caller may send again.

**Change.** Track whether the final click has been requested. From that point on, return confirmed status when available and `unknown` for ambiguous outcomes, including host timeouts and exceptions. Avoid clearing a draft that may now belong to the user. Keep explicit pre-click refusals.

**Acceptance.** In the Playwright input loop perform the click once, then withhold only its acknowledgement. Separately delay the fixture's draft clearing and bubble rendering past 2.5 seconds. In both cases expect one entry in `sends`, no error and confirmed success or `unknown`. An existing draft must still yield `draft_present` and zero clicks.

## MSG-2 · P1 · A thread switch can redirect a reply or mislabel a read

**Evidence and trigger.** `page/bridge.js:204–231,343–360,409–413` checks the requested path once in `openConversation`. If the visible helper switches from thread 42 to 44 while 42 is still loading, the global compose query can resolve against 44. The later `threadPath` snapshot then validates 44 against itself. Likewise, switching during `recentReady` can return 44's bubbles labeled as 42.

**Change.** Bind the operation to the requested account path and thread before waiting for content. Recheck after asynchronous waits, before typing, before clicking and before extracting messages or status. Abort on a mismatch and preserve the other draft. Apply MSG-1 after click dispatch.

**Acceptance.** In the fixture, display path 42 with no compose box or messages, then open a writable 44 during loading. Assert no text insertion or click in 44 and an interrupted send. Switch during the read stability delay and require an error without 44's content. Retain the back-to-back send test.

## MSG-3 · P1 · Number matching can approve another recipient

**Evidence and trigger.** This affects `send` with `to`, including sample `sendto`. In `page/bridge.js:318–335`, `openNewThread` considers +1 212 555 0100 equal to +1 646 555 0100 because only the last seven digits count. For names, `src/Sample/Program.cs:80–85` repeats the search with `allowContactMatch: true`. The second result can differ from the name the user confirmed. Either path can send to an unintended contact.

**Change.** Require an unambiguous full number match after normalization. For a saved name, return a stable conversation identifier with the proposed recipient and bind confirmation to that exact conversation and label. Reject changed, empty or conflicting results. Update the protocol README, `src/Client/MessagesHelper.cs:80–85,158–161`, `src/Client/Models.cs` and the sample together.

**Acceptance.** Set fixture `newHeader` to the conflicting number above, then test changing a saved contact between attempts. Require zero sends in both cases. A formatted exact match and an unchanged explicitly confirmed contact should each send once. Extend `tests/Tests/ClientTests.cs` to check confirmation data survives the round trip.

## MSG-4 · P2 · A late notification can lose the full message

**Evidence and trigger.** In `page/bridge.js:62–85,138–157`, `scanList` emits a snippet after 2.5 seconds. For 15 seconds after that, `onNotification` drops a matching prefix from the same conversation. A list preview of “code” can suppress “code 123456”. The full text never reaches the host. An unrelated message sharing that prefix can also disappear.

**Change.** Preserve full notifications whenever the earlier event has less information. Prefer stable source IDs when available. Without reliable identity, deliver the full notification separately and document possible duplicates. If using replacement events, update the Rust consumer and persistence tests in the same change.

**Acceptance.** Emit a list-only preview, wait until its event arrives, then issue a longer notification for the same conversation inside the window. Verify the host receives the full text. Cover two distinct messages sharing a prefix and preserve the existing notification-first and identical-message cases.

## MSG-5 · P2 · A malformed event can leave .NET calls waiting indefinitely

**Evidence and trigger.** In `src/Client/MessagesHelper.cs:94–151,183–195`, `ReadAsync` catches JSON parsing failures but dispatches outside that catch. A valid JSON message event with an invalid `receivedAt` fails conversion to the `DateTimeOffset` in `src/Client/Models.cs:5`. The reader faults before setting `_ended` or settling pending calls. Calls without cancellation can wait forever and disposal awaits the faulted reader.

**Change.** Validate event shapes and handle conversion failures per event. Guarantee reader shutdown cleanup in a finally block. Settle pending sends as `unknown`, fail other outstanding work and report stopped once if the reader terminates.

**Acceptance.** In `tests/FakeHelper/Program.cs`, emit a malformed timestamp before a valid reply. In `tests/Tests/ClientTests.cs`, bound waits and assert that the reply arrives and a later call succeeds. Also terminate the stream with pending work and check that calls settle, stopped fires once and disposal completes.
