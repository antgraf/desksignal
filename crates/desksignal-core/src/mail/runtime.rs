use std::sync::{Arc, Mutex};

use rusqlite::Connection;
use serde::Serialize;

use crate::error::{Error, Result};
use crate::mail::connector::{GmailConnector, MailAuth, MailConnector, MailMessage};
use crate::mail::oauth::{
    clear_mail_secrets, has_refresh_token, stored_app_password, stored_email, OAuthEndpoints, OauthWizard,
    PendingOAuth,
};
use crate::mail::otp::extract_otp;
use crate::mail::rfc822::snippet;
use crate::mail::rules::{decide, MailRule, MailRuleAction};
use crate::mail::store::{
    list_mail_messages, list_mail_rules, mail_uid_seen, reapply_rules, save_mail_rule, upsert_mail_message,
    StoredMailMessage,
};
use crate::ports::SecretStore;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailSnapshot {
    pub connected: bool,
    pub waiting_for_google: bool,
    pub email: Option<String>,
    pub detail: Option<String>,
    pub messages: Vec<StoredMailMessage>,
    pub rules: Vec<MailRule>,
}

pub struct MailRuntime {
    secrets: Arc<dyn SecretStore>,
    wizard: OauthWizard,
    pending: Mutex<Option<PendingOAuth>>,
    connector: Mutex<GmailConnector>,
    detail: Mutex<Option<String>>,
    caught_up: Mutex<bool>,
}

