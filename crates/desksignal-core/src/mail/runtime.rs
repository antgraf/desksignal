use std::sync::{Arc, Mutex};

use rusqlite::Connection;
use serde::Serialize;

use crate::error::{Error, Result};
use crate::filter::FilterEngine;
use crate::mail::connector::{GmailConnector, MailAuth, MailConnector, MailMessage};
use crate::mail::oauth::{
    clear_mail_auth, clear_mail_secrets, has_refresh_token, stored_app_password, stored_email,
    validate_app_password, OAuthEndpoints, OauthWizard, PendingOAuth,
};
use crate::mail::otp::extract_otp;
use crate::mail::rfc822::snippet;
use crate::mail::rules::{MailRule, MailRuleAction};
use crate::mail::store::{
    delete_mail_rule, list_mail_messages, list_mail_rules, mail_cursor, reapply_rules,
    save_mail_rule, set_mail_cursor, upsert_mail_message, StoredMailMessage,
};
use crate::ports::SecretStore;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailSnapshot {
    pub connected: bool,
    pub has_saved_credentials: bool,
    pub waiting_for_google: bool,
    pub email: Option<String>,
    pub detail: Option<String>,
    pub messages: Vec<StoredMailMessage>,
    pub rules: Vec<MailRule>,
}

#[derive(Default)]
struct Session {
    active: Option<(String, u32)>,
    pending: Option<PendingOAuth>,
    exchanging: bool,
    detail: Option<String>,
}

pub struct MailRuntime {
    secrets: Arc<dyn SecretStore>,
    wizard: OauthWizard,
    // Serialize mailbox I/O and changes of identity. Snapshots and the app
    // database never wait for this lock, even during a slow OAuth exchange.
    connector: Mutex<GmailConnector>,
    session: Mutex<Session>,
    filter: Arc<FilterEngine>,
}

impl MailRuntime {
    pub fn new(secrets: Arc<dyn SecretStore>) -> Self {
        let filter = Arc::new(FilterEngine::production(secrets.clone()));
        Self {
            secrets,
            wizard: OauthWizard::new(),
            connector: Mutex::new(GmailConnector::gmail()),
            session: Mutex::default(),
            filter,
        }
    }

    pub fn with_fakes(
        secrets: Arc<dyn SecretStore>,
        imap_host: String,
        imap_port: u16,
        endpoints: OAuthEndpoints,
    ) -> Self {
        // Existing Gmail tests stay on rules. Filter tests inject a fake evaluator.
        let filter = Arc::new(FilterEngine::rules_only(secrets.clone()));
        Self {
            secrets,
            wizard: OauthWizard::with_endpoints(endpoints),
            connector: Mutex::new(GmailConnector::at(imap_host, imap_port, false)),
            session: Mutex::default(),
            filter,
        }
    }

    pub fn with_filter(mut self, filter: Arc<FilterEngine>) -> Self {
        self.filter = filter;
        self
    }

    pub fn filter(&self) -> &FilterEngine {
        &self.filter
    }

    pub(crate) fn ensure_signed_out(&self) -> Result<()> {
        if self.waiting_for_google() || self.has_credentials()? {
            return Err(Error::msg(
                "Disconnect Gmail before changing sign-in details.",
            ));
        }
        Ok(())
    }

    pub(crate) fn install_api(
        &self,
        email: &str,
        client_id: &str,
        tokens: &crate::calendar::oauth::GoogleTokens,
        cloud: bool,
    ) -> Result<()> {
        let _guard = self.connector.lock().expect("mail lock");
        self.ensure_signed_out()?;
        super::oauth::install_api(self.secrets.as_ref(), email, client_id, tokens, cloud)?;
        self.set_active(email.to_string(), 0);
        Ok(())
    }

    pub fn save_client(&self, email: &str, client_id: &str, client_secret: &str) -> Result<()> {
        let _guard = self.connector.lock().expect("mail lock");
        self.ensure_signed_out()?;
        self.secrets.delete(super::oauth::API_MODE)?;
        OauthWizard::save_client(self.secrets.as_ref(), email, client_id, client_secret)
    }

