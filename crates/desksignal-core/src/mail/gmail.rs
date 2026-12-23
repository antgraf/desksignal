use crate::error::{Error, Result};
use crate::mail::connector::{MailAuth, MailMessage};
use crate::mail::imap::ImapClient;
use crate::mail::rfc822::parse_rfc822;

pub const GMAIL_IMAP_HOST: &str = "imap.gmail.com";
pub const GMAIL_IMAP_PORT: u16 = 993;

pub struct GmailConnector {
    host: String,
    port: u16,
    tls: bool,
    client: Option<ImapClient>,
}

impl GmailConnector {
    pub fn gmail() -> Self {
        Self::at(GMAIL_IMAP_HOST, GMAIL_IMAP_PORT, true)
    }

    pub fn at(host: impl Into<String>, port: u16, tls: bool) -> Self {
        Self {
            host: host.into(),
            port,
            tls,
            client: None,
        }
    }

    pub fn connect(&mut self, auth: &MailAuth) -> Result<()> {
        self.disconnect();
        let mut client = ImapClient::connect(&self.host, self.port, self.tls)?;
        client.authenticate(auth)?;
        client.select_inbox()?;
        self.client = Some(client);
        Ok(())
    }

    pub fn list_recent(&mut self, limit: u32) -> Result<Vec<MailMessage>> {
        let uids = self.client_mut()?.uid_search_all()?;
        let start = uids.len().saturating_sub(limit as usize);
        self.fetch_uids(&uids[start..])
    }

    pub fn fetch_since(&mut self, after_uid: u32) -> Result<Vec<MailMessage>> {
        let uids: Vec<u32> = self
            .client_mut()?
            .uid_search_all()?
            .into_iter()
            .filter(|uid| *uid > after_uid)
            .collect();
        self.fetch_uids(&uids)
    }

    pub fn disconnect(&mut self) {
        if let Some(mut client) = self.client.take() {
            client.logout();
        }
    }

    fn fetch_uids(&mut self, uids: &[u32]) -> Result<Vec<MailMessage>> {
        let mut messages = Vec::new();
        for uid in uids {
            let fetched = self.client_mut()?.uid_fetch(*uid)?;
            let parsed = parse_rfc822(&fetched.raw);
            messages.push(MailMessage {
                uid: fetched.uid,
                from: parsed.from,
                subject: parsed.subject,
                body: parsed.text,
                received_at: fetched.internal_date,
            });
        }
        Ok(messages)
    }

    fn client_mut(&mut self) -> Result<&mut ImapClient> {
        self.client
            .as_mut()
            .ok_or_else(|| Error::msg("Gmail is not connected."))
    }
}
