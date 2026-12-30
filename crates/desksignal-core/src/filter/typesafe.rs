use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use super::evaluator::{questions, Evaluation, Evaluator};
use crate::error::{Error, Result};
use crate::ports::SecretStore;

// Never reuse the previous provider's credential for a different destination.
pub(crate) const TYPESAFE_SECRET: &str = "typesafe.api_key";
const SYSTEM_ONE_URL: &str = "https://api.typesafe.ai/v1/systemone";
const JEV_MODEL: &str = "jev-latest";

pub struct TypeSafeEvaluator {
    secrets: Arc<dyn SecretStore>,
    url: String,
}

impl TypeSafeEvaluator {
    pub fn new(secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            secrets,
            url: SYSTEM_ONE_URL.into(),
        }
    }
}

impl Evaluator for TypeSafeEvaluator {
    fn kind(&self) -> &'static str {
        "jev"
    }

    fn evaluate(&self, state: &Value) -> Result<Evaluation> {
        self.evaluate_authorized(state, &|| true)
    }

    fn evaluate_authorized(&self, state: &Value, allowed: &dyn Fn() -> bool) -> Result<Evaluation> {
        let key = self
            .secrets
            .get(TYPESAFE_SECRET)?
            .filter(|key| !key.trim().is_empty())
            .ok_or_else(|| Error::msg("Save a TypeSafe API key to classify with Jev."))?;
        let request = reqwest::blocking::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|_| unavailable())?
            .post(&self.url)
            .bearer_auth(key)
            .json(&json!({
                "model": JEV_MODEL,
                "state": state,
                "questions": questions(),
            }));
        if !allowed() {
            return Err(Error::msg("Sharing revoked."));
        }
        let response = request.send().map_err(|_| unavailable())?;
        if !response.status().is_success() {
            return Err(unavailable());
        }
        parse_answers(&response.json().map_err(|_| unavailable())?)
    }
}

fn unavailable() -> Error {
    Error::msg("Jev is unavailable.")
}

// Invalid answers must follow the rules-only fallback, never silence a message.
fn parse_answers(response: &Value) -> Result<Evaluation> {
    let action = &response["answers"]["action"];
    let noise = &response["answers"]["noise"];
    if action["type"] != "choice" || noise["type"] != "noul" {
        return Err(unavailable());
    }
    let choice = action["choice"]
        .as_str()
        .filter(|&value| matches!(value, "silence" | "notify" | "important"))
        .ok_or_else(unavailable)?;
    let probability = |value: &Value| {
        value
            .as_f64()
            .filter(|n| (0.0..=1.0).contains(n))
            .ok_or_else(unavailable)
    };
    Ok(Evaluation {
        action: choice.into(),
        action_probability: probability(&action["probabilities"][choice])?,
        noise_probability: probability(&noise["noul"])?,
    })
}

pub fn save_typesafe_key(secrets: &dyn SecretStore, key: &str) -> Result<()> {
    let trimmed = key.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err(Error::msg("Enter a TypeSafe API key."));
    }
    secrets.set(TYPESAFE_SECRET, trimmed)
}

pub fn clear_typesafe_key(secrets: &dyn SecretStore) -> Result<()> {
    secrets.delete(TYPESAFE_SECRET)
}

pub fn has_typesafe_key(secrets: &dyn SecretStore) -> Result<bool> {
    Ok(secrets
        .get(TYPESAFE_SECRET)?
        .is_some_and(|value| !value.trim().is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MemoryPorts;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    #[test]
    fn system_one_uses_direct_key_and_named_questions() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let secrets = Arc::new(MemoryPorts::default());
        secrets.set("gateway.api_key", "old-key").unwrap();
        save_typesafe_key(secrets.as_ref(), " direct-key ").unwrap();
        let mut evaluator = TypeSafeEvaluator::new(secrets);
        assert_eq!(evaluator.url, "https://api.typesafe.ai/v1/systemone");
        evaluator.url = format!("http://{}/v1/systemone", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&stream);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut headers).unwrap() > 0);
            }
            let headers = headers.to_ascii_lowercase();
            assert!(headers.starts_with("post /v1/systemone "));
            assert!(headers.contains("\r\nauthorization: bearer direct-key\r\n"));
            let size = headers
                .lines()
                .find_map(|s| s.strip_prefix("content-length: "))
                .unwrap();
            let mut body = vec![0; size.parse().unwrap()];
            reader.read_exact(&mut body).unwrap();
            let request: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(
                request,
                json!({
                    "model": "jev-latest", "state": {"text":"promo"}, "questions": questions()
                })
            );
            assert_eq!(request["questions"]["action"]["type"], "choice");
            assert_eq!(request["questions"]["noise"]["type"], "noul");
            let response = json!({"answers": {
                "action": {"type":"choice","choice":"silence","confidence":0.7,
                    "probabilities":{"silence":0.9,"notify":0.08,"important":0.02}},
                "noise": {"type":"noul","noul":0.85}
            }})
            .to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{response}",
                response.len()
            )
            .unwrap();
        });
        let result = evaluator.evaluate(&json!({"text":"promo"})).unwrap();
        server.join().unwrap();
        assert_eq!(
            result,
            Evaluation {
                action: "silence".into(),
                action_probability: 0.9,
                noise_probability: 0.85,
            }
        );
    }

    #[test]
    fn revoked_sharing_blocks_delivery() {
        let secrets = Arc::new(MemoryPorts::default());
        save_typesafe_key(secrets.as_ref(), "direct-key").unwrap();
        let mut evaluator = TypeSafeEvaluator::new(secrets);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        evaluator.url = format!("http://{}", listener.local_addr().unwrap());
        let err = evaluator
            .evaluate_authorized(&json!({}), &|| false)
            .unwrap_err();
        assert_eq!(err.to_string(), "Sharing revoked.");
        listener.set_nonblocking(true).unwrap();
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }

    #[test]
    fn missing_or_invalid_probabilities_do_not_produce_decisions() {
        let mut response = json!({"answers":{
            "action":{"type":"choice","choice":"silence","probabilities":{"silence":1}},
            "noise":{"type":"noul","noul":1.5}
        }});
        assert!(parse_answers(&response).is_err());
        response["answers"]["noise"] = json!({"type":"noul","probability":1});
        assert!(parse_answers(&response).is_err());
        response["answers"]["noise"]["noul"] = json!(0.9);
        response["answers"]["action"]["choice"] = json!("unknown");
        assert!(parse_answers(&response).is_err());
    }
}