    pub fn begin_oauth(&self) -> Result<String> {
        let _guard = self.connector.lock().expect("mail lock");
        self.ensure_signed_out()?;
        let pending = self.wizard.begin(self.secrets.as_ref())?;
        let url = pending.auth_url.clone();
        let mut session = self.session.lock().expect("session lock");
        session.pending = Some(pending);
        session.detail = None;
        Ok(url)
    }

    pub fn waiting_for_google(&self) -> bool {
        self.session.lock().expect("session lock").pending.is_some()
    }

    pub fn connect_app_password(&self, email: &str, password: &str) -> Result<()> {
        let mut connector = self.connector.lock().expect("mail lock");
        self.ensure_signed_out()?;
        validate_app_password(email, password)?;
        let user = email.trim().to_string();
        connector.connect(&MailAuth::Password {
            user: user.clone(),
            password: password.trim().to_string(),
        })?;
        self.secrets.delete(super::oauth::API_MODE)?;
        OauthWizard::save_app_password(self.secrets.as_ref(), email, password)?;
        self.set_active(user, connector.uid_validity());
        Ok(())
    }

    fn set_active(&self, email: String, validity: u32) {
        let mut session = self.session.lock().expect("session lock");
        session.active = Some((email, validity));
        session.exchanging = false;
        session.detail = None;
    }

    pub fn disconnect(&self) -> Result<()> {
        let mut connector = self.connector.lock().expect("mail lock");
        *self.session.lock().expect("session lock") = Session::default();
        clear_mail_secrets(self.secrets.as_ref())?;
        connector.disconnect();
        Ok(())
    }

    // Both manual and scheduled refresh deliver each committed page through
    // the same callback. A later failed page can be retried without skipping
    // its predecessors' alerts or alerting twice.
    pub fn poll(&self, db: &Mutex<Connection>, notify: impl Fn(&StoredMailMessage)) -> Result<()> {
        let mut connector = self.connector.lock().expect("mail lock");
        match self.sync(&mut connector, db, notify) {
            Ok(mailbox) => {
                // Keep the connector lock through retry so sign-out and another
                // poll cannot race delivery to the classifier.
                let _ = self.filter.retry_queue(db, mailbox);
                Ok(())
            }
            Err(err) => {
                let mut session = self.session.lock().expect("session lock");
                session.active = None;
                session.exchanging = false;
                session.detail = Some(err.to_string());
                Err(err)
            }
        }
    }

