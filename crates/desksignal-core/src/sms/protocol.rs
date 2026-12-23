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
pub enum Inbound {
    State { state: String },
    Fatal { code: String },
    Reply {
        id: u64,
        result: Option<Value>,
        error_code: Option<String>,
    },
    /// Recognized as JSON, but not used by the skeleton. Message text is dropped here.
    Ignored,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperStatus {
    pub state: String,
    pub version: Option<String>,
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
            "fatal" => Inbound::Fatal {
                code: object
                    .get("code")
                    .and_then(Value::as_str)
                    .unwrap_or("fatal")
                    .to_string(),
            },
            // Includes `message` and `warning`. The skeleton does not keep message text.
            _ => Inbound::Ignored,
        });
    }

    let Some(id) = object.get("id").and_then(Value::as_u64) else {
        return Ok(Inbound::Ignored);
    };
    if let Some(error) = object.get("error") {
        let code = error
            .get("code")
            .and_then(Value::as_str)
            .unwrap_or("internal")
            .to_string();
        return Ok(Inbound::Reply {
            id,
            result: None,
            error_code: Some(code),
        });
    }
    Ok(Inbound::Reply {
        id,
        result: object.get("result").cloned(),
        error_code: None,
    })
}

pub fn status_request(id: u64) -> String {
    serde_json::json!({ "id": id, "method": "status", "params": {} }).to_string()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_state_status_and_drops_message_text() {
        assert_eq!(
            parse_line(r#"{"event":"state","state":"signed_out"}"#).unwrap(),
            Inbound::State {
                state: "signed_out".into()
            }
        );
        let reply = parse_line(r#"{"id":7,"result":{"state":"ready","version":"0.1.0"}}"#).unwrap();
        match reply {
            Inbound::Reply { id, result, error_code } => {
                assert_eq!(id, 7);
                assert!(error_code.is_none());
                let status = status_from_result(&result.unwrap()).unwrap();
                assert_eq!(status.state, "ready");
                assert_eq!(status.version.as_deref(), Some("0.1.0"));
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(
            parse_line(r#"{"event":"message","from":"Alex","text":"Your code is 123456"}"#).unwrap(),
            Inbound::Ignored
        );
        assert_eq!(
            parse_line(r#"{"event":"fatal","code":"already_running","message":"DeskSignal Messages is already running."}"#)
                .unwrap(),
            Inbound::Fatal {
                code: "already_running".into()
            }
        );
    }

    #[test]
    fn status_request_is_one_json_object() {
        let line = status_request(3);
        assert!(!line.contains('\n'));
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["id"], 3);
        assert_eq!(value["method"], "status");
    }
}
