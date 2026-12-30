# DeskSignal M3 — Windows test

This build connects Gmail, applies one-click rules, and copies a one-time code. SMS from the previous build stays in the same window.

## Before you start

- Windows 10 or 11, 64-bit.
- [Install the separate Messages plugin](plugins/README.md) only for text tests. Skip those checks for a base-only build.
- Gmail IMAP must be on for the account: Gmail settings → Forwarding and POP/IMAP → Enable IMAP.
- The programs are not code-signed. If Windows says the PC is protected, choose **More info**, then **Run anyway**.
- Do not put client secrets, refresh tokens, or message bodies in the repository.

## Bring-your-own Google OAuth

For the [Google pilot](google-pilot.md#add-the-other-service), use **Connect Google**. With Calendar already connected, choose **Connect Gmail** and approve inbox access. Verify Calendar remains connected and no client ID, secret or app password prompt appears. For the legacy IMAP tests below, choose **Advanced Google setup** if available and expand **Advanced Gmail setup**.

1. In Google Cloud, create a project. Enable the Gmail API if the console asks.
2. Configure the OAuth consent screen as External / Testing. Add your Gmail address as a test user. Add the scope `https://mail.google.com/`.
3. Create an OAuth client of type **Desktop app**. Copy the client ID and client secret.
4. Start `DeskSignal.exe` and open it from the tray. Choose **Connections** in the workspace.
5. Enter the Gmail address, client ID, and client secret. Choose **Connect with Google**.
6. Approve access in the browser. The local page directs you back to DeskSignal to verify sign-in.
7. **Pass:** DeskSignal shows **Connected as** that address. Tokens are in the Windows Credential Manager under `DeskSignal`, not in `%LOCALAPPDATA%\DeskSignal\desksignal.db`.

Testing-mode refresh tokens can expire after seven days. Connect again if Gmail asks you to sign in.

## App password fallback

1. If you cannot create an OAuth client, create a Google app password and use **Connect with app password**.
2. **Pass:** the inbox loads the same way.

## Rules and OTP

1. Choose **Mail → Refresh mail**. Recent inbox rows show sender, subject, and a short snippet. The full body is not stored.
2. Send yourself a message whose subject or text contains a verification code, for example `Your verification code is 482193`.
3. **Pass:** the row masks the digits and **Copy code** puts it on the clipboard. A notification says a Gmail code is ready. It does not include the message body.
4. Open a marketing message, choose **Silence sender**, verify the address and choose **Apply rule**.
5. **Pass:** that sender's rule appears under **Rules & filtering → Mail rules**, and later mail from them is marked `silence` and does not notify.
6. **Always notify** and **Treat as code** are the other one-click rules. **Remove** deletes a rule.

## Disconnect

1. Choose **Connections → Disconnect Gmail**.
2. **Pass:** the inbox and rules disappear, password fields are empty, and Gmail credentials are gone from Credential Manager. Calendar credentials are unaffected.
3. Sign in to a second test account. Verify that no mail or rules from the first account appear. Disconnect hides cached data and retains it locally for that account. SQLite stores senders, subjects, snippets and extracted codes. Use synthetic messages for this test.

## Also check

- SMS sign-in, receive, read, and send still work.
- Quit stops the Messages helper.
- Settings and the database stay in `%LOCALAPPDATA%\DeskSignal`. Do not copy that folder, or any token, into the repository.
