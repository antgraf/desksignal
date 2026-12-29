use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use super::evaluator::{questions, Evaluation, Evaluator, GATEWAY_SECRET, JEV_MODEL};
use crate::error::{Error, Result};
use crate::ports::SecretStore;

const EVALUATE_URL: &str = "https://ai-gateway.vercel.sh/v1/evaluate";
const DECISIONS_URL: &str = "https://ai-gateway.vercel.sh/v1/decisions";

/// Calls Vercel AI Gateway evaluate for `typesafe-ai/jev`. The API key comes
/// from the OS secret store. Request and response bodies are not logged.
pub struct GatewayEvaluator {
    secrets: Arc<dyn SecretStore>,
    evaluate_url: String,
    decisions_url: String,
}

impl GatewayEvaluator {
    pub fn new(secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            secrets,
            evaluate_url: EVALUATE_URL.into(),
            decisions_url: DECISIONS_URL.into(),
        }
    }

    fn api_key(&self) -> Result<String> {
        self.secrets
            .get(GATEWAY_SECRET)?
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| Error::msg("Save an AI Gateway key to classify with Jev."))
    }
}

impl Evaluator for GatewayEvaluator {
    fn kind(&self) -> &'static str {
        "jev"
    }

    fn evaluate(&self, state: &Value) -> Result<Evaluation> {
        self.evaluate_authorized(state, &|| true)
    }

    fn evaluate_authorized(&self, state: &Value, allowed: &dyn Fn() -> bool) -> Result<Evaluation> {
        let key = self.api_key()?;
        let evaluate_body = json!({
            "model": JEV_MODEL,
            "state": state,
            "questions": questions(),
            "providerOptions": { "gateway": { "zeroDataRetention": true } }
        });
        match post_json(&self.evaluate_url, &key, &evaluate_body, allowed) {
            Ok(response) => parse_evaluate(&response),
            Err(EvaluateError::Gone) => {
                let decisions_body = json!({
                    "model": JEV_MODEL,
                    "input": [{ "role": "user", "content": [{ "type": "input_json", "data": state }] }],
                    "questions": [
                        {
                            "type": "choice",
                            "name": "action",
                            "instructions": "How should a personal inbox assistant treat this message?",
                            "choices": [
                                { "value": "silence", "description": "Marketing, promotions, newsletters, or automated noise the user can ignore." },
                                { "value": "notify", "description": "A person or service wrote something the user should see." },
                                { "value": "important", "description": "Time-sensitive, personal, or needs a reply soon." }
                            ]
                        },
                        {
                            "type": "predicate",
                            "name": "noise",
                            "instructions": "Is this marketing or automated noise?"
                        }
                    ],
                    "providerOptions": { "gateway": { "zeroDataRetention": true } }
                });
                let response = post_json(&self.decisions_url, &key, &decisions_body, allowed)
                    .map_err(|_| Error::msg("Jev is unavailable."))?;
                parse_decisions(&response)
            }
            Err(_) => Err(Error::msg("Jev is unavailable.")),
        }
    }
}

enum EvaluateError {
    Gone,
    Failed,
}

fn post_json(
    url: &str,
    key: &str,
    body: &Value,
    allowed: &dyn Fn() -> bool,
) -> std::result::Result<Value, EvaluateError> {
    let client = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| EvaluateError::Failed)?;
    if !allowed() {
        return Err(EvaluateError::Failed);
    }
    let response = client
        .post(url)
        .bearer_auth(key)
        .json(body)
        .send()
        .map_err(|_| EvaluateError::Failed)?;
    let status = response.status();
    if status.as_u16() == 404 || status.as_u16() == 410 {
        return Err(EvaluateError::Gone);
    }
    if !status.is_success() {
        return Err(EvaluateError::Failed);
    }
    response.json().map_err(|_| EvaluateError::Failed)
}

fn parse_evaluate(response: &Value) -> Result<Evaluation> {
    let answers = response
        .get("answers")
        .ok_or_else(|| Error::msg("Jev is unavailable."))?;
    if answers.is_array() {
        return parse_decisions(response);
    }
    let action = answers
        .get("action")
        .ok_or_else(|| Error::msg("Jev is unavailable."))?;
    let noise = answers
        .get("noise")
        .ok_or_else(|| Error::msg("Jev is unavailable."))?;
    evaluation_from_parts(action, noise)
}

fn parse_decisions(response: &Value) -> Result<Evaluation> {
    let answers = response
        .get("answers")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::msg("Jev is unavailable."))?;
    let mut action = None;
    let mut noise = None;
    for answer in answers {
        match answer.get("name").and_then(Value::as_str) {
            Some("action") => action = Some(answer),
            Some("noise") => noise = Some(answer),
            _ => {}
        }
    }
    evaluation_from_parts(
        action.ok_or_else(|| Error::msg("Jev is unavailable."))?,
        noise.ok_or_else(|| Error::msg("Jev is unavailable."))?,
    )
}

fn evaluation_from_parts(action: &Value, noise: &Value) -> Result<Evaluation> {
    let choice = action
        .get("choice")
        .and_then(Value::as_str)
        .unwrap_or("notify")
        .to_string();
    let action_probability = action
        .get("probabilities")
        .and_then(|probs| probs.get(&choice))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let noise_probability = noise
        .get("probability")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    Ok(Evaluation {
        action: choice,
        action_probability,
        noise_probability,
    })
}

pub fn save_gateway_key(secrets: &dyn SecretStore, key: &str) -> Result<()> {
    let trimmed = key.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(Error::msg("Enter an AI Gateway key."));
    }
    secrets.set(GATEWAY_SECRET, trimmed)
}

pub fn clear_gateway_key(secrets: &dyn SecretStore) -> Result<()> {
    secrets.delete(GATEWAY_SECRET)
}

pub fn has_gateway_key(secrets: &dyn SecretStore) -> Result<bool> {
    Ok(secrets
        .get(GATEWAY_SECRET)?
        .is_some_and(|value| !value.trim().is_empty()))
}

#[cfg(test)]
#[test]
fn revocation_blocks_fallback_request() {
    use std::{
        cell::Cell,
        io::{Read, Write},
        net::TcpListener,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0; 8192];
        let _ = stream.read(&mut buf).unwrap();
        stream
            .write_all(b"HTTP/1.1 410 Gone\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .unwrap();
    });
    let secrets = Arc::new(crate::MemoryPorts::default());
    save_gateway_key(secrets.as_ref(), "fake").unwrap();
    let evaluator = GatewayEvaluator {
        secrets,
        evaluate_url: url.clone(),
        decisions_url: url,
    };
    let calls = Cell::new(0);
    assert!(evaluator
        .evaluate_authorized(&json!({}), &|| {
            calls.set(calls.get() + 1);
            calls.get() == 1
        })
        .is_err());
    server.join().unwrap();
    assert_eq!(calls.get(), 2);
}
