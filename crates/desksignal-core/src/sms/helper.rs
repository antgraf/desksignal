use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

use super::protocol::{
    parse_line, request_line, status_from_result, tray_label, Conversation, HelperError, HelperStatus,
    Inbound, IncomingMessage, SendResult, SmsMessage,
};
use super::SmsBridge;
use crate::error::{Error, Result};

const STATUS_TIMEOUT: Duration = Duration::from_secs(15);
const PAGE_TIMEOUT: Duration = Duration::from_secs(130);
const RESTART_DELAY: Duration = Duration::from_secs(2);
const STOP_WAIT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone)]
pub enum HelperEvent {
    State(String),
    Message(IncomingMessage),
    Warning { code: String, host: String },
    Fatal(String),
    Stopped,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HelperSnapshot {
    pub running: bool,
    pub state: String,
    pub version: Option<String>,
    pub detail: Option<String>,
    pub helper_path: Option<String>,
    pub tray_label: String,
}

impl HelperSnapshot {
    pub fn new(state: impl Into<String>) -> Self {
        let state = state.into();
        Self {
            running: false,
            tray_label: tray_label(&state),
            state,
            version: None,
            detail: None,
            helper_path: None,
        }
    }
}

type Reply = std::result::Result<Value, HelperError>;

/// Starts a Messages helper process and exchanges JSON lines on stdin/stdout.
pub struct HelperClient {
    child: Mutex<Child>,
    stdin: Mutex<Option<ChildStdin>>,
    pending: Arc<Mutex<HashMap<u64, mpsc::Sender<Reply>>>>,
    state: Arc<Mutex<String>>,
    version: Arc<Mutex<Option<String>>>,
    detail: Arc<Mutex<Option<String>>>,
    alive: Arc<AtomicBool>,
    next_id: AtomicU64,
    reader: Mutex<Option<JoinHandle<()>>>,
}

impl HelperClient {
    pub fn spawn(program: &Path, args: &[&str]) -> Result<Self> {
        Self::spawn_with_events(program, args, |_| {})
    }

