# Install DeskSignal

This guide is for a friend installing DeskSignal from a GitHub release. You do not need the source tree.

DeskSignal is a Windows tray app. It reads Gmail, Google Calendar, and optionally Android SMS/RCS, copies one-time codes, and offers a small assistant. SMS and RCS go through the official Google Messages website, run by `desksignal-messages.exe`.

## Account risk

DeskSignal drives the official Google Messages web client from another program. Google offers no API for that. Using web automation can conflict with Google's Terms of Service and can put the Google account at risk, including a lock or restriction. Use a personal account you are willing to sign in with. DeskSignal sends a text only when you choose **Send reply** or confirm a draft. It does not send messages on its own.

With the optional plugin installed, the first time you open **Connections**, read the warning before pairing Google Messages.

## What you need

- Windows 10 or 11, 64-bit.
- WebView2. Windows 11 already includes it. On Windows 10, install the [Evergreen WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) if DeskSignal says it is missing.
- An Android phone that uses Google Messages, if you want SMS/RCS.
- Your own Google Cloud project for Gmail and Calendar in the public zip. Private pilot builds may offer **Connect Google** instead.
- Optional: a TypeSafe API key for Jev filtering.
- Optional: an OpenAI-compatible chat base URL, model id, and API key, or a local Ollama model.

Do not put passwords, client secrets, API keys, tokens, or message text in GitHub, chat, or this repository.

## Install from GitHub

