//! Loopback IMAP and OAuth servers for tests. They never talk to Gmail.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::thread::{self, JoinHandle};

use base64::Engine;

#[derive(Clone)]
pub struct FakeMailbox {
    pub user: String,
    pub access_token: String,
    pub password: Option<String>,
    pub messages: Vec<FakeImapMessage>,
}

#[derive(Clone)]
pub struct FakeImapMessage {
    pub uid: u32,
    pub raw: String,
}

type FetchBarrier = Arc<Mutex<Option<Arc<Barrier>>>>;

pub struct FakeImapServer {
    barrier: FetchBarrier,
    pub port: u16,
    mailbox: Arc<Mutex<FakeMailbox>>,
    generation: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl FakeImapServer {
    pub fn set_fetch_barrier(&self, barrier: Arc<Barrier>) {
        *self.barrier.lock().unwrap() = Some(barrier);
    }

    pub fn set_user(&self, user: &str) {
        self.mailbox.lock().unwrap().user = user.to_string();
    }

    pub fn set_messages(&self, messages: Vec<FakeImapMessage>) {
        self.mailbox.lock().unwrap().messages = messages;
    }

    pub fn set_uid_validity(&self, generation: u32) {
        self.generation.store(generation, Ordering::SeqCst);
    }

    pub fn start(mailbox: FakeMailbox) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake imap");
        listener.set_nonblocking(true).ok();
        let port = listener.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let mailbox = Arc::new(Mutex::new(mailbox));
        let shared = mailbox.clone();
        let barrier = FetchBarrier::default();
        let gate = barrier.clone();
        let generation = Arc::new(AtomicU32::new(1));
        let validity = generation.clone();
        let thread = thread::spawn(move || {
            while !stop_flag.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let mailbox = shared.clone();
                        let validity = validity.clone();
                        let gate = gate.clone();
                        thread::spawn(move || serve_imap(stream, mailbox, validity, gate));
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(std::time::Duration::from_millis(15));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            port,
            mailbox,
            barrier,
            generation,
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for FakeImapServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn serve_imap(
    stream: TcpStream,
    shared: Arc<Mutex<FakeMailbox>>,
    validity: Arc<AtomicU32>,
    barrier: FetchBarrier,
) {
    // Windows inherits nonblocking mode from the listening socket.
    stream.set_nonblocking(false).unwrap();
    stream.set_nodelay(true).unwrap();
    let mut writer = stream.try_clone().expect("clone");
    let mut reader = BufReader::new(stream);
    let _ = writer.write_all(b"* OK DeskSignal fake IMAP ready\r\n");
    let mut authed = false;
    loop {
        let mut line = String::new();
        if reader
            .read_line(&mut line)
            .ok()
            .filter(|n| *n > 0)
            .is_none()
        {
            break;
        }
        let mailbox = shared.lock().unwrap().clone();
        let line = line.trim_end();
        let mut parts = line.splitn(2, ' ');
        let tag = parts.next().unwrap_or("");
        let rest = parts.next().unwrap_or("");
        let upper = rest.to_ascii_uppercase();
        if upper.starts_with("AUTHENTICATE XOAUTH2 ") {
            let payload = rest.split_whitespace().nth(2).unwrap_or("");
            if xoauth_ok(payload, &mailbox) {
                authed = true;
                let _ = write!(writer, "{tag} OK authenticated\r\n");
            } else {
                let challenge = base64::engine::general_purpose::STANDARD.encode(
                    br#"{"status":"401","schemes":"bearer","scope":"https://mail.google.com/"}"#,
                );
                let _ = write!(writer, "+ {challenge}\r\n");
                let mut ignored = String::new();
                let _ = reader.read_line(&mut ignored);
                let _ = write!(writer, "{tag} NO SASL authentication failed\r\n");
            }
        } else if upper.starts_with("LOGIN ") {
            if login_ok(rest, &mailbox) {
                authed = true;
                let _ = write!(writer, "{tag} OK logged in\r\n");
            } else {
                let _ = write!(writer, "{tag} NO login failed\r\n");
            }
        } else if upper.starts_with("SELECT ") {
            if !authed {
                let _ = write!(writer, "{tag} NO not authenticated\r\n");
            } else {
                let _ = write!(
                    writer,
                    "* {} EXISTS\r\n* OK [UIDVALIDITY {}] stable\r\n{tag} OK selected\r\n",
                    mailbox.messages.len(),
                    validity.load(Ordering::SeqCst)
                );
            }
        } else if upper.starts_with("UID SEARCH") {
            let ids = mailbox
                .messages
                .iter()
                .map(|message| message.uid.to_string())
                .collect::<Vec<_>>()
                .join(" ");
            let _ = write!(writer, "* SEARCH {ids}\r\n{tag} OK search\r\n");
        } else if upper.starts_with("UID FETCH ") {
            let gate = barrier.lock().unwrap().take();
            if let Some(gate) = gate {
                gate.wait();
                gate.wait();
            }
            let uid = rest
                .split_whitespace()
                .nth(2)
                .and_then(|value| value.parse::<u32>().ok())
                .unwrap_or(0);
            if let Some(message) = mailbox.messages.iter().find(|message| message.uid == uid) {
                let raw = message.raw.as_bytes();
                let _ = write!(
                    writer,
                    "* 1 FETCH (UID {uid} INTERNALDATE \"23-Dec-2026 00:00:00 +0000\" BODY[] {{{}}}\r\n",
                    raw.len()
                );
                let _ = writer.write_all(raw);
                let _ = write!(writer, ")\r\n{tag} OK fetch\r\n");
            } else {
                let _ = write!(writer, "{tag} NO missing\r\n");
            }
        } else if upper.starts_with("LOGOUT") {
            let _ = write!(writer, "* BYE\r\n{tag} OK logout\r\n");
            break;
        } else if upper.starts_with("CAPABILITY") {
            let _ = write!(
                writer,
                "* CAPABILITY IMAP4rev1 AUTH=XOAUTH2\r\n{tag} OK capability\r\n"
            );
        } else {
            let _ = write!(writer, "{tag} BAD unknown\r\n");
        }
    }
}

fn xoauth_ok(payload: &str, mailbox: &FakeMailbox) -> bool {
    let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(payload) else {
        return false;
    };
    let text = String::from_utf8_lossy(&decoded);
    text.contains(&format!("user={}", mailbox.user))
        && text.contains(&format!("auth=Bearer {}", mailbox.access_token))
}

fn login_ok(rest: &str, mailbox: &FakeMailbox) -> bool {
    let Some(password) = mailbox.password.as_deref() else {
        return false;
    };
    rest.contains(&mailbox.user) && rest.contains(password)
}

pub struct FakeTokenServer {
    pub url: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl FakeTokenServer {
    pub fn start(access_token: &str, refresh_token: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake token");
        listener.set_nonblocking(true).ok();
        let port = listener.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let access = access_token.to_string();
        let refresh = refresh_token.to_string();
        let thread = thread::spawn(move || {
            while !stop_flag.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream.set_nonblocking(false).unwrap();
                        let mut reader = BufReader::new(&stream);
                        let mut size = 0usize;
                        loop {
                            let mut line = String::new();
                            if reader.read_line(&mut line).unwrap_or(0) == 0
                                || line.trim().is_empty()
                            {
                                break;
                            }
                            if let Some(length) =
                                line.to_ascii_lowercase().strip_prefix("content-length:")
                            {
                                size = length.trim().parse().unwrap();
                            }
                        }
                        let mut bytes = vec![0; size];
                        reader.read_exact(&mut bytes).unwrap();
                        let request = String::from_utf8_lossy(&bytes);
                        let body = if request.contains("grant_type=refresh_token")
                            || request.contains("grant_type=authorization_code")
                        {
                            format!(
                                "{{\"access_token\":\"{access}\",\"refresh_token\":\"{refresh}\",\"expires_in\":3600,\"token_type\":\"Bearer\"}}"
                            )
                        } else {
                            "{\"error\":\"unsupported_grant_type\"}".into()
                        };
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(response.as_bytes());
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(std::time::Duration::from_millis(15));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            url: format!("http://127.0.0.1:{port}/token"),
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for FakeTokenServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
