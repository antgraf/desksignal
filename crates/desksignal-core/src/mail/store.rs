use rusqlite::{params, Connection};
use serde::Serialize;

use crate::error::Result;
use crate::mail::rules::{MailRule, MailRuleAction};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredMailMessage {
    pub uid: u32,
    pub sender: String,
    pub subject: String,
    pub snippet: String,
    pub otp: Option<String>,
    pub action: String,
    pub received_at: String,
}

/// Store a triaged message. The body is not a column.
pub fn upsert_mail_message(conn: &Connection, message: &StoredMailMessage) -> Result<bool> {
    let changed = conn.execute(
        "INSERT INTO mail_messages (uid, sender, subject, snippet, otp, action, received_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(uid) DO UPDATE SET
            sender = excluded.sender,
            subject = excluded.subject,
            snippet = excluded.snippet,
            otp = excluded.otp,
            action = excluded.action,
            received_at = excluded.received_at",
        params![
            message.uid,
            message.sender,
            message.subject,
            message.snippet,
            message.otp,
            message.action,
            message.received_at
        ],
    )?;
    Ok(changed > 0)
}

pub fn list_mail_messages(conn: &Connection, limit: u32) -> Result<Vec<StoredMailMessage>> {
    let mut stmt = conn.prepare(
        "SELECT uid, sender, subject, snippet, otp, action, received_at
         FROM mail_messages ORDER BY uid DESC LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit], |row| {
        Ok(StoredMailMessage {
            uid: row.get(0)?,
            sender: row.get(1)?,
            subject: row.get(2)?,
            snippet: row.get(3)?,
            otp: row.get(4)?,
            action: row.get(5)?,
            received_at: row.get(6)?,
        })
    })?;
    let mut messages = Vec::new();
    for row in rows {
        messages.push(row?);
    }
    Ok(messages)
}

pub fn mail_uid_seen(conn: &Connection, uid: u32) -> Result<bool> {
    let count: i64 = conn.query_row(
        "SELECT count(*) FROM mail_messages WHERE uid = ?1",
        [uid],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

pub fn list_mail_rules(conn: &Connection) -> Result<Vec<MailRule>> {
    let mut stmt = conn.prepare("SELECT id, field, pattern, action FROM mail_rules ORDER BY id")?;
    let rows = stmt.query_map([], |row| {
        let action: String = row.get(3)?;
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            action,
        ))
    })?;
    let mut rules = Vec::new();
    for row in rows {
        let (id, field, pattern, action) = row?;
        rules.push(MailRule {
            id,
            field,
            pattern,
            action: MailRuleAction::parse(&action)?,
        });
    }
    Ok(rules)
}

pub fn save_mail_rule(conn: &Connection, rule: &MailRule) -> Result<MailRule> {
    conn.execute(
        "INSERT INTO mail_rules (field, pattern, action) VALUES (?1, ?2, ?3)",
        params![rule.field, rule.pattern, rule.action.as_str()],
    )?;
    let id = conn.last_insert_rowid();
    Ok(MailRule {
        id,
        field: rule.field.clone(),
        pattern: rule.pattern.clone(),
        action: rule.action,
    })
}

pub fn delete_mail_rule(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM mail_rules WHERE id = ?1", [id])?;
    Ok(())
}

pub fn reapply_rules(conn: &Connection) -> Result<()> {
    let rules = list_mail_rules(conn)?;
    let messages = list_mail_messages(conn, 200)?;
    for message in messages {
        let action = crate::mail::rules::decide(
            &message.sender,
            &message.subject,
            message.otp.as_deref(),
            &rules,
        );
        conn.execute(
            "UPDATE mail_messages SET action = ?1 WHERE uid = ?2",
            params![action.as_str(), message.uid],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_database;

    #[test]
    fn stores_headers_without_a_body_column() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open_database(&dir.path().join("desksignal.db")).unwrap();
        let message = StoredMailMessage {
            uid: 7,
            sender: "Bank <otp@bank.example>".into(),
            subject: "Your verification code is 441122".into(),
            snippet: "Use the code to sign in.".into(),
            otp: Some("441122".into()),
            action: "otp".into(),
            received_at: "2026-12-23T00:00:00Z".into(),
        };
        upsert_mail_message(&conn, &message).unwrap();
        let stored = list_mail_messages(&conn, 10).unwrap();
        assert_eq!(stored, vec![message]);
        let columns: Vec<String> = conn
            .prepare("PRAGMA table_info(mail_messages)")
            .unwrap()
            .query_map([], |row| row.get(1))
            .unwrap()
            .map(|row| row.unwrap())
            .collect();
        assert!(!columns.iter().any(|name| name == "body"));
    }
}