impl MailRuntime {
    pub fn new(secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            secrets,
            wizard: OauthWizard::new(),
            pending: Mutex::new(None),
            connector: Mutex::new(GmailConnector::gmail()),
            detail: Mutex::new(None),
            caught_up: Mutex::new(false),
        }
    }

    pub fn with_fakes(
        secrets: Arc<dyn SecretStore>,
        imap_host: String,
        imap_port: u16,
        endpoints: OAuthEndpoints,
    ) -> Self {
        Self {
            secrets,
            wizard: OauthWizard::with_endpoints(endpoints),
            pending: Mutex::new(None),
            connector: Mutex::new(GmailConnector::at(imap_host, imap_port, false)),
            detail: Mutex::new(None),
            caught_up: Mutex::new(false),
        }
    }

    pub fn save_client(&self, email: &str, client_id: &str, client_secret: &str) -> Result<()> {
        OauthWizard::save_client(self.secrets.as_ref(), email, client_id, client_secret)
    }

    pub fn begin_oauth(&self) -> Result<String> {
        let pending = self.wizard.begin(self.secrets.as_ref())?;
        let url = pending.auth_url.clone();
        *self.pending.lock().expect("oauth lock") = Some(pending);
        self.set_detail(Some("Waiting for Google sign-in.".into()));
        Ok(url)
    }

    pub fn poll_oauth(&self) -> Result<bool> {
        let mut slot = self.pending.lock().expect("oauth lock");
        let Some(pending) = slot.as_ref() else {
            return Ok(false);
        };
        match pending.try_code() {
            None => Ok(false),
            Some(Err(err)) => {
                *slot = None;
                self.set_detail(Some(err.to_string()));
                Err(err)
            }
            Some(Ok(code)) => {
                let redirect = pending.redirect_uri.clone();
                let verifier = pending.verifier.clone();
                *slot = None;
                drop(slot);
                self.wizard
                    .exchange(self.secrets.as_ref(), &code, &redirect, &verifier)?;
                self.connect_now()?;
                self.set_detail(None);
                Ok(true)
            }
        }
    }

    pub fn connect_app_password(&self, email: &str, password: &str) -> Result<()> {
        OauthWizard::save_app_password(self.secrets.as_ref(), email, password)?;
        self.connect_now()
    }

    pub fn connect_now(&self) -> Result<()> {
        let auth = self.current_auth()?;
        let mut connector = self.connector.lock().expect("mail lock");
        connector.connect(&auth)?;
        self.set_detail(None);
        Ok(())
    }

    pub fn disconnect(&self) -> Result<()> {
        self.connector.lock().expect("mail lock").disconnect();
        clear_mail_secrets(self.secrets.as_ref())?;
        *self.pending.lock().expect("oauth lock") = None;
        *self.caught_up.lock().expect("mail lock") = false;
        self.set_detail(None);
        Ok(())
    }

    pub fn refresh(&self, db: &Connection) -> Result<Vec<StoredMailMessage>> {
        self.poll(db)?;
        list_mail_messages(db, 40)
    }

    /// Fetch mail and return only messages that were not stored before.
    /// The first successful poll stores the current inbox without treating it as new.
    pub fn poll(&self, db: &Connection) -> Result<Vec<StoredMailMessage>> {
        self.poll_oauth().ok();
        if !self.is_ready()? {
            return Ok(Vec::new());
        }
        if let Err(err) = self.connect_now() {
            self.set_detail(Some(err.to_string()));
            return Err(err);
        }
        let fetched = {
            let mut connector = self.connector.lock().expect("mail lock");
            connector.list_recent(30)?
        };
        let rules = list_mail_rules(db)?;
        let mut fresh = Vec::new();
        let first = !*self.caught_up.lock().expect("mail lock");
        for message in fetched {
            let stored = triage(&message, &rules);
            let is_new = !mail_uid_seen(db, stored.uid)?;
            upsert_mail_message(db, &stored)?;
            if is_new && !first {
                fresh.push(stored);
            }
        }
        *self.caught_up.lock().expect("mail lock") = true;
        Ok(fresh)
    }

    pub fn add_one_click_rule(&self, db: &Connection, sender: &str, action: MailRuleAction) -> Result<MailRule> {
        let rule = MailRule::one_click(sender, action)?;
        let saved = save_mail_rule(db, &rule)?;
        reapply_rules(db)?;
        Ok(saved)
    }

    pub fn snapshot(&self, db: &Connection) -> Result<MailSnapshot> {
        let _ = self.poll_oauth();
        Ok(MailSnapshot {
            connected: self.is_ready().unwrap_or(false),
            waiting_for_google: self.pending.lock().expect("oauth lock").is_some(),
            email: stored_email(self.secrets.as_ref()).ok().flatten(),
            detail: self.detail.lock().expect("detail lock").clone(),
            messages: list_mail_messages(db, 40)?,
            rules: list_mail_rules(db)?,
        })
    }

    pub fn secrets(&self) -> &dyn SecretStore {
        self.secrets.as_ref()
    }

    fn is_ready(&self) -> Result<bool> {
        Ok(has_refresh_token(self.secrets.as_ref())? || stored_app_password(self.secrets.as_ref())?.is_some())
    }

    fn current_auth(&self) -> Result<MailAuth> {
        let email = stored_email(self.secrets.as_ref())?
            .ok_or_else(|| Error::msg("Enter the Gmail address first."))?;
        if has_refresh_token(self.secrets.as_ref())? {
            let token = self.wizard.refresh_if_needed(self.secrets.as_ref())?;
            return Ok(MailAuth::Xoauth2 {
                user: email,
                access_token: token,
            });
        }
        if let Some(password) = stored_app_password(self.secrets.as_ref())? {
            return Ok(MailAuth::Password {
                user: email,
                password,
            });
        }
        Err(Error::msg("Gmail is not signed in."))
    }

    fn set_detail(&self, detail: Option<String>) {
        *self.detail.lock().expect("detail lock") = detail;
    }
}

fn triage(message: &MailMessage, rules: &[MailRule]) -> StoredMailMessage {
    let otp = extract_otp(&message.subject, &message.body);
    let action = decide(&message.from, &message.subject, otp.as_deref(), rules);
    StoredMailMessage {
        uid: message.uid,
        sender: message.from.clone(),
        subject: message.subject.clone(),
        snippet: snippet(&message.body),
        otp,
        action: action.as_str().to_string(),
        received_at: message.received_at.clone(),
    }
}
