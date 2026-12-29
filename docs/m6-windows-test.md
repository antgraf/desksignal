# DeskSignal M6 — Windows test

This build adds a quick assistant window. Gmail, Google Calendar, SMS, rules, and Jev from earlier builds stay in the same app.

## Before you start

- Windows 10 or 11, 64-bit.
- [Install the separate Messages plugin](plugins/README.md) only for text tests. Skip those checks for a base-only build.
- The programs are not code-signed. If Windows says the PC is protected, choose **More info**, then **Run anyway**.
- Chat needs an OpenAI-compatible base URL and a model id. A cheap model id from your provider is enough. DeskSignal does not require a particular vendor.
- Ollama is optional. If you use it, start Ollama and keep the suggested local URL `http://127.0.0.1:11434/v1`, then enter the model id you pulled.
- Do not put the chat API key, Gmail secrets, or message bodies in the repository.

## Save chat settings

1. Start `DeskSignal.exe` and open it from the tray. On the **Today** preview, choose **Live controls**.
2. Choose **Open assistant**, or use **Open assistant** on the tray menu.
3. Leave **OpenAI-compatible cloud** selected. Enter the base URL and model id. Choose **Save chat settings**.
4. Paste the chat API key and choose **Save chat key**.
5. **Pass:** the window says the key is saved. Windows Credential Manager holds `chat.api_key` under `DeskSignal`. The key is not in `%LOCALAPPDATA%\DeskSignal\desksignal.db`.
6. **Remove chat key** clears it from Credential Manager.

## Chat and tools

1. Connect Gmail, Google Calendar, and Google Messages as in the earlier notes if you want live data.
2. Enable chat sharing in Connections for the active provider. Ask the assistant to list recent mail and recent texts.
3. **Pass:** the reply refers to messages DeskSignal already stored. A verification code is not repeated in the chat transcript.
4. Send yourself a message whose text contains a labeled code, for example `Your verification code is 482193`. Ask the assistant to show the latest code.
5. **Pass:** the assistant window shows the code with **Copy code**. The transcript says a code is ready. It does not print the digits.
6. Ask the assistant to list upcoming calendar events.
7. Ask it to create a short event a few minutes from now.
8. **Pass:** the event is not created until you choose **Confirm**. After confirm, it appears in Google Calendar and a local reminder is stored.
9. Open one thread in Live controls, then ask it to draft an SMS reply.
10. **Pass:** nothing is sent until you choose **Confirm**. Dismiss leaves the conversation unchanged.

## Ollama

1. Select **Ollama (local)**, save the local base URL and a model id you have pulled, and send a short chat.
2. **Pass:** a reply arrives without a cloud chat key.

## Also check

- Gmail connect, rules, and **Copy code** still work as in the M3 notes.
- Google Calendar connect, event create, and a local reminder still work as in the M4 notes.
- Jev key save, rule-miss classification, and the no-key queue still work as in the M5 notes.
- SMS list, read, send, and sign-out still work.
- Quit stops the Messages helper.
- Settings and the database stay in `%LOCALAPPDATA%\DeskSignal`. Do not copy that folder into the repository.
