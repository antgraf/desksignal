use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};

use crate::error::Result;

#[derive(Debug, Clone)]
pub struct QueuedMiss {
    pub id: i64,
    pub channel: String,
    pub message_key: String,
    pub redacted_state: String,
    #[allow(dead_code)]
    pub fallback_action: String,
    pub cache_key: String,
}

pub fn cache_key(channel: &str, sender: &str, subject: &str, redacted: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(channel.as_bytes());
    hasher.update(b"\n");
    hasher.update(sender.as_bytes());
    hasher.update(b"\n");
    hasher.update(subject.as_bytes());
    hasher.update(b"\n");
    hasher.update(redacted.as_bytes());
    format!("{:x}", hasher.finalize())
}

pub fn lookup_cache(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT action FROM classifier_cache WHERE cache_key = ?1",
            [key],
            |row| row.get(0),
        )
        .optional()?)
}

pub fn store_cache(conn: &Connection, key: &str, action: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO classifier_cache (cache_key, action, created_at)
         VALUES (?1, ?2, datetime('now'))
         ON CONFLICT(cache_key) DO UPDATE SET action = excluded.action",
        params![key, action],
    )?;
    Ok(())
}

pub fn enqueue_miss(
    conn: &Connection,
    channel: &str,
    message_key: &str,
    redacted_state: &str,
    fallback_action: &str,
    cache_key: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO classifier_queue (channel, message_key, redacted_state, fallback_action, cache_key, queued_at)
         VALUES (?1, ?2, ?3, ?4, ?5, datetime('now'))
         ON CONFLICT(channel, message_key) DO UPDATE SET
            redacted_state = excluded.redacted_state,
            fallback_action = excluded.fallback_action,
            cache_key = excluded.cache_key",
        params![channel, message_key, redacted_state, fallback_action, cache_key],
    )?;
    Ok(())
}

#[cfg(test)]
pub fn list_queue(conn: &Connection, limit: u32) -> Result<Vec<QueuedMiss>> {
    list_mail_queue(conn, limit, "mail")
}
pub fn list_mail_queue(conn: &Connection, limit: u32, channel: &str) -> Result<Vec<QueuedMiss>> {
    let mut stmt = conn.prepare(
        "SELECT id, channel, message_key, redacted_state, fallback_action, cache_key
         FROM classifier_queue WHERE channel=?2 ORDER BY id LIMIT ?1",
    )?;
    let rows = stmt.query_map(params![limit, channel], |row| {
        Ok(QueuedMiss {
            id: row.get(0)?,
            channel: row.get(1)?,
            message_key: row.get(2)?,
            redacted_state: row.get(3)?,
            fallback_action: row.get(4)?,
            cache_key: row.get::<_, Option<String>>(5)?.unwrap_or_default(),
        })
    })?;
    let mut items = Vec::new();
    for row in rows {
        items.push(row?);
    }
    Ok(items)
}

#[cfg(test)]
pub fn queue_len(conn: &Connection) -> Result<u32> {
    let count: i64 = conn.query_row("SELECT count(*) FROM classifier_queue", [], |row| {
        row.get(0)
    })?;
    Ok(count as u32)
}

pub fn delete_queued(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM classifier_queue WHERE id = ?1", [id])?;
    Ok(())
}

pub fn mail_still_unmatched(
    conn: &Connection,
    account: &str,
    validity: u32,
    uid: u32,
) -> Result<bool> {
    let headers = conn
        .query_row(
            "SELECT sender, subject FROM inbox_messages
             WHERE account=?1 AND validity=?2 AND uid=?3 AND otp IS NULL",
            params![account, validity, uid],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()?;
    let Some((sender, subject)) = headers else {
        return Ok(false);
    };
    Ok(!crate::mail::list_mail_rules(conn, account)?
        .iter()
        .any(|rule| rule.matches(&sender, &subject)))
}

pub fn set_mail_action(
    conn: &Connection,
    account: &str,
    validity: u32,
    uid: u32,
    action: &str,
) -> Result<()> {
    conn.execute(
        "UPDATE inbox_messages SET action = ?1, classified_action = ?1
         WHERE account = ?2 AND validity = ?3 AND uid = ?4",
        params![action, account, validity, uid],
    )?;
    Ok(())
}
