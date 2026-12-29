//! Shared desktop sign-in. Never send the verifier or tokens to the webview.
use crate::calendar::oauth::{authorization_url, begin_loopback, exchange_code, Pkce};
use crate::{Error, GoogleCalendar, MailRuntime, OAuthClient, Result, SecretStore};

// This is a public Desktop app identifier. Never embed a client secret.
const DEFAULT_CLIENT_ID: &str =
    "131196751636-auifv1k3oordhgmp4t487kdvi1fr1417.apps.googleusercontent.com";
const MAIL: &str = "https://www.googleapis.com/auth/gmail.readonly";
pub(crate) const EVENTS: &str = "https://www.googleapis.com/auth/calendar.events.owned";

pub(crate) fn client_id() -> &'static str {
    option_env!("DESKSIGNAL_GOOGLE_CLIENT_ID")
        .unwrap_or(DEFAULT_CLIENT_ID)
        .trim()
}

pub fn configured() -> bool {
    !client_id().is_empty()
}

// Refresh uses the ID saved with the grant, even after a build changes clients.
fn secret_key(id: &str) -> String {
    format!("google.desktop.{id}.client_secret")
}

fn saved_secret(secrets: &dyn SecretStore, id: &str) -> Result<Option<String>> {
    Ok(secrets.get(&secret_key(id))?.filter(|s| !s.is_empty()))
}

// Explicit credentials from Advanced setup and older builds take precedence.
pub(crate) fn service_secret(secrets: &dyn SecretStore, id: &str, key: &str) -> Result<String> {
    match secrets.get(key)? {
        Some(secret) => Ok(secret),
        None => Ok(saved_secret(secrets, id)?.unwrap_or_default()),
    }
}

pub fn has_client_secret(secrets: &dyn SecretStore) -> Result<bool> {
    Ok(saved_secret(secrets, client_id())?.is_some())
}

pub fn save_client_secret(secrets: &dyn SecretStore, secret: &str) -> Result<()> {
    let secret = secret.trim();
    if !configured() {
        return Err(Error::msg("This build has no Google client."));
    }
    if secret.is_empty()
        || secret.chars().any(|c| c.is_control() || c.is_whitespace())
        || secret.starts_with('{')
        || secret.ends_with(".apps.googleusercontent.com")
    {
        return Err(Error::msg(
            "Paste only the Google Desktop app client secret.",
        ));
    }
    secrets.set(&secret_key(client_id()), secret)
}

pub fn clear_client_secret(secrets: &dyn SecretStore) -> Result<()> {
    secrets.delete(&secret_key(client_id()))
}

fn desktop_client(secrets: &dyn SecretStore) -> Result<OAuthClient> {
    if !configured() {
        return Err(Error::msg("This build has no Google client."));
    }
    let client_secret = saved_secret(secrets, client_id())?
        .ok_or_else(|| Error::msg("Save the Google client secret before connecting."))?;
    Ok(OAuthClient {
        client_id: client_id().into(),
        client_secret,
    })
}

fn scopes(mail: bool, calendar: bool) -> Result<String> {
    if !mail && !calendar {
        return Err(Error::msg("Choose Gmail or Calendar."));
    }
    let mut scopes = vec!["openid", "email"];
    if mail {
        scopes.push(MAIL);
    }
    if calendar {
        scopes.push(EVENTS);
    }
    Ok(scopes.join(" "))
}

pub fn connect(
    secrets: &dyn SecretStore,
    calendar: &GoogleCalendar,
    mail: &MailRuntime,
    gmail: bool,
    events: bool,
    cloud_mail: bool,
    open: impl FnOnce(&str) -> Result<()>,
) -> Result<String> {
    let scope = scopes(gmail, events)?;
    let client = desktop_client(secrets)?;
    if events && calendar.is_connected()? {
        return Err(Error::msg(
            "Calendar is already connected. Uncheck it or disconnect first.",
        ));
    }
    if gmail {
        mail.ensure_signed_out()?;
    }
    let pkce = Pkce::generate();
    let (redirect, state, wait) = begin_loopback()?;
    open(&authorization_url(
        calendar.endpoints(),
        &client.client_id,
        &redirect,
        &state,
        &pkce.challenge,
        &scope,
    ))?;
    let code = wait.wait()?;
    let tokens = exchange_code(
        calendar.http(),
        calendar.endpoints(),
        &client,
        &redirect,
        &code,
        &pkce.verifier,
    )?;
    let (gmail, events) = granted(gmail, events, &tokens.scope)?;
    let info: serde_json::Value = calendar
        .http()
        .get("https://openidconnect.googleapis.com/v1/userinfo")
        .bearer_auth(&tokens.access_token)
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.json())
        .map_err(|_| Error::msg("Allow Google account email access and try again."))?;
    let email = info["email"]
        .as_str()
        .filter(|s| s.contains('@') && info["email_verified"] == true)
        .ok_or_else(|| Error::msg("Google did not confirm the account address."))?;
    if gmail {
        mail.install_api(email, &client.client_id, &tokens, cloud_mail)?;
    }
    if events {
        if let Err(e) = calendar.install_pilot(&client.client_id, &tokens) {
            if gmail {
                return Err(Error::msg(format!(
                    "Gmail authorized. Calendar failed. {e}"
                )));
            }
            return Err(e);
        }
    }
    let services = match (gmail, events) {
        (true, true) => "Gmail and Calendar",
        (true, false) => "Gmail only",
        _ => "Calendar only",
    };
    Ok(format!("Authorized {services} for {email}."))
}

