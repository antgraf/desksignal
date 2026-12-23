use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::protocol::{parse_line, status_from_result, status_request, tray_label, HelperStatus, Inbound};
use super::SmsBridge;
use crate::error::{Error, Result};

const STATUS_TIMEOUT: Duration = Duration::from_secs(10);
const RESTART_DELAY: Duration = Duration::from_secs(2);
const STOP_WAIT: Duration = Duration::from_secs(5);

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

/// Starts a Messages helper process and exchanges JSON lines on stdin/stdout.
/// M1 uses this only for lifecycle and `status`. List, read, send, show, and sign-out stay in M2.
pub struct HelperClient {
    child: Mutex<Child>,
    stdin: Mutex<Option<ChildStdin>>,
    pending: Arc<Mutex<HashMap<u64, mpsc::Sender<Result<HelperStatus>>>>>,
    state: Arc<Mutex<String>>,
    version: Arc<Mutex<Option<String>>>,
    detail: Arc<Mutex<Option<String>>>,
    alive: Arc<AtomicBool>,
    next_id: AtomicU64,
    reader: Mutex<Option<JoinHandle<()>>>,
}

impl HelperClient {
    pub fn spawn(program: &Path, args: &[&str]) -> Result<Self> {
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
            let version = Arc::clone(&version);
            let detail = Arc::clone(&detail);
            let alive = Arc::clone(&alive);
            thread::spawn(move || read_loop(stdout, pending, state, version, detail, alive))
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
        if !self.is_alive() {
            return Err(Error::msg("The Messages helper is not running."));
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        self.pending.lock().expect("pending lock").insert(id, tx);
        let line = status_request(id);
        let write_result = {
            let mut stdin = self.stdin.lock().expect("stdin lock");
            match stdin.as_mut() {
                Some(stdin) => writeln!(stdin, "{line}").and_then(|_| stdin.flush()),
                None => Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, "helper stdin is closed")),
            }
        };
        if let Err(err) = write_result {
            self.pending.lock().expect("pending lock").remove(&id);
            return Err(Error::msg(format!("Could not ask the helper for status ({err}).")));
        }
        match rx.recv_timeout(STATUS_TIMEOUT) {
            Ok(result) => result,
            Err(RecvTimeoutError::Timeout) => {
                self.pending.lock().expect("pending lock").remove(&id);
                Err(Error::msg("The Messages helper did not answer status in time."))
            }
            Err(RecvTimeoutError::Disconnected) => Err(Error::msg("The Messages helper stopped before answering status.")),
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

    fn stop(&mut self) -> Result<()> {
        self.shutdown();
        Ok(())
    }
}

fn read_loop(
    stdout: std::process::ChildStdout,
    pending: Arc<Mutex<HashMap<u64, mpsc::Sender<Result<HelperStatus>>>>>,
    state: Arc<Mutex<String>>,
    version: Arc<Mutex<Option<String>>>,
    detail: Arc<Mutex<Option<String>>>,
    alive: Arc<AtomicBool>,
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
                *state.lock().expect("state lock") = next;
            }
            Inbound::Fatal { code } => {
                *state.lock().expect("state lock") = "fatal".into();
                *detail.lock().expect("detail lock") = Some(code);
            }
            Inbound::Reply {
                id,
                result,
                error_code,
            } => {
                let waiter = pending.lock().expect("pending lock").remove(&id);
                if let Some(waiter) = waiter {
                    let reply = if let Some(code) = error_code {
                        Err(Error::msg(format!("The helper refused status ({code}).")))
                    } else if let Some(result) = result {
                        status_from_result(&result)
                    } else {
                        Err(Error::msg("The helper status reply was empty."))
                    };
                    if let Ok(status) = &reply {
                        *state.lock().expect("state lock") = status.state.clone();
                        *version.lock().expect("version lock") = status.version.clone();
                    }
                    let _ = waiter.send(reply);
                }
            }
            Inbound::Ignored => {}
        }
    }
    alive.store(false, Ordering::SeqCst);
    let mut waiting = pending.lock().expect("pending lock");
    for (_, waiter) in waiting.drain() {
        let _ = waiter.send(Err(Error::msg("The Messages helper stopped.")));
    }
    let mut current = state.lock().expect("state lock");
    if *current != "fatal" {
        *current = "stopped".into();
    }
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
        let stop = Arc::new(AtomicBool::new(false));
        let snapshot = Arc::new(Mutex::new(HelperSnapshot::new("starting")));
        let client = Arc::new(Mutex::new(None));
        let thread = {
            let stop = Arc::clone(&stop);
            let snapshot = Arc::clone(&snapshot);
            let client = Arc::clone(&client);
            thread::spawn(move || supervise(stop, snapshot, client, locate, extra_args))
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
        let client = self.client.lock().expect("client lock").clone();
        let Some(client) = client else {
            return Ok(self.snapshot());
        };
        let status = client.status()?;
        let mut snap = self.snapshot();
        snap.running = client.is_alive();
        snap.state = status.state;
        snap.version = status.version;
        snap.tray_label = tray_label(&snap.state);
        snap.detail = None;
        *self.snapshot.lock().expect("snapshot lock") = snap.clone();
        Ok(snap)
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
        match HelperClient::spawn(&path, &arg_refs) {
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
