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
    received_at TEXT NOT NULL,
    otp TEXT,
    action TEXT NOT NULL DEFAULT 'notify',
    classified_action TEXT,
    filter_source TEXT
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
CREATE TABLE IF NOT EXISTS gmail_history (
    account TEXT PRIMARY KEY, history_id TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS gmail_ids (
    uid INTEGER PRIMARY KEY, account TEXT NOT NULL, gmail_id TEXT NOT NULL,
    UNIQUE(account, gmail_id)
);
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
    classified_action TEXT,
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
CREATE TABLE IF NOT EXISTS sms_rules (
    id INTEGER PRIMARY KEY,
    sender TEXT NOT NULL COLLATE NOCASE UNIQUE,
    action TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS classifier_cache (
    cache_key TEXT PRIMARY KEY,
    action TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS classifier_queue (
    id INTEGER PRIMARY KEY,
    channel TEXT NOT NULL,
    message_key TEXT NOT NULL,
    redacted_state TEXT NOT NULL,
    fallback_action TEXT NOT NULL,
    cache_key TEXT NOT NULL DEFAULT '',
    queued_at TEXT NOT NULL,
    UNIQUE(channel, message_key)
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
    if version < 4 {
        migrate_v4(&conn)?;
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('schema_version', '4')
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [],
        )?;
    }
    // Builds that already recorded schema 4 may still lack the queue cache key.
    add_column(
        &conn,
        "classifier_queue",
        "cache_key",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    conn.execute_batch(include_str!("plugins/storage.sql"))?;
    Ok(conn)
}

// This acknowledgment belongs to the local profile, outside transferable preferences.
pub fn messages_risk_acknowledged(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM settings WHERE key = 'messages_risk_acknowledged' AND value = 'true')",
        [],
        |row| row.get(0),
    )?)
}

pub fn acknowledge_messages_risk(conn: &Connection) -> Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES ('messages_risk_acknowledged', 'true')
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [],
    )?;
    Ok(())
}

fn migrate_v4(conn: &Connection) -> Result<()> {
    add_column(conn, "sms_events", "otp", "TEXT")?;
    add_column(
        conn,
        "sms_events",
        "action",
        "TEXT NOT NULL DEFAULT 'notify'",
    )?;
    add_column(conn, "sms_events", "classified_action", "TEXT")?;
    add_column(conn, "sms_events", "filter_source", "TEXT")?;
    add_column(conn, "inbox_messages", "classified_action", "TEXT")?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS sms_rules (
            id INTEGER PRIMARY KEY,
            sender TEXT NOT NULL COLLATE NOCASE UNIQUE,
            action TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS classifier_cache (
            cache_key TEXT PRIMARY KEY,
            action TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS classifier_queue (
            id INTEGER PRIMARY KEY,
            channel TEXT NOT NULL,
            message_key TEXT NOT NULL,
            redacted_state TEXT NOT NULL,
            fallback_action TEXT NOT NULL,
            cache_key TEXT NOT NULL DEFAULT '',
            queued_at TEXT NOT NULL,
            UNIQUE(channel, message_key)
        );",
    )?;
    add_column(
        conn,
        "classifier_queue",
        "cache_key",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    Ok(())
}

fn add_column(conn: &Connection, table: &str, column: &str, decl: &str) -> Result<()> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let names: Vec<String> = stmt
        .query_map([], |row| row.get(1))?
        .collect::<std::result::Result<_, _>>()?;
    if !names.iter().any(|name| name == column) {
        conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN {column} {decl}"),
            [],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_risk_acknowledgment_survives_migration_and_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("desksignal.db");
        let conn = open_database(&path).unwrap();
        assert!(!messages_risk_acknowledged(&conn).unwrap());
        acknowledge_messages_risk(&conn).unwrap();
        crate::SettingsManager::open(dir.path(), &conn).unwrap();
        drop(conn);
        let conn = open_database(&path).unwrap();
        assert!(messages_risk_acknowledged(&conn).unwrap());
        acknowledge_messages_risk(&conn).unwrap();
        assert!(messages_risk_acknowledged(&conn).unwrap());
    }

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
        assert_eq!(version, "4");
        // Opening again is idempotent.
        drop(conn);
        let conn = open_database(&path).unwrap();
        let tables: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name IN ('meta', 'settings', 'sms_events', 'calendar_reminders', 'inbox_messages', 'inbox_rules', 'inbox_cursors', 'sms_rules', 'classifier_cache', 'classifier_queue')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(tables, 10);
    }
}
