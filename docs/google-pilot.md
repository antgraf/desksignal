# Google pilot for Windows

> Text messaging ships as an [optional native plugin](plugins/README.md). The base app skips text features. Plugin pairing is independent of Gmail and Calendar OAuth.

## Configure once as the maintainer

1. In [Google Cloud](https://console.cloud.google.com/projectcreate), create a dedicated project. Enable [Gmail API](https://console.cloud.google.com/apis/library/gmail.googleapis.com) and [Google Calendar API](https://console.cloud.google.com/apis/library/calendar-json.googleapis.com) in it.
2. Open [Google Auth Platform](https://console.cloud.google.com/auth/overview). Set Branding to DeskSignal, your support email and developer contact. Choose External under Audience. Use a separate development project in Testing with named test users for initial trials. [Testing authorizations expire after seven days](https://support.google.com/cloud/answer/15549945).
3. In Data Access select only the scopes below. In Clients create a **Desktop app** for Windows. The system browser returns to a random loopback port with PKCE. No hosted callback, service account, API key or Messages scope is needed.
4. For a genuinely limited release to fewer than 100 users, use the External pilot project in production. Expect an unverified-app warning and a lifetime user cap. See [verification exceptions](https://support.google.com/cloud/answer/13464323). Production allows people beyond a test list to attempt authorization. Distribute privately. Workspace administrators can block access.
5. Set the build process environment and run `.\build.bat` from the repository root. Set `DESKSIGNAL_GOOGLE_CLIENT_ID` to the desktop client ID. Supply `DESKSIGNAL_GOOGLE_CLIENT_SECRET` if required for that desktop registration. Use only the matching desktop value. [Installed apps are public clients](https://developers.google.com/identity/protocols/oauth2/native-app). Embedded values can be extracted from binaries and build artifacts. Never use a web server secret. Keep credentials, downloaded JSON and build outputs out of source control and logs. Remove the variables after building. Without the ID, only advanced setup is available.

| Scope | Use |
| --- | --- |
| `openid` and `https://www.googleapis.com/auth/userinfo.email` (requested as `email`) | Confirm the signed-in address |
| `https://www.googleapis.com/auth/gmail.readonly` | Read inbox messages for rules and code detection |
| `https://www.googleapis.com/auth/calendar.events.owned` | List and create primary calendar events. Google grants broader event management across owned calendars |

## Try a pilot build

Choose **Live controls → Connect Google**. Select either service or both, choose **Continue with Google** and confirm the account and requested access in the browser. Check the authorization report and each service below it. Allow time for the initial inbox load. Sign in separately to add another service. Existing connections must be disconnected before replacement.

Gmail starts with up to 30 recent inbox messages without notifications. It follows new deliveries using [Gmail history](https://developers.google.com/workspace/gmail/api/guides/sync). Expired history starts another silent baseline. This is a local history of incoming mail, not a mirror of later archive or delete operations. Local storage includes senders, subjects, snippets and codes. Windows Credential Manager holds tokens.

By default pilot mail bypasses AI filtering and assistant mail tools. Opting in allows configured providers to receive redacted message content for classification and mail summaries for chat, including cached rows. Redaction can miss sensitive content. Calendar and SMS have separate data paths. Assistant event tools can send event details to the configured chat provider. Advanced IMAP retains its existing filtering behavior.

Disconnect locally to change mail sharing or switch accounts. Disconnecting Gmail clears the current assistant session and pending actions. Cached mail and previously transmitted provider data remain. With combined consent each service retains a copy of the same grant. Disconnecting one leaves the other working and does not narrow Google's grant. [Remove Google account access](https://myaccount.google.com/connections) to revoke the whole grant, then reconnect only desired services.

Before distributing, test Gmail alone, Calendar alone, both, partial consent, denial and restart. Verify code detection and sender rules with synthetic mail, create a test event and reminder, check refresh after access-token expiry and test revocation, disconnect and account switching. Confirm local-only mail stays out of AI requests. Check [advanced Gmail](m3-windows-test.md) and [Calendar](m4-windows-test.md) separately.

## Before public distribution

* Use a verified domain, public homepage, accurate privacy policy and working support contact. Describe collection, retention, deletion, cloud processors and sharing choices. Review [Workspace data rules](https://developers.google.com/workspace/workspace-api-user-data-developer-policy), including encryption and Limited Use. Resolve local protection and deletion gaps before applying.
* In Verification Center submit branding, scope justifications, testing instructions and a demonstration video of consent and each feature. Respond to Google's follow-up. See [submission](https://support.google.com/cloud/answer/13461325). Gmail read access is restricted. Plan for [annual review and security assessment](https://developers.google.com/identity/protocols/oauth2/production-readiness/restricted-scope-verification) given the capability to transfer mail to third-party servers, even with optional AI. Ordinary binary updates alone do not trigger submission. [Scope and branding changes can](https://support.google.com/cloud/answer/13464018).
* The [Messages helper](../sms-web-helper/README.md) separately hosts Google Messages in WebView2 and injects a bridge guarded by the Messages origin. DeskSignal OAuth runs in the system browser. Never route it through that view. OAuth verification does not authorize Messages automation. Review [embedded authorization restrictions](https://developers.google.com/identity/protocols/oauth2/policies) and [service terms](https://policies.google.com/terms), including automated access rules. Disclose the integration and obtain clarification or omit it from the public build pending resolution.
