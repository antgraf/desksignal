//! Local reminders. DeskSignal stores them and raises its own notification.

use rusqlite::{params, Connection};
use serde::Serialize;

use super::{parse_rfc3339, CalendarEvent, CalendarProvider, NewCalendarEvent};
use crate::error::{Error, Result};
use crate::ports::Notifier;
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarReminder {
    pub id: i64,
    pub provider: String,
    pub event_id: String,
    pub title: String,
    pub fire_at: String,
    pub fired_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewReminder {
    pub provider: String,
    pub event_id: String,
    pub title: String,
    pub fire_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarCreation {
    pub event: CalendarEvent,
    pub reminder_scheduled: bool,
}

pub fn create_with_reminder(
    calendar: &dyn CalendarProvider,
    db: &Mutex<Connection>,
    input: NewCalendarEvent,
    minutes: i64,
) -> Result<CalendarCreation> {
    let input = input.validated()?;
    reminder_fire_at(&input.start, minutes)?;
    let event = calendar.create_event(&input)?;
    // The remote write succeeded. Never turn a local error into a failed create.
    let reminder_scheduled = schedule_event_reminder(db, calendar.id(), &event, minutes).is_ok();
    Ok(CalendarCreation {
        event,
        reminder_scheduled,
    })
}

pub fn schedule_event_reminder(
    db: &Mutex<Connection>,
    provider: &str,
    event: &CalendarEvent,
    minutes: i64,
) -> Result<()> {
    let fire_at = reminder_fire_at(&event.start, minutes)?;
    let mut db = db
        .lock()
        .map_err(|_| Error::msg("The database is unavailable."))?;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM calendar_reminders WHERE provider = ?1 AND event_id = ?2)",
        params![provider, event.id],
        |row| row.get(0),
    )?;
    if !exists {
        insert_reminder(
            &tx,
            &NewReminder {
                provider: provider.into(),
                event_id: event.id.clone(),
                title: event.title.clone(),
                fire_at,
            },
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub fn reminder_fire_at(event_start: &str, minutes_before: i64) -> Result<String> {
    if !(0..=10_080).contains(&minutes_before) {
        return Err(Error::msg(
            "Choose a reminder from 0 to 10080 minutes before the event.",
        ));
    }
    let start = parse_rfc3339(event_start)?;
    let fire = start.with_timezone(&chrono::Utc) - chrono::Duration::minutes(minutes_before);
    Ok(fire.to_rfc3339())
}

pub fn insert_reminder(conn: &Connection, reminder: &NewReminder) -> Result<CalendarReminder> {
    let title = reminder.title.trim();
    if title.is_empty() {
        return Err(Error::msg("A reminder needs an event title."));
    }
    parse_rfc3339(&reminder.fire_at)?;
    conn.execute(
        "INSERT INTO calendar_reminders (provider, event_id, title, fire_at, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            reminder.provider,
            reminder.event_id,
            title,
            reminder.fire_at,
            chrono::Utc::now().to_rfc3339()
        ],
    )?;
    let id = conn.last_insert_rowid();
    Ok(CalendarReminder {
        id,
        provider: reminder.provider.clone(),
        event_id: reminder.event_id.clone(),
        title: title.to_string(),
        fire_at: reminder.fire_at.clone(),
        fired_at: None,
    })
}

pub fn list_reminders(conn: &Connection, limit: u32) -> Result<Vec<CalendarReminder>> {
    let mut stmt = conn.prepare(
        "SELECT id, provider, event_id, title, fire_at, fired_at
         FROM calendar_reminders ORDER BY fire_at ASC, id ASC LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit], reminder_from_row)?;
    let mut reminders = Vec::new();
    for row in rows {
        reminders.push(row?);
    }
    Ok(reminders)
}

pub fn due_reminders(conn: &Connection, now: &str) -> Result<Vec<CalendarReminder>> {
    let now = parse_rfc3339(now)?;
    let mut stmt = conn.prepare(
        "SELECT id, provider, event_id, title, fire_at, fired_at
         FROM calendar_reminders
         WHERE fired_at IS NULL
         ORDER BY fire_at ASC, id ASC",
    )?;
    let rows = stmt.query_map([], reminder_from_row)?;
    let mut reminders = Vec::new();
    for row in rows {
        let reminder = row?;
        if parse_rfc3339(&reminder.fire_at)? <= now {
            reminders.push(reminder);
        }
    }
    Ok(reminders)
}

/// Show a notification for each due reminder, then mark it fired.
/// When notifications are off, due reminders stay pending.
pub fn fire_due_reminders(
    conn: &Connection,
    notifier: &dyn Notifier,
    notifications_enabled: bool,
    now: &str,
) -> Result<usize> {
    if !notifications_enabled {
        return Ok(0);
    }
    let due = due_reminders(conn, now)?;
    let mut fired = 0;
    for reminder in due {
        notifier.notify("Calendar reminder", &reminder.title)?;
        mark_reminder_fired(conn, reminder.id, now)?;
        fired += 1;
    }
    Ok(fired)
}

pub fn mark_reminder_fired(conn: &Connection, id: i64, fired_at: &str) -> Result<()> {
    conn.execute(
        "UPDATE calendar_reminders SET fired_at = ?1 WHERE id = ?2 AND fired_at IS NULL",
        params![fired_at, id],
    )?;
    Ok(())
}

fn reminder_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CalendarReminder> {
    Ok(CalendarReminder {
        id: row.get(0)?,
        provider: row.get(1)?,
        event_id: row.get(2)?,
        title: row.get(3)?,
        fire_at: row.get(4)?,
        fired_at: row.get(5)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_database;

    #[test]
    fn stores_a_reminder_and_lists_it_when_due() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open_database(&dir.path().join("desksignal.db")).unwrap();
        let fire_at = reminder_fire_at("2026-12-23T15:00:00Z", 10).unwrap();
        assert_eq!(fire_at, "2026-12-23T14:50:00+00:00");
        insert_reminder(
            &conn,
            &NewReminder {
                provider: "memory".into(),
                event_id: "mem-1".into(),
                title: "Dentist".into(),
                fire_at: fire_at.clone(),
            },
        )
        .unwrap();
        assert!(due_reminders(&conn, "2026-12-23T14:49:00Z")
            .unwrap()
            .is_empty());
        let due = due_reminders(&conn, "2026-12-23T14:50:00Z").unwrap();
        assert_eq!(due.len(), 1);
        mark_reminder_fired(&conn, due[0].id, "2026-12-23T14:50:01Z").unwrap();
        assert!(due_reminders(&conn, "2026-12-23T16:00:00Z")
            .unwrap()
            .is_empty());
        assert_eq!(
            list_reminders(&conn, 10).unwrap()[0].fired_at.as_deref(),
            Some("2026-12-23T14:50:01Z")
        );
    }
}
