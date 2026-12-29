//! Google desktop OAuth with PKCE and a loopback redirect. Tokens stay in the secret store.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::google::GoogleEndpoints;
use crate::error::{Error, Result};
use crate::ports::SecretStore;

pub const SECRET_CLIENT_ID: &str = "calendar.google.client_id";
pub const SECRET_CLIENT_SECRET: &str = "calendar.google.client_secret";
pub const SECRET_ACCESS_TOKEN: &str = "calendar.google.access_token";
pub const SECRET_REFRESH_TOKEN: &str = "calendar.google.refresh_token";
pub const SECRET_EXPIRES_AT: &str = "calendar.google.expires_at";

const LOOPBACK_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Debug, Clone)]
pub struct OAuthClient {
    pub client_id: String,
    pub client_secret: String,
}

#[derive(Debug, Clone)]
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in: u64,
    #[serde(default)]
    pub scope: String,
}

pub struct LoopbackWait {
    rx: mpsc::Receiver<Result<String>>,
    _thread: thread::JoinHandle<()>,
}

impl Pkce {
    pub fn generate() -> Self {
        let mut bytes = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut bytes);
        let verifier = URL_SAFE_NO_PAD.encode(bytes);
        let challenge = pkce_challenge(&verifier);
        Self {
            verifier,
            challenge,
        }
    }
}

pub fn pkce_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

pub fn random_state() -> String {
    let mut bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn authorization_url(
    endpoints: &GoogleEndpoints,
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    challenge: &str,
    scope: &str,
) -> String {
    let mut url = url::Url::parse(&endpoints.auth_url).expect("auth url");
    url.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", scope)
        .append_pair("state", state)
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent");
    url.to_string()
}

/// Bind `127.0.0.1` on a free port and wait for the browser redirect.
pub fn begin_loopback() -> Result<(String, String, LoopbackWait)> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|err| Error::msg(format!("Could not start the sign-in listener ({err}).")))?;
    listener
        .set_nonblocking(false)
        .map_err(|err| Error::msg(format!("Could not start the sign-in listener ({err}).")))?;
    let port = listener
        .local_addr()
        .map_err(|err| Error::msg(format!("Could not start the sign-in listener ({err}).")))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}");
    let state = random_state();
    let expected_state = state.clone();
    let (tx, rx) = mpsc::channel();
    let thread = thread::spawn(move || {
        let result = accept_redirect(&listener, &expected_state, LOOPBACK_TIMEOUT);
        let _ = tx.send(result);
    });
    Ok((
        redirect_uri.clone(),
        state.clone(),
        LoopbackWait {
            rx,
            _thread: thread,
        },
    ))
}

impl LoopbackWait {
    pub fn wait(self) -> Result<String> {
        self.rx
            .recv_timeout(LOOPBACK_TIMEOUT + Duration::from_secs(5))
            .map_err(|_| Error::msg("Google sign-in timed out. Try connecting again."))?
    }
}

fn accept_redirect(
    listener: &TcpListener,
    expected_state: &str,
    timeout: Duration,
) -> Result<String> {
    let deadline = Instant::now() + timeout;
    listener
        .set_nonblocking(true)
        .map_err(|err| Error::msg(format!("Could not wait for Google sign-in ({err}).")))?;
    loop {
        if Instant::now() > deadline {
            return Err(Error::msg(
                "Google sign-in timed out. Try connecting again.",
            ));
        }
        match listener.accept() {
            Ok((stream, addr)) => {
                if !addr.ip().is_loopback() {
                    continue;
                }
                return read_redirect(stream, expected_state);
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(40));
            }
            Err(err) => {
                return Err(Error::msg(format!(
                    "Could not wait for Google sign-in ({err})."
                )))
            }
        }
    }
}

