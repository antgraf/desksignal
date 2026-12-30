# Google pilot for Windows

> Text messaging ships as an [optional native plugin](plugins/README.md). The base app skips text features. Plugin pairing is independent of Gmail and Calendar OAuth.

## Connect on this PC

1. Run `.\run.bat` or open a pilot build of DeskSignal. Local builds include the pilot's public Desktop OAuth client ID by default. The [public release zip](github-release.md) uses advanced setup.
2. In **Live controls → Connect Google**, paste the matching **Google client secret** and choose **Save secret**. Use only the `client_secret` value for that Desktop app. Keep the full JSON file, your Google password and web server credentials out of this field.
3. Select Gmail, Calendar or both. Choose **Continue with Google** and confirm the account and permissions in the browser. Check the authorization report and the connection status for each service. Allow time for the initial inbox load.

### Add the other service

Return to **Live controls → Connect Google**. If Calendar is connected, choose **Connect Gmail** and approve read-only inbox access in the browser. Mail stays local unless you opt into AI filtering and chat. If Gmail is connected, choose **Connect Calendar**. Both actions use the saved Desktop client and leave the existing connection in place. If Google grants only one permission, the same panel offers the remaining service again.

If Gmail already has a saved sign-in but has not synced, use **Retry saved sign-in** in Gmail. For a separate custom OAuth client or IMAP app password, choose **Advanced Google setup**. **Back to Connect Google** returns to the shared flow.

### Manage the saved client

Windows Credential Manager keeps one secret per Desktop client ID across restarts and rebuilds. DeskSignal never displays the saved value or includes it in settings backups. Use **Manage secret** to replace or remove it. A replacement applies on the next sign-in or token refresh for connections made with this setting. Removing it leaves tokens and cached data in place and can prevent refresh. Use **Disconnect** to sign out. Disconnecting either service keeps the shared secret.

Existing connections from older builds keep their saved credentials. To switch those to the new secret, disconnect and reconnect through **Connect Google**.

## Configure once as the maintainer

1. In [Google Cloud](https://console.cloud.google.com/projectcreate), create a dedicated project. Enable [Gmail API](https://console.cloud.google.com/apis/library/gmail.googleapis.com) and [Google Calendar API](https://console.cloud.google.com/apis/library/calendar-json.googleapis.com) in it.
2. Open [Google Auth Platform](https://console.cloud.google.com/auth/overview). Set Branding to DeskSignal, your support email and developer contact. Choose External under Audience. Use a separate development project in Testing with named test users for initial trials. [Testing authorizations expire after seven days](https://support.google.com/cloud/answer/15549945).
3. In Data Access select only the scopes below. In Clients create a **Desktop app** for Windows. The system browser returns to a random loopback port with PKCE. No hosted callback, service account, API key or Messages scope is needed.
4. For a genuinely limited release to fewer than 100 users, use the External pilot project in production. Expect an unverified-app warning and a lifetime user cap. See [verification exceptions](https://support.google.com/cloud/answer/13464323). Production allows people beyond a test list to attempt authorization. Distribute privately. Workspace administrators can block access.
5. Use the [built-in client ID](../crates/desksignal-core/src/google_setup.rs) for the existing pilot. For a separate registration, set only `DESKSIGNAL_GOOGLE_CLIENT_ID` in the build environment and run `.\build.bat`. An explicitly blank ID disables the pilot. A different ID needs its own saved secret. The build no longer reads `DESKSIGNAL_GOOGLE_CLIENT_SECRET`. [Installed apps are public clients](https://developers.google.com/identity/protocols/oauth2/native-app). Keep secrets, downloaded JSON and tokens out of source control and logs.

| Scope | Use |
| --- | --- |
| `openid` and `https://www.googleapis.com/auth/userinfo.email` (requested as `email`) | Confirm the signed-in address |
| `https://www.googleapis.com/auth/gmail.readonly` | Read inbox messages for rules and code detection |
| `https://www.googleapis.com/auth/calendar.events.owned` | List and create primary calendar events. Google grants broader event management across owned calendars |

## Check the pilot

Gmail starts with up to 30 recent inbox messages without notifications. It follows new deliveries using [Gmail history](https://developers.google.com/workspace/gmail/api/guides/sync). Expired history starts another silent baseline. This is a local history of incoming mail, not a mirror of later archive or delete operations. Local storage includes senders, subjects, snippets and codes. Windows Credential Manager holds tokens.

By default pilot mail bypasses AI filtering and assistant mail tools. Opting in allows configured providers to receive redacted message content for classification and mail summaries for chat, including cached rows. Redaction can miss sensitive content. Calendar and SMS have separate data paths. Assistant event tools can send event details to the configured chat provider. Advanced IMAP retains its existing filtering behavior.

Disconnect locally to change mail sharing or switch accounts. Disconnecting Gmail clears the current assistant session and pending actions. Cached mail and previously transmitted provider data remain. With combined consent each service retains a copy of the same grant. Disconnecting one leaves the other working and does not narrow Google's grant. [Remove Google account access](https://myaccount.google.com/connections) to revoke the whole grant, then reconnect only desired services.

Before distributing, test saving, replacing and removing the secret. Restart and rebuild to confirm the saved state persists. Check that even **Export with secrets** omits Google credentials. Test Gmail alone, Calendar alone, both, partial consent and denial. Verify code detection and sender rules with synthetic mail, create a test event and reminder, check refresh after access-token expiry and test revocation, disconnect and account switching. Confirm local-only mail stays out of AI requests. Check [advanced Gmail](m3-windows-test.md) and [Calendar](m4-windows-test.md) separately.

## Before public distribution

* Use a verified domain, public homepage, accurate privacy policy and working support contact. Describe collection, retention, deletion, cloud processors and sharing choices. Review [Workspace data rules](https://developers.google.com/workspace/workspace-api-user-data-developer-policy), including encryption and Limited Use. Resolve local protection and deletion gaps before applying.
* In Verification Center submit branding, scope justifications, testing instructions and a demonstration video of consent and each feature. Respond to Google's follow-up. See [submission](https://support.google.com/cloud/answer/13461325). Gmail read access is restricted. Plan for [annual review and security assessment](https://developers.google.com/identity/protocols/oauth2/production-readiness/restricted-scope-verification) given the capability to transfer mail to third-party servers, even with optional AI. Ordinary binary updates alone do not trigger submission. [Scope and branding changes can](https://support.google.com/cloud/answer/13464018).
* The [Messages helper](../sms-web-helper/README.md) separately hosts Google Messages in WebView2 and injects a bridge guarded by the Messages origin. DeskSignal OAuth runs in the system browser. Never route it through that view. OAuth verification does not authorize Messages automation. Review [embedded authorization restrictions](https://developers.google.com/identity/protocols/oauth2/policies) and [service terms](https://policies.google.com/terms), including automated access rules. Disclose the integration and obtain clarification or omit it from the public build pending resolution.
