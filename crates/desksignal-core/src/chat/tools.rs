//! Tools that read real DeskSignal data. Event create and SMS send only
//! queue a confirmation. They never write or send on their own.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::provider::ToolSpec;
use crate::calendar::{CalendarEvent, CalendarProvider, NewCalendarEvent};
use crate::error::{Error, Result};
use crate::events::StoredSmsEvent;
use crate::filter::redact_for_classifier;
use crate::mail::StoredMailMessage;
#[derive(Default)]
pub struct TextAccess {
    pub events: Option<Vec<StoredSmsEvent>>,
    // Connection handle, conversation, visible recipient, selection nonce.
    pub target: Option<(String, String, String, String)>,
}

const MAIL_LIMIT: u32 = 12;
const SMS_LIMIT: u32 = 12;
const CALENDAR_LIMIT: u32 = 12;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurfacedOtp {
    pub source: String,
    pub sender: String,
    pub code: String,
    pub received_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PendingAction {
    #[serde(rename_all = "camelCase")]
    CreateEvent {
        id: String,
        title: String,
        description: String,
        start: String,
        end: String,
        reminder_minutes: i64,
    },
    #[serde(rename_all = "camelCase")]
    SendSms {
        id: String,
        conversation_id: String,
        handle: String,
        recipient: String,
        selection: String,
        text: String,
    },
}

pub struct ToolOutcome {
    pub model_result: String,
    pub pending: Option<PendingAction>,
    pub surfaced: Option<SurfacedOtp>,
}

pub fn tool_specs() -> Vec<ToolSpec> {
    vec![
        spec(
            "list_recent_mail",
            "List recent Gmail messages stored by DeskSignal. Codes are omitted.",
            json!({ "type": "object", "properties": { "limit": { "type": "integer" } } }),
        ),
        spec(
            "list_recent_sms",
            "List recent SMS/RCS messages stored by DeskSignal. Codes are omitted.",
            json!({ "type": "object", "properties": { "limit": { "type": "integer" } } }),
        ),
        spec(
            "surface_otp",
            "Show the latest one-time code in DeskSignal so the user can copy it. The code is not returned to the model.",
            json!({ "type": "object", "properties": {} }),
        ),
        spec(
            "list_calendar_events",
            "List upcoming Google Calendar events.",
            json!({ "type": "object", "properties": { "limit": { "type": "integer" } } }),
        ),
        spec(
            "create_calendar_event",
            "Propose a calendar event. DeskSignal creates it only after the user confirms in the UI.",
            json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "description": { "type": "string" },
                    "start": { "type": "string", "description": "RFC 3339 start time" },
                    "end": { "type": "string", "description": "RFC 3339 end time" },
                    "reminderMinutes": { "type": "integer" }
                },
                "required": ["title", "start", "end"]
            }),
        ),
        spec(
            "propose_sms_reply",
            "Propose an SMS reply only to the user-selected thread. DeskSignal sends it only after the user confirms in the UI. Never send automatically.",
            json!({
                "type": "object",
                "properties": {
                    "text": { "type": "string" }
                },
                "required": ["text"]
            }),
        ),
    ]
}

fn spec(name: &str, description: &str, parameters: Value) -> ToolSpec {
    ToolSpec {
        name: name.into(),
        description: description.into(),
        parameters,
    }
}

pub fn execute_tool(
    name: &str,
    arguments: &str,
    texts: &TextAccess,
    mail: &[StoredMailMessage],
    calendar: &dyn CalendarProvider,
    next_id: &str,
) -> Result<ToolOutcome> {
    let args: Value = if arguments.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(arguments).unwrap_or_else(|_| json!({}))
    };
    match name {
        "list_recent_mail" => Ok(ToolOutcome {
            model_result: list_mail(mail, limit_of(&args, MAIL_LIMIT)),
            pending: None,
            surfaced: None,
        }),
        "list_recent_sms" => Ok(ToolOutcome {
            model_result: list_sms(texts, limit_of(&args, SMS_LIMIT))?,
            pending: None,
            surfaced: None,
        }),
        "surface_otp" | "copy_otp" => surface_otp(texts, mail),
        "list_calendar_events" => Ok(ToolOutcome {
            model_result: list_events(calendar, limit_of(&args, CALENDAR_LIMIT))?,
            pending: None,
            surfaced: None,
        }),
        "create_calendar_event" => propose_event(&args, next_id),
        "propose_sms_reply" | "send_sms" => propose_sms(&args, next_id, texts),
        other => Err(Error::msg(format!("Unknown tool {other}."))),
    }
}

fn limit_of(args: &Value, fallback: u32) -> u32 {
    args.get("limit")
        .and_then(Value::as_u64)
        .map(|value| value.clamp(1, 40) as u32)
        .unwrap_or(fallback)
}

fn redact(text: &str) -> String {
    redact_for_classifier("", text)
}

fn list_mail(mail: &[StoredMailMessage], limit: u32) -> String {
    let rows: Vec<Value> = mail
        .iter()
        .take(limit as usize)
        .map(|message| {
            json!({
                "uid": message.uid,
                "sender": redact(&message.sender),
                "subject": redact(&message.subject),
                "snippet": redact(&message.snippet),
                "action": message.action,
                "hasCode": message.otp.is_some(),
                "receivedAt": message.received_at,
            })
        })
        .collect();
    json!({ "messages": rows }).to_string()
}

