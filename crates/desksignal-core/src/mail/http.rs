//! Minimal HTTP/1.1 client for the Google token endpoint and the local OAuth loopback.
//! It avoids crates that need a newer Cargo than this project currently builds with.

use std::io::{Read, Write};
use std::net::TcpStream;

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};

use crate::error::{Error, Result};
use crate::mail::imap::ensure_crypto;

pub fn post_form(url: &str, fields: &[(&str, &str)]) -> Result<String> {
    let body = fields
        .iter()
        .map(|(key, value)| format!("{}={}", form_encode(key), form_encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    request(
        "POST",
        url,
        Some(("application/x-www-form-urlencoded", body.as_bytes())),
    )
}

#[cfg(test)]
pub fn get(url: &str) -> Result<String> {
    request("GET", url, None)
}

fn request(method: &str, url: &str, body: Option<(&str, &[u8])>) -> Result<String> {
    let parsed = parse_url(url)?;
    let tcp = TcpStream::connect((parsed.host.as_str(), parsed.port))
        .map_err(|_| Error::msg("Could not reach the sign-in server."))?;
    tcp.set_read_timeout(Some(std::time::Duration::from_secs(20))).ok();
    tcp.set_write_timeout(Some(std::time::Duration::from_secs(20))).ok();

    let mut payload = format!(
        "{method} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n",
        parsed.path, parsed.host
    );
    if let Some((content_type, bytes)) = body {
        payload.push_str(&format!(
            "Content-Type: {content_type}\r\nContent-Length: {}\r\n",
            bytes.len()
        ));
    }
    payload.push_str("\r\n");

    let mut response = Vec::new();
    if parsed.tls {
        ensure_crypto();
        let mut roots = RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let config = ClientConfig::builder_with_provider(std::sync::Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .expect("tls versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
        let name = ServerName::try_from(parsed.host.clone())
            .map_err(|_| Error::msg("The sign-in server name is not valid."))?;
        let conn = ClientConnection::new(std::sync::Arc::new(config), name)
            .map_err(|_| Error::msg("Could not start a secure sign-in connection."))?;
        let mut stream = StreamOwned::new(conn, tcp);
        stream
            .write_all(payload.as_bytes())
            .map_err(|_| Error::msg("Could not send the sign-in request."))?;
        if let Some((_, bytes)) = body {
            stream
                .write_all(bytes)
                .map_err(|_| Error::msg("Could not send the sign-in request."))?;
        }
        stream
            .read_to_end(&mut response)
            .map_err(|_| Error::msg("Could not read the sign-in reply."))?;
    } else {
        let mut stream = tcp;
        stream
            .write_all(payload.as_bytes())
            .map_err(|_| Error::msg("Could not send the sign-in request."))?;
        if let Some((_, bytes)) = body {
            stream
                .write_all(bytes)
                .map_err(|_| Error::msg("Could not send the sign-in request."))?;
        }
        stream
            .read_to_end(&mut response)
            .map_err(|_| Error::msg("Could not read the sign-in reply."))?;
    }

    let text = String::from_utf8_lossy(&response);
    let (_, body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| Error::msg("The sign-in server returned an unreadable reply."))?;
    Ok(body.to_string())
}

struct ParsedUrl {
    tls: bool,
    host: String,
    port: u16,
    path: String,
}

fn parse_url(url: &str) -> Result<ParsedUrl> {
    let (tls, rest) = if let Some(rest) = url.strip_prefix("https://") {
        (true, rest)
    } else if let Some(rest) = url.strip_prefix("http://") {
        (false, rest)
    } else {
        return Err(Error::msg("The sign-in URL is not valid."));
    };
    let (hostport, path) = rest.split_once('/').unwrap_or((rest, ""));
    let path = format!("/{path}");
    let (host, port) = if let Some((host, port)) = hostport.split_once(':') {
        (
            host.to_string(),
            port.parse()
                .map_err(|_| Error::msg("The sign-in URL is not valid."))?,
        )
    } else {
        (hostport.to_string(), if tls { 443 } else { 80 })
    };
    if host.is_empty() {
        return Err(Error::msg("The sign-in URL is not valid."));
    }
    Ok(ParsedUrl {
        tls,
        host,
        port,
        path,
    })
}

fn form_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}