fn granted(mail: bool, calendar: bool, scope: &str) -> Result<(bool, bool)> {
    let has = |name| scope.split_ascii_whitespace().any(|s| s == name);
    let allowed = (mail && has(MAIL), calendar && has(EVENTS));
    if allowed == (false, false) {
        return Err(Error::msg(
            "Google did not grant access to the selected services.",
        ));
    }
    Ok(allowed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{load_oauth_client, GoogleEndpoints, MemoryPorts};
    use std::sync::Arc;

    #[test]
    fn desktop_secret_is_write_only_per_client_and_excluded_from_backups() {
        let store = MemoryPorts::default();
        assert!(desktop_client(&store).is_err());
        assert!(!has_client_secret(&store).unwrap());
        if !configured() {
            assert!(save_client_secret(&store, "unused").is_err());
            return;
        }
        save_client_secret(&store, "  test-desktop-secret  ").unwrap();
        assert!(has_client_secret(&store).unwrap());
        for invalid in [
            " ",
            "bad\0value",
            "bad\nvalue",
            "id.apps.googleusercontent.com",
            "{}",
        ] {
            assert!(save_client_secret(&store, invalid).is_err());
        }
        let client = desktop_client(&store).unwrap();
        assert_eq!(client.client_id, client_id());
        assert_eq!(client.client_secret, "test-desktop-secret");
        assert!(saved_secret(&store, "unrelated-client").unwrap().is_none());
        let backup = crate::transfer::export(&crate::Settings::default(), Some(&store)).unwrap();
        assert!(!String::from_utf8_lossy(&backup).contains("test-desktop-secret"));
        clear_client_secret(&store).unwrap();
        assert!(!has_client_secret(&store).unwrap());
        assert!(desktop_client(&store).is_err());
    }

    #[test]
    fn services_share_one_rotatable_secret_and_keep_separate_grants() {
        let store = Arc::new(MemoryPorts::default());
        let vault = store.as_ref();
        let mail = MailRuntime::new(store.clone());
        let calendar = GoogleCalendar::new(store.clone(), GoogleEndpoints::production()).unwrap();
        assert!(
            connect(vault, &calendar, &mail, true, true, false, |_| panic!(
                "must not open browser without a secret"
            ))
            .is_err()
        );
        if !configured() {
            return;
        }
        save_client_secret(vault, "first").unwrap();
        let tokens = crate::calendar::oauth::GoogleTokens {
            access_token: "access".into(),
            refresh_token: Some("refresh".into()),
            expires_in: 3600,
            scope: scopes(true, true).unwrap(),
        };
        mail.install_api("test@example.org", client_id(), &tokens, false)
            .unwrap();
        calendar.install_pilot(client_id(), &tokens).unwrap();
        assert!(store.get("gmail.client_secret").unwrap().is_none());
        assert!(store
            .get("calendar.google.client_secret")
            .unwrap()
            .is_none());
        save_client_secret(vault, "replacement").unwrap();
        assert_eq!(
            load_oauth_client(vault).unwrap().unwrap().client_secret,
            "replacement"
        );
        let mail_id = store.get("gmail.client_id").unwrap().unwrap();
        assert_eq!(
            service_secret(vault, &mail_id, "gmail.client_secret").unwrap(),
            "replacement"
        );
        mail.disconnect().unwrap();
        assert!(calendar.is_connected().unwrap());
        calendar.disconnect().unwrap();
        assert!(has_client_secret(vault).unwrap());

        calendar.save_client(client_id(), "explicit").unwrap();
        clear_client_secret(vault).unwrap();
        assert_eq!(
            load_oauth_client(vault).unwrap().unwrap().client_secret,
            "explicit"
        );
    }

    #[test]
    fn narrow_requests_and_partial_consent() {
        assert!(scopes(false, false).is_err());
        assert_eq!(scopes(true, false).unwrap(), format!("openid email {MAIL}"));
        assert_eq!(
            scopes(false, true).unwrap(),
            format!("openid email {EVENTS}")
        );
        assert_eq!(granted(true, true, EVENTS).unwrap(), (false, true));
        assert_eq!(
            granted(true, false, &scopes(true, true).unwrap()).unwrap(),
            (true, false)
        );
        assert!(granted(true, false, "email").is_err());
    }
}
