use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::error::Result;
use crate::sms::IncomingMessage;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredSmsEvent {
    pub id: i64,
    pub conversation_id: String,
    pub sender: String,
    pub body: String,
    pub source: String,
    pub received_at: String,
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
    conn.execute(
        "INSERT INTO sms_events (conversation_id, sender, body, source, received_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            message.conversation_id,
            message.from,
            message.text,
            message.source,
            message.received_at
        ],
    )?;
    Ok(true)
}

pub fn list_sms_events(conn: &Connection, limit: u32) -> Result<Vec<StoredSmsEvent>> {
    let mut stmt = conn.prepare(
        "SELECT id, conversation_id, sender, body, source, received_at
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
    }
}
