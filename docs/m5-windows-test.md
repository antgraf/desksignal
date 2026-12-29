# DeskSignal M5 — Windows test

This build classifies Gmail and SMS that miss a one-click rule. Gmail, Google Calendar, and SMS from earlier builds stay in the same window.

## Before you start

- Windows 10 or 11, 64-bit.
- [Install the separate Messages plugin](plugins/README.md) only for text tests. Skip those checks for a base-only build.
- The programs are not code-signed. If Windows says the PC is protected, choose **More info**, then **Run anyway**.
- A Vercel AI Gateway key is optional for the first pass. Without a key, DeskSignal uses rules only and queues misses.
- Do not put the Gateway key, Gmail secrets, or message bodies in the repository.

## Save the Gateway key

1. Start `DeskSignal.exe` and open it from the tray. On the **Today** preview, choose **Live controls**.
2. In **Jev filtering**, paste an AI Gateway key and choose **Save Gateway key**.
3. **Pass:** the section says the key is saved. Windows Credential Manager holds `gateway.api_key` under `DeskSignal`. The key is not in `%LOCALAPPDATA%\DeskSignal\desksignal.db`.
4. **Remove Gateway key** clears it from Credential Manager.

In **Settings**, leave **Cloud Jev** selected. Choose **Save settings** after changing the classifier. **Local classifier** is a stub that keeps rules-only behavior and queues misses.

## Mail

1. Connect Gmail as in the M3 notes and choose **Refresh mail**.
2. On a sender that has no rule, wait for a new message that is ordinary marketing, or use a synthetic promo you send yourself.
3. **Pass:** with a working Gateway key, a confident noise message is marked `silence` and does not notify. A verification-code message still shows **Copy code**. The code is not required for this check to use a live inbox; a labeled code such as `Your verification code is 482193` is enough.
4. **Silence sender** still wins over Jev. Later mail from that sender stays `silence`.
5. Without a Gateway key, unmatched mail stays on the previous rules (`otp` or `notify`) and **Jev filtering** shows a queued count.

## SMS

Enable filtering for the active provider under **Connections** after configuring Jev.

1. Sign in to Google Messages as in the M2 notes.
2. Receive a text that is not a code. **Pass:** Incoming shows an action such as `notify` or `silence`.
3. Receive a text whose body contains a verification code. **Pass:** **Copy code** copies it.
4. Choose **Silence sender** on a noisy text. **Pass:** later texts from that sender are `silence` and do not notify.

## Also check

- Google Calendar connect, event create, and a local reminder still work as in the M4 notes.
- SMS list, read, send, and sign-out still work.
- Quit stops the Messages helper.
- Settings and the database stay in `%LOCALAPPDATA%\DeskSignal`. Do not copy that folder into the repository.