1. Open the latest DeskSignal release on [GitHub Releases](https://github.com/antgraf/desksignal/releases).
2. Download `DeskSignal-0.1.0-win-x64.zip`.
3. Unzip it into a normal folder, for example `Documents\DeskSignal`. Keep these files together:
   - `DeskSignal.exe`
   - `LICENSE`
   - `NOTICE`
   - `THIRD_PARTY_NOTICES.md`
   - `licenses\`
4. The programs are unsigned. Verify that the zip came from the project’s GitHub release before opening it.
5. Start `DeskSignal.exe`. Left-click the tray icon or choose **Open DeskSignal**. Choose **Connections** in the workspace.
6. If you installed the optional plugin, read the Google Messages account-risk warning and choose **I understand the account risk**.

See the [live workspace guide](https://github.com/antgraf/desksignal/blob/main/docs/ux/live-workspace.md) for controls, limits and recovery. Closing the window hides it. **Quit** on the tray menu exits DeskSignal and stops the Messages helper.

Settings, the local database, and saved keys stay on this PC:

- Preferences in `%LOCALAPPDATA%\DeskSignal\settings.json`
- Local history and the account-risk acknowledgment in `%LOCALAPPDATA%\DeskSignal\desksignal.db`
- Google Messages session: `%LOCALAPPDATA%\DeskSignal\MessagesProfile`
- Gmail, Calendar, TypeSafe, and chat keys: Windows Credential Manager, under `DeskSignal`

Treat the Messages profile like a signed-in browser. Do not copy it, or any key, into the repository.

## Optional Google Messages plugin

Quit DeskSignal. Verify the source and checksum of `DeskSignal-google.messages-0.1.0-win-x64.zip` and extract it into the same folder as `DeskSignal.exe`. Only install trusted packages. They run as your Windows user. Keep this directory private and launch without administrator privileges. Start DeskSignal and open **Connections**. Read the warning before pairing.

History and rules are hidden after a disconnect or restart. AI filtering and chat sharing each require opt-in for the current connection. To remove the plugin, sign out, quit DeskSignal and remove `plugins/google.messages`. Use **Settings → Delete local plugin data** to erase local history and rules across providers and clear the classifier cache.

### Pair your phone

1. On the phone, open Google Messages and turn on message previews. Otherwise incoming text is only "New message".
2. Close messages.google.com in other browsers. Only one web session can be active.
3. In DeskSignal, choose **Open Google Messages**.
4. Sign in with the phone's Google account and confirm the pairing on the phone.
5. **Pass:** the state becomes `ready`. The tray tooltip includes Google Messages.

If a previous session is still signed in, `ready` can appear without a new sign-in.

**Sign out** in DeskSignal clears the helper session on this PC. To end it on Google's side too, remove the session in Google Messages on the phone and on the [Google Account security page](https://myaccount.google.com/security).

## Google sign-in

If **Connect Google** is available, paste the matching Desktop app client secret and choose **Save secret** once on this PC. Select Gmail, Calendar or both. Mail stays local by default. Enable sharing only if you want AI filtering and assistant mail tools to use mail content. Choose **Continue with Google**, finish sign-in in your browser and check each service in **Connections**. Skip advanced setup for services you connected.

If Calendar is already connected, choose **Connect Gmail** in that same panel. If Gmail is connected, choose **Connect Calendar**. Approve the new permission in the browser. DeskSignal reuses the saved client and keeps the first service connected.

For custom credentials, choose **Advanced Google setup**. Builds without **Connect Google** show the advanced setup sections below directly.

## Gmail with your own OAuth client

Advanced Gmail setup requires IMAP access.

1. Create or pick a [Google Cloud project](https://console.cloud.google.com/projectcreate).
2. Configure the [OAuth consent screen](https://console.cloud.google.com/auth/overview) as External / Testing. Add your Gmail address as a test user. Add the scope `https://mail.google.com/`.
3. Create an [OAuth client](https://console.cloud.google.com/auth/clients) of type **Desktop app**. Copy the client ID and client secret.
4. In **Gmail → Advanced Gmail setup · IMAP**, enter the Gmail address, client ID, and client secret. Choose **Connect with Google**.
5. Approve access in the browser. The local page directs you back to DeskSignal.
6. **Pass:** DeskSignal shows **Connected as** that address.

Testing-mode refresh tokens can expire after seven days. Connect again if Gmail asks you to sign in.

If you cannot create an OAuth client, a Google app password is the fallback: **Connect with app password**.

You can reuse the same Desktop client for Calendar if that project also has the Calendar API enabled. Paste the client ID and secret in each section. DeskSignal stores them separately.

## Google Calendar with your own OAuth client

1. Use the same Google Cloud project, or create one.
2. [Enable the Google Calendar API](https://console.cloud.google.com/apis/library/calendar-json.googleapis.com).
3. Configure the OAuth consent screen and add your Google account as a test user.
4. Create a Desktop OAuth client if you do not already have one.
5. In **Google Calendar → Advanced Calendar setup**, paste the client ID and client secret, then choose **Save Google client**.
6. Choose **Connect Google Calendar**. Finish sign-in in the browser and allow calendar access.
7. **Pass:** the Calendar section says **Connected**.

`redirect_uri_mismatch` means the OAuth client is not a Desktop app. An unverified-app warning is expected for a personal Desktop client. Continue with the test user you added.

## Jev filtering

Jev is optional. Without a key, local rules still work. DeskSignal queues unmatched mail eligible for AI filtering. After you save a key, the next successful mail sync retries queued mail for the connected inbox. DeskSignal discards pending classification requests for disconnected or replaced inboxes.

1. In **Rules & filtering → Jev filtering**, choose **Get a key from TypeSafe** to open the [TypeSafe console](https://console.typesafe.ai/keys). Create an API key.
2. In **Jev filtering**, paste the key and choose **Save TypeSafe key**.
3. In **Settings → Jev filtering**, select **Cloud Jev** and choose **Save settings** if you changed it.
4. **Pass:** the section says the key is saved. Credential Manager holds `typesafe.api_key` under `DeskSignal`. The key is not in `desksignal.db`.

With **Connect Google**, enable mail sharing during sign-in. Advanced IMAP accounts use the classifier selected in Settings. For new texts, turn on filtering under **Connections** after saving settings and the key.

DeskSignal sends eligible messages directly to `https://api.typesafe.ai/v1/systemone` after redacting detected codes and secrets. Redaction can miss sensitive information. [TypeSafe pricing and retention terms](https://typesafe.ai/pricing) apply.

If you used an earlier build, create a TypeSafe key. DeskSignal leaves old Vercel keys untouched and ignores them in settings backups. **Remove TypeSafe key** clears only the TypeSafe credential.

## Assistant chat key

The assistant is optional.

1. Choose **Assistant**, or use the tray menu.
2. Leave **OpenAI-compatible cloud** selected.
3. Enter the provider base URL and a model id from that provider. A cheap model is enough. DeskSignal does not require a particular vendor. `https://api.openai.com/v1` is only an example.
4. Choose **Save chat settings**.
5. Paste the chat API key and choose **Save chat key**.
6. **Pass:** Credential Manager holds `chat.api_key` under `DeskSignal`. The key is not in `desksignal.db`.

Ollama is optional. Start Ollama, keep `http://127.0.0.1:11434/v1`, and enter a model id you pulled. A local model does not need a cloud chat key.

The assistant can list mail, texts, and events. Creating a calendar event or sending a text waits until you choose **Confirm**.

## After install

- If Google Messages is missing from Connections, check that `plugins/google.messages/plugin.json` and `plugins/google.messages/desksignal-messages.exe` are under the app directory. Loose helpers and saved helper paths are ignored.
- If the state is `in_use_elsewhere`, close Messages in other browsers and refresh.
- If a send says **Not confirmed**, check the conversation before sending again. DeskSignal will not resend by itself.
- License texts for DeskSignal and the bundled libraries are in `LICENSE`, `THIRD_PARTY_NOTICES.md`, and `licenses\`.

## Uninstall

1. Quit DeskSignal from the tray.
2. Delete the unzipped folder.
3. If you want local data gone too, delete `%LOCALAPPDATA%\DeskSignal` and remove the `DeskSignal` entries in Windows Credential Manager.
4. Remove the Google Messages web session on the phone and in the Google Account if it is still listed.
