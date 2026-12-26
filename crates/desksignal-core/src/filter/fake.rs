use std::sync::Mutex;

use serde_json::Value;

use super::evaluator::{Evaluation, Evaluator};
use crate::error::{Error, Result};

/// Test double. Records the redacted state it was given. Never calls the network.
pub struct FakeEvaluator {
    pub calls: Mutex<Vec<Value>>,
    result: Mutex<std::result::Result<Evaluation, String>>,
}

impl FakeEvaluator {
    pub fn answering(evaluation: Evaluation) -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            result: Mutex::new(Ok(evaluation)),
        }
    }

    pub fn failing(message: &str) -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            result: Mutex::new(Err(message.to_string())),
        }
    }

    pub fn set_result(&self, result: std::result::Result<Evaluation, String>) {
        *self.result.lock().expect("fake evaluator") = result;
    }

    pub fn call_count(&self) -> usize {
        self.calls.lock().expect("fake evaluator").len()
    }
}

impl Evaluator for FakeEvaluator {
    fn kind(&self) -> &'static str {
        "fake"
    }

    fn evaluate(&self, state: &Value) -> Result<Evaluation> {
        self.calls
            .lock()
            .expect("fake evaluator")
            .push(state.clone());
        match self.result.lock().expect("fake evaluator").clone() {
            Ok(evaluation) => Ok(evaluation),
            Err(message) => Err(Error::msg(message)),
        }
    }
}

#[cfg(test)]
pub fn silence_confidently() -> Evaluation {
    Evaluation {
        action: "silence".into(),
        action_probability: 0.93,
        noise_probability: 0.95,
    }
}

#[cfg(test)]
pub fn notify_confidently() -> Evaluation {
    Evaluation {
        action: "notify".into(),
        action_probability: 0.88,
        noise_probability: 0.12,
    }
}

#[cfg(test)]
pub fn silence_uncertain() -> Evaluation {
    Evaluation {
        action: "silence".into(),
        action_probability: 0.51,
        noise_probability: 0.55,
    }
}
