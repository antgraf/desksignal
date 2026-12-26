use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::error::Result;
use crate::sms::IncomingMessage;

/// Session health for the single incoming SMS consumer.
#[derive(Default)]
pub struct SmsStorage {
    retrying: AtomicBool,
    lost: AtomicUsize,
}

impl SmsStorage {
    pub fn warning(&self) -> Option<String> {
        let lost = self.lost.load(Ordering::Relaxed);
        if lost > 0 {
            Some(format!("Incoming messages not saved this session: {lost}. Check Google Messages."))
        } else if self.retrying.load(Ordering::Relaxed) {
            Some("Could not save an incoming message. Retrying…".into())
        } else {
            None
        }
    }

    /// Return true only when a new row was committed. Delay outside the database lock.
    pub fn store(&self, db: &Mutex<Connection>, message: &IncomingMessage) -> bool {
        self.store_with_delay(db, message, std::thread::sleep)
    }

    fn store_with_delay(
        &self,
        db: &Mutex<Connection>,
        message: &IncomingMessage,
        mut delay: impl FnMut(Duration),
    ) -> bool {
        for wait_ms in [0, 200, 800] {
            if wait_ms > 0 {
                self.retrying.store(true, Ordering::Relaxed);
                delay(Duration::from_millis(wait_ms));
            }
            let Ok(conn) = db.lock() else { break };
            if let Ok(inserted) = record_sms_event(&conn, message) {
                self.retrying.store(false, Ordering::Relaxed);
                return inserted;
            }
        }
        self.lost.fetch_add(1, Ordering::Relaxed);
        self.retrying.store(false, Ordering::Relaxed);
        false
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredSmsEvent {
    pub id: i64,
    pub conversation_id: String,
    pub sender: String,
    pub body: String,
    pub source: String,
    pub received_at: String,
    pub otp: Option<String>,
    pub action: String,
    pub filter_source: String,
}

/// Store one incoming message. Returns false when the same event is already stored.
pub fn record_sms_event(conn: &Connection, message: &IncomingMessage) -> Result<bool> {
    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM sms_events
             WHERE conversation_id = ?1 AND received_at = ?2 AND body = ?3 AND source = ?4",
            params![
                message.conversation_id,
                message.received_at,
                message.text,
                message.source
            ],
            |row| row.get(0),
        )
        .optional()?;
    if existing.is_some() {
        return Ok(false);
    }
    let otp = crate::mail::extract_otp("", &message.text);
    conn.execute(
        "INSERT INTO sms_events (conversation_id, sender, body, source, received_at, otp, action, classified_action, filter_source)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'notify', 'notify', 'pending')",
        params![
            message.conversation_id,
            message.from,
            message.text,
            message.source,
            message.received_at,
            otp
        ],
    )?;
    Ok(true)
}

pub fn set_sms_filter(
    conn: &Connection,
    id: i64,
    action: &str,
    classified_action: &str,
    filter_source: &str,
) -> Result<()> {
    conn.execute(
        "UPDATE sms_events SET action = ?1, classified_action = ?2, filter_source = ?3 WHERE id = ?4",
        params![action, classified_action, filter_source, id],
    )?;
    Ok(())
}

pub fn list_sms_events(conn: &Connection, limit: u32) -> Result<Vec<StoredSmsEvent>> {
    let mut stmt = conn.prepare(
        "SELECT id, conversation_id, sender, body, source, received_at, otp, action, filter_source
         FROM sms_events ORDER BY id DESC LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit], |row| {
        Ok(StoredSmsEvent {
            id: row.get(0)?,
            conversation_id: row.get(1)?,
            sender: row.get(2)?,
            body: row.get(3)?,
            source: row.get(4)?,
            received_at: row.get(5)?,
            otp: row.get(6)?,
            action: row
                .get::<_, Option<String>>(7)?
                .unwrap_or_else(|| "notify".into()),
            filter_source: row.get::<_, Option<String>>(8)?.unwrap_or_default(),
        })
    })?;
    let mut events = Vec::new();
    for row in rows {
        events.push(row?);
    }
    Ok(events)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_database;

    #[test]
    fn transient_and_permanent_write_failures_are_distinct_from_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let db = Mutex::new(open_database(&dir.path().join("desksignal.db")).unwrap());
        let storage = SmsStorage::default();
        let mut message = IncomingMessage {
            conversation_id: "42".into(),
            from: "private sender".into(),
            text: "private body".into(),
            source: "notification".into(),
            received_at: "2026-12-22T22:24:00.000Z".into(),
        };
        let fail = "CREATE TEMP TRIGGER fail BEFORE INSERT ON sms_events
                    BEGIN SELECT RAISE(ABORT, 'private error'); END;";
        db.lock().unwrap().execute_batch(fail).unwrap();
        assert!(storage.store_with_delay(&db, &message, |_| {
            assert!(storage.warning().unwrap().contains("Retrying"));
            db.try_lock().unwrap().execute_batch("DROP TRIGGER fail").unwrap();
        }));
        assert!(!storage.store(&db, &message));
        assert_eq!(storage.warning(), None);
        assert_eq!(list_sms_events(&db.lock().unwrap(), 10).unwrap().len(), 1);

        message.text.push('!');
        db.lock().unwrap().execute_batch(fail).unwrap();
        let mut delays = 0;
        assert!(!storage.store_with_delay(&db, &message, |_| delays += 1));
        assert_eq!(delays, 2);
        let warning = storage.warning().unwrap();
        assert!(warning.contains("session: 1"));
        assert!(!warning.contains("private"));
    }

    #[test]
    fn stores_a_message_once() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open_database(&dir.path().join("desksignal.db")).unwrap();
        let message = IncomingMessage {
            conversation_id: "42".into(),
            from: "Alex".into(),
            text: "hello".into(),
            source: "notification".into(),
            received_at: "2026-12-22T22:24:00.000Z".into(),
        };
        assert!(record_sms_event(&conn, &message).unwrap());
        assert!(!record_sms_event(&conn, &message).unwrap());
        let stored = list_sms_events(&conn, 10).unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].sender, "Alex");
        assert_eq!(stored[0].body, "hello");
        assert_eq!(stored[0].action, "notify");
    }

    #[test]
    fn extracts_an_sms_code_locally() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open_database(&dir.path().join("desksignal.db")).unwrap();
        let message = IncomingMessage {
            conversation_id: "7".into(),
            from: "Bank".into(),
            text: "Your verification code is 482193.".into(),
            source: "notification".into(),
            received_at: "2026-12-23T12:00:00.000Z".into(),
        };
        assert!(record_sms_event(&conn, &message).unwrap());
        let stored = list_sms_events(&conn, 1).unwrap();
        assert_eq!(stored[0].otp.as_deref(), Some("482193"));
    }
}
