//! Google Calendar API provider.

use std::sync::{Arc, Mutex, MutexGuard};

use serde::Deserialize;
use serde_json::json;

use super::oauth::{
    authorization_url, begin_loopback, clear_tokens, complete_with_code, google_error,
    load_oauth_client, refresh_access_token, save_oauth_client, store_tokens, stored_refresh_token,
    GoogleTokens, LoopbackWait, OAuthClient, Pkce, SECRET_ACCESS_TOKEN, SECRET_EXPIRES_AT,
};
use super::{parse_rfc3339, CalendarEvent, CalendarProvider, NewCalendarEvent};
use crate::error::{Error, Result};
use crate::ports::SecretStore;

pub const CALENDAR_SCOPE: &str = "https://www.googleapis.com/auth/calendar.events";

#[derive(Debug, Clone)]
pub struct GoogleEndpoints {
    pub auth_url: String,
    pub token_url: String,
    pub calendar_base: String,
}

impl GoogleEndpoints {
    pub fn production() -> Self {
        Self {
            auth_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token_url: "https://oauth2.googleapis.com/token".into(),
            calendar_base: "https://www.googleapis.com/calendar/v3".into(),
        }
    }
}

pub struct GoogleCalendar {
    session: Mutex<u64>,
    secrets: Arc<dyn SecretStore>,
    http: reqwest::blocking::Client,
    endpoints: GoogleEndpoints,
}

impl GoogleCalendar {
    pub fn new(secrets: Arc<dyn SecretStore>, endpoints: GoogleEndpoints) -> Result<Self> {
        let http = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| Error::msg("Could not start the Google Calendar client."))?;
        Ok(Self {
            session: Mutex::new(0),
            secrets,
            http,
            endpoints,
        })
    }

    pub fn endpoints(&self) -> &GoogleEndpoints {
        &self.endpoints
    }

    pub fn http(&self) -> &reqwest::blocking::Client {
        &self.http
    }

    pub fn is_connected(&self) -> Result<bool> {
        let _guard = self.session()?;
        Ok(stored_refresh_token(self.secrets.as_ref())?.is_some())
    }

    // Serialize credential changes with refresh and the request using it.
    // Never hold this lock while waiting for the browser redirect.
    fn session(&self) -> Result<MutexGuard<'_, u64>> {
        self.session
            .lock()
            .map_err(|_| Error::msg("Calendar session unavailable."))
    }

    pub fn save_client(&self, id: &str, secret: &str) -> Result<()> {
        let mut session = self.session()?;
        *session += 1;
        save_oauth_client(self.secrets.as_ref(), id, secret)
    }

    pub(crate) fn install_pilot(&self, client: &OAuthClient, tokens: &GoogleTokens) -> Result<()> {
        let mut session = self.session()?;
        if stored_refresh_token(self.secrets.as_ref())?.is_some() {
            return Err(Error::msg(
                "Disconnect Calendar before connecting a new account.",
            ));
        }
        *session += 1;
        self.secrets.delete(super::oauth::SECRET_CLIENT_SECRET)?;
        save_oauth_client(
            self.secrets.as_ref(),
            &client.client_id,
            &client.client_secret,
        )?;
        store_tokens(self.secrets.as_ref(), tokens)
    }

    fn client(&self) -> Result<OAuthClient> {
        load_oauth_client(self.secrets.as_ref())?
            .ok_or_else(|| Error::msg("Save a Google OAuth client ID before connecting Calendar."))
    }

    fn access_token(&self) -> Result<String> {
        let refresh = stored_refresh_token(self.secrets.as_ref())?
            .ok_or_else(|| Error::msg("Connect Google Calendar first."))?;
        let expires_at = self
            .secrets
            .get(SECRET_EXPIRES_AT)?
            .and_then(|value| value.parse::<i64>().ok())
            .unwrap_or(0);
        if let Some(access) = self.secrets.get(SECRET_ACCESS_TOKEN)? {
            if !access.is_empty() && chrono::Utc::now().timestamp() < expires_at {
                return Ok(access);
            }
        }
        self.refresh_and_store(&refresh)
    }

    pub fn begin_connect(&self) -> Result<PendingGoogleConnect> {
        let mut session = self.session()?;
        *session += 1;
        let client = self.client()?;
        let pkce = Pkce::generate();
        let (redirect_uri, state, wait) = begin_loopback()?;
        let authorization_url = authorization_url(
            &self.endpoints,
            &client.client_id,
            &redirect_uri,
            &state,
            &pkce.challenge,
            if Some(client.client_id.as_str())
                == option_env!("DESKSIGNAL_GOOGLE_CLIENT_ID").map(str::trim)
            {
                crate::google_setup::EVENTS
            } else {
                CALENDAR_SCOPE
            },
        );
        Ok(PendingGoogleConnect {
            session: *session,
            authorization_url,
            redirect_uri,
            verifier: pkce.verifier,
            client,
            wait,
        })
    }

    pub fn finish_connect(&self, pending: PendingGoogleConnect) -> Result<()> {
        let code = pending.wait.wait()?;
        let session = self.session()?;
        if *session != pending.session {
            return Err(Error::msg("Calendar settings changed. Connect again."));
        }
        complete_with_code(
            &self.http,
            &self.endpoints,
            self.secrets.as_ref(),
            &pending.client,
            &pending.redirect_uri,
            &code,
            &pending.verifier,
        )
    }

    pub fn disconnect(&self) -> Result<()> {
        let mut session = self.session()?;
        *session += 1;
        clear_tokens(self.secrets.as_ref())
    }

    fn refresh_and_store(&self, refresh: &str) -> Result<String> {
        let tokens = refresh_access_token(&self.http, &self.endpoints, &self.client()?, refresh)?;
        let access = tokens.access_token.clone();
        store_tokens(
            self.secrets.as_ref(),
            &GoogleTokens {
                scope: tokens.scope,
                access_token: tokens.access_token,
                refresh_token: tokens.refresh_token.or(Some(refresh.to_string())),
                expires_in: tokens.expires_in,
            },
        )?;
        Ok(access)
    }
}

