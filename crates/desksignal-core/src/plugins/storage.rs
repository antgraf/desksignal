//! Caller holds the matching provider gate before taking the database lock.
use super::View;
use crate::{extract_otp, MailRuleAction, Result, SmsRule, StoredSmsEvent};
use rusqlite::{params, Connection};
use serde_json::Value;

pub fn ensure(db: &Connection, v: &View, generation: &str, target: &Value) -> Result<i64> {
    let h = v.connection_handle.as_deref().unwrap();
    db.execute("INSERT INTO plugin_connections(handle,plugin_id,generation,session,account_id) VALUES(?,?,?,?,?) ON CONFLICT(handle) DO NOTHING",
 params![h,v.id,generation,target["session"].as_str(),target["accountId"].as_str()])?;
    Ok(db.query_row(
        "SELECT id FROM plugin_connections WHERE handle=?",
        [h],
        |r| r.get(0),
    )?)
}

pub fn recent(db: &Connection, c: i64) -> Result<Vec<StoredSmsEvent>> {
    let mut s=db.prepare("SELECT id,conversation_id,sender,body,source,received_at,otp,action,filter_source FROM plugin_messages WHERE connection_id=? ORDER BY id DESC LIMIT 40")?;
    let rows = s.query_map([c], |r| {
        Ok(StoredSmsEvent {
            id: r.get(0)?,
            conversation_id: r.get(1)?,
            sender: r.get(2)?,
            body: r.get(3)?,
            source: r.get(4)?,
            received_at: r.get(5)?,
            otp: r.get(6)?,
            action: r.get(7)?,
            filter_source: r.get(8)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
pub fn rules(db: &Connection, c: i64) -> Result<Vec<SmsRule>> {
    let mut s =
        db.prepare("SELECT id,sender,action FROM plugin_rules WHERE connection_id=? ORDER BY id")?;
    let mut rows = s.query([c])?;
    let mut out = vec![];
    while let Some(r) = rows.next()? {
        out.push(SmsRule {
            id: r.get(0)?,
            sender: r.get(1)?,
            action: MailRuleAction::parse(&r.get::<_, String>(2)?)?,
        })
    }
    Ok(out)
}
fn apply(db: &Connection, c: i64) -> Result<()> {
    db.execute("UPDATE plugin_messages SET action=COALESCE((SELECT action FROM plugin_rules WHERE connection_id=?1 AND sender=trim(plugin_messages.sender)),classified_action) WHERE connection_id=?1",[c])?;
    Ok(())
}
pub fn change(db: &Connection, c: i64, rule: std::result::Result<SmsRule, i64>) -> Result<()> {
    let tx = db.unchecked_transaction()?;
    match rule {
        Ok(rule) => {
            if rule.sender.chars().count() > 256 {
                return Err(crate::Error::msg("Invalid sender"));
            }
            tx.execute("INSERT INTO plugin_rules(connection_id,sender,action) VALUES(?,?,?) ON CONFLICT(connection_id,sender) DO UPDATE SET action=excluded.action",params![c,rule.sender,rule.action.as_str()])?;
        }
        Err(id) => {
            tx.execute(
                "DELETE FROM plugin_rules WHERE connection_id=? AND id=?",
                [c, id],
            )?;
        }
    }
    apply(&tx, c)?;
    tx.commit()?;
    Ok(())
}
pub fn insert(db: &Connection, c: i64, v: &Value, grant: Option<&str>) -> Result<Option<i64>> {
    let text = v["text"].as_str().unwrap_or_default();
    let otp = extract_otp("", text);
    let class = if otp.is_some() { "otp" } else { "notify" };
    let sender = v["from"].as_str().unwrap_or_default();
    let rule = rules(db, c)?
        .into_iter()
        .find(|r| r.sender.eq_ignore_ascii_case(sender.trim()));
    let pending = grant.filter(|_| rule.is_none() && otp.is_none());
    let action = rule.as_ref().map_or(class, |r| r.action.as_str());
    let inserted=db.execute("INSERT INTO plugin_messages(connection_id,event_id,conversation_id,sender,body,source,received_at,otp,action,classified_action,filter_source,pending_grant)
 VALUES(?,?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(connection_id,event_id) DO NOTHING",
 params![c,v["eventId"].as_str(),v["conversationId"].as_str(),sender,text,v["source"].as_str(),v["receivedAt"].as_str(),otp,action,class,if rule.is_some(){"rule"}else if otp.is_some(){"otp"}else{"local"},pending])?;
    Ok((inserted == 1).then(|| db.last_insert_rowid()))
}
pub fn pending(db: &Connection, c: i64, grant: &str) -> Result<Vec<(i64, String, String)>> {
    let mut s=db.prepare("SELECT id,sender,body FROM plugin_messages WHERE connection_id=? AND pending_grant=? AND NOT EXISTS(SELECT 1 FROM plugin_rules r WHERE r.connection_id=plugin_messages.connection_id AND r.sender=trim(plugin_messages.sender)) ORDER BY id DESC LIMIT 10")?;
    let rows = s.query_map(params![c, grant], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
pub fn classified(db: &Connection, c: i64, grant: &str, id: i64, action: &str) -> Result<()> {
    let tx = db.unchecked_transaction()?;
    tx.execute("UPDATE plugin_messages SET pending_grant=NULL,classified_action=?,filter_source='jev' WHERE connection_id=? AND id=? AND pending_grant=?",params![action,c,id,grant])?;
    apply(&tx, c)?;
    tx.commit()?;
    Ok(())
}
pub fn delete(db: &Connection) -> Result<()> {
    let tx = db.unchecked_transaction()?;
    // Legacy cache keys are one-way digests without a source column.
    tx.execute_batch(
        "DELETE FROM plugin_connections; DELETE FROM sms_rules; DELETE FROM sms_events;
 DELETE FROM classifier_queue WHERE channel='sms'; DELETE FROM classifier_cache;",
    )?;
    tx.commit()?;
    Ok(())
}
