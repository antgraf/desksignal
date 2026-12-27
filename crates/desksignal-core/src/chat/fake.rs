//! Test double. Records every request it receives. Never calls a live model API.

use std::collections::VecDeque;
use std::sync::Mutex;

use super::provider::{ChatProvider, ChatRequest, ChatResponse, ToolCall};
use crate::error::{Error, Result};

pub struct FakeChatProvider {
    pub requests: Mutex<Vec<ChatRequest>>,
    replies: Mutex<VecDeque<std::result::Result<ChatResponse, String>>>,
}

impl FakeChatProvider {
    pub fn scripted(replies: Vec<ChatResponse>) -> Self {
        Self {
            requests: Mutex::new(Vec::new()),
            replies: Mutex::new(replies.into_iter().map(Ok).collect()),
        }
    }

    pub fn failing(message: &str) -> Self {
        Self {
            requests: Mutex::new(Vec::new()),
            replies: Mutex::new(VecDeque::from([Err(message.to_string())])),
        }
    }

    pub fn fail_then(message: &str, reply: ChatResponse) -> Self {
        Self {
            requests: Mutex::new(Vec::new()),
            replies: Mutex::new(VecDeque::from([Err(message.to_string()), Ok(reply)])),
        }
    }

    pub fn text(content: &str) -> ChatResponse {
        ChatResponse {
            content: Some(content.to_string()),
            tool_calls: Vec::new(),
        }
    }

    pub fn tool(id: &str, name: &str, arguments: &str) -> ChatResponse {
        ChatResponse {
            content: None,
            tool_calls: vec![ToolCall {
                id: id.into(),
                name: name.into(),
                arguments: arguments.into(),
            }],
        }
    }

    pub fn recorded_json(&self) -> String {
        serde_json::to_string(&*self.requests.lock().expect("fake chat")).unwrap_or_default()
    }

    pub fn call_count(&self) -> usize {
        self.requests.lock().expect("fake chat").len()
    }
}

impl ChatProvider for FakeChatProvider {
    fn kind(&self) -> &'static str {
        "fake"
    }

    fn complete(&self, request: &ChatRequest) -> Result<ChatResponse> {
        self.requests
            .lock()
            .expect("fake chat")
            .push(request.clone());
        match self.replies.lock().expect("fake chat").pop_front() {
            Some(Ok(response)) => Ok(response),
            Some(Err(message)) => Err(Error::msg(message)),
            None => Ok(FakeChatProvider::text("Done.")),
        }
    }
}