impl CalendarProvider for GoogleCalendar {
    fn id(&self) -> &str {
        "google"
    }

    fn create_event(&self, event: &NewCalendarEvent) -> Result<CalendarEvent> {
        let _guard = self.session()?;
        let event = event.clone().validated()?;
        self.create_event_inner(&event, true)
    }

    fn list_upcoming(&self, limit: u32) -> Result<Vec<CalendarEvent>> {
        let _guard = self.session()?;
        self.list_upcoming_inner(limit, true)
    }
}

impl GoogleCalendar {
    fn create_event_inner(
        &self,
        event: &NewCalendarEvent,
        allow_refresh: bool,
    ) -> Result<CalendarEvent> {
        let start = parse_rfc3339(&event.start)?;
        let end = parse_rfc3339(&event.end)?;
        let body = json!({
            "summary": event.title,
            "description": event.description,
            "start": { "dateTime": start.to_rfc3339() },
            "end": { "dateTime": end.to_rfc3339() },
        });
        let url = format!(
            "{}/calendars/primary/events",
            self.endpoints.calendar_base.trim_end_matches('/')
        );
        let token = self.access_token()?;
        let response = self
            .http
            .post(&url)
            .bearer_auth(&token)
            .json(&body)
            .send()
            .map_err(|_| uncertain_creation())?;
        if response.status().as_u16() == 401 && allow_refresh {
            let refresh = stored_refresh_token(self.secrets.as_ref())?
                .ok_or_else(|| Error::msg("Connect Google Calendar first."))?;
            self.refresh_and_store(&refresh)?;
            return self.create_event_inner(event, false);
        }
        read_event(response)
    }

