//! Shared desktop sign-in. Never send the verifier or tokens to the webview.
use crate::calendar::oauth::{authorization_url, begin_loopback, exchange_code, Pkce};
use crate::{Error, GoogleCalendar, MailRuntime, OAuthClient, Result};

const MAIL: &str = "https://www.googleapis.com/auth/gmail.readonly";
pub(crate) const EVENTS: &str = "https://www.googleapis.com/auth/calendar.events.owned";

pub fn configured() -> bool {
    !option_env!("DESKSIGNAL_GOOGLE_CLIENT_ID")
        .unwrap_or("")
        .trim()
        .is_empty()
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
    calendar: &GoogleCalendar,
    mail: &MailRuntime,
    gmail: bool,
    events: bool,
    cloud_mail: bool,
    open: impl FnOnce(&str) -> Result<()>,
) -> Result<String> {
    if !configured() {
        return Err(Error::msg("This build has no Google client."));
    }
    let client = OAuthClient {
        client_id: option_env!("DESKSIGNAL_GOOGLE_CLIENT_ID")
            .unwrap_or("")
            .trim()
            .into(),
        client_secret: option_env!("DESKSIGNAL_GOOGLE_CLIENT_SECRET")
            .unwrap_or("")
            .trim()
            .into(),
    };
    let scope = scopes(gmail, events)?;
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
        mail.install_api(email, &client, &tokens, cloud_mail)?;
    }
    if events {
        if let Err(e) = calendar.install_pilot(&client, &tokens) {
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