    // Return only the mailbox and generation eligible for cloud filtering.
    fn sync(
        &self,
        connector: &mut GmailConnector,
        db: &Mutex<Connection>,
        notify: impl Fn(&StoredMailMessage),
    ) -> Result<Option<(String, u32)>> {
        let authorization = {
            let mut session = self.session.lock().expect("session lock");
            if let Some(pending) = session.pending.as_ref() {
                let Some(result) = pending.try_code() else {
                    return Ok(None);
                };
                let pending = session.pending.take().expect("pending authorization");
                session.exchanging = true;
                Some((result?, pending))
            } else {
                None
            }
        };
        let signing_in = authorization.is_some();
        if let Some((code, pending)) = authorization {
            self.wizard.exchange(
                self.secrets.as_ref(),
                &code,
                &pending.redirect_uri,
                &pending.verifier,
            )?;
            if !has_refresh_token(self.secrets.as_ref())? {
                clear_mail_auth(self.secrets.as_ref())?;
                return Err(Error::msg(
                    "Google did not grant offline access. Retry sign-in.",
                ));
            }
        } else if !self.has_credentials()? {
            return Ok(None);
        }

        let email = stored_email(self.secrets.as_ref())?
            .ok_or_else(|| Error::msg("Enter the Gmail address first."))?;
        if let Some(mode) = self.secrets.get(super::oauth::API_MODE)? {
            let token = self.wizard.refresh_if_needed(self.secrets.as_ref())?;
            let http = reqwest::blocking::Client::builder()
                .timeout(std::time::Duration::from_secs(30))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|_| Error::msg("Could not start Gmail."))?;
            let inbox = super::api::Inbox {
                http: &http,
                token: &token,
                base: "https://gmail.googleapis.com/gmail/v1/users/me",
            };
            self.sync_api(db, &email, &inbox, mode == "cloud", notify)?;
            self.set_active(email.clone(), 0);
            return Ok((mode == "cloud").then_some((email, 0)));
        }
        let auth = self.current_auth(&email)?;
        if let Err(err) = connector.connect(&auth) {
            if signing_in {
                clear_mail_auth(self.secrets.as_ref())?;
            }
            return Err(err);
        }
        let validity = connector.uid_validity();
        self.set_active(email.clone(), validity);
        let mut cursor = mail_cursor(&*db.lock().expect("database lock"), &email, validity)?;
        const PAGE: usize = 30;
        loop {
            let fetched = match cursor {
                Some(uid) => connector.fetch_page(uid, PAGE)?,
                None => connector.list_recent(PAGE as u32)?,
            };
            let count = fetched.len();
            if count == 0 && cursor.is_some() {
                break;
            }
            let next = fetched.iter().map(|message| message.uid).max().unwrap_or(0);
            // Decode, redact, and classify outside the SQLite lock. Bodies are not stored.
            let rules = list_mail_rules(&*db.lock().expect("database lock"), &email)?;
            let mut stored = Vec::new();
            for message in fetched {
                let body = message.body.clone();
                let mut row = summarize(message);
                let decision = self.filter.classify_mail(
                    db,
                    &email,
                    validity,
                    row.uid,
                    &row.sender,
                    &row.subject,
                    &body,
                    row.otp.as_deref(),
                    &rules,
                )?;
                row.action = decision.action;
                row.classified_action = decision.classified_action;
                stored.push(row);
            }
            {
                let db = db.lock().expect("database lock");
                let tx = db.unchecked_transaction()?;
                for row in &stored {
                    upsert_mail_message(&tx, &email, validity, row)?;
                }
                set_mail_cursor(&tx, &email, validity, next)?;
                tx.commit()?;
            }
            if cursor.is_none() {
                break; // Silent initial baseline, including an empty inbox.
            }
            for message in &stored {
                if message.action != "silence" {
                    notify(message);
                }
            }
            cursor = Some(next);
            if count < PAGE {
                break;
            }
        }
        Ok(Some((email, validity)))
    }

    pub(super) fn sync_api(
        &self,
        db: &Mutex<Connection>,
        email: &str,
        inbox: &super::api::Inbox,
        cloud: bool,
        notify: impl Fn(&StoredMailMessage),
    ) -> Result<()> {
        let (ids, next, baseline) = inbox.changes(email, super::api::cursor(db, email)?)?;
        for id in ids {
            if super::api::known(db, email, &id)? {
                continue;
            }
            let Some(message) = inbox.message(&id)? else {
                continue;
            };
            let body = message.body.clone();
            let mut row = summarize(message);
            let rules = {
                let db = db.lock().expect("database lock");
                row.uid =
                    db.query_row("SELECT COALESCE(MAX(uid),0)+1 FROM gmail_ids", [], |r| {
                        r.get(0)
                    })?;
                list_mail_rules(&db, email)?
            };
            if cloud {
                let decision = self.filter.classify_mail(
                    db,
                    email,
                    0,
                    row.uid,
                    &row.sender,
                    &row.subject,
                    &body,
                    row.otp.as_deref(),
                    &rules,
                )?;
                row.action = decision.action;
                row.classified_action = decision.classified_action;
            } else {
                row.action = super::decide(&row.sender, &row.subject, row.otp.as_deref(), &rules)
                    .as_str()
                    .into();
            }
            {
                let db = db.lock().expect("database lock");
                let tx = db.unchecked_transaction()?;
                tx.execute(
                    "INSERT INTO gmail_ids(uid,account,gmail_id) VALUES(?1,?2,?3)",
                    rusqlite::params![row.uid, email, id],
                )?;
                upsert_mail_message(&tx, email, 0, &row)?;
                tx.commit()?;
            }
            if !baseline && row.action != "silence" {
                notify(&row);
            }
        }
        db.lock().expect("database lock").execute(
            "INSERT OR REPLACE INTO gmail_history(account,history_id) VALUES(?1,?2)",
            [email, &next],
        )?;
        Ok(())
    }

    pub fn add_one_click_rule(
        &self,
        db: &Connection,
        account: &str,
        sender: &str,
        action: MailRuleAction,
    ) -> Result<MailRule> {
        let session = self.session.lock().expect("session lock");
        let validity = session.validity_for(account)?;
        let rule = MailRule::one_click(sender, action)?;
        let tx = db.unchecked_transaction()?;
        let saved = save_mail_rule(&tx, account, &rule)?;
        reapply_rules(&tx, account, validity)?;
        tx.commit()?;
        Ok(saved)
    }

    pub fn delete_rule(&self, db: &Connection, account: &str, id: i64) -> Result<()> {
        let session = self.session.lock().expect("session lock");
        let validity = session.validity_for(account)?;
        let tx = db.unchecked_transaction()?;
        delete_mail_rule(&tx, account, id)?;
        reapply_rules(&tx, account, validity)?;
        tx.commit()?;
        Ok(())
    }

    pub fn snapshot(&self, db: &Connection) -> Result<MailSnapshot> {
        let session = self.session.lock().expect("session lock");
        let (email, messages, rules) = match &session.active {
            Some((email, validity)) => (
                Some(email.clone()),
                list_mail_messages(db, email, *validity, 40)?,
                list_mail_rules(db, email)?,
            ),
            None => (stored_email(self.secrets.as_ref())?, vec![], vec![]),
        };
        Ok(MailSnapshot {
            connected: session.active.is_some(),
            has_saved_credentials: session.active.is_some() || self.has_credentials()?,
            waiting_for_google: session.pending.is_some() || session.exchanging,
            email,
            detail: session.detail.clone(),
            messages,
            rules,
        })
    }

    /// Recent inbox rows for the assistant. Cached mail stays hidden after disconnect.
    pub fn assistant_mail(&self, db: &Connection, limit: u32) -> Result<Vec<StoredMailMessage>> {
        let session = self.session.lock().expect("session lock");
        let Some((email, validity)) = &session.active else {
            return Ok(Vec::new());
        };
        if *validity == 0 && self.secrets.get(super::oauth::API_MODE)?.as_deref() != Some("cloud") {
            return Ok(Vec::new());
        }
        list_mail_messages(db, email, *validity, limit.min(40))
    }

    fn has_credentials(&self) -> Result<bool> {
        Ok(has_refresh_token(self.secrets.as_ref())?
            || stored_app_password(self.secrets.as_ref())?.is_some())
    }

    fn current_auth(&self, email: &str) -> Result<MailAuth> {
        if has_refresh_token(self.secrets.as_ref())? {
            let token = self.wizard.refresh_if_needed(self.secrets.as_ref())?;
            return Ok(MailAuth::Xoauth2 {
                user: email.to_string(),
                access_token: token,
            });
        }
        if let Some(password) = stored_app_password(self.secrets.as_ref())? {
            return Ok(MailAuth::Password {
                user: email.to_string(),
                password,
            });
        }
        Err(Error::msg("Gmail is not signed in."))
    }
}

impl Session {
    fn validity_for(&self, account: &str) -> Result<u32> {
        self.active
            .as_ref()
            .filter(|(email, _)| email == account)
            .map(|(_, validity)| *validity)
            .ok_or_else(|| Error::msg("The Gmail account changed. Refresh the inbox."))
    }
}

fn summarize(message: MailMessage) -> StoredMailMessage {
    let otp = extract_otp(&message.subject, &message.body);
    StoredMailMessage {
        uid: message.uid,
        sender: message.from,
        subject: message.subject,
        snippet: snippet(&message.body),
        otp,
        action: String::new(),
        classified_action: String::new(),
        received_at: message.received_at,
    }
}
