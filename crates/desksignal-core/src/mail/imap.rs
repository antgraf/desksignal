//! A small IMAP client: greeting, AUTHENTICATE/LOGIN, SELECT, UID SEARCH, UID FETCH.
//! Literal bodies are parsed here and never written to logs.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};

use crate::error::{Error, Result};
use crate::mail::connector::MailAuth;
use crate::mail::xoauth2::xoauth2_response;

const TIMEOUT: Duration = Duration::from_secs(20);

enum Stream {
    Plain(TcpStream),
    Tls(StreamOwned<ClientConnection, TcpStream>),
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.read(buf),
            Self::Tls(stream) => stream.read(buf),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.write(buf),
            Self::Tls(stream) => stream.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(stream) => stream.flush(),
            Self::Tls(stream) => stream.flush(),
        }
    }
}

pub struct ImapClient {
    reader: BufReader<Stream>,
    tag: u32,
}

impl ImapClient {
    pub fn connect(host: &str, port: u16, tls: bool) -> Result<Self> {
        let tcp = TcpStream::connect((host, port))
            .map_err(|_| Error::msg("Could not reach the mail server."))?;
        tcp.set_read_timeout(Some(TIMEOUT)).ok();
        tcp.set_write_timeout(Some(TIMEOUT)).ok();
        let stream = if tls {
            Stream::Tls(tls_stream(host, tcp)?)
        } else {
            Stream::Plain(tcp)
        };
        let mut client = Self {
            reader: BufReader::new(stream),
            tag: 0,
        };
        let greeting = client.read_response()?;
        let greeting = String::from_utf8_lossy(&greeting);
        if !greeting.starts_with("* OK") && !greeting.starts_with("* PREAUTH") {
            return Err(Error::msg("The mail server did not greet the client."));
        }
        Ok(client)
    }

    pub fn authenticate(&mut self, auth: &MailAuth) -> Result<()> {
        match auth {
            MailAuth::Xoauth2 { user, access_token } => {
                let payload = xoauth2_response(user, access_token);
                self.command(&format!("AUTHENTICATE XOAUTH2 {payload}"))?;
            }
            MailAuth::Password { user, password } => {
                self.command(&format!(
                    "LOGIN {} {}",
                    imap_quote(user),
                    imap_quote(password)
                ))?;
            }
        }
        Ok(())
    }

    pub fn select_inbox(&mut self) -> Result<u32> {
        self.command("SELECT INBOX")?
            .iter()
            .find_map(|line| {
                let upper = String::from_utf8_lossy(line).to_ascii_uppercase();
                let value = upper.strip_prefix("* OK [UIDVALIDITY ")?.split_once(']')?.0;
                value.parse::<u32>().ok().filter(|id| *id != 0)
            })
            .ok_or_else(|| Error::msg("The mail server did not identify the inbox generation."))
    }

    pub fn uid_search_after(&mut self, after: u32) -> Result<Vec<u32>> {
        let Some(first) = after.checked_add(1) else {
            return Ok(Vec::new());
        };
        let lines = self.command(&format!("UID SEARCH UID {first}:*"))?;
        let mut uids = Vec::new();
        for line in lines {
            let text = String::from_utf8_lossy(&line);
            if let Some(rest) = text.strip_prefix("* SEARCH") {
                for part in rest.split_whitespace() {
                    if let Ok(uid) = part.parse::<u32>() {
                        uids.push(uid);
                    }
                }
            }
        }
        // A reversed IMAP range can also match the highest existing UID.
        uids.retain(|uid| *uid > after);
        uids.sort_unstable();
        uids.dedup();
        Ok(uids)
    }

    pub fn uid_fetch(&mut self, uid: u32) -> Result<Fetched> {
        let lines = self.command(&format!("UID FETCH {uid} (UID INTERNALDATE BODY.PEEK[])"))?;
        for line in lines {
            if let Some(fetched) = parse_fetch(&line) {
                if fetched.uid == uid {
                    return Ok(fetched);
                }
            }
        }
        Err(Error::msg(
            "The mail server returned a message DeskSignal could not read.",
        ))
    }

    pub fn logout(&mut self) {
        let _ = self.command("LOGOUT");
    }

