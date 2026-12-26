//! Local OpenAI-compatible server. Live model APIs are not called.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use desksignal_core::{save_chat_key, ChatProvider, ChatRequest, MemoryPorts, OpenAiChat};
use serde_json::json;

struct FakeChatServer {
    base: String,
    requests: Arc<Mutex<Vec<String>>>,
}

impl FakeChatServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stored = Arc::clone(&requests);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut buf = vec![0u8; 16_384];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).to_string();
                stored.lock().unwrap().push(request.clone());
                let body = json!({
                    "choices": [{
                        "message": { "role": "assistant", "content": "Hello from the fake server." }
                    }]
                })
                .to_string();
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        Self {
            base: format!("http://{addr}/v1"),
            requests,
        }
    }
}

#[test]
fn openai_compatible_client_posts_the_user_model() {
    let server = FakeChatServer::start();
    let ports = Arc::new(MemoryPorts::default());
    save_chat_key(ports.as_ref(), "local-test-key").unwrap();
    let client = OpenAiChat::new(ports, "cloud", server.base.clone());
    let reply = client
        .complete(&ChatRequest {
            model: "user-chosen-model".into(),
            messages: vec![desksignal_core::ChatMessage::user("hello")],
            tools: vec![],
        })
        .unwrap();
    assert_eq!(
        reply.content.as_deref(),
        Some("Hello from the fake server.")
    );
    let recorded = server.requests.lock().unwrap().join("\n");
    assert!(recorded.contains("POST /v1/chat/completions"));
    assert!(recorded.contains("user-chosen-model"));
    assert!(recorded.contains("Bearer local-test-key"));
    assert!(!recorded.contains("https://api.openai.com"));
}

#[test]
fn ollama_client_does_not_require_a_key() {
    let server = FakeChatServer::start();
    let ports = Arc::new(MemoryPorts::default());
    let client = OpenAiChat::new(ports, "ollama", server.base.clone());
    let reply = client
        .complete(&ChatRequest {
            model: "local-model".into(),
            messages: vec![desksignal_core::ChatMessage::user("hello")],
            tools: vec![],
        })
        .unwrap();
    assert_eq!(
        reply.content.as_deref(),
        Some("Hello from the fake server.")
    );
    let recorded = server.requests.lock().unwrap().join("\n");
    assert!(recorded.contains("local-model"));
    assert!(!recorded.to_ascii_lowercase().contains("authorization:"));
}