fn list_sms(texts: &TextAccess, limit: u32) -> Result<String> {
    let rows: Vec<Value> = texts
        .events
        .as_ref()
        .ok_or_else(|| Error::msg("Tool unavailable."))?
        .iter()
        .take(limit as usize)
        .map(|event| {
            json!({
                "id": event.id,
                "sender": redact(&event.sender),
                "body": redact(&event.body),
                "action": event.action,
                "hasCode": event.otp.is_some(),
                "receivedAt": event.received_at,
            })
        })
        .collect();
    Ok(json!({ "messages": rows }).to_string())
}

fn list_events(calendar: &dyn CalendarProvider, limit: u32) -> Result<String> {
    let rows: Vec<Value> = calendar
        .list_upcoming(limit)?
        .into_iter()
        .map(|event| event_json(&event))
        .collect();
    Ok(json!({ "events": rows }).to_string())
}

fn event_json(event: &CalendarEvent) -> Value {
    json!({
        "id": event.id,
        "title": redact(&event.title),
        "description": redact(&event.description),
        "start": event.start,
        "end": event.end,
    })
}

fn surface_otp(texts: &TextAccess, mail: &[StoredMailMessage]) -> Result<ToolOutcome> {
    if let Some(found) = latest_otp(texts, mail)? {
        let sender = redact(&found.sender);
        return Ok(ToolOutcome {
            model_result: format!(
                "A one-time code from {sender} is shown in DeskSignal so the user can copy it. The code itself is not included."
            ),
            pending: None,
            surfaced: Some(found),
        });
    }
    Ok(ToolOutcome {
        model_result: "No one-time code is available.".into(),
        pending: None,
        surfaced: None,
    })
}

fn latest_otp(texts: &TextAccess, mail: &[StoredMailMessage]) -> Result<Option<SurfacedOtp>> {
    let sms = texts.events.clone().unwrap_or_default();
    let sms_hit = sms.into_iter().find_map(sms_otp);
    let mail_hit = mail.iter().find_map(mail_otp);
    Ok(match (sms_hit, mail_hit) {
        (Some(sms), Some(mail)) => {
            if received_at_key(&sms.received_at) >= received_at_key(&mail.received_at) {
                Some(sms)
            } else {
                Some(mail)
            }
        }
        (Some(sms), None) => Some(sms),
        (None, Some(mail)) => Some(mail),
        (None, None) => None,
    })
}

fn received_at_key(value: &str) -> i64 {
    let value = value.trim();
    if let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(value) {
        return parsed.timestamp();
    }
    for format in ["%d-%b-%Y %H:%M:%S %z", "%e-%b-%Y %H:%M:%S %z"] {
        if let Ok(parsed) = chrono::DateTime::parse_from_str(value, format) {
            return parsed.timestamp();
        }
    }
    0
}

fn sms_otp(event: StoredSmsEvent) -> Option<SurfacedOtp> {
    event.otp.map(|code| SurfacedOtp {
        source: "sms".into(),
        sender: event.sender,
        code,
        received_at: event.received_at,
    })
}

fn mail_otp(message: &StoredMailMessage) -> Option<SurfacedOtp> {
    message.otp.clone().map(|code| SurfacedOtp {
        source: "mail".into(),
        sender: message.sender.clone(),
        code,
        received_at: message.received_at.clone(),
    })
}

fn propose_event(args: &Value, id: &str) -> Result<ToolOutcome> {
    let reminder_minutes = args
        .get("reminderMinutes")
        .and_then(Value::as_i64)
        .unwrap_or(10);
    if !(0..=10_080).contains(&reminder_minutes) {
        return Err(Error::msg(
            "Choose a reminder from 0 to 10080 minutes before the event.",
        ));
    }
    let event = NewCalendarEvent {
        title: string_arg(args, "title"),
        description: string_arg(args, "description"),
        start: string_arg(args, "start"),
        end: string_arg(args, "end"),
    }
    .validated()?;
    Ok(ToolOutcome {
        model_result:
            "The event is waiting for the user to confirm in DeskSignal. It has not been created."
                .into(),
        pending: Some(PendingAction::CreateEvent {
            id: id.into(),
            title: event.title,
            description: event.description,
            start: event.start,
            end: event.end,
            reminder_minutes,
        }),
        surfaced: None,
    })
}

fn propose_sms(args: &Value, id: &str, texts: &TextAccess) -> Result<ToolOutcome> {
    let (handle, conversation_id, recipient, selection) = texts
        .target
        .clone()
        .ok_or_else(|| Error::msg("Tool unavailable."))?;
    if args.get("accountPath").is_some() || args.get("conversationId").is_some() {
        return Err(Error::msg("Use the selected thread."));
    }
    let text = string_arg(args, "text");
    if text.trim().is_empty() {
        return Err(Error::msg("Enter a reply before proposing it."));
    }
    Ok(ToolOutcome {
        model_result:
            "The reply is waiting for the user to confirm in DeskSignal. It has not been sent."
                .into(),
        pending: Some(PendingAction::SendSms {
            id: id.into(),
            conversation_id,
            handle,
            recipient,
            selection,
            text,
        }),
        surfaced: None,
    })
}

fn string_arg(args: &Value, key: &str) -> String {
    args.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}