    pub fn spawn_with_events(
        program: &Path,
        args: &[&str],
        on_event: impl Fn(HelperEvent) + Send + 'static,
    ) -> Result<Self> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| Error::msg(format!("Could not start the Messages helper ({}).", err.kind())))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| Error::msg("The Messages helper stdin was not available."))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| Error::msg("The Messages helper stdout was not available."))?;

        let pending = Arc::new(Mutex::new(HashMap::new()));
        let state = Arc::new(Mutex::new("starting".to_string()));
        let version = Arc::new(Mutex::new(None));
        let detail = Arc::new(Mutex::new(None));
        let alive = Arc::new(AtomicBool::new(true));

        let reader = {
            let pending = Arc::clone(&pending);
            let state = Arc::clone(&state);
            let detail = Arc::clone(&detail);
            let alive = Arc::clone(&alive);
            thread::spawn(move || read_loop(stdout, pending, state, detail, alive, on_event))
        };

        Ok(Self {
            child: Mutex::new(child),
            stdin: Mutex::new(Some(stdin)),
            pending,
            state,
            version,
            detail,
            alive,
            next_id: AtomicU64::new(1),
            reader: Mutex::new(Some(reader)),
        })
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    pub fn state(&self) -> String {
        self.state.lock().expect("state lock").clone()
    }

    pub fn snapshot(&self, helper_path: Option<&Path>) -> HelperSnapshot {
        let state = self.state();
        HelperSnapshot {
            running: self.is_alive(),
            tray_label: tray_label(&state),
            state,
            version: self.version.lock().expect("version lock").clone(),
            detail: self.detail.lock().expect("detail lock").clone(),
            helper_path: helper_path.map(|path| path.display().to_string()),
        }
    }

    pub fn status(&self) -> Result<HelperStatus> {
        let result = self.call("status", json!({}), STATUS_TIMEOUT)?;
        let status = status_from_result(&result)?;
        *self.state.lock().expect("state lock") = status.state.clone();
        *self.version.lock().expect("version lock") = status.version.clone();
        Ok(status)
    }

    pub fn show(&self) -> Result<()> {
        self.call("show", json!({}), STATUS_TIMEOUT).map(|_| ())
    }

    pub fn hide(&self) -> Result<()> {
        self.call("hide", json!({}), STATUS_TIMEOUT).map(|_| ())
    }

    pub fn sign_out(&self) -> Result<()> {
        self.call("sign_out", json!({}), STATUS_TIMEOUT).map(|_| ())
    }

    pub fn list_conversations(&self, limit: u32) -> Result<Vec<Conversation>> {
        let result = self.call("conversations.list", json!({ "limit": limit }), PAGE_TIMEOUT)?;
        read_list(result.get("conversations"))
    }

    pub fn list_messages(&self, account_path: &str, conversation_id: &str, limit: u32) -> Result<Vec<SmsMessage>> {
        let result = self.call(
            "messages.list",
            json!({ "accountPath": account_path, "conversationId": conversation_id, "limit": limit }),
            PAGE_TIMEOUT,
        )?;
        if result.get("conversationId").and_then(Value::as_str) != Some(conversation_id)
            || !result.get("messages").is_some_and(Value::is_array)
        {
            return Err(Error::msg("The helper did not confirm the requested conversation."));
        }
        read_list(result.get("messages"))
    }

    /// Sends once. A timeout or a helper exit after the request was written returns `unknown`.
    /// The caller must not send that text again automatically.
    pub fn send(&self, account_path: &str, conversation_id: &str, text: &str) -> Result<SendResult> {
        self.send_with_timeout(account_path, conversation_id, text, PAGE_TIMEOUT)
    }

    /// The deadline covers the reply once the request has been written.
    pub fn send_with_timeout(&self, account_path: &str, conversation_id: &str, text: &str, timeout: Duration) -> Result<SendResult> {
        let reply = self.request(
            "send",
            json!({ "accountPath": account_path, "conversationId": conversation_id, "text": text }),
            timeout,
        )?;
        let unknown = || SendResult::unknown(Some(conversation_id.to_owned()));
        match reply {
            Ok(value) => Ok(serde_json::from_value::<SendResult>(value)
                .ok()
                .filter(|result| {
                    matches!(result.status.as_str(), "sent" | "accepted" | "delivered" | "read" | "failed" | "unknown")
                        && result.conversation_id.as_deref() == Some(conversation_id)
                })
                .unwrap_or_else(unknown)),
            Err(error) if matches!(
                error.code.as_str(),
                "invalid" | "not_ready" | "not_sent" | "not_found" | "read_only"
                    | "draft_present" | "recipient_unverified" | "interrupted" | "layout_changed"
            ) => Err(helper_error(error)),
            Err(_) => Ok(unknown()),
        }
    }

    fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value> {
        self.request(method, params, timeout)?.map_err(helper_error)
    }

    // Outer errors guarantee nothing was written. Once writing starts,
    // preserve typed reply codes so send can distinguish refusals from uncertainty.
    fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Reply> {
        if !self.is_alive() {
            return Err(Error::msg("The Messages helper is not running."));
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        self.pending.lock().expect("pending lock").insert(id, tx);
        let line = request_line(id, method, params);
        let write_result = {
            let mut stdin = self.stdin.lock().expect("stdin lock");
            match stdin.as_mut() {
                Some(stdin) => writeln!(stdin, "{line}").and_then(|_| stdin.flush()),
                None => {
                    self.pending.lock().expect("pending lock").remove(&id);
                    return Err(Error::msg("The Messages helper is not running."));
                }
            }
        };
        if let Err(err) = write_result {
            self.pending.lock().expect("pending lock").remove(&id);
            return Ok(Err(HelperError {
                code: "helper_write".into(),
                message: format!("Could not send {method} to the helper ({err})."),
                recipient: None,
            }));
        }
        match rx.recv_timeout(timeout) {
            Ok(reply) => Ok(reply),
            Err(error) => {
                self.pending.lock().expect("pending lock").remove(&id);
                let code = match error {
                    RecvTimeoutError::Timeout => "helper_timeout",
                    RecvTimeoutError::Disconnected => "helper_stopped",
                };
                Ok(Err(HelperError {
                    code: code.into(),
                    message: method.to_owned(),
                    recipient: None,
                }))
            }
        }
    }

    /// Close stdin so the helper exits, then reap the process.
    pub fn shutdown(&self) {
        if let Ok(mut stdin) = self.stdin.lock() {
            stdin.take();
        }
        let deadline = Instant::now() + STOP_WAIT;
        if let Ok(mut child) = self.child.lock() {
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(40)),
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                }
            }
        }
        if let Ok(mut reader) = self.reader.lock() {
            if let Some(handle) = reader.take() {
                let _ = handle.join();
            }
        }
        self.alive.store(false, Ordering::SeqCst);
    }
}

impl Drop for HelperClient {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl SmsBridge for HelperClient {
    fn start(&mut self) -> Result<()> {
        if self.is_alive() {
            Ok(())
        } else {
            Err(Error::msg("The Messages helper is not running."))
        }
    }

    fn status(&mut self) -> Result<HelperStatus> {
        HelperClient::status(self)
    }

