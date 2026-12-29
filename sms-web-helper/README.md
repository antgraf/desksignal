# DeskSignal Messages helper

> Text messaging ships as an [optional native plugin](../docs/plugins/README.md). The base app skips text features. Plugin pairing is independent of Gmail and Calendar OAuth.

Reads and sends SMS/RCS from a Windows desktop app by running the official Google Messages web client in its own WebView2 window. The phone needs nothing beyond Google Messages.

```
Your app  <- JSON lines over stdin/stdout ->  desksignal-messages.exe  ->  messages.google.com  ->  phone
```

**Status:** on a Windows PC with a paired phone, sign-in, listing, reading and sending all worked, and reading is prompt. The day-long run is postponed until the first prototype is ready. See [What has been tested](#what-has-been-tested).

> [Proposed plugin mode](../docs/plugins/README.md) is a future host integration. The standalone protocol and launch instructions below remain current.

## Try it

You need Windows 10 or 11 (64-bit) and an Android phone that uses Google Messages. Windows 11 already includes the WebView2 Runtime; on Windows 10 the helper tells you if it is missing.

Unzip `desksignal-messages-win-x64.zip` into a normal folder. The programs are not code-signed, so Windows may show "Windows protected your PC". Choose **More info**, then **Run anyway**.

### 1. Sign in

1. Close messages.google.com in your other browsers. Only one can be active at a time.
2. Run `desksignal-messages.exe`. Sign in with the phone's Google account and confirm the pairing on the phone.
3. **Pass:** your conversations appear and the title says "ready". Close the window, run it again, and it should reach "ready" without a new sign-in.

If Google says the browser may not be secure, stop here and note the exact text. That is the main thing this POC has to find out.

### 2. Receive

1. Close the helper window, then run `desksignal-messages-sample.exe`. It starts the helper in the background.
2. Wait for `State: ready`. Have someone send you SMS and RCS messages, including a long one, two in quick succession, and one in a group.
3. **Pass:** each appears once within about 5 seconds, with the right sender and full text.

### 3. Send

```
list
read 1
send 1 Testing from my PC
sendto +12125550100 Hello
```

`list` numbers your conversations, and `read` and `send` use those numbers. `read` and `send` open the conversation, which can mark it as read on the phone.

**Pass:** the phone shows each message exactly once. If the sample says "Not confirmed", check the phone before sending again.

### 4. Leave it running

This check is postponed until the first prototype is ready. When it runs, keep the sample open for a day, including a PC sleep and some time with the phone offline. `desksignal-soak.log`, next to the program, records states and message counts. It holds no names or message text, so it is safe to share.

### Afterwards

`signout` clears the helper's Google sign-in from this PC. To end the session on Google's side too, remove it from the device list in Google Messages on the phone and in your Google Account's security page. The browser profile is in `%LOCALAPPDATA%\DeskSignal\MessagesProfile`; treat it like a signed-in browser.

## Use it from your app

**.NET:** reference `src/Client`.

```csharp
await using var helper = new MessagesHelper("desksignal-messages.exe");
helper.MessageReceived += m => Console.WriteLine($"{m.From}: {m.Text}");
helper.StateChanged += async s => { if (s == "signed_out") await helper.ShowAsync(); };
helper.Start();
```

**Anything else:** start `desksignal-messages.exe --stdio` and exchange one UTF-8 JSON object per line. The helper exits when its stdin closes.

```json
{"id":7,"method":"send","params":{"accountPath":"/web/u/0","conversationId":"42","text":"Thanks!"}}
{"id":7,"result":{"status":"sent","messageId":"...","kind":"rcs","conversationId":"42"}}
{"event":"message","conversationId":"42","from":"Alex","text":"Your code is 123456","source":"notification","receivedAt":"2026-12-22T22:24:00.000Z"}
```

| Method | Params | Result |
|---|---|---|
| `status` | | `state`, `version` |
| `show`, `hide` | | Opens or hides the Google Messages window |
| `conversations.list` | `limit` | `conversations` that the page has loaded, each with `accountPath` and `conversationId` |
| `messages.list` | `accountPath`, `conversationId`, `limit` | Required `conversationId` matching the request and required `messages` array. Returns the newest messages the page has loaded, oldest first, as soon as they are on screen |
| `send` | `accountPath` and `conversationId` or `to`, `text`, optional `confirmation` for saved contacts | `status`, `messageId`, `kind`, `conversationId` |
| `sign_out` | | Clears the helper's browser profile |

**Events**

- `state`: `loading`, `signed_out`, `pairing`, `ready`, `phone_offline`, `paused`, `in_use_elsewhere`, `network_error` or `layout_changed`. Reading and sending work only in `ready`.
- `message`: a new incoming message.
- `warning`: `navigation_blocked` or `sign_in_rejected`.
- `fatal`: `webview2_missing`, `already_running`, `browser_failed` or `browser_exited`. The helper then exits; start it again if you want to continue.

**Send status**

- `sent`, `delivered`, `read` or `failed`, as Google Messages shows it.
- `accepted`: it is in the conversation, but no delivery status is shown.
- `unknown`: it may have been sent. This includes a lost click acknowledgement, a thread switch after dispatch or an inconclusive page update. **Never resend automatically**, because the person could get it twice. Check the conversation first.

An `error` reply to `send` means nothing was sent. Codes: `invalid`, `not_ready`, `not_found`, `not_sent`, `read_only`, `draft_present`, `recipient_unverified`, `interrupted`, `layout_changed`, `internal`.

Pass the listed `accountPath` unchanged alongside the conversation ID on every read and reply. In .NET, pass `accountPath: conversation.AccountPath` to `ListMessagesAsync` and `SendAsync`. A changed account path or thread before dispatch returns `interrupted`. Legacy requests omitting the path use the account active when the page receives the request and cannot detect an earlier switch. Account paths identify web slots and can be reused after sign-out. Discard cached conversations on session loss.

The helper does not erase an unconfirmed draft. If host input times out before reaching the page, the page guards against late delivery and refuses further automated input until acknowledgement or page reload. Check the conversation before taking any further action.

**Sending by number.** Use the full number including country code. The helper compares all digits after removing formatting. A missing or mismatching number returns `recipient_unverified`. Only a saved name can offer a confirmation. Show the proposed recipient and number to the user. After explicit approval repeat the same request with the returned `confirmation` object unchanged. A changed name or account-specific conversation path aborts the send. If there is no confirmation object, stop and check the conversation manually.

```json
{"id":8,"method":"send","params":{"to":"+12125550100","text":"Hello"}}
{"id":8,"error":{"code":"recipient_unverified","message":"The opened conversation does not show this number. Nothing was sent.","recipient":"Alex","confirmation":{"recipient":"Alex","threadPath":"/web/u/0/conversations/77"}}}
{"id":9,"method":"send","params":{"to":"+12125550100","text":"Hello","confirmation":{"recipient":"Alex","threadPath":"/web/u/0/conversations/77"}}}
```

The former `allowContactMatch` flag no longer authorizes a saved name. Update .NET callers to pass `MessagesException.Confirmation` as the third argument to `SendToNumberAsync` after approval. Deploy matching helper and client versions.

## Limits

- Text only: no attachments, reactions or group management.
- It depends on Google's page. Every selector is at the top of `page/bridge.js`, and `layout_changed` is reported when the page is not recognized. That can also appear briefly on an unfamiliar sign-in step.
- It is unofficial automation of the official Google Messages website. That can conflict with Google's Terms of Service and can put the account at risk. Sends stay user-initiated.
- Google Messages must have message previews on, otherwise the text is only "New message".
- Messages without a notification, such as muted conversations, are picked up from the conversation list (`source: "list"`). Their text can be shortened, and several arriving together may be reported as one.
- A paused session is reloaded once every 10 minutes at most. If it stays `paused`, someone has to open the window.
- Accounts that sign in through a company's own login page are not supported.
- Dialogs are recognized by their English text, so the helper runs the page in English.

## Build and test

Needs the .NET 10 SDK, Node 22 and Chrome. Everything builds on Windows or Linux; the helper runs only on Windows.

```bash
dotnet test
(cd page && npm ci && npm test)
./publish.sh      # dist/desksignal-messages-win-x64.zip
```

Set `CHROME_PATH` if Playwright does not find Chrome. Run the helper with `--devtools` to inspect the page.

## What has been tested

| Test | Result |
|---|---|
| Windows PC, signed-in phone | Sign-in, pairing, listing, reading and sending worked. After the second build, reading was much faster and the reply was sent. Pairing survived closing the helper |
| Page script against a stand-in page in Chrome | 24 tests cover recipient and account changes, delayed delivery and lost click acknowledgements. The stand-in ignores script-made clicks and Enter, as Google Messages does |
| Client library and the helper's request handling | 20 tests pass |
| The packaged programs with the real WebView2 Runtime 159, under Wine on Linux | Receive, list, read, send, refusals, pause recovery, sign-out and offline start work against the stand-in page |

The day-long run is postponed until the first prototype is ready. Under Wine the window stayed blank and the browser process stopped after about 25 seconds. Those did not happen on the Windows PC.