fn read_redirect(mut stream: TcpStream, expected_state: &str) -> Result<String> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut buf = vec![0u8; 8192];
    let n = stream
        .read(&mut buf)
        .map_err(|err| Error::msg(format!("Could not read the Google sign-in reply ({err}).")))?;
    let request = String::from_utf8_lossy(&buf[..n]);
    let path = request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/");
    let parsed = url::Url::parse(&format!("http://127.0.0.1{path}"))
        .map_err(|_| Error::msg("Google returned an unreadable sign-in reply."))?;
    let mut code = None;
    let mut state = None;
    let mut error = None;
    for (key, value) in parsed.query_pairs() {
        match key.as_ref() {
            "code" => code = Some(value.into_owned()),
            "state" => state = Some(value.into_owned()),
            "error" => error = Some(value.into_owned()),
            _ => {}
        }
    }
    let (status, body) = if error.is_some() {
        (
            "400 Bad Request",
            "Google sign-in was cancelled. You can close this window.",
        )
    } else if state.as_deref() != Some(expected_state) {
        (
            "400 Bad Request",
            "Google sign-in did not match this DeskSignal session. You can close this window.",
        )
    } else if code.as_ref().map(|value| value.is_empty()).unwrap_or(true) {
        (
            "400 Bad Request",
            "Google sign-in did not return a code. You can close this window.",
        )
    } else {
        (
            "200 OK",
            "Return to DeskSignal to check which services connected. You can close this window.",
        )
    };
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    if let Some(error) = error {
        return Err(Error::msg(format!("Google sign-in failed ({error}).")));
    }
    if state.as_deref() != Some(expected_state) {
        return Err(Error::msg(
            "Google sign-in did not match this DeskSignal session.",
        ));
    }
    code.filter(|value| !value.is_empty())
        .ok_or_else(|| Error::msg("Google sign-in did not return a code."))
}

pub fn exchange_code(
    http: &reqwest::blocking::Client,
    endpoints: &GoogleEndpoints,
    client: &OAuthClient,
    redirect_uri: &str,
    code: &str,
    verifier: &str,
) -> Result<GoogleTokens> {
    let mut form = vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect_uri),
        ("client_id", client.client_id.as_str()),
        ("code_verifier", verifier),
    ];
    if !client.client_secret.is_empty() {
        form.push(("client_secret", client.client_secret.as_str()));
    }
    token_request(http, &endpoints.token_url, &form)
}

pub fn refresh_access_token(
    http: &reqwest::blocking::Client,
    endpoints: &GoogleEndpoints,
    client: &OAuthClient,
    refresh_token: &str,
) -> Result<GoogleTokens> {
    let mut form = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("client_id", client.client_id.as_str()),
    ];
    if !client.client_secret.is_empty() {
        form.push(("client_secret", client.client_secret.as_str()));
    }
    token_request(http, &endpoints.token_url, &form)
}

fn token_request(
    http: &reqwest::blocking::Client,
    token_url: &str,
    form: &[(&str, &str)],
) -> Result<GoogleTokens> {
    let response = http
        .post(token_url)
        .form(form)
        .send()
        .map_err(|_| Error::msg("Could not reach Google to finish sign-in."))?;
    let status = response.status();
    let body = response
        .text()
        .map_err(|_| Error::msg("Google returned an unreadable token reply."))?;
    if !status.is_success() {
        return Err(Error::msg(google_error(
            &body,
            "Google rejected the sign-in.",
        )));
    }
    let parsed: TokenResponse = serde_json::from_str(&body)
        .map_err(|_| Error::msg("Google returned an unreadable token reply."))?;
    if parsed.access_token.trim().is_empty() {
        return Err(Error::msg("Google did not return an access token."));
    }
    Ok(GoogleTokens {
        scope: parsed.scope,
        access_token: parsed.access_token,
        refresh_token: parsed.refresh_token.filter(|value| !value.is_empty()),
        expires_in: parsed.expires_in.unwrap_or(3600),
    })
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
    #[serde(default)]
    scope: String,
}

pub fn google_error(body: &str, fallback: &str) -> String {
    let parsed: serde_json::Value = serde_json::from_str(body).unwrap_or(serde_json::Value::Null);
    let description = parsed
        .get("error_description")
        .or_else(|| parsed.pointer("/error/message"))
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty());
    match description {
        Some(text) if !looks_secret(text) => format!("{fallback} {text}"),
        _ => fallback.to_string(),
    }
}

fn looks_secret(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("token") || lower.contains("secret") || text.len() > 180
}

pub fn load_oauth_client(secrets: &dyn SecretStore) -> Result<Option<OAuthClient>> {
    let client_id = secrets.get(SECRET_CLIENT_ID)?;
    let Some(client_id) = client_id.filter(|value| !value.trim().is_empty()) else {
        return Ok(None);
    };
    let client_secret =
        crate::google_setup::service_secret(secrets, &client_id, SECRET_CLIENT_SECRET)?;
    Ok(Some(OAuthClient {
        client_id,
        client_secret,
    }))
}