    fn state(&self) -> String {
        HelperClient::state(self)
    }

    fn show(&mut self) -> Result<()> {
        HelperClient::show(self)
    }

    fn hide(&mut self) -> Result<()> {
        HelperClient::hide(self)
    }

    fn sign_out(&mut self) -> Result<()> {
        HelperClient::sign_out(self)
    }

    fn list_conversations(&mut self, limit: u32) -> Result<Vec<Conversation>> {
        HelperClient::list_conversations(self, limit)
    }

    fn list_messages(&mut self, account_path: &str, conversation_id: &str, limit: u32) -> Result<Vec<SmsMessage>> {
        HelperClient::list_messages(self, account_path, conversation_id, limit)
    }

    fn send(&mut self, account_path: &str, conversation_id: &str, text: &str) -> Result<SendResult> {
        HelperClient::send(self, account_path, conversation_id, text)
    }

    fn stop(&mut self) -> Result<()> {
        self.shutdown();
        Ok(())
    }
}

fn helper_error(error: HelperError) -> Error {
    match error.recipient {
        Some(recipient) => Error::msg(format!("{}: {} ({recipient})", error.code, error.message)),
        None => Error::msg(format!("{}: {}", error.code, error.message)),
    }
}

fn read_list<T: DeserializeOwned>(value: Option<&Value>) -> Result<Vec<T>> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    serde_json::from_value(value.clone()).map_err(Error::from)
}

fn read_loop(
    stdout: std::process::ChildStdout,
    pending: Arc<Mutex<HashMap<u64, mpsc::Sender<Reply>>>>,
    state: Arc<Mutex<String>>,
    detail: Arc<Mutex<Option<String>>>,
    alive: Arc<AtomicBool>,
    on_event: impl Fn(HelperEvent),
) {
    let reader = BufReader::new(stdout);
    for line in reader.lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(inbound) = parse_line(&line) else { continue };
        match inbound {
            Inbound::State { state: next } => {
                *state.lock().expect("state lock") = next.clone();
                on_event(HelperEvent::State(next));
            }
            Inbound::Message(message) => on_event(HelperEvent::Message(message)),
            Inbound::Warning { code, host } => on_event(HelperEvent::Warning { code, host }),
            Inbound::Fatal { code } => {
                *state.lock().expect("state lock") = "fatal".into();
                *detail.lock().expect("detail lock") = Some(code.clone());
                on_event(HelperEvent::Fatal(code));
            }
            Inbound::Reply { id, result, error } => {
                let waiter = pending.lock().expect("pending lock").remove(&id);
                if let Some(waiter) = waiter {
                    let reply = if let Some(error) = error {
                        Err(error)
                    } else {
                        Ok(result.unwrap_or(Value::Object(Default::default())))
                    };
                    let _ = waiter.send(reply);
                }
            }
            Inbound::Ignored => {}
        }
    }
    alive.store(false, Ordering::SeqCst);
    let mut waiting = pending.lock().expect("pending lock");
    for (_, waiter) in waiting.drain() {
        let _ = waiter.send(Err(HelperError {
            code: "helper_stopped".into(),
            message: "The Messages helper stopped.".into(),
            recipient: None,
        }));
    }
    let mut current = state.lock().expect("state lock");
    if *current != "fatal" {
        *current = "stopped".into();
    }
    drop(current);
    on_event(HelperEvent::Stopped);
}

