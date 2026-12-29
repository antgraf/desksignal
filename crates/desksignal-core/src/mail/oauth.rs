use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine;
use rand::RngCore;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::ports::SecretStore;

pub const GMAIL_SCOPE: &str = "https://mail.google.com/";
const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";

pub(super) const API_MODE: &str = "gmail.api_mode";
pub(super) fn install_api(
    secrets: &dyn SecretStore,
    email: &str,
    client: &crate::OAuthClient,
    tokens: &crate::calendar::oauth::GoogleTokens,
    cloud: bool,
) -> Result<()> {
    let refresh = tokens
        .refresh_token
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .ok_or_else(|| Error::msg("Google did not grant offline access."))?;
    clear_mail_secrets(secrets)?;
    secrets.set(SECRET_EMAIL, email)?;
    secrets.set(SECRET_CLIENT_ID, &client.client_id)?;
    if !client.client_secret.is_empty() {
        secrets.set(SECRET_CLIENT_SECRET, &client.client_secret)?;
    }
    secrets.set(API_MODE, if cloud { "cloud" } else { "local" })?;
    secrets.set(SECRET_ACCESS, &tokens.access_token)?;
    secrets.set(
        SECRET_EXPIRES,
        &(now_secs() + tokens.expires_in).to_string(),
    )?;
    secrets.set(SECRET_REFRESH, refresh)
}

const SECRET_EMAIL: &str = "gmail.email";
const SECRET_CLIENT_ID: &str = "gmail.client_id";
const SECRET_CLIENT_SECRET: &str = "gmail.client_secret";
const SECRET_REFRESH: &str = "gmail.refresh_token";
const SECRET_ACCESS: &str = "gmail.access_token";
const SECRET_EXPIRES: &str = "gmail.expires_at";
const SECRET_APP_PASSWORD: &str = "gmail.app_password";

#[derive(Clone)]
pub struct OAuthEndpoints {
    pub auth_url: String,
    pub token_url: String,
}

impl Default for OAuthEndpoints {
    fn default() -> Self {
        Self {
            auth_url: AUTH_URL.into(),
            token_url: TOKEN_URL.into(),
        }
    }
}

pub struct PendingOAuth {
    pub auth_url: String,
    pub redirect_uri: String,
    pub verifier: String,
    result: Receiver<Result<String>>,
    _keep_alive: mpsc::Sender<()>,
}

impl PendingOAuth {
    pub fn try_code(&self) -> Option<Result<String>> {
        self.result.try_recv().ok()
    }
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
    error: Option<String>,
}

pub struct OauthWizard {
    endpoints: OAuthEndpoints,
}

impl OauthWizard {
    pub fn new() -> Self {
        Self {
            endpoints: OAuthEndpoints::default(),
        }
    }

    pub fn with_endpoints(endpoints: OAuthEndpoints) -> Self {
        Self { endpoints }
    }

    pub fn save_client(
        secrets: &dyn SecretStore,
        email: &str,
        client_id: &str,
        client_secret: &str,
    ) -> Result<()> {
        let email = email.trim();
        let client_id = client_id.trim();
        let client_secret = client_secret.trim();
        if !email.contains('@') || client_id.is_empty() || client_secret.is_empty() {
            return Err(Error::msg(
                "Enter the Gmail address, client ID, and client secret.",
            ));
        }
        secrets.set(SECRET_EMAIL, email)?;
        secrets.set(SECRET_CLIENT_ID, client_id)?;
        secrets.set(SECRET_CLIENT_SECRET, client_secret)?;
        Ok(())
    }

    pub fn save_app_password(secrets: &dyn SecretStore, email: &str, password: &str) -> Result<()> {
        let email = email.trim();
        let password = password.trim();
        validate_app_password(email, password)?;
        secrets.set(SECRET_EMAIL, email)?;
        secrets.set(SECRET_APP_PASSWORD, password)?;
        Ok(())
    }

