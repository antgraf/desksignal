//! Rules run first. Rule-misses go to TypeSafe Jev in the cloud by default.
//! Message bodies are redacted before classification and are not logged.

mod engine;
mod evaluator;
pub(crate) use evaluator::GATEWAY_SECRET;
mod fake;
mod gateway;
mod local;
mod redact;
mod sms;
mod store;

pub use engine::{FilterEngine, FilterStatus};
pub use fake::FakeEvaluator;
#[cfg(test)]
pub(crate) use fake::silence_confidently;
pub use gateway::{clear_gateway_key, has_gateway_key, save_gateway_key};
pub use redact::redact_for_classifier;
pub use sms::{
    delete_sms_rule, list_sms_rules, one_click_sms_rule, reapply_sms_rules, save_sms_rule,
    sms_event_id, triage_sms, SmsRule,
};

#[cfg(test)]
mod tests;