/// Keeps one helper process running and starts it again if it exits.
pub struct HelperSupervisor {
    stop: Arc<AtomicBool>,
    snapshot: Arc<Mutex<HelperSnapshot>>,
    client: Arc<Mutex<Option<Arc<HelperClient>>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl HelperSupervisor {
    pub fn start(
        locate: impl Fn() -> Option<PathBuf> + Send + Sync + 'static,
        extra_args: Vec<String>,
    ) -> Self {
        Self::start_with_events(locate, extra_args, |_| {})
    }

    pub fn start_with_events(
        locate: impl Fn() -> Option<PathBuf> + Send + Sync + 'static,
        extra_args: Vec<String>,
        on_event: impl Fn(HelperEvent) + Send + Sync + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let snapshot = Arc::new(Mutex::new(HelperSnapshot::new("starting")));
        let client = Arc::new(Mutex::new(None));
        let on_event = Arc::new(on_event);
        let thread = {
            let stop = Arc::clone(&stop);
            let snapshot = Arc::clone(&snapshot);
            let client = Arc::clone(&client);
            thread::spawn(move || supervise(stop, snapshot, client, locate, extra_args, on_event))
        };
        Self {
            stop,
            snapshot,
            client,
            thread: Mutex::new(Some(thread)),
        }
    }

    pub fn snapshot(&self) -> HelperSnapshot {
        self.snapshot.lock().expect("snapshot lock").clone()
    }

    pub fn refresh_status(&self) -> Result<HelperSnapshot> {
        let client = self.client()?;
        let status = client.status()?;
        let mut snap = client.snapshot(self.snapshot().helper_path.as_deref().map(Path::new));
        snap.state = status.state;
        snap.version = status.version;
        snap.tray_label = tray_label(&snap.state);
        *self.snapshot.lock().expect("snapshot lock") = snap.clone();
        Ok(snap)
    }

    pub fn show(&self) -> Result<()> {
        self.client()?.show()
    }

    pub fn hide(&self) -> Result<()> {
        self.client()?.hide()
    }

    pub fn sign_out(&self) -> Result<()> {
        self.client()?.sign_out()
    }

    pub fn list_conversations(&self, limit: u32) -> Result<Vec<Conversation>> {
        self.client()?.list_conversations(limit)
    }

    pub fn list_messages(&self, account_path: &str, conversation_id: &str, limit: u32) -> Result<Vec<SmsMessage>> {
        self.client()?.list_messages(account_path, conversation_id, limit)
    }

    pub fn send(&self, account_path: &str, conversation_id: &str, text: &str) -> Result<SendResult> {
        self.client()?.send(account_path, conversation_id, text)
    }

    fn client(&self) -> Result<Arc<HelperClient>> {
        self.client
            .lock()
            .expect("client lock")
            .clone()
            .ok_or_else(|| Error::msg("The Messages helper is not running."))
    }

    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(client) = self.client.lock().expect("client lock").clone() {
            client.shutdown();
        }
        if let Some(handle) = self.thread.lock().expect("thread lock").take() {
            let _ = handle.join();
        }
    }
}

impl Drop for HelperSupervisor {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn supervise(
    stop: Arc<AtomicBool>,
    snapshot: Arc<Mutex<HelperSnapshot>>,
    client_slot: Arc<Mutex<Option<Arc<HelperClient>>>>,
    locate: impl Fn() -> Option<PathBuf>,
    extra_args: Vec<String>,
    on_event: Arc<dyn Fn(HelperEvent) + Send + Sync>,
) {
    while !stop.load(Ordering::SeqCst) {
        let Some(path) = locate() else {
            *snapshot.lock().expect("snapshot lock") = HelperSnapshot {
                detail: Some(
                    "Place desksignal-messages next to DeskSignal, or set the helper path in settings.".into(),
                ),
                ..HelperSnapshot::new("helper_missing")
            };
            sleep_while(&stop, RESTART_DELAY);
            continue;
        };

        let arg_refs: Vec<&str> = extra_args.iter().map(String::as_str).collect();
        let events = Arc::clone(&on_event);
        match HelperClient::spawn_with_events(&path, &arg_refs, move |event| events(event)) {
            Err(err) => {
                *snapshot.lock().expect("snapshot lock") = HelperSnapshot {
                    helper_path: Some(path.display().to_string()),
                    detail: Some(err.to_string()),
                    ..HelperSnapshot::new("stopped")
                };
                sleep_while(&stop, RESTART_DELAY);
            }
            Ok(client) => {
                let client = Arc::new(client);
                *client_slot.lock().expect("client lock") = Some(Arc::clone(&client));
                match client.status() {
                    Ok(_) => *snapshot.lock().expect("snapshot lock") = client.snapshot(Some(&path)),
                    Err(err) => {
                        let mut snap = client.snapshot(Some(&path));
                        snap.detail = Some(err.to_string());
                        *snapshot.lock().expect("snapshot lock") = snap;
                    }
                }
                while !stop.load(Ordering::SeqCst) && client.is_alive() {
                    *snapshot.lock().expect("snapshot lock") = client.snapshot(Some(&path));
                    thread::sleep(Duration::from_millis(400));
                }
                client.shutdown();
                *client_slot.lock().expect("client lock") = None;
                if !stop.load(Ordering::SeqCst) {
                    let mut snap = client.snapshot(Some(&path));
                    snap.running = false;
                    if snap.state != "fatal" {
                        snap.state = "stopped".into();
                        snap.tray_label = tray_label("stopped");
                    }
                    *snapshot.lock().expect("snapshot lock") = snap;
                    sleep_while(&stop, RESTART_DELAY);
                }
            }
        }
    }
}

fn sleep_while(stop: &AtomicBool, duration: Duration) {
    let deadline = Instant::now() + duration;
    while Instant::now() < deadline && !stop.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(50));
    }
}