    pub fn begin(&self, secrets: &dyn SecretStore) -> Result<PendingOAuth> {
        let client_id = secrets
            .get(SECRET_CLIENT_ID)?
            .ok_or_else(|| Error::msg("Save the Google client ID first."))?;
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|_| Error::msg("Could not start the local sign-in listener."))?;
        let port = listener
            .local_addr()
            .map_err(|_| Error::msg("Could not start the local sign-in listener."))?
            .port();
        let redirect_uri = format!("http://127.0.0.1:{port}/");
        let verifier = random_token(64);
        let challenge = pkce_challenge(&verifier);
        let state = random_token(24);
        let auth_url = format!(
            "{}?response_type=code&client_id={}&redirect_uri={}&scope={}&access_type=offline&prompt=consent&code_challenge={}&code_challenge_method=S256&state={}",
            self.endpoints.auth_url,
            urlencoding(&client_id),
            urlencoding(&redirect_uri),
            urlencoding(GMAIL_SCOPE),
            urlencoding(&challenge),
            urlencoding(&state),
        );
        let (tx, rx) = mpsc::channel();
        let (keep_alive, cancelled) = mpsc::channel();
        thread::spawn(move || {
            let outcome = wait_for_code(listener, &state, cancelled);
            let _ = tx.send(outcome);
        });
        // The verifier is kept by finishing the exchange in `finish`, which re-reads it from the pending struct.
        Ok(PendingOAuth {
            auth_url,
            redirect_uri,
            verifier,
            result: rx,
            _keep_alive: keep_alive,
        })
    }

    pub fn finish(&self, secrets: &dyn SecretStore, pending: &PendingOAuth) -> Result<()> {
        let code = pending
            .result
            .recv_timeout(Duration::from_secs(180))
            .map_err(|_| Error::msg("Google sign-in timed out."))??;
        self.exchange(secrets, &code, &pending.redirect_uri, &pending.verifier)
    }

    pub fn exchange(
        &self,
        secrets: &dyn SecretStore,
        code: &str,
        redirect_uri: &str,
        verifier: &str,
    ) -> Result<()> {
        let client_id = secrets
            .get(SECRET_CLIENT_ID)?
            .ok_or_else(|| Error::msg("Save the Google client ID first."))?;
        let client_secret = secrets
            .get(SECRET_CLIENT_SECRET)?
            .ok_or_else(|| Error::msg("Save the Google client secret first."))?;
        let body = crate::mail::http::post_form(
            &self.endpoints.token_url,
            &[
                ("code", code),
                ("client_id", &client_id),
                ("client_secret", &client_secret),
                ("redirect_uri", redirect_uri),
                ("grant_type", "authorization_code"),
                ("code_verifier", verifier),
            ],
        )
        .map_err(|_| Error::msg("Could not finish Google sign-in."))?;
        store_tokens(
            secrets,
            serde_json::from_str(&body)
                .map_err(|_| Error::msg("Google sign-in returned an unreadable reply."))?,
        )
    }

    pub fn refresh_if_needed(&self, secrets: &dyn SecretStore) -> Result<String> {
        if let (Some(token), Some(expires)) =
            (secrets.get(SECRET_ACCESS)?, secrets.get(SECRET_EXPIRES)?)
        {
            if expires.parse::<u64>().unwrap_or(0) > now_secs() + 60 {
                return Ok(token);
            }
        }
        self.refresh(secrets)
    }

    pub fn refresh(&self, secrets: &dyn SecretStore) -> Result<String> {
        let client_id = secrets
            .get(SECRET_CLIENT_ID)?
            .ok_or_else(|| Error::msg("Gmail is not signed in."))?;
        let client_secret = secrets.get(SECRET_CLIENT_SECRET)?.unwrap_or_default();
        let refresh = secrets
            .get(SECRET_REFRESH)?
            .ok_or_else(|| Error::msg("Gmail is not signed in."))?;
        let mut form = vec![
            ("client_id", client_id.as_str()),
            ("refresh_token", refresh.as_str()),
            ("grant_type", "refresh_token"),
        ];
        if !client_secret.is_empty() {
            form.push(("client_secret", client_secret.as_str()));
        }
        let body = crate::mail::http::post_form(&self.endpoints.token_url, &form)
            .map_err(|_| Error::msg("Could not refresh the Gmail sign-in."))?;
        store_tokens(
            secrets,
            serde_json::from_str(&body)
                .map_err(|_| Error::msg("Google sign-in returned an unreadable reply."))?,
        )?;
        secrets
            .get(SECRET_ACCESS)?
            .ok_or_else(|| Error::msg("Could not refresh the Gmail sign-in."))
    }
}

pub fn stored_email(secrets: &dyn SecretStore) -> Result<Option<String>> {
    secrets.get(SECRET_EMAIL)
}

pub fn stored_app_password(secrets: &dyn SecretStore) -> Result<Option<String>> {
    secrets.get(SECRET_APP_PASSWORD)
}

pub fn has_refresh_token(secrets: &dyn SecretStore) -> Result<bool> {
    Ok(secrets.get(SECRET_REFRESH)?.is_some())
}

pub fn validate_app_password(email: &str, password: &str) -> Result<()> {
    if !email.trim().contains('@')
        || password.trim().is_empty()
        || email.contains(['\r', '\n', '\0'])
        || password.contains(['\r', '\n', '\0'])
    {
        return Err(Error::msg("Enter the Gmail address and the app password."));
    }
    Ok(())
}

pub fn clear_mail_auth(secrets: &dyn SecretStore) -> Result<()> {
    for name in [
        SECRET_REFRESH,
        SECRET_ACCESS,
        SECRET_EXPIRES,
        SECRET_APP_PASSWORD,
    ] {
        secrets.delete(name)?;
    }
    Ok(())
}

