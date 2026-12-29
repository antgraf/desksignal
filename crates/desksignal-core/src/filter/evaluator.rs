use serde_json::Value;

use crate::error::Result;

/// Answers from one Jev (or fake) evaluation. Probabilities are 0..=1.
#[derive(Debug, Clone, PartialEq)]
pub struct Evaluation {
    pub action: String,
    pub action_probability: f64,
    pub noise_probability: f64,
}

/// Classify redacted message state. Implementations must not log `state`.
pub trait Evaluator: Send + Sync {
    fn kind(&self) -> &'static str;
    fn evaluate(&self, state: &Value) -> Result<Evaluation>;
    fn evaluate_authorized(&self, state: &Value, allowed: &dyn Fn() -> bool) -> Result<Evaluation> {
        if !allowed() {
            return Err(crate::Error::msg("Sharing revoked."));
        }
        self.evaluate(state)
    }
}

/// Cloud default: TypeSafe Jev through Vercel AI Gateway.
pub const JEV_MODEL: &str = "typesafe-ai/jev";
pub const GATEWAY_SECRET: &str = "gateway.api_key";

/// Silence only when the model is confident. Uncertain mail stays visible.
pub const SILENCE_NOISE: f64 = 0.80;
pub const SILENCE_CHOICE: f64 = 0.75;

pub fn apply_thresholds(evaluation: &Evaluation) -> &'static str {
    let silence_choice =
        evaluation.action == "silence" && evaluation.action_probability >= SILENCE_CHOICE;
    let noisy = evaluation.noise_probability >= SILENCE_NOISE && evaluation.action != "important";
    if silence_choice || noisy {
        "silence"
    } else {
        "notify"
    }
}

pub fn questions() -> Value {
    serde_json::json!({
        "action": {
            "type": "choice",
            "instructions": "How should a personal inbox assistant treat this message?",
            "criteria": {
                "silence": "Marketing, promotions, newsletters, or automated noise the user can ignore.",
                "notify": "A person or service wrote something the user should see.",
                "important": "Time-sensitive, personal, or needs a reply soon."
            }
        },
        "noise": {
            "type": "boolean",
            "instructions": "Is this marketing or automated noise?",
            "criteria": {
                "true": "The message is promotional, a newsletter, or automated bulk mail.",
                "false": "The message is personal, transactional, or otherwise worth seeing."
            }
        }
    })
}
