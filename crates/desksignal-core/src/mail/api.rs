//! Gmail API synchronization. UIDVALIDITY zero is reserved for API rows.
//! Gmail IDs are opaque strings, mapped to stable local UIDs for rules and alerts.
use super::{rfc822::parse_rfc822, MailMessage};
use crate::{Error, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use reqwest::blocking::Client;
use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;
use std::sync::Mutex;

pub struct Inbox<'a> {
    pub http: &'a Client,
    pub token: &'a str,
    pub base: &'a str,
}

fn invalid() -> Error {
    Error::msg("Gmail returned an incomplete response. Try refreshing mail.")
}
impl Inbox<'_> {
    fn get(&self, path: &str, params: &[(&str, &str)]) -> Result<Option<Value>> {
        let response = self
            .http
            .get(format!("{}/{path}", self.base))
            .query(params)
            .bearer_auth(self.token)
            .send()
            .map_err(|_| Error::msg("Could not reach Gmail."))?;
        match response.status().as_u16() {
            404 => Ok(None),
            401 | 403 => Err(Error::msg(
                "Gmail denied access. Check permissions and reconnect.",
            )),
            200 => response.json().map(Some).map_err(|_| invalid()),
            _ => Err(Error::msg("Gmail is unavailable. Try again later.")),
        }
    }

    // Read a history watermark before the initial list so concurrent deliveries
    // are replayed safely. Expired history starts a new silent baseline.
    pub fn changes(
        &self,
        email: &str,
        mut history: Option<String>,
    ) -> Result<(Vec<String>, String, bool)> {
        let mut ids = Vec::new();
        let mut page = String::new();
        while let Some(start) = history.as_deref() {
            let mut params = vec![("startHistoryId", start), ("historyTypes", "messageAdded")];
            if !page.is_empty() {
                params.push(("pageToken", &page));
            }
            let Some(data) = self.get("history", &params)? else {
                ids.clear();
                history = None;
                continue;
            };
            for record in data["history"].as_array().into_iter().flatten() {
                for added in record["messagesAdded"].as_array().into_iter().flatten() {
                    let message = &added["message"];
                    if message["labelIds"]
                        .as_array()
                        .is_some_and(|a| !a.iter().any(|v| v == "INBOX"))
                    {
                        continue;
                    }
                    ids.push(message["id"].as_str().ok_or_else(invalid)?.to_owned());
                }
            }
            if let Some(next) = data["nextPageToken"].as_str() {
                page = next.to_owned();
                continue;
            }
            return Ok((
                ids,
                data["historyId"].as_str().ok_or_else(invalid)?.into(),
                false,
            ));
        }
        let profile = self.get("profile", &[])?.ok_or_else(invalid)?;
        if !profile["emailAddress"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(email))
        {
            return Err(Error::msg(
                "The Gmail mailbox does not match the connected account.",
            ));
        }
        let data = self
            .get("messages", &[("labelIds", "INBOX"), ("maxResults", "30")])?
            .ok_or_else(invalid)?;
        for message in data["messages"].as_array().into_iter().flatten().rev() {
            ids.push(message["id"].as_str().ok_or_else(invalid)?.to_owned());
        }
        Ok((
            ids,
            profile["historyId"].as_str().ok_or_else(invalid)?.into(),
            true,
        ))
    }

    pub fn message(&self, id: &str) -> Result<Option<MailMessage>> {
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(invalid());
        }
        let Some(data) = self.get(&format!("messages/{id}"), &[("format", "raw")])? else {
            return Ok(None);
        };
        if !data["labelIds"]
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .any(|v| v == "INBOX")
        {
            return Ok(None);
        }
        let raw = data["raw"].as_str().ok_or_else(invalid)?;
        let parsed = parse_rfc822(
            &URL_SAFE_NO_PAD
                .decode(raw.trim_end_matches('='))
                .map_err(|_| invalid())?,
        );
        let received_at = data["internalDate"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .and_then(chrono::DateTime::from_timestamp_millis)
            .ok_or_else(invalid)?
            .to_rfc3339();
        Ok(Some(MailMessage {
            uid: 0,
            from: parsed.from,
            subject: parsed.subject,
            body: parsed.text,
            received_at,
        }))
    }
}

pub fn cursor(db: &Mutex<Connection>, email: &str) -> Result<Option<String>> {
    Ok(db
        .lock()
        .expect("database lock")
        .query_row(
            "SELECT history_id FROM gmail_history WHERE account=?1",
            [email],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn known(db: &Mutex<Connection>, email: &str, id: &str) -> Result<bool> {
    Ok(db.lock().expect("database lock").query_row(
        "SELECT EXISTS(SELECT 1 FROM gmail_ids WHERE account=?1 AND gmail_id=?2)",
        [email, id],
        |r| r.get(0),
    )?)
}
