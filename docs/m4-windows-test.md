# DeskSignal M4 — Windows test

This build creates Google Calendar events and local reminders. For the [Google pilot](google-pilot.md#add-the-other-service), use **Connect Google**. With Gmail already connected, choose **Connect Calendar** and verify the inbox stays connected. For the custom client tests below, choose **Advanced Google setup** if available.

## Before you start

- Windows 10 or 11, 64-bit.
- [Install the separate Messages plugin](plugins/README.md) only for text tests. Skip those checks for a base-only build.
- The programs are not code-signed. If Windows says the PC is protected, choose **More info**, then **Run anyway**.
- In the Calendar section, follow the setup links:
  - [Create or pick a Google Cloud project](https://console.cloud.google.com/projectcreate)
  - [Enable the Google Calendar API](https://console.cloud.google.com/apis/library/calendar-json.googleapis.com)
  - [Configure the OAuth consent screen](https://console.cloud.google.com/auth/overview) and add your Google account as a test user
  - [Create a Desktop OAuth client](https://console.cloud.google.com/auth/clients)
- Copy the client ID and client secret. Do not put them in the repository.
- **Test notification** should show a Windows toast. This zip registers DeskSignal for notifications even though it is not installed.

## Connect

1. Start `DeskSignal.exe` and open it from the tray. Choose **Connections** in the workspace.
2. In **Google Calendar**, paste the client ID and client secret, then choose **Save Google client**.
3. Choose **Connect Google Calendar**. Finish sign-in in the browser and allow calendar access.
4. **Pass:** the Calendar section says **Connected**. Tokens stay in the Windows secret store, not in `%LOCALAPPDATA%\DeskSignal\desksignal.db`.

## Create an event and a reminder

1. Choose **Schedule → New event**. Enter a title, a start a few minutes from now, an end after that, and a local reminder of `0` or `1` minute before.
2. Choose **Create event and reminder**.
3. **Pass:** the event appears under **Upcoming** and on Google Calendar. A local reminder row appears.
4. Leave DeskSignal running, including hidden in the tray.
5. **Pass:** when the reminder time arrives, a notification shows the event title. In **Schedule → Reminders**, choose **Refresh calendar** and verify the notification time.

## Also check

- **Disconnect** clears the calendar connection. Creating an event asks you to connect again.
- Settings and the database stay in `%LOCALAPPDATA%\DeskSignal`. The Google session for Messages stays in `%LOCALAPPDATA%\DeskSignal\MessagesProfile`.
- SMS sign-in, receive, read, and send still work as in the M2 notes.

## If sign-in fails

- `redirect_uri_mismatch` means the OAuth client is not a Desktop app.
- An unverified-app warning is expected for a personal Desktop client. Continue with the test user you added.
- If Google does not return a refresh token, disconnect, connect again, and approve access.
- If reconnecting reports an error but Calendar is still connected, verify the active
  account before creating events. Changing the client ID requires signing in again.

## Check event recovery

- Enter `-1` reminder minutes. Verify that the app rejects the value before creating anything.
- If the app reports unconfirmed creation, check Google Calendar before trying again.
- If Google created the event but the local write failed, **Retry local reminder** saves
  only the reminder. Verify a single event and reminder. Retry before quitting because the
  pending reminder is held in memory. **Continue without reminder** dismisses the retry.
