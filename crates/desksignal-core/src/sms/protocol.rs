use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};

/// States the Messages helper can report, plus states the desktop app adds.
pub const HELPER_STATES: &[&str] = &[
    "loading",
    "signed_out",
    "pairing",
    "ready",
    "phone_offline",
    "paused",
    "in_use_elsewhere",
    "network_error",
    "layout_changed",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperError {
    pub code: String,
    pub message: String,
    pub recipient: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inbound {
    State { state: String },
    Message(IncomingMessage),
    Warning { code: String, host: String },
    Fatal { code: String },
    Reply {
        id: u64,
        result: Option<Value>,
        error: Option<HelperError>,
    },
    Ignored,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelperStatus {
    pub state: String,
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomingMessage {
    pub conversation_id: String,
    pub from: String,
    pub text: String,
    pub source: String,
    pub received_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub account_path: String,
    pub conversation_id: String,
    pub name: String,
    pub snippet: String,
    pub unread: bool,
    pub muted: bool,
    pub time: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmsMessage {
    pub message_id: String,
    pub outgoing: bool,
    pub text: String,
    pub kind: Option<String>,
    pub status: Option<String>,
    pub time: String,
}

/// `unknown` means the message may have left. Callers must not send it again automatically.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendResult {
    pub status: String,
    pub message_id: Option<String>,
    pub kind: Option<String>,
    pub conversation_id: Option<String>,
}

impl SendResult {
    pub fn unknown(conversation_id: Option<String>) -> Self {
        Self {
            status: "unknown".into(),
            message_id: None,
            kind: None,
            conversation_id,
        }
    }

    pub fn is_unknown(&self) -> bool {
        self.status == "unknown"
    }
}

pub fn parse_line(line: &str) -> Result<Inbound> {
    let value: Value = serde_json::from_str(line)?;
    let object = value
        .as_object()
        .ok_or_else(|| Error::msg("Helper output was not a JSON object."))?;

    if let Some(event) = object.get("event").and_then(Value::as_str) {
        return Ok(match event {
            "state" => Inbound::State {
                state: object
                    .get("state")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
                    .to_string(),
            },
            "message" => Inbound::Message(IncomingMessage {
                conversation_id: string_field(object.get("conversationId")),
                from: string_field(object.get("from")),
                text: string_field(object.get("text")),
                source: string_field(object.get("source")),
                received_at: string_field(object.get("receivedAt")),
            }),
            "warning" => Inbound::Warning {
                code: string_field(object.get("code")),
                host: string_field(object.get("host")),
            },
            "fatal" => Inbound::Fatal {
                code: object
                    .get("code")
                    .and_then(Value::as_str)
                    .unwrap_or("fatal")
                    .to_string(),
            },
            _ => Inbound::Ignored,
        });
    }

    let Some(id) = object.get("id").and_then(Value::as_u64) else {
        return Ok(Inbound::Ignored);
    };
    if let Some(error) = object.get("error") {
        return Ok(Inbound::Reply {
            id,
            result: None,
            error: Some(HelperError {
                code: error
                    .get("code")
                    .and_then(Value::as_str)
                    .unwrap_or("internal")
                    .to_string(),
                message: error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("The helper refused the request.")
                    .to_string(),
                recipient: error
                    .get("recipient")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            }),
        });
    }
    Ok(Inbound::Reply {
        id,
        result: object.get("result").cloned(),
        error: None,
    })
}

pub fn request_line(id: u64, method: &str, params: Value) -> String {
    serde_json::json!({ "id": id, "method": method, "params": params }).to_string()
}

pub fn status_from_result(result: &Value) -> Result<HelperStatus> {
    let state = result
        .get("state")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::msg("The helper status reply had no state."))?
        .to_string();
    let version = result
        .get("version")
        .and_then(Value::as_str)
        .map(str::to_string);
    Ok(HelperStatus { state, version })
}

pub fn tray_label(state: &str) -> String {
    match state {
        "ready" => "DeskSignal — SMS ready".into(),
        "signed_out" => "DeskSignal — SMS signed out".into(),
        "pairing" => "DeskSignal — SMS pairing".into(),
        "phone_offline" => "DeskSignal — phone offline".into(),
        "paused" => "DeskSignal — SMS paused".into(),
        "in_use_elsewhere" => "DeskSignal — SMS in use elsewhere".into(),
        "network_error" => "DeskSignal — SMS network error".into(),
        "layout_changed" => "DeskSignal — SMS page changed".into(),
        "loading" | "starting" => "DeskSignal — SMS starting".into(),
        "helper_missing" => "DeskSignal — Messages helper missing".into(),
        "stopped" => "DeskSignal — SMS helper stopped".into(),
        "fatal" => "DeskSignal — SMS helper failed".into(),
        other => format!("DeskSignal — SMS {other}"),
    }
}

fn string_field(value: Option<&Value>) -> String {
    value.and_then(Value::as_str).unwrap_or("").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_state_message_and_status() {
        assert_eq!(
            parse_line(r#"{"event":"state","state":"signed_out"}"#).unwrap(),
            Inbound::State {
                state: "signed_out".into()
            }
        );
        match parse_line(
            r#"{"event":"message","conversationId":"42","from":"Alex","text":"Your code is 123456","source":"notification","receivedAt":"2026-12-22T22:24:00.000Z"}"#,
        )
        .unwrap()
        {
            Inbound::Message(message) => {
                assert_eq!(message.conversation_id, "42");
                assert_eq!(message.from, "Alex");
                assert_eq!(message.text, "Your code is 123456");
                assert_eq!(message.source, "notification");
            }
            other => panic!("unexpected {other:?}"),
        }
        let reply = parse_line(r#"{"id":7,"result":{"state":"ready","version":"0.1.0"}}"#).unwrap();
        match reply {
            Inbound::Reply { id, result, error } => {
                assert_eq!(id, 7);
                assert!(error.is_none());
                let status = status_from_result(&result.unwrap()).unwrap();
                assert_eq!(status.state, "ready");
                assert_eq!(status.version.as_deref(), Some("0.1.0"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn parses_send_refusal_with_recipient() {
        match parse_line(
            r#"{"id":4,"error":{"code":"recipient_unverified","message":"No.","recipient":"Mom"}}"#,
        )
        .unwrap()
        {
            Inbound::Reply { error: Some(error), .. } => {
                assert_eq!(error.code, "recipient_unverified");
                assert_eq!(error.recipient.as_deref(), Some("Mom"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn request_is_one_json_object() {
        let line = request_line(3, "status", serde_json::json!({}));
        assert!(!line.contains('\n'));
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["id"], 3);
        assert_eq!(value["method"], "status");
    }
}
