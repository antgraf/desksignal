use std::path::Path;

use rusqlite::Connection;

use crate::error::Result;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS sms_events (
    id INTEGER PRIMARY KEY,
    conversation_id TEXT NOT NULL,
    sender TEXT NOT NULL,
    body TEXT NOT NULL,
    source TEXT NOT NULL,
    received_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS calendar_reminders (
    id INTEGER PRIMARY KEY,
    provider TEXT NOT NULL,
    event_id TEXT NOT NULL,
    title TEXT NOT NULL,
    fire_at TEXT NOT NULL,
    fired_at TEXT,
    created_at TEXT NOT NULL
);
-- Earlier preview builds used unscoped mail_messages/mail_rules. Leave
-- those tables untouched: there is no reliable owner for their data.
CREATE TABLE IF NOT EXISTS inbox_cursors (
    account TEXT NOT NULL,
    validity INTEGER NOT NULL,
    uid INTEGER NOT NULL,
    PRIMARY KEY (account, validity)
);
CREATE TABLE IF NOT EXISTS inbox_messages (
    account TEXT NOT NULL,
    validity INTEGER NOT NULL,
    uid INTEGER NOT NULL,
    sender TEXT NOT NULL,
    subject TEXT NOT NULL,
    snippet TEXT NOT NULL,
    otp TEXT,
    action TEXT NOT NULL,
    received_at TEXT NOT NULL,
    PRIMARY KEY (account, validity, uid)
);
CREATE TABLE IF NOT EXISTS inbox_rules (
    account TEXT NOT NULL,
    id INTEGER PRIMARY KEY,
    field TEXT NOT NULL,
    pattern TEXT NOT NULL COLLATE NOCASE,
    action TEXT NOT NULL,
    UNIQUE(account, field, pattern)
);
";

pub fn open_database(path: &Path) -> Result<Connection> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(path)?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.execute_batch(SCHEMA)?;
    let version: i64 = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |row| row.get::<_, String>(0),
        )
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    if version < 2 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS sms_events (
                id INTEGER PRIMARY KEY,
                conversation_id TEXT NOT NULL,
                sender TEXT NOT NULL,
                body TEXT NOT NULL,
                source TEXT NOT NULL,
                received_at TEXT NOT NULL
            );",
        )?;
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('schema_version', '2')
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [],
        )?;
    }
    if version < 3 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS calendar_reminders (
                id INTEGER PRIMARY KEY,
                provider TEXT NOT NULL,
                event_id TEXT NOT NULL,
                title TEXT NOT NULL,
                fire_at TEXT NOT NULL,
                fired_at TEXT,
                created_at TEXT NOT NULL
            );",
        )?;
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('schema_version', '3')
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [],
        )?;
    }
    Ok(conn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_schema_and_records_version() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("desksignal.db");
        let conn = open_database(&path).unwrap();
        let version: String = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(version, "3");
        // Opening again is idempotent.
        drop(conn);
        let conn = open_database(&path).unwrap();
        let tables: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name IN ('meta', 'settings', 'sms_events', 'calendar_reminders', 'inbox_messages', 'inbox_rules', 'inbox_cursors')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(tables, 7);
    }
}
