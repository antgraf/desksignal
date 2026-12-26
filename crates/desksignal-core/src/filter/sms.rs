use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::events::{list_sms_events, record_sms_event, set_sms_filter, SmsStorage, StoredSmsEvent};
use crate::filter::engine::FilterEngine;
use crate::mail::{extract_otp, MailRuleAction};
use crate::sms::IncomingMessage;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmsRule {
    pub id: i64,
    pub sender: String,
    pub action: MailRuleAction,
}

pub fn one_click_sms_rule(sender: &str, action: MailRuleAction) -> Result<SmsRule> {
    let pattern = sender.trim().to_string();
    if pattern.is_empty() || pattern.contains('\0') {
        return Err(Error::msg("That sender cannot be used in a rule."));
    }
    Ok(SmsRule {
        id: 0,
        sender: pattern,
        action,
    })
}

pub fn list_sms_rules(conn: &Connection) -> Result<Vec<SmsRule>> {
    let mut stmt = conn.prepare("SELECT id, sender, action FROM sms_rules ORDER BY id")?;
    let rows = stmt.query_map([], |row| {
        let action: String = row.get(2)?;
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?, action))
    })?;
    let mut rules = Vec::new();
    for row in rows {
        let (id, sender, action) = row?;
        rules.push(SmsRule {
            id,
            sender,
            action: MailRuleAction::parse(&action)?,
        });
    }
    Ok(rules)
}

pub fn save_sms_rule(conn: &Connection, rule: &SmsRule) -> Result<SmsRule> {
    let id = conn.query_row(
        "INSERT INTO sms_rules (sender, action) VALUES (?1, ?2)
         ON CONFLICT(sender) DO UPDATE SET action = excluded.action RETURNING id",
        params![rule.sender, rule.action.as_str()],
        |row| row.get(0),
    )?;
    Ok(SmsRule {
        id,
        sender: rule.sender.clone(),
        action: rule.action,
    })
}

pub fn delete_sms_rule(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM sms_rules WHERE id = ?1", [id])?;
    Ok(())
}

pub fn matching_sms_rule<'a>(sender: &str, rules: &'a [SmsRule]) -> Option<&'a SmsRule> {
    let needle = sender.trim();
    rules
        .iter()
        .find(|rule| rule.sender.eq_ignore_ascii_case(needle))
}

pub fn sms_event_id(
    conn: &Connection,
    conversation_id: &str,
    received_at: &str,
    body: &str,
    source: &str,
) -> Result<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT id FROM sms_events
             WHERE conversation_id = ?1 AND received_at = ?2 AND body = ?3 AND source = ?4",
            params![conversation_id, received_at, body, source],
            |row| row.get(0),
        )
        .optional()?)
}

/// Store a new SMS, then apply one-click rules and Jev. Returns the stored row
/// when this event was new. Duplicate events return None.
pub fn triage_sms(
    db: &Mutex<Connection>,
    filter: &FilterEngine,
    message: &IncomingMessage,
) -> Result<Option<StoredSmsEvent>> {
    let stored = {
        let conn = db.lock().expect("database lock");
        record_sms_event(&conn, message)?
    };
    if !stored {
        return Ok(None);
    }
    classify_stored_sms(db, filter, message)
}

impl SmsStorage {
    /// Retry only the insert. Replaying triage after a successful insert would
    /// treat the message as a duplicate and skip its rules and notification.
    pub fn triage(
        &self,
        db: &Mutex<Connection>,
        filter: &FilterEngine,
        message: &IncomingMessage,
    ) -> Result<Option<StoredSmsEvent>> {
        if !self.store(db, message) {
            return Ok(None);
        }
        classify_stored_sms(db, filter, message)
    }
}

fn classify_stored_sms(
    db: &Mutex<Connection>,
    filter: &FilterEngine,
    message: &IncomingMessage,
) -> Result<Option<StoredSmsEvent>> {
    let (id, otp, rules) = {
        let conn = db.lock().expect("database lock");
        let id = sms_event_id(
            &conn,
            &message.conversation_id,
            &message.received_at,
            &message.text,
            &message.source,
        )?
        .ok_or_else(|| Error::msg("The text was stored but could not be read back."))?;
        let otp = extract_otp("", &message.text);
        let rules = list_sms_rules(&conn)?;
        (id, otp, rules)
    };
    let decision = filter.classify_sms(db, id, &message.from, &message.text, otp.as_deref(), &rules)?;
    {
        let conn = db.lock().expect("database lock");
        set_sms_filter(
            &conn,
            id,
            &decision.action,
            &decision.classified_action,
            &decision.source,
        )?;
    }
    let events = list_sms_events(&*db.lock().expect("database lock"), 50)?;
    Ok(events.into_iter().find(|event| event.id == id))
}

pub fn reapply_sms_rules(conn: &Connection) -> Result<()> {
    let rules = list_sms_rules(conn)?;
    let mut read = conn.prepare(
        "SELECT id, sender, body, otp, classified_action FROM sms_events ORDER BY id",
    )?;
    let rows = read.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, Option<String>>(4)?,
        ))
    })?;
    let mut updates = Vec::new();
    for row in rows {
        let (id, sender, body, otp, classified) = row?;
        let action = if let Some(rule) = matching_sms_rule(&sender, &rules) {
            rule.action.as_str().to_string()
        } else if otp.is_some() {
            "otp".into()
        } else {
            classified.unwrap_or_else(|| {
                if crate::mail::extract_otp("", &body).is_some() {
                    "otp".into()
                } else {
                    "notify".into()
                }
            })
        };
        updates.push((id, action));
    }
    drop(read);
    for (id, action) in updates {
        conn.execute(
            "UPDATE sms_events SET action = ?1 WHERE id = ?2",
            params![action, id],
        )?;
    }
    Ok(())
}
