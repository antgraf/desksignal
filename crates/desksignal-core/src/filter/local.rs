use serde_json::Value;

use super::evaluator::{Evaluation, Evaluator};
use crate::error::{Error, Result};

/// Local classifier placeholder. A later build can swap in an on-device model
/// behind the same [`Evaluator`] trait. This stub always reports unavailable.
pub struct LocalClassifier;

impl Evaluator for LocalClassifier {
    fn kind(&self) -> &'static str {
        "local"
    }

    fn evaluate(&self, _state: &Value) -> Result<Evaluation> {
        Err(Error::msg("The local classifier is not installed."))
    }
}
