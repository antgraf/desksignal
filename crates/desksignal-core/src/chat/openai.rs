//! OpenAI-compatible chat completions. The same client talks to a cloud
//! endpoint or a local Ollama server. Request and response bodies are not logged.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use url::Url;

use super::provider::{ChatMessage, ChatProvider, ChatRequest, ChatResponse, ToolCall};
use super::secrets::chat_api_key;
use crate::error::{Error, Result};
use crate::ports::SecretStore;

/// Suggested cloud base URL. The user can point this at any compatible host.
pub const SUGGESTED_CLOUD_BASE_URL: &str = "https://api.openai.com/v1";
/// Suggested local Ollama OpenAI-compatible base URL.
pub const SUGGESTED_OLLAMA_BASE_URL: &str = "http://127.0.0.1:11434/v1";

pub struct OpenAiChat {
    secrets: Arc<dyn SecretStore>,
    provider: String,
    base_url: String,
}

impl OpenAiChat {
    pub fn new(
        secrets: Arc<dyn SecretStore>,
        provider: impl Into<String>,
        base_url: impl Into<String>,
    ) -> Self {
        Self {
            secrets,
            provider: provider.into(),
            base_url: base_url.into(),
        }
    }
}

impl ChatProvider for OpenAiChat {
    fn kind(&self) -> &'static str {
        "openai-compatible"
    }

    fn complete(&self, request: &ChatRequest) -> Result<ChatResponse> {
        let url = completions_url(&self.base_url)?;
        let key = chat_api_key(self.secrets.as_ref())?;
        if self.provider != "ollama" && key.is_none() {
            return Err(Error::msg("Save a chat API key."));
        }
        if request.model.trim().is_empty() {
            return Err(Error::msg("Enter a chat model id."));
        }
        let body = json!({
            "model": request.model,
            "messages": request.messages.iter().map(wire_message).collect::<Vec<_>>(),
            "tools": request.tools.iter().map(|tool| json!({
                "type": "function",
                "function": {
                    "name": tool.name,
                    "description": tool.description,
                    "parameters": tool.parameters,
                }
            })).collect::<Vec<_>>(),
        });
        let response = post_json(&url, key.as_deref(), &body)?;
        parse_response(&response)
    }
}

pub fn completions_url(base_url: &str) -> Result<String> {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(Error::msg("Enter a chat base URL."));
    }
    let parsed = Url::parse(trimmed).map_err(|_| Error::msg("The chat base URL is not valid."))?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err(Error::msg(
            "The chat base URL must start with http or https.",
        ));
    }
    if trimmed.ends_with("/chat/completions") {
        return Ok(trimmed.to_string());
    }
    if trimmed.ends_with("/v1") {
        return Ok(format!("{trimmed}/chat/completions"));
    }
    Ok(format!("{trimmed}/v1/chat/completions"))
}

fn wire_message(message: &ChatMessage) -> Value {
    let mut value = json!({ "role": message.role });
    if let Some(content) = &message.content {
        value["content"] = json!(content);
    } else if message.role == "assistant" && !message.tool_calls.is_empty() {
        value["content"] = json!("");
    }
    if let Some(id) = &message.tool_call_id {
        value["tool_call_id"] = json!(id);
    }
    if !message.tool_calls.is_empty() {
        value["tool_calls"] = json!(message
            .tool_calls
            .iter()
            .map(|call| json!({
                "id": call.id,
                "type": "function",
                "function": { "name": call.name, "arguments": call.arguments }
            }))
            .collect::<Vec<_>>());
    }
    value
}

fn post_json(url: &str, key: Option<&str>, body: &Value) -> Result<Value> {
    let client = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|_| Error::msg("The chat request failed."))?;
    let mut builder = client.post(url).json(body);
    if let Some(key) = key {
        builder = builder.bearer_auth(key);
    }
    let response = builder
        .send()
        .map_err(|_| Error::msg("The chat provider is unavailable."))?;
    if !response.status().is_success() {
        return Err(Error::msg("The chat provider returned an error."));
    }
    response
        .json()
        .map_err(|_| Error::msg("The chat provider returned an error."))
}

fn parse_response(response: &Value) -> Result<ChatResponse> {
    let message = response
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("message"))
        .ok_or_else(|| Error::msg("The chat provider returned an error."))?;
    Ok(ChatResponse {
        content: message_text(message.get("content")),
        tool_calls: parse_tool_calls(message.get("tool_calls")),
    })
}

fn message_text(content: Option<&Value>) -> Option<String> {
    match content {
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        Some(Value::Array(parts)) => {
            let joined = parts
                .iter()
                .filter_map(|part| {
                    part.get("text")
                        .and_then(Value::as_str)
                        .or_else(|| part.as_str())
                })
                .collect::<Vec<_>>()
                .join("");
            if joined.is_empty() {
                None
            } else {
                Some(joined)
            }
        }
        _ => None,
    }
}

fn parse_tool_calls(value: Option<&Value>) -> Vec<ToolCall> {
    let Some(Value::Array(calls)) = value else {
        return Vec::new();
    };
    calls
        .iter()
        .enumerate()
        .filter_map(|(index, call)| {
            let function = call.get("function").unwrap_or(call);
            let name = function.get("name").and_then(Value::as_str)?.to_string();
            let arguments = match function.get("arguments") {
                Some(Value::String(text)) => text.clone(),
                Some(other) => other.to_string(),
                None => "{}".into(),
            };
            let id = call
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("call-{index}"));
            Some(ToolCall {
                id,
                name,
                arguments,
            })
        })
        .collect()
}
