> Historical M1 guide. For current installation see [Plugins](plugins/README.md).

# DeskSignal M1 — Windows test

This build is the tray skeleton. It starts `desksignal-messages.exe` and shows the helper state. It does not yet open the Google Messages sign-in window, list texts, or send them.

## Before you start

- Windows 10 or 11, 64-bit. Windows 11 already includes WebView2. The app uses it for its own window.
- Keep `DeskSignal.exe` and `desksignal-messages.exe` in the same folder.
- Close messages.google.com in other browsers, and close any Google Messages helper window that is already open. Only one helper can run.
- The programs are not code-signed. If Windows says the PC is protected, choose **More info**, then **Run anyway**.

## Run it

1. Unzip the folder and start `DeskSignal.exe`.
2. Look for the DeskSignal icon in the tray. Left-click it, or use **Open DeskSignal**. On the **Today** preview, choose **Live controls**.
3. The window should show the Messages helper state and a helper version.
4. **Refresh status** asks the helper again over stdin/stdout.
5. Closing the window hides it. **Quit** on the tray menu exits DeskSignal and stops the helper.

## What the state means

| State | What to expect |
|---|---|
| `ready` | The helper is signed in and paired, from an earlier session on this PC. |
| `signed_out` or `pairing` | The helper started. This build does not open the sign-in window yet. |
| `helper_missing` | `desksignal-messages.exe` is not beside `DeskSignal.exe`. |
| `fatal` | Read the detail line. `already_running` means another helper is open. |
| `stopped` | The helper exited. DeskSignal starts it again. |

A previously paired phone should come back as `ready` without a new sign-in. If the helper profile was never signed in, `signed_out` is the expected result for this milestone.

## Settings

- **Launch at login** writes the Windows startup entry.
- **Notifications** must be on for **Test notification**.
- **Helper path** can point at `desksignal-messages.exe`. Leave it empty to use the copy beside the app. Restart DeskSignal after changing the path.
- Choose **Save settings**. Verify that `%LOCALAPPDATA%\DeskSignal\settings.json` contains the changed preferences. Defaults are omitted. Runtime data stays in `desksignal.db`.
- On upgrade, check that existing preferences survive the first launch and restart. Edit notifications in the main window, save a model in the assistant, then save the main window and verify both changes survive a restart.
- The helper's Google session stays in `%LOCALAPPDATA%\DeskSignal\MessagesProfile`. Do not copy that folder into the repository.

## Pass

- The tray icon appears and the window opens from it.
- The helper state is one of the helper's real states, not a crash.
- Refresh status returns the same state and a version.
- A test notification appears when notifications are on.
- Quit removes the tray icon and the helper process.
