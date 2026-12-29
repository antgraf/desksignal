//! Assistant turn loop. User text and tool results are redacted before they
//! are sent to the chat provider. Message bodies and keys are not logged.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use rusqlite::Connection;
use serde::Serialize;

use super::openai::OpenAiChat;
use super::provider::{ChatMessage, ChatProvider, ChatRequest};
use super::secrets::has_chat_key;
use super::tools::{execute_tool, tool_specs, PendingAction, SurfacedOtp, TextAccess};
use crate::calendar::{create_with_reminder, CalendarEvent, CalendarProvider, NewCalendarEvent};
use crate::error::{Error, Result};
use crate::filter::redact_for_classifier;
use crate::mail::StoredMailMessage;
use crate::ports::SecretStore;
use crate::settings::Settings;

const MAX_TOOL_ROUNDS: usize = 8;
const SYSTEM_PROMPT: &str = "You are DeskSignal, a desktop assistant for Gmail and Google Calendar. \
Use tools to read real app data. One-time codes are shown only in DeskSignal; never ask the user to paste a code, and never invent a code. \
Creating a calendar event only proposes the action. The user must confirm it in the DeskSignal window. Never claim that an event was created or an action succeeded until the user confirms.";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VisibleMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantStatus {
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub has_chat_key: bool,
    pub ready: bool,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantSnapshot {
    pub messages: Vec<VisibleMessage>,
    pub pending: Vec<PendingAction>,
    pub surfaced_otp: Option<SurfacedOtp>,
    pub status: AssistantStatus,
}

#[derive(Default)]
struct Session {
    history: Vec<ChatMessage>,
    visible: Vec<VisibleMessage>,
    pending: Vec<PendingAction>,
    surfaced: Option<SurfacedOtp>,
}

pub struct AssistantRuntime {
    secrets: Arc<dyn SecretStore>,
    provider: Mutex<Arc<dyn ChatProvider>>,
    session: Mutex<Session>,
    next_id: AtomicU64,
}

impl AssistantRuntime {
    pub fn with_provider(secrets: Arc<dyn SecretStore>, provider: Arc<dyn ChatProvider>) -> Self {
        Self {
            secrets,
            provider: Mutex::new(provider),
            session: Mutex::new(Session::default()),
            next_id: AtomicU64::new(1),
        }
    }

    pub fn production(secrets: Arc<dyn SecretStore>, settings: &Settings) -> Self {
        Self::with_provider(
            secrets.clone(),
            Arc::new(OpenAiChat::new(
                secrets,
                settings.chat_provider.clone(),
                settings.chat_base_url.clone(),
            )),
        )
    }

    pub fn set_provider(&self, provider: Arc<dyn ChatProvider>) {
        *self.provider.lock().expect("chat provider") = provider;
    }

    pub fn configure(&self, secrets: Arc<dyn SecretStore>, settings: &Settings) {
        self.set_provider(Arc::new(OpenAiChat::new(
            secrets,
            settings.chat_provider.clone(),
            settings.chat_base_url.clone(),
        )));
    }

    pub fn status(&self, settings: &Settings) -> Result<AssistantStatus> {
        let has_chat_key = has_chat_key(self.secrets.as_ref())?;
        let model_ready = !settings.chat_model.trim().is_empty();
        let url_ready = !settings.chat_base_url.trim().is_empty();
        let key_ready = settings.chat_provider == "ollama" || has_chat_key;
        let ready = model_ready && url_ready && key_ready;
        let detail = if ready {
            None
        } else if !url_ready {
            Some("Enter a chat base URL.".into())
        } else if !model_ready {
            Some("Enter a chat model id.".into())
        } else {
            Some("Save a chat API key.".into())
        };
        Ok(AssistantStatus {
            provider: settings.chat_provider.clone(),
            base_url: settings.chat_base_url.clone(),
            model: settings.chat_model.clone(),
            has_chat_key,
            ready,
            detail,
        })
    }

    pub fn snapshot(&self, settings: &Settings) -> Result<AssistantSnapshot> {
        let session = self.session.lock().expect("assistant session");
        Ok(AssistantSnapshot {
            messages: session.visible.clone(),
            pending: session.pending.clone(),
            surfaced_otp: session.surfaced.clone(),
            status: self.status(settings)?,
        })
    }

    pub fn clear(&self) {
        *self.session.lock().expect("assistant session") = Session::default();
    }

    pub fn ask(
        &self,
        texts: &TextAccess,
        authorized: impl Fn() -> bool,
        mail: &[StoredMailMessage],
        calendar: &dyn CalendarProvider,
        settings: &Settings,
        user_text: &str,
    ) -> Result<AssistantSnapshot> {
        let text = user_text.trim();
        if text.is_empty() {
            return Err(Error::msg("Enter a message."));
        }
        if settings.chat_model.trim().is_empty() {
            return Err(Error::msg("Enter a chat model id."));
        }
        let redacted_user = redact_for_classifier("", text);
        {
            let mut session = self.session.lock().expect("assistant session");
            session.visible.push(VisibleMessage {
                role: "user".into(),
                content: text.to_string(),
            });
            session.history.push(ChatMessage::user(redacted_user));
        }

        let provider = self.provider.lock().expect("chat provider").clone();
        let mut answered = false;
        for _ in 0..MAX_TOOL_ROUNDS {
            let request = self.build_request(settings, texts)?;
            if !authorized() {
                return Err(Error::msg("Sharing changed."));
            }
            let response = match provider.complete(&request) {
                Ok(response) => response,
                Err(err) => {
                    if !answered {
                        let mut session = self.session.lock().expect("assistant session");
                        session.visible.pop();
                        session.history.pop();
                    }
                    return Err(err);
                }
            };
            if !authorized() {
                return Err(Error::msg("Sharing changed."));
            }
            answered = true;
            if response.tool_calls.is_empty() {
                let reply = response
                    .content
                    .unwrap_or_else(|| "I could not produce a reply.".into());
                let safe_reply = redact_for_classifier("", &reply);
                let mut session = self.session.lock().expect("assistant session");
                if !authorized() {
                    return Err(Error::msg("Sharing changed."));
                }
                session.history.push(ChatMessage::assistant(
                    Some(redact_for_classifier("", &reply)),
                    Vec::new(),
                ));
                session.visible.push(VisibleMessage {
                    role: "assistant".into(),
                    content: safe_reply,
                });
                drop(session);
                return self.snapshot(settings);
            }

            {
                let mut session = self.session.lock().expect("assistant session");
                if !authorized() {
                    return Err(Error::msg("Sharing changed."));
                }
                session.history.push(ChatMessage::assistant(
                    response
                        .content
                        .clone()
                        .map(|text| redact_for_classifier("", &text)),
                    response.tool_calls.clone(),
                ));
            }

            for call in &response.tool_calls {
                let id = format!("act-{}", self.next_id.fetch_add(1, Ordering::Relaxed));
                let outcome =
                    match execute_tool(&call.name, &call.arguments, texts, mail, calendar, &id) {
                        Ok(outcome) => outcome,
                        Err(err) => super::tools::ToolOutcome {
                            model_result: err.to_string(),
                            pending: None,
                            surfaced: None,
                        },
                    };
                let redacted_result = redact_for_classifier("", &outcome.model_result);
                let mut session = self.session.lock().expect("assistant session");
                if !authorized() {
                    return Err(Error::msg("Sharing changed."));
                }
                if let Some(pending) = outcome.pending {
                    session.pending.push(pending);
                    session.visible.push(VisibleMessage {
                        role: "assistant".into(),
                        content: "Waiting for you to confirm in this window.".into(),
                    });
                }
                if let Some(surfaced) = outcome.surfaced {
                    session.surfaced = Some(surfaced);
                    session.visible.push(VisibleMessage {
                        role: "assistant".into(),
                        content: "A one-time code is ready to copy below.".into(),
                    });
                }
                session
                    .history
                    .push(ChatMessage::tool(&call.id, redacted_result));
            }
        }
        Err(Error::msg(
            "The assistant stopped after too many tool calls.",
        ))
    }

    fn build_request(&self, settings: &Settings, texts: &TextAccess) -> Result<ChatRequest> {
        let session = self.session.lock().expect("assistant session");
        let mut messages = vec![ChatMessage::system(SYSTEM_PROMPT)];
        messages.extend(session.history.iter().cloned());
        Ok(ChatRequest {
            model: settings.chat_model.clone(),
            messages,
            tools: tool_specs()
                .into_iter()
                .filter(|t| match t.name.as_str() {
                    "list_recent_sms" => texts.events.is_some(),
                    "propose_sms_reply" => texts.target.is_some(),
                    _ => true,
                })
                .collect(),
        })
    }

    pub fn dismiss(&self, id: &str) -> Result<()> {
        let mut session = self.session.lock().expect("assistant session");
        let before = session.pending.len();
        session.pending.retain(|action| pending_id(action) != id);
        if session.pending.len() == before {
            return Err(Error::msg("That confirmation is no longer waiting."));
        }
        Ok(())
    }

    pub fn confirm_event(
        &self,
        id: &str,
        db: &Mutex<Connection>,
        calendar: &dyn CalendarProvider,
    ) -> Result<CalendarEvent> {
        let pending = {
            let session = self.session.lock().expect("assistant session");
            session
                .pending
                .iter()
                .find(|action| pending_id(action) == id)
                .cloned()
                .ok_or_else(|| Error::msg("That confirmation is no longer waiting."))?
        };
        let PendingAction::CreateEvent {
            title,
            description,
            start,
            end,
            reminder_minutes,
            ..
        } = pending
        else {
            return Err(Error::msg("That confirmation is not a calendar event."));
        };
        let created = create_with_reminder(
            calendar,
            db,
            NewCalendarEvent {
                title,
                description,
                start,
                end,
            },
            reminder_minutes,
        )?;
        self.dismiss(id)?;
        let mut session = self.session.lock().expect("assistant session");
        let note = if created.reminder_scheduled {
            format!("Created “{}”.", created.event.title)
        } else {
            format!(
                "Created “{}”. The local reminder was not saved.",
                created.event.title
            )
        };
        session.visible.push(VisibleMessage {
            role: "assistant".into(),
            content: note,
        });
        Ok(created.event)
    }

    pub fn pending_sms(&self, id: &str) -> Result<(String, String, String, String)> {
        let session = self.session.lock().expect("assistant session");
        match session
            .pending
            .iter()
            .find(|action| pending_id(action) == id)
        {
            Some(PendingAction::SendSms {
                conversation_id,
                handle,
                selection,
                text,
                ..
            }) => Ok((
                handle.clone(),
                selection.clone(),
                conversation_id.clone(),
                text.clone(),
            )),
            Some(_) => Err(Error::msg("That confirmation is not an SMS reply.")),
            None => Err(Error::msg("That confirmation is no longer waiting.")),
        }
    }

    pub fn finish_sms(&self, id: &str, note: &str) -> Result<()> {
        self.dismiss(id)?;
        self.record_send(note)
    }
    pub fn record_send(&self, note: &str) -> Result<()> {
        let mut session = self.session.lock().expect("assistant session");
        session.visible.push(VisibleMessage {
            role: "assistant".into(),
            content: note.to_string(),
        });
        Ok(())
    }

    pub fn clear_otp(&self) {
        self.session.lock().expect("assistant session").surfaced = None;
    }
}

fn pending_id(action: &PendingAction) -> &str {
    match action {
        PendingAction::CreateEvent { id, .. } | PendingAction::SendSms { id, .. } => id,
    }
}
