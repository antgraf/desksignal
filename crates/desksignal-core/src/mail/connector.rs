use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::mail::gmail::GmailConnector as Gmail;

/// How a connector signs in. Tokens and passwords are never written to logs.
#[derive(Clone)]
pub enum MailAuth {
    Xoauth2 { user: String, access_token: String },
    Password { user: String, password: String },
}

/// One message after the connector has fetched it. `body` stays in memory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MailMessage {
    pub uid: u32,
    pub from: String,
    pub subject: String,
    pub body: String,
    pub received_at: String,
}

/// Mail transport. v0 ships Gmail. Another IMAP host can implement this later.
pub trait MailConnector: Send {
    fn kind(&self) -> &'static str;
    fn connect(&mut self, auth: &MailAuth) -> Result<()>;
    fn list_recent(&mut self, limit: u32) -> Result<Vec<MailMessage>>;
    fn fetch_since(&mut self, after_uid: u32) -> Result<Vec<MailMessage>>;
    fn disconnect(&mut self);
}

/// Gmail over IMAP. The same type can later point at another IMAP host.
pub struct GmailConnector {
    inner: Gmail,
}

impl GmailConnector {
    pub fn uid_validity(&self) -> u32 {
        self.inner.uid_validity()
    }

    pub fn fetch_page(&mut self, after_uid: u32, limit: usize) -> Result<Vec<MailMessage>> {
        self.inner.fetch_page(after_uid, limit)
    }

    pub fn gmail() -> Self {
        Self {
            inner: Gmail::gmail(),
        }
    }

    pub fn at(host: impl Into<String>, port: u16, tls: bool) -> Self {
        Self {
            inner: Gmail::at(host, port, tls),
        }
    }
}

impl MailConnector for GmailConnector {
    fn kind(&self) -> &'static str {
        "gmail"
    }

    fn connect(&mut self, auth: &MailAuth) -> Result<()> {
        self.inner.connect(auth)
    }

    fn list_recent(&mut self, limit: u32) -> Result<Vec<MailMessage>> {
        self.inner.list_recent(limit)
    }

    fn fetch_since(&mut self, after_uid: u32) -> Result<Vec<MailMessage>> {
        self.inner.fetch_since(after_uid)
    }

    fn disconnect(&mut self) {
        self.inner.disconnect();
    }
}

/// In-memory mailbox for tests and for hosts without a live Gmail account.
#[derive(Default)]
pub struct FakeMailConnector {
    connected: bool,
    messages: Vec<MailMessage>,
}

impl FakeMailConnector {
    pub fn with_messages(messages: Vec<MailMessage>) -> Self {
        Self {
            connected: false,
            messages,
        }
    }
}

impl MailConnector for FakeMailConnector {
    fn kind(&self) -> &'static str {
        "fake"
    }

    fn connect(&mut self, _auth: &MailAuth) -> Result<()> {
        self.connected = true;
        Ok(())
    }

    fn list_recent(&mut self, limit: u32) -> Result<Vec<MailMessage>> {
        if !self.connected {
            return Err(crate::error::Error::msg("Mail is not connected."));
        }
        let mut messages = self.messages.clone();
        messages.sort_by_key(|message| std::cmp::Reverse(message.uid));
        messages.truncate(limit as usize);
        Ok(messages)
    }

    fn fetch_since(&mut self, after_uid: u32) -> Result<Vec<MailMessage>> {
        if !self.connected {
            return Err(crate::error::Error::msg("Mail is not connected."));
        }
        Ok(self
            .messages
            .iter()
            .filter(|message| message.uid > after_uid)
            .cloned()
            .collect())
    }

    fn disconnect(&mut self) {
        self.connected = false;
    }
}
