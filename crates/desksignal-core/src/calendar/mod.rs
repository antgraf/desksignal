//! Calendar access. v0 ships a Google provider. Other calendars can implement the same trait.

mod fake;
mod google;
pub(crate) mod oauth;
mod reminders;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

pub use fake::MemoryCalendar;
pub use google::{GoogleCalendar, GoogleEndpoints, PendingGoogleConnect, CALENDAR_SCOPE};
pub use oauth::{
    clear_tokens, complete_with_code, load_oauth_client, save_oauth_client, stored_refresh_token,
    OAuthClient,
};
pub use reminders::{
    create_with_reminder, schedule_event_reminder, CalendarCreation,
    due_reminders, fire_due_reminders, insert_reminder, list_reminders, reminder_fire_at,
    CalendarReminder, NewReminder,
};

/// One calendar backend. Google is the v0 implementation.
pub trait CalendarProvider: Send + Sync {
    fn id(&self) -> &str;
    fn create_event(&self, event: &NewCalendarEvent) -> Result<CalendarEvent>;
    fn list_upcoming(&self, limit: u32) -> Result<Vec<CalendarEvent>>;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEvent {
    pub id: String,
    pub calendar_id: String,
    pub title: String,
    pub description: String,
    pub start: String,
    pub end: String,
    pub html_link: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewCalendarEvent {
    pub title: String,
    pub description: String,
    /// RFC 3339 timestamp with offset.
    pub start: String,
    /// RFC 3339 timestamp with offset.
    pub end: String,
}

impl NewCalendarEvent {
    pub fn validated(mut self) -> Result<Self> {
        self.title = self.title.trim().to_string();
        self.description = self.description.trim().to_string();
        self.start = self.start.trim().to_string();
        self.end = self.end.trim().to_string();
        if self.title.is_empty() {
            return Err(Error::msg("Enter an event title."));
        }
        if self.title.len() > 500 {
            return Err(Error::msg("The event title is too long."));
        }
        if self.description.len() > 4000 {
            return Err(Error::msg("The event description is too long."));
        }
        let start = parse_rfc3339(&self.start)?;
        let end = parse_rfc3339(&self.end)?;
        if end <= start {
            return Err(Error::msg("The event must end after it starts."));
        }
        Ok(self)
    }
}

pub fn utc_now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}

pub fn parse_rfc3339(value: &str) -> Result<chrono::DateTime<chrono::FixedOffset>> {
    chrono::DateTime::parse_from_rfc3339(value).map_err(|_| {
        Error::msg("Use a date and time with a time zone, such as 2026-12-23T15:00:00-05:00.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_a_backwards_event() {
        let err = NewCalendarEvent {
            title: "Standup".into(),
            description: String::new(),
            start: "2026-12-23T16:00:00Z".into(),
            end: "2026-12-23T15:00:00Z".into(),
        }
        .validated()
        .unwrap_err();
        assert!(err.to_string().contains("end after"));
    }
}
