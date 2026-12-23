//! In-memory calendar used by tests when live Google Calendar is unavailable.

use std::sync::Mutex;

use super::{CalendarEvent, CalendarProvider, NewCalendarEvent};
use crate::error::Result;

#[derive(Default)]
pub struct MemoryCalendar {
    events: Mutex<Vec<CalendarEvent>>,
}

impl MemoryCalendar {
    pub fn new() -> Self {
        Self::default()
    }
}

impl CalendarProvider for MemoryCalendar {
    fn id(&self) -> &str {
        "memory"
    }

    fn create_event(&self, event: &NewCalendarEvent) -> Result<CalendarEvent> {
        let event = event.clone().validated()?;
        let mut events = self.events.lock().expect("calendar lock");
        let created = CalendarEvent {
            id: format!("mem-{}", events.len() + 1),
            calendar_id: "primary".into(),
            title: event.title,
            description: event.description,
            start: event.start,
            end: event.end,
            html_link: None,
        };
        events.push(created.clone());
        Ok(created)
    }

    fn list_upcoming(&self, limit: u32) -> Result<Vec<CalendarEvent>> {
        let events = self.events.lock().expect("calendar lock");
        Ok(events.iter().take(limit as usize).cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_provider_creates_and_lists() {
        let calendar = MemoryCalendar::new();
        let created = calendar
            .create_event(&NewCalendarEvent {
                title: "Dentist".into(),
                description: "Bring the form".into(),
                start: "2026-12-24T15:00:00Z".into(),
                end: "2026-12-24T15:30:00Z".into(),
            })
            .unwrap();
        assert_eq!(created.title, "Dentist");
        assert_eq!(calendar.list_upcoming(10).unwrap().len(), 1);
        assert_eq!(calendar.id(), "memory");
    }
}
