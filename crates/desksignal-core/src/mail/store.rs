use rusqlite::{params, Connection, OptionalExtension};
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
    pub classified_action: String,
    pub received_at: String,
}

// Gmail only synchronizes INBOX. A UID is unique within one account and UIDVALIDITY.
pub fn mail_cursor(conn: &Connection, account: &str, validity: u32) -> Result<Option<u32>> {
    Ok(conn
        .query_row(
            "SELECT uid FROM inbox_cursors WHERE account=?1 AND validity=?2",
            params![account, validity],
            |row| row.get(0),
        )
        .optional()?)
}

pub fn set_mail_cursor(conn: &Connection, account: &str, validity: u32, uid: u32) -> Result<()> {
    conn.execute(
        "INSERT INTO inbox_cursors(account, validity, uid) VALUES (?1,?2,?3)
                 ON CONFLICT(account, validity) DO UPDATE SET uid=excluded.uid",
        params![account, validity, uid],
    )?;
    Ok(())
}

/// Store a triaged message. The body is not a column.
pub fn upsert_mail_message(
    conn: &Connection,
    account: &str,
    validity: u32,
    message: &StoredMailMessage,
) -> Result<bool> {
    let changed = conn.execute(
        "INSERT INTO inbox_messages (uid, sender, subject, snippet, otp, action, classified_action, received_at, account, validity)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(account, validity, uid) DO UPDATE SET
            sender = excluded.sender,
            subject = excluded.subject,
            snippet = excluded.snippet,
            otp = excluded.otp,
            action = excluded.action,
            classified_action = excluded.classified_action,
            received_at = excluded.received_at",
        params![
            message.uid,
            message.sender,
            message.subject,
            message.snippet,
            message.otp,
            message.action,
            message.classified_action,
            message.received_at, account, validity
        ],
    )?;
    Ok(changed > 0)
}

pub fn list_mail_messages(
    conn: &Connection,
    account: &str,
    validity: u32,
    limit: u32,
) -> Result<Vec<StoredMailMessage>> {
    let mut stmt = conn.prepare(
        "SELECT uid, sender, subject, snippet, otp, action, classified_action, received_at
         FROM inbox_messages WHERE account=?2 AND validity=?3 ORDER BY uid DESC LIMIT ?1",
    )?;
    let rows = stmt.query_map(params![limit, account, validity], |row| {
        Ok(StoredMailMessage {
            uid: row.get(0)?,
            sender: row.get(1)?,
            subject: row.get(2)?,
            snippet: row.get(3)?,
            otp: row.get(4)?,
            action: row.get(5)?,
            classified_action: row.get::<_, Option<String>>(6)?.unwrap_or_default(),
            received_at: row.get(7)?,
        })
    })?;
    let mut messages = Vec::new();
    for row in rows {
        messages.push(row?);
    }
    Ok(messages)
}

pub fn list_mail_rules(conn: &Connection, account: &str) -> Result<Vec<MailRule>> {
    let mut stmt = conn.prepare(
        "SELECT id, field, pattern, action FROM inbox_rules WHERE account=?1 ORDER BY id",
    )?;
    let rows = stmt.query_map([account], |row| {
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

pub fn save_mail_rule(conn: &Connection, account: &str, rule: &MailRule) -> Result<MailRule> {
    let id = conn.query_row(
        "INSERT INTO inbox_rules (account, field, pattern, action) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(account, field, pattern) DO UPDATE SET action=excluded.action RETURNING id",
        params![account, rule.field, rule.pattern, rule.action.as_str()],
        |row| row.get(0),
    )?;
    Ok(MailRule {
        id,
        field: rule.field.clone(),
        pattern: rule.pattern.clone(),
        action: rule.action,
    })
}

pub fn delete_mail_rule(conn: &Connection, account: &str, id: i64) -> Result<()> {
    conn.execute(
        "DELETE FROM inbox_rules WHERE id = ?1 AND account=?2",
        params![id, account],
    )?;
    Ok(())
}

pub fn reapply_rules(conn: &Connection, account: &str, validity: u32) -> Result<()> {
    let rules = list_mail_rules(conn, account)?;
    let mut read = conn.prepare(
        "SELECT uid, sender, subject, otp, action, classified_action FROM inbox_messages
         WHERE account=?1 AND validity=?2 AND uid>?3 ORDER BY uid LIMIT 256",
    )?;
    let mut update = conn.prepare(
        "UPDATE inbox_messages SET action=?1 WHERE uid=?2 AND account=?3 AND validity=?4",
    )?;
    let mut last = 0u32;
    loop {
        let mut rows = read.query(params![account, validity, last])?;
        let start = last;
        let mut changes = Vec::new();
        while let Some(row) = rows.next()? {
            last = row.get(0)?;
            let sender = row.get::<_, String>(1)?;
            let subject = row.get::<_, String>(2)?;
            let otp = row.get::<_, Option<String>>(3)?;
            let classified = row
                .get::<_, Option<String>>(5)?
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| {
                    crate::mail::rules::decide(&sender, &subject, otp.as_deref(), &[])
                        .as_str()
                        .to_string()
                });
            let action = if rules.iter().any(|rule| rule.matches(&sender, &subject)) {
                crate::mail::rules::decide(&sender, &subject, otp.as_deref(), &rules)
                    .as_str()
                    .to_string()
            } else {
                classified
            };
            if action != row.get::<_, String>(4)? {
                changes.push((last, action));
            }
        }
        drop(rows);
        if last == start {
            break;
        }
        for (uid, action) in changes {
            update.execute(params![action, uid, account, validity])?;
        }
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
            classified_action: "otp".into(),
            received_at: "2026-12-23T00:00:00Z".into(),
        };
        upsert_mail_message(&conn, "a", 1, &message).unwrap();
        let stored = list_mail_messages(&conn, "a", 1, 10).unwrap();
        assert_eq!(stored, vec![message]);
        assert!(list_mail_messages(&conn, "b", 1, 10).unwrap().is_empty());
        assert!(list_mail_messages(&conn, "a", 2, 10).unwrap().is_empty());
        set_mail_cursor(&conn, "a", 1, 7).unwrap();
        assert_eq!(mail_cursor(&conn, "a", 2).unwrap(), None);
        assert_eq!(mail_cursor(&conn, "b", 1).unwrap(), None);
        let mut rule = MailRule::one_click("otp@bank.example", MailRuleAction::Silence).unwrap();
        let saved = save_mail_rule(&conn, "a", &rule).unwrap();
        assert!(list_mail_rules(&conn, "b").unwrap().is_empty());
        rule.action = MailRuleAction::Notify;
        assert_eq!(save_mail_rule(&conn, "a", &rule).unwrap().id, saved.id);
        delete_mail_rule(&conn, "b", saved.id).unwrap();
        assert_eq!(list_mail_rules(&conn, "a").unwrap().len(), 1);
        reapply_rules(&conn, "a", 1).unwrap();
        assert_eq!(
            list_mail_messages(&conn, "a", 1, 1).unwrap()[0].action,
            "notify"
        );
        delete_mail_rule(&conn, "a", saved.id).unwrap();
        reapply_rules(&conn, "a", 1).unwrap();
        assert_eq!(
            list_mail_messages(&conn, "a", 1, 1).unwrap()[0].action,
            "otp"
        );
        let columns: Vec<String> = conn
            .prepare("PRAGMA table_info(inbox_messages)")
            .unwrap()
            .query_map([], |row| row.get(1))
            .unwrap()
            .map(|row| row.unwrap())
            .collect();
        assert!(!columns.iter().any(|name| name == "body"));
    }
}