pub fn save_oauth_client(
    secrets: &dyn SecretStore,
    client_id: &str,
    client_secret: &str,
) -> Result<()> {
    let client_id = client_id.trim();
    if client_id.is_empty() {
        return Err(Error::msg("Enter the Google OAuth client ID."));
    }
    if client_id.contains('\0') || client_secret.contains('\0') {
        return Err(Error::msg("The Google OAuth client is not valid."));
    }
    if secrets.get(SECRET_CLIENT_ID)?.as_deref() != Some(client_id) {
        clear_tokens(secrets)?;
        secrets.delete(SECRET_CLIENT_SECRET)?;
        secrets.set(SECRET_CLIENT_ID, client_id)?;
    }
    if !client_secret.trim().is_empty() {
        secrets.set(SECRET_CLIENT_SECRET, client_secret.trim())?;
    }
    Ok(())
}

pub fn store_tokens(secrets: &dyn SecretStore, tokens: &GoogleTokens) -> Result<()> {
    let refresh = tokens
        .refresh_token
        .as_deref()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| {
            Error::msg("Google did not return a refresh token. Reconnect and approve access.")
        })?;
    // Refresh presence gates every access. Publish it last so failed writes
    // cannot pair a new access token with a previous session's refresh token.
    secrets.delete(SECRET_REFRESH_TOKEN)?;
    secrets.set(SECRET_ACCESS_TOKEN, &tokens.access_token)?;
    let expires_at = chrono::Utc::now().timestamp() + tokens.expires_in as i64 - 60;
    secrets.set(SECRET_EXPIRES_AT, &expires_at.to_string())?;
    secrets.set(SECRET_REFRESH_TOKEN, refresh)
}

pub fn clear_tokens(secrets: &dyn SecretStore) -> Result<()> {
    secrets.delete(SECRET_REFRESH_TOKEN)?;
    secrets.delete(SECRET_ACCESS_TOKEN)?;
    secrets.delete(SECRET_EXPIRES_AT)?;
    Ok(())
}

pub fn stored_refresh_token(secrets: &dyn SecretStore) -> Result<Option<String>> {
    Ok(secrets
        .get(SECRET_REFRESH_TOKEN)?
        .filter(|value| !value.trim().is_empty()))
}

/// Exchange a fresh authorization code. Only same-session refresh may reuse a token.
pub fn complete_with_code(
    http: &reqwest::blocking::Client,
    endpoints: &GoogleEndpoints,
    secrets: &dyn SecretStore,
    client: &OAuthClient,
    redirect_uri: &str,
    code: &str,
    verifier: &str,
) -> Result<()> {
    let tokens = exchange_code(http, endpoints, client, redirect_uri, code, verifier)?;
    store_tokens(secrets, &tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FailingStore(crate::MemoryPorts, &'static str);
    impl SecretStore for FailingStore {
        fn get(&self, key: &str) -> Result<Option<String>> {
            self.0.get(key)
        }
        fn delete(&self, key: &str) -> Result<()> {
            self.0.delete(key)
        }
        fn set(&self, key: &str, value: &str) -> Result<()> {
            if key == self.1 {
                return Err(Error::msg("test failure"));
            }
            self.0.set(key, value)
        }
    }

    #[test]
    fn failed_client_change_never_inherits_secrets() {
        for failure in [SECRET_CLIENT_ID, SECRET_CLIENT_SECRET] {
            let store = FailingStore(crate::MemoryPorts::default(), failure);
            save_oauth_client(&store.0, "old", "old-secret").unwrap();
            store.set(SECRET_REFRESH_TOKEN, "old-refresh").unwrap();
            assert!(save_oauth_client(&store, "new", "new-secret").is_err());
            assert!(stored_refresh_token(&store).unwrap().is_none());
            assert!(store.get(SECRET_CLIENT_SECRET).unwrap().is_none());
        }
    }

    #[test]
    fn failed_session_write_disables_old_refresh() {
        let store = FailingStore(crate::MemoryPorts::default(), SECRET_EXPIRES_AT);
        store.set(SECRET_REFRESH_TOKEN, "old").unwrap();
        assert!(store_tokens(
            &store,
            &GoogleTokens {
                scope: String::new(),
                access_token: "new".into(),
                refresh_token: Some("new-refresh".into()),
                expires_in: 3600,
            }
        )
        .is_err());
        assert!(stored_refresh_token(&store).unwrap().is_none());
    }

    #[test]
    fn pkce_challenge_is_stable_for_a_known_verifier() {
        // RFC 7636 appendix B.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            pkce_challenge(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn authorization_url_asks_for_offline_calendar_access() {
        let endpoints = GoogleEndpoints::production();
        let url = authorization_url(
            &endpoints,
            "client.apps.googleusercontent.com",
            "http://127.0.0.1:9",
            "abc",
            "challenge",
            crate::calendar::CALENDAR_SCOPE,
        );
        assert!(url.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("access_type=offline"));
        assert!(url.contains("calendar.events"));
    }
}
