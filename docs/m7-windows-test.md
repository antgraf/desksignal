# DeskSignal M7 — Windows install check

Test the separate host and optional Google Messages archives, license notices and install guide.

## Before you start

- Windows 10 or 11, 64-bit.
- Use the two archives from the same approved build.
- The programs are unsigned. Check the source of the zip before opening it.
- Use a fresh Windows profile or one that has never acknowledged the warning. Resetting preferences leaves the acknowledgment intact.
- Do not put secrets, tokens, or message bodies in the repository.

## Install

1. Extract the host alone outside any checkout. Verify it starts without any text features or account warning. Quit, then extract the plugin zip into the host folder.
2. Confirm `README.md`, `LICENSE`, `NOTICE`, `THIRD_PARTY_NOTICES.md`, and `licenses\` are present.
3. Start `DeskSignal.exe`, open it from the tray and choose **Live controls** from the **Today** preview.
4. **Pass:** the first-run card **Google Messages account risk** is visible. It says web automation can conflict with Google's Terms of Service and can put the account at risk. It also says a text is sent only when you choose Send or Confirm.
5. Choose **I understand the account risk**.
6. **Pass:** the first-run card goes away. The Messages section still says sends stay under your control.
7. Quit and start DeskSignal again. Reopen **Live controls**.
8. **Pass:** the first-run card does not return. The standing Messages warning remains.

## Friend setup

Follow [`install.md`](install.md) for:

1. Google Messages pairing
2. Gmail bring-your-own OAuth, or the app-password fallback
3. Google Calendar bring-your-own OAuth
4. Optional TypeSafe API key for Jev
5. Optional assistant chat key or Ollama

## Also check

- Gmail connect, rules, and **Copy code** still work as in the M3 notes.
- Google Calendar connect, event create, and a local reminder still work as in the M4 notes.
- Jev key save, rule-miss classification, and the no-key queue still work as in the M5 notes.
- Assistant chat, local code copy, and confirm-before-send still work as in the M6 notes.
- SMS list, read, send, and sign-out still work.
- Quit stops the Messages helper.
- Settings and the database stay in `%LOCALAPPDATA%\DeskSignal`. Do not copy that folder into the repository.
