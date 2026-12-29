use std::sync::{Arc, Mutex};

use rusqlite::Connection;
use serde::Serialize;
use serde_json::json;

use super::evaluator::{apply_thresholds, Evaluator};
use super::gateway::{has_gateway_key, GatewayEvaluator};
use super::local::LocalClassifier;
use super::redact::{redact_for_classifier, redact_text};
use super::sms::{matching_sms_rule, SmsRule};
use super::store::{
    cache_key, delete_queued, enqueue_miss, list_mail_queue, lookup_cache, set_mail_action,
    set_sms_action, store_cache,
};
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
    pub has_gateway_key: bool,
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
            evaluator: Arc::new(GatewayEvaluator::new(secrets.clone())),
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

    pub fn retry_queue(&self, db: &Mutex<Connection>) -> Result<u32> {
        let pending = list_mail_queue(&*db.lock().expect("database lock"), 20, "mail")?;
        let mut done = 0;
        for item in pending {
            // A previously opted-in Gmail session may have left queued work.
            if item.channel == "mail"
                && item
                    .message_key
                    .rsplit_once(':')
                    .is_some_and(|(key, _)| key.ends_with(":0"))
            {
                let email = self.secrets.get("gmail.email")?.unwrap_or_default();
                if self.secrets.get("gmail.api_mode")?.as_deref() != Some("cloud")
                    || !item.message_key.starts_with(&format!("{email}:0:"))
                {
                    delete_queued(&*db.lock().expect("database lock"), item.id)?;
                    continue;
                }
            }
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
            match evaluator.evaluate(&state) {
                Ok(evaluation) => {
                    let action = apply_thresholds(&evaluation).to_string();
                    let conn = db.lock().expect("database lock");
                    apply_queued_action(&conn, &item.channel, &item.message_key, &action)?;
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
        let has_key = has_gateway_key(self.secrets.as_ref())?;
        let queued: u32 = db.query_row(
            "SELECT count(*) FROM classifier_queue WHERE channel='mail'",
            [],
            |r| r.get(0),
        )?;
        let detail = if backend == "local" {
            Some(
                "The local classifier is not installed. Rule-misses stay on rules and are queued."
                    .into(),
            )
        } else if !has_key {
            Some("Save an AI Gateway key to classify rule-misses with Jev.".into())
        } else if queued > 0 {
            Some(format!("{queued} message(s) waiting for Jev."))
        } else {
            None
        };
        Ok(FilterStatus {
            backend,
            has_gateway_key: has_key,
            local_available: false,
            queued,
            detail,
        })
    }
}

fn apply_queued_action(
    conn: &Connection,
    channel: &str,
    message_key: &str,
    action: &str,
) -> Result<()> {
    if channel == "sms" {
        if let Ok(id) = message_key.parse::<i64>() {
            set_sms_action(conn, id, action, "jev")?;
        }
        return Ok(());
    }
    let mut parts = message_key.splitn(3, ':');
    let account = parts.next().unwrap_or("");
    let validity = parts
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let uid = parts
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    if !account.is_empty() && uid > 0 {
        set_mail_action(conn, account, validity, uid, action)?;
    }
    Ok(())
}
