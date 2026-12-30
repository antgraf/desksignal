//! Rules run first. Rule-misses go to TypeSafe Jev in the cloud by default.
//! Message bodies are redacted before classification and are not logged.

mod engine;
mod evaluator;
mod fake;
mod local;
mod redact;
mod sms;
mod store;
mod typesafe;

pub use engine::{FilterEngine, FilterStatus};
pub use fake::FakeEvaluator;
#[cfg(test)]
pub(crate) use fake::silence_confidently;
pub use redact::redact_for_classifier;
pub use sms::{
    delete_sms_rule, list_sms_rules, one_click_sms_rule, reapply_sms_rules, save_sms_rule,
    sms_event_id, triage_sms, SmsRule,
};
pub(crate) use typesafe::TYPESAFE_SECRET;
pub use typesafe::{clear_typesafe_key, has_typesafe_key, save_typesafe_key};

#[cfg(test)]
mod tests;