    fn list_upcoming_inner(&self, limit: u32, allow_refresh: bool) -> Result<Vec<CalendarEvent>> {
        let limit = limit.clamp(1, 50);
        let time_min = chrono::Utc::now().to_rfc3339();
        let url = format!(
            "{}/calendars/primary/events",
            self.endpoints.calendar_base.trim_end_matches('/')
        );
        let token = self.access_token()?;
        let response = self
            .http
            .get(&url)
            .query(&[
                ("singleEvents", "true"),
                ("orderBy", "startTime"),
                ("timeMin", time_min.as_str()),
                ("maxResults", &limit.to_string()),
            ])
            .bearer_auth(&token)
            .send()
            .map_err(|_| Error::msg("Could not reach Google Calendar."))?;
        if response.status().as_u16() == 401 && allow_refresh {
            let refresh = stored_refresh_token(self.secrets.as_ref())?
                .ok_or_else(|| Error::msg("Connect Google Calendar first."))?;
            self.refresh_and_store(&refresh)?;
            return self.list_upcoming_inner(limit, false);
        }
        let status = response.status();
        let body = response
            .text()
            .map_err(|_| Error::msg("Google Calendar returned an unreadable reply."))?;
        if !status.is_success() {
            return Err(Error::msg(google_error(
                &body,
                "Google Calendar could not list events.",
            )));
        }
        let parsed: EventList = serde_json::from_str(&body)
            .map_err(|_| Error::msg("Google Calendar returned an unreadable reply."))?;
        Ok(parsed
            .items
            .unwrap_or_default()
            .into_iter()
            .filter_map(event_from_google)
            .collect())
    }
}

fn uncertain_creation() -> Error {
    Error::msg("Event creation is unconfirmed. Check Google Calendar before trying again.")
}

fn read_event(response: reqwest::blocking::Response) -> Result<CalendarEvent> {
    let status = response.status();
    if status.is_server_error() || status.as_u16() == 408 {
        return Err(uncertain_creation());
    }
    let body = response.text().map_err(|_| uncertain_creation())?;
    if !status.is_success() {
        return Err(Error::msg(google_error(
            &body,
            "Google Calendar could not create the event.",
        )));
    }
    let parsed: GoogleEvent = serde_json::from_str(&body).map_err(|_| uncertain_creation())?;
    event_from_google(parsed).ok_or_else(uncertain_creation)
}

#[derive(Deserialize)]
struct EventList {
    items: Option<Vec<GoogleEvent>>,
}

#[derive(Deserialize)]
struct GoogleEvent {
    id: Option<String>,
    summary: Option<String>,
    description: Option<String>,
    start: Option<GoogleEventTime>,
    end: Option<GoogleEventTime>,
    #[serde(rename = "htmlLink")]
    html_link: Option<String>,
}

#[derive(Deserialize)]
struct GoogleEventTime {
    #[serde(rename = "dateTime")]
    date_time: Option<String>,
    date: Option<String>,
}

fn event_from_google(event: GoogleEvent) -> Option<CalendarEvent> {
    let id = event.id.filter(|value| !value.is_empty())?;
    let start = event_time(event.start.as_ref())?;
    let end = event_time(event.end.as_ref())?;
    Some(CalendarEvent {
        id,
        calendar_id: "primary".into(),
        title: event.summary.unwrap_or_else(|| "(no title)".into()),
        description: event.description.unwrap_or_default(),
        start,
        end,
        html_link: event.html_link,
    })
}

pub struct PendingGoogleConnect {
    session: u64,
    pub authorization_url: String,
    redirect_uri: String,
    verifier: String,
    client: OAuthClient,
    wait: LoopbackWait,
}

impl PendingGoogleConnect {
    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }
}

fn event_time(value: Option<&GoogleEventTime>) -> Option<String> {
    let value = value?;
    if let Some(date_time) = value.date_time.as_deref().filter(|item| !item.is_empty()) {
        return Some(date_time.to_string());
    }
    value
        .date
        .as_ref()
        .filter(|item| !item.is_empty())
        .map(|date| format!("{date}T00:00:00Z"))
}
