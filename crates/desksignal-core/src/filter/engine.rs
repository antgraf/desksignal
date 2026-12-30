use std::sync::{Arc, Mutex};

use rusqlite::Connection;
use serde::Serialize;
use serde_json::json;

use super::evaluator::{apply_thresholds, Evaluator};
use super::local::LocalClassifier;
use super::redact::{redact_for_classifier, redact_text};
use super::sms::{matching_sms_rule, SmsRule};
use super::store::{
    cache_key, delete_queued, enqueue_miss, list_mail_queue, lookup_cache, mail_still_unmatched,
    set_mail_action, store_cache,
};
use super::typesafe::{has_typesafe_key, TypeSafeEvaluator};
use crate::error::Result;
use crate::mail::{decide, MailRule};
use crate::ports::SecretStore;
use crate::settings::{Settings, SettingsManager};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterDecision {
    pub action: String,
    pub classified_action: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterStatus {
    pub backend: String,
    pub has_typesafe_key: bool,
    pub local_available: bool,
    pub queued: u32,
    pub detail: Option<String>,
}

pub struct FilterEngine {
    settings: Option<Arc<Mutex<SettingsManager>>>,
    secrets: Arc<dyn SecretStore>,
    evaluator: Arc<dyn Evaluator>,
}

impl FilterEngine {
    pub fn production(secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            settings: None,
            evaluator: Arc::new(TypeSafeEvaluator::new(secrets.clone())),
            secrets,
        }
    }

    pub fn with_evaluator(secrets: Arc<dyn SecretStore>, evaluator: Arc<dyn Evaluator>) -> Self {
        Self {
            settings: None,
            secrets,
            evaluator,
        }
    }

    /// Rules-only engine for hosts that have not wired a classifier yet.
    pub fn rules_only(secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            settings: None,
            evaluator: Arc::new(LocalClassifier),
            secrets,
        }
    }

    pub fn with_settings(mut self, manager: Arc<Mutex<SettingsManager>>) -> Self {
        self.settings = Some(manager);
        self
    }

    fn backend(&self) -> String {
        match &self.settings {
            Some(manager) => manager
                .lock()
                .map(|m| m.current.classifier_backend.clone())
                .unwrap_or_else(|_| "local".into()),
            None => Settings::default().classifier_backend,
        }
    }

    pub fn classify_mail(
        &self,
        db: &Mutex<Connection>,
        account: &str,
        validity: u32,
        uid: u32,
        sender: &str,
        subject: &str,
        body: &str,
        otp: Option<&str>,
        rules: &[MailRule],
    ) -> Result<FilterDecision> {
        let rule_action = decide(sender, subject, otp, rules);
        if rules.iter().any(|rule| rule.matches(sender, subject)) {
            // Keep the pre-rule result so deleting the rule restores OTP or notify.
            let classified_action = if otp.is_some() { "otp" } else { "notify" };
            return Ok(FilterDecision {
                action: rule_action.as_str().to_string(),
                classified_action: classified_action.into(),
                source: "rule".into(),
            });
        }
        if otp.is_some() {
            return Ok(FilterDecision {
                action: "otp".into(),
                classified_action: "otp".into(),
                source: "otp".into(),
            });
        }
        self.classify_miss(
            db,
            "mail",
            &format!("{account}:{validity}:{uid}"),
            sender,
            subject,
            body,
            "notify",
        )
    }

    pub fn classify_sms(
        &self,
        db: &Mutex<Connection>,
        event_id: i64,
        sender: &str,
        body: &str,
        otp: Option<&str>,
        rules: &[SmsRule],
    ) -> Result<FilterDecision> {
        if let Some(rule) = matching_sms_rule(sender, rules) {
            let classified_action = if otp.is_some() { "otp" } else { "notify" };
            return Ok(FilterDecision {
                action: rule.action.as_str().to_string(),
                classified_action: classified_action.into(),
                source: "rule".into(),
            });
        }
        if otp.is_some() {
            return Ok(FilterDecision {
                action: "otp".into(),
                classified_action: "otp".into(),
                source: "otp".into(),
            });
        }
        self.classify_miss(db, "sms", &event_id.to_string(), sender, "", body, "notify")
    }

    fn classify_miss(
        &self,
        db: &Mutex<Connection>,
        channel: &str,
        message_key: &str,
        sender: &str,
        subject: &str,
        body: &str,
        fallback: &str,
    ) -> Result<FilterDecision> {
        let redacted = redact_for_classifier(subject, body);
        let key = cache_key(channel, sender, subject, &redacted);
        if let Some(action) = lookup_cache(&*db.lock().expect("database lock"), &key)? {
            return Ok(FilterDecision {
                action: action.clone(),
                classified_action: action,
                source: "cache".into(),
            });
        }
        let backend = self.backend();
        let evaluator: Arc<dyn Evaluator> = if backend == "local" {
            Arc::new(LocalClassifier)
        } else {
            self.evaluator.clone()
        };
        let state = json!({
            "channel": channel,
            "from": redact_text(sender),
            "subject": redact_text(subject),
            "text": redacted,
        });
        match evaluator.evaluate(&state) {
            Ok(evaluation) => {
                let action = apply_thresholds(&evaluation).to_string();
                let conn = db.lock().expect("database lock");
                store_cache(&conn, &key, &action)?;
                Ok(FilterDecision {
                    action: action.clone(),
                    classified_action: action,
                    source: evaluator.kind().to_string(),
                })
            }
            Err(_) => {
                let conn = db.lock().expect("database lock");
                enqueue_miss(&conn, channel, message_key, &redacted, fallback, &key)?;
                Ok(FilterDecision {
                    action: fallback.to_string(),
                    classified_action: fallback.to_string(),
                    source: "fallback".into(),
                })
            }
        }
    }

    pub fn evaluate_plugin(
        &self,
        sender: &str,
        body: &str,
        allowed: &dyn Fn() -> bool,
    ) -> Result<String> {
        if self.backend() == "local" {
            return Err(crate::Error::msg("Local classifier unavailable"));
        }
        let state = json!({"channel":"sms","from":redact_text(sender),"subject":"","text":redact_for_classifier("",body)});
        Ok(apply_thresholds(&self.evaluator.evaluate_authorized(&state, allowed)?).into())
    }

    pub(crate) fn retry_queue(
        &self,
        db: &Mutex<Connection>,
        mailbox: Option<(String, u32)>,
    ) -> Result<u32> {
        let Some((account, validity)) = mailbox else {
            db.lock()
                .expect("database lock")
                .execute("DELETE FROM classifier_queue WHERE channel='mail'", [])?;
            return Ok(0);
        };
        let prefix = format!("{account}:{validity}:");
        let pending = list_mail_queue(&*db.lock().expect("database lock"), 20, "mail")?;
        let mut done = 0;
        for item in pending {
            let Some(uid) = item
                .message_key
                .strip_prefix(&prefix)
                .and_then(|id| id.parse::<u32>().ok())
                .filter(|uid| *uid > 0)
            else {
                delete_queued(&*db.lock().expect("database lock"), item.id)?;
                continue;
            };
            let state = json!({
                "channel": item.channel,
                "text": item.redacted_state,
            });
            let backend = self.backend();
            let evaluator: Arc<dyn Evaluator> = if backend == "local" {
                Arc::new(LocalClassifier)
            } else {
                self.evaluator.clone()
            };
            // Rules can change while mail is queued or while a request is in flight.
            let result = evaluator.evaluate_authorized(&state, &|| {
                let conn = db.lock().expect("database lock");
                mail_still_unmatched(&conn, &account, validity, uid).unwrap_or(false)
            });
            let conn = db.lock().expect("database lock");
            if !mail_still_unmatched(&conn, &account, validity, uid)? {
                delete_queued(&conn, item.id)?;
                continue;
            }
            match result {
                Ok(evaluation) => {
                    let action = apply_thresholds(&evaluation).to_string();
                    set_mail_action(&conn, &account, validity, uid, &action)?;
                    if !item.cache_key.is_empty() {
                        store_cache(&conn, &item.cache_key, &action)?;
                    }
                    delete_queued(&conn, item.id)?;
                    done += 1;
                }
                Err(_) => break,
            }
        }
        Ok(done)
    }

    pub fn status(&self, db: &Connection) -> Result<FilterStatus> {
        let backend = self.backend();
        let has_key = has_typesafe_key(self.secrets.as_ref())?;
        let queued: u32 = db.query_row(
            "SELECT count(*) FROM classifier_queue WHERE channel='mail'",
            [],
            |r| r.get(0),
        )?;
        let detail = if backend == "local" {
            Some("The local classifier is unavailable. Only local rules apply.".into())
        } else if !has_key {
            Some("Save a TypeSafe API key to use Jev when no rule matches.".into())
        } else {
            None
        };
        Ok(FilterStatus {
            backend,
            has_typesafe_key: has_key,
            local_available: false,
            queued,
            detail,
        })
    }
}
