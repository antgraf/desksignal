pub struct ParsedMail {
    pub from: String,
    pub subject: String,
    pub text: String,
}

/// Parse headers and a text body. Callers must not log `text`.
pub fn parse_rfc822(raw: &[u8]) -> ParsedMail {
    let raw = String::from_utf8_lossy(raw);
    let (header_text, body) = split_header_body(&raw);
    let headers = parse_headers(header_text);
    let from = headers
        .iter()
        .find(|(name, _)| name == "from")
        .map(|(_, value)| decode_encoded_words(value))
        .unwrap_or_default();
    let subject = headers
        .iter()
        .find(|(name, _)| name == "subject")
        .map(|(_, value)| decode_encoded_words(value))
        .unwrap_or_default();
    let content_type = headers
        .iter()
        .find(|(name, _)| name == "content-type")
        .map(|(_, value)| value.clone())
        .unwrap_or_else(|| "text/plain".into());
    let transfer = headers
        .iter()
        .find(|(name, _)| name == "content-transfer-encoding")
        .map(|(_, value)| value.to_ascii_lowercase())
        .unwrap_or_default();
    let text = extract_text(&content_type, &transfer, body);
    ParsedMail {
        from,
        subject,
        text,
    }
}

pub fn snippet(text: &str) -> String {
    let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(140).collect()
}

pub fn sender_address(from: &str) -> String {
    if let Some(start) = from.rfind('<') {
        if let Some(end) = from[start + 1..].find('>') {
            return from[start + 1..start + 1 + end].trim().to_ascii_lowercase();
        }
    }
    from.trim().to_ascii_lowercase()
}

fn split_header_body(raw: &str) -> (&str, &str) {
    if let Some(at) = raw.find("\r\n\r\n") {
        (&raw[..at], &raw[at + 4..])
    } else if let Some(at) = raw.find("\n\n") {
        (&raw[..at], &raw[at + 2..])
    } else {
        (raw, "")
    }
}

fn parse_headers(header_text: &str) -> Vec<(String, String)> {
    let mut headers = Vec::new();
    let mut current: Option<(String, String)> = None;
    for line in header_text.lines() {
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some((_, value)) = current.as_mut() {
                value.push(' ');
                value.push_str(line.trim());
            }
            continue;
        }
        if let Some(header) = current.take() {
            headers.push(header);
        }
        if let Some((name, value)) = line.split_once(':') {
            current = Some((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }
    if let Some(header) = current {
        headers.push(header);
    }
    headers
}

fn extract_text(content_type: &str, transfer: &str, body: &str) -> String {
    let media_type = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if media_type.starts_with("multipart/") {
        if let Some(boundary) = boundary_of(content_type) {
            if let Some(plain) = multipart_part(body, &boundary, "text/plain") {
                return plain;
            }
            if let Some(html) = multipart_part(body, &boundary, "text/html") {
                return html;
            }
        }
    }
    let decoded = decode_body(transfer, body);
    if media_type == "text/html" {
        strip_tags(&decoded)
    } else {
        decoded
    }
}

fn boundary_of(content_type: &str) -> Option<String> {
    // Parameter names are case-insensitive, boundary strings are case-sensitive.
    let value = content_type.split(';').skip(1).find_map(|param| {
        let (name, value) = param.split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case("boundary")
            .then(|| value.trim().trim_matches('"'))
    })?;
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

fn multipart_part(body: &str, boundary: &str, want: &str) -> Option<String> {
    let marker = format!("--{boundary}");
    for part in body.split(&marker).skip(1) {
        if part.starts_with("--") {
            break;
        }
        let (headers, content) = split_header_body(part);
        let headers = parse_headers(headers);
        let content_type = headers
            .iter()
            .find(|(name, _)| name == "content-type")
            .map(|(_, value)| value.to_ascii_lowercase())
            .unwrap_or_default();
        if content_type.contains(want)
            || (want == "text/plain" && content_type.is_empty() && !content.trim().is_empty())
        {
            let transfer = headers
                .iter()
                .find(|(name, _)| name == "content-transfer-encoding")
                .map(|(_, value)| value.to_ascii_lowercase())
                .unwrap_or_default();
            let decoded = decode_body(&transfer, content.trim());
            if content_type.contains("text/html") {
                return Some(strip_tags(&decoded));
            }
            if !decoded.trim().is_empty() {
                return Some(decoded);
            }
        }
    }
    None
}

fn decode_body(transfer: &str, body: &str) -> String {
    if transfer.contains("base64") {
        let compact: String = body.chars().filter(|ch| !ch.is_whitespace()).collect();
        if let Ok(bytes) = base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            compact.as_bytes(),
        ) {
            return String::from_utf8_lossy(&bytes).into_owned();
        }
    }
    if transfer.contains("quoted-printable") {
        return decode_quoted_printable(body);
    }
    body.to_string()
}

fn decode_quoted_printable(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'=' {
            if i + 1 < bytes.len() && (bytes[i + 1] == b'\n' || bytes[i + 1] == b'\r') {
                i += 1;
                if i < bytes.len() && bytes[i] == b'\r' {
                    i += 1;
                }
                if i < bytes.len() && bytes[i] == b'\n' {
                    i += 1;
                }
                continue;
            }
            if i + 2 < bytes.len() {
                let pair = &bytes[i + 1..i + 3];
                if let Some(byte) = std::str::from_utf8(pair)
                    .ok()
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok())
                {
                    out.push(byte);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn decode_encoded_words(value: &str) -> String {
    // Keep unread encoded words as-is rather than dropping the header.
    value.replace('\n', " ").trim().to_string()
}

fn strip_tags(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_from_subject_and_plain_body() {
        let raw = b"From: Bank <otp@bank.example>\r\nSubject: Your verification code is 441122\r\n\r\nUse 441122 to sign in.\r\n";
        let parsed = parse_rfc822(raw);
        assert_eq!(parsed.from, "Bank <otp@bank.example>");
        assert!(parsed.subject.contains("441122"));
        assert!(parsed.text.contains("441122"));
        assert_eq!(sender_address(&parsed.from), "otp@bank.example");
    }

    #[test]
    fn preserves_boundary_case_and_decodes_only_the_plain_part() {
        let raw = b"Content-Type: Multipart/Alternative; Boundary = \"AbC\"\r\n\r\n--AbC\r\nContent-Type: text/plain\r\nContent-Transfer-Encoding: base64\r\n\r\nSGVsbG8=\r\n--AbC--\r\n";
        assert_eq!(parse_rfc822(raw).text, "Hello");
    }

    #[test]
    fn malformed_quoted_printable_preserves_multibyte_text() {
        assert_eq!(
            decode_quoted_printable("=A\u{20ac}=20end"),
            "=A\u{20ac} end"
        );
    }

    #[test]
    fn reads_a_multipart_plain_part() {
        let raw = b"From: a@b.c\r\nSubject: Hi\r\nContent-Type: multipart/alternative; boundary=xyz\r\n\r\n--xyz\r\nContent-Type: text/plain\r\n\r\nYour OTP is 556677\r\n--xyz\r\nContent-Type: text/html\r\n\r\n<p>ignore</p>\r\n--xyz--\r\n";
        let parsed = parse_rfc822(raw);
        assert!(parsed.text.contains("556677"));
    }
}
