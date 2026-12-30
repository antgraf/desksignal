# DeskSignal M5 — Windows test

This build classifies Gmail and SMS that miss a one-click rule. Gmail, Google Calendar, and SMS from earlier builds stay in the same window.

## Before you start

- Windows 10 or 11, 64-bit.
- [Install the separate Messages plugin](plugins/README.md) only for text tests. Skip those checks for a base-only build.
- The programs are not code-signed. If Windows says the PC is protected, choose **More info**, then **Run anyway**.
- A TypeSafe API key is optional for the first pass. Without a key, DeskSignal uses rules only and queues misses.
- Do not put the TypeSafe key, Gmail secrets, or message bodies in the repository.

## Save the TypeSafe key

1. Start `DeskSignal.exe` and open it from the tray. Choose **Rules & filtering** in the workspace.
2. Check **Jev filtering** on a fresh launch. It should show the key status without an internal error. Open the assistant from the tray and check that both windows hide and reopen normally.
3. Choose **Get a key from TypeSafe** and verify the browser opens [the TypeSafe console](https://console.typesafe.ai/keys). Paste the key in **TypeSafe API key** and choose **Save TypeSafe key**.
4. **Pass:** the section says the key is saved. Windows Credential Manager holds `typesafe.api_key` under `DeskSignal`. The key is not in `%LOCALAPPDATA%\DeskSignal\desksignal.db`.
5. **Remove TypeSafe key** clears it from Credential Manager. Save it again for the live tests.

In **Settings**, leave **Cloud Jev** selected. Choose **Save settings** after changing the classifier. **Local classifier** is a stub that keeps rules-only behavior and queues misses.

## Mail

1. Connect Gmail using **Connect Google** with mail sharing enabled, or use advanced IMAP with **Cloud Jev** selected. Choose **Mail → Refresh mail**.
2. On a sender that has no rule, wait for a new message that is ordinary marketing, or use a synthetic promo you send yourself.
3. **Pass:** with a working TypeSafe key, a confident noise message is marked `silence` and does not notify. A verification-code message still shows **Copy code**. The code is not required for this check to use a live inbox; a labeled code such as `Your verification code is 482193` is enough.
4. Open the message and choose **Silence sender → Apply rule**. The rule still wins over Jev. Later mail from that sender stays `silence`.
5. Without a TypeSafe key, unmatched mail stays on the previous rules (`otp` or `notify`) and **Jev filtering** shows a queued count.
6. Add a sender rule for queued mail, save the key, then refresh mail. The new rule should win. Only unmatched mail for the connected inbox should be retried. Repeat after disconnecting Gmail and verify that the mail worker clears pending requests without sending them.

## SMS

After signing in and saving the key and settings, enable **Filter new texts** under **Connections**. Confirm it names TypeSafe Jev, `jev-latest` and `https://api.typesafe.ai/v1/systemone`.

1. Sign in to Google Messages as in the M2 notes.
2. Receive a text that is not a code. **Pass:** Open a row under **Texts → Incoming** and check for an action such as `notify` or `silence`.
3. Receive a text whose body contains a verification code. **Pass:** **Copy code** copies it.
4. Open a noisy text in Incoming and choose **Silence sender → Apply rule**. **Pass:** later texts from that sender are `silence` and do not notify.

## Also check

- Google Calendar connect, event create, and a local reminder still work as in the M4 notes.
- SMS list, read, send, and sign-out still work.
- Quit stops the Messages helper.
- Settings and the database stay in `%LOCALAPPDATA%\DeskSignal`. Do not copy that folder into the repository.
