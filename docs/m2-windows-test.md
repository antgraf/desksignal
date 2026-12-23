# DeskSignal M2 — Windows test

This build signs in to Google Messages, stores incoming texts, lists and reads conversations, sends a reply, and signs out. The tray shows the helper state.

## Before you start

- Windows 10 or 11, 64-bit, with an Android phone that uses Google Messages.
- Keep `DeskSignal.exe` and `desksignal-messages.exe` in the same folder.
- Close messages.google.com in other browsers, and close any Google Messages helper that is already open. Only one can be active.
- The programs are not code-signed. If Windows says the PC is protected, choose **More info**, then **Run anyway**.
- Turn on message previews in Google Messages on the phone, otherwise incoming text is only "New message".

## Sign in

1. Start `DeskSignal.exe` and open it from the tray.
2. Choose **Open Google Messages**. Sign in with the phone's Google account and confirm on the phone.
3. **Pass:** the state becomes `ready`. The tray tooltip says SMS ready.
4. If a previous session is still signed in, `ready` can appear without a new sign-in.

## Receive

1. Leave DeskSignal running. Have someone send an SMS and an RCS message.
2. **Pass:** each appears under **Incoming**, and a notification appears when notifications are on.
3. Incoming rows are stored in `%LOCALAPPDATA%\DeskSignal\desksignal.db`. Do not copy the helper profile.

## Read and reply

1. Choose **List conversations**, then open one. Opening it can mark it as read on the phone.
2. Send a short reply.
3. **Pass:** the phone shows that reply once.
4. If DeskSignal says **Not confirmed**, check the phone before sending again. It will not resend by itself.

## Sign out

1. Choose **Sign out**.
2. **Pass:** the state returns to `signed_out`, and **Open Google Messages** asks you to sign in again.
3. To end the session on Google's side too, remove it in Google Messages on the phone and in the Google Account security page.

## Also check

- The tray menu can open DeskSignal, open Google Messages, and quit.
- Quit stops the helper.
- Settings and the database stay in `%LOCALAPPDATA%\DeskSignal`. The Google session stays in `%LOCALAPPDATA%\DeskSignal\MessagesProfile`. Do not put that folder in the repository.
