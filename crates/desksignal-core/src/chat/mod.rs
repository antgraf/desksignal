//! OpenAI-compatible chat with tools over mail, SMS, and calendar.
//! OTPs are redacted before any chat context is sent to a model.

mod fake;
mod openai;
mod provider;
mod runtime;
mod secrets;
mod tools;

pub use fake::FakeChatProvider;
pub use openai::{
    completions_url, OpenAiChat, SUGGESTED_CLOUD_BASE_URL, SUGGESTED_OLLAMA_BASE_URL,
};
pub use provider::{ChatMessage, ChatProvider, ChatRequest};
pub use runtime::{AssistantRuntime, AssistantSnapshot, AssistantStatus, VisibleMessage};
pub use secrets::{clear_chat_key, has_chat_key, save_chat_key, CHAT_SECRET};
pub use tools::{PendingAction, SurfacedOtp, TextAccess};

#[cfg(test)]
mod tests;