    fn command(&mut self, command: &str) -> Result<Vec<Vec<u8>>> {
        if command.contains(['\r', '\n', '\0']) {
            return Err(Error::msg("A mail command contains invalid characters."));
        }
        self.tag += 1;
        let tag = format!("A{:03}", self.tag);
        let line = format!("{tag} {command}\r\n");
        self.reader
            .get_mut()
            .write_all(line.as_bytes())
            .map_err(|_| Error::msg("Could not send a mail command."))?;
        self.reader
            .get_mut()
            .flush()
            .map_err(|_| Error::msg("Could not send a mail command."))?;

        let mut collected = Vec::new();
        loop {
            let response = self.read_response()?;
            let text = String::from_utf8_lossy(&response);
            if text.starts_with('+') {
                // Gmail XOAUTH2 errors arrive as a continuation. SASL requires an empty reply.
                self.reader
                    .get_mut()
                    .write_all(b"\r\n")
                    .map_err(|_| Error::msg("Could not finish mail sign-in."))?;
                continue;
            }
            if text.starts_with(&format!("{tag} ")) {
                if text
                    .split_whitespace()
                    .nth(1)
                    .is_some_and(|v| v.eq_ignore_ascii_case("OK"))
                {
                    return Ok(collected);
                }
                return Err(Error::msg("The mail server refused the request."));
            }
            collected.push(response);
        }
    }

    fn read_response(&mut self) -> Result<Vec<u8>> {
        let mut buf = Vec::new();
        loop {
            let mut chunk = Vec::new();
            let read = self
                .reader
                .read_until(b'\n', &mut chunk)
                .map_err(|_| Error::msg("The mail server closed the connection."))?;
            if read == 0 {
                return Err(Error::msg("The mail server closed the connection."));
            }
            let size = literal_size(&chunk);
            buf.extend_from_slice(&chunk);
            if let Some(size) = size {
                let mut literal = vec![0u8; size];
                self.reader
                    .read_exact(&mut literal)
                    .map_err(|_| Error::msg("The mail server closed the connection."))?;
                buf.extend_from_slice(&literal);
                continue;
            }
            break;
        }
        Ok(buf)
    }
}

fn literal_size(line: &[u8]) -> Option<usize> {
    let text = std::str::from_utf8(line).ok()?;
    let trimmed = text.trim_end();
    let start = trimmed.rfind('{')?;
    let end = trimmed.rfind('}')?;
    if end + 1 != trimmed.len() || start >= end {
        return None;
    }
    trimmed[start + 1..end].parse().ok()
}

fn imap_quote(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

pub struct Fetched {
    pub uid: u32,
    pub internal_date: String,
    pub raw: Vec<u8>,
}

fn parse_fetch(bytes: &[u8]) -> Option<Fetched> {
    let text = String::from_utf8_lossy(bytes);
    if !text.contains("FETCH") {
        return None;
    }
    let uid = capture_number(&text, "UID ")?;
    let internal_date = capture_quoted(&text, "INTERNALDATE ").unwrap_or_default();
    let raw = literal_after_body(bytes)?;
    Some(Fetched {
        uid,
        internal_date,
        raw,
    })
}

fn capture_number(text: &str, label: &str) -> Option<u32> {
    let at = text.find(label)? + label.len();
    let digits: String = text[at..]
        .chars()
        .take_while(|ch| ch.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

fn capture_quoted(text: &str, label: &str) -> Option<String> {
    let at = text.find(label)? + label.len();
    let rest = text[at..].trim_start();
    let stripped = rest.strip_prefix('"')?;
    let end = stripped.find('"')?;
    Some(stripped[..end].to_string())
}

fn literal_after_body(bytes: &[u8]) -> Option<Vec<u8>> {
    let text = String::from_utf8_lossy(bytes);
    let marker = find_body_marker(&text)?;
    let after = &text[marker..];
    let brace = after.find('{')?;
    let close = after[brace..].find('}')? + brace;
    let size: usize = after[brace + 1..close].parse().ok()?;
    // Offsets in the lossy string match the original when the headers are ASCII, which IMAP is.
    let header_end = marker + close + 1;
    let mut offset = header_end;
    if bytes.get(offset) == Some(&b'\r') {
        offset += 1;
    }
    if bytes.get(offset) == Some(&b'\n') {
        offset += 1;
    }
    if offset + size > bytes.len() {
        return None;
    }
    Some(bytes[offset..offset + size].to_vec())
}

fn find_body_marker(text: &str) -> Option<usize> {
    text.find("BODY[]").or_else(|| text.find("BODY.PEEK[]"))
}

fn tls_stream(host: &str, tcp: TcpStream) -> Result<StreamOwned<ClientConnection, TcpStream>> {
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = ServerName::try_from(host.to_string())
        .map_err(|_| Error::msg("The mail server name is not valid."))?;
    let conn = ClientConnection::new(Arc::new(config), name)
        .map_err(|_| Error::msg("Could not start a secure mail connection."))?;
    Ok(StreamOwned::new(conn, tcp))
}