pub fn clear_mail_secrets(secrets: &dyn SecretStore) -> Result<()> {
    clear_mail_auth(secrets)?;
    for name in [
        SECRET_EMAIL,
        SECRET_CLIENT_ID,
        SECRET_CLIENT_SECRET,
        API_MODE,
    ] {
        secrets.delete(name)?;
    }
    Ok(())
}

fn store_tokens(secrets: &dyn SecretStore, tokens: TokenResponse) -> Result<()> {
    if let Some(error) = tokens.error {
        return Err(Error::msg(format!("Google sign-in failed ({error}).")));
    }
    let access = tokens
        .access_token
        .ok_or_else(|| Error::msg("Google sign-in did not return an access token."))?;
    secrets.set(SECRET_ACCESS, &access)?;
    if let Some(refresh) = tokens.refresh_token {
        secrets.set(SECRET_REFRESH, &refresh)?;
    }
    let expires = now_secs() + tokens.expires_in.unwrap_or(3600);
    secrets.set(SECRET_EXPIRES, &expires.to_string())?;
    Ok(())
}

fn wait_for_code(
    listener: TcpListener,
    expected_state: &str,
    cancelled: Receiver<()>,
) -> Result<String> {
    listener
        .set_nonblocking(true)
        .map_err(|_| Error::msg("Could not wait for Google sign-in."))?;
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        if Instant::now() >= deadline {
            return Err(Error::msg("Google sign-in timed out."));
        }
        let (mut stream, _) = match listener.accept() {
            Ok(pair) => pair,
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                if !matches!(
                    cancelled.recv_timeout(Duration::from_millis(100)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ) {
                    return Err(Error::msg("Google sign-in was cancelled."));
                }
                continue;
            }
            Err(_) => return Err(Error::msg("Google sign-in did not return to DeskSignal.")),
        };
        let timeout = Some(Duration::from_secs(3));
        if stream.set_nonblocking(false).is_err()
            || stream.set_read_timeout(timeout).is_err()
            || stream.set_write_timeout(timeout).is_err()
        {
            continue;
        }
        let mut line = String::new();
        let mut reader = BufReader::new(&stream).take(8192);
        if reader.read_line(&mut line).is_err() || !line.ends_with('\n') {
            continue;
        }
        let result = callback(&line, expected_state);
        let (status, body) = match &result {
            Some(Ok(_)) => ("200 OK", "Return to DeskSignal to verify Gmail sign-in."),
            Some(Err(_)) => (
                "400 Bad Request",
                "DeskSignal could not finish Gmail sign-in.",
            ),
            None => ("400 Bad Request", "Invalid Gmail sign-in callback."),
        };
        let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        if let Some(result) = result {
            return result;
        }
    }
}

// Ignore unrelated loopback requests (for example, browser favicon fetches).
fn callback(line: &str, expected_state: &str) -> Option<Result<String>> {
    let query = line.strip_prefix("GET /?")?.split_whitespace().next()?;
    let mut state = None;
    let mut code = None;
    let mut denied = false;
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        match key.as_ref() {
            "code" => code = Some(value.into_owned()),
            "state" => state = Some(value),
            "error" => denied = true,
            _ => {}
        }
    }
    if state.as_deref() != Some(expected_state) {
        return None;
    }
    if denied {
        return Some(Err(Error::msg("Google sign-in was not approved.")));
    }
    Some(
        code.filter(|code| !code.is_empty())
            .ok_or_else(|| Error::msg("Google sign-in did not return a code.")),
    )
}

fn pkce_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest)
}

fn random_token(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn urlencoding(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::MemoryPorts;

    #[test]
    fn rejects_unrelated_callbacks_and_checks_state_before_accepting_a_code() {
        assert!(callback("GET /favicon.ico HTTP/1.1", "ok").is_none());
        assert!(callback("GET /?state=wrong&code=123 HTTP/1.1", "ok").is_none());
        assert!(callback("GET /?state=ok&error=denied HTTP/1.1", "ok")
            .unwrap()
            .is_err());
        assert_eq!(
            callback("GET /?code=x%2By&state=ok HTTP/1.1", "ok")
                .unwrap()
                .unwrap(),
            "x+y"
        );
    }

    #[test]
    fn pkce_challenge_is_s256() {
        let challenge = pkce_challenge("verifier");
        assert!(!challenge.contains('+'));
        assert!(!challenge.is_empty());
    }

    #[test]
    fn saves_client_in_the_secret_store_only() {
        let secrets = MemoryPorts::default();
        OauthWizard::save_client(&secrets, "me@gmail.com", "client", "secret").unwrap();
        assert_eq!(
            secrets.get(SECRET_CLIENT_SECRET).unwrap().as_deref(),
            Some("secret")
        );
        assert_eq!(
            stored_email(&secrets).unwrap().as_deref(),
            Some("me@gmail.com")
        );
    }
}
