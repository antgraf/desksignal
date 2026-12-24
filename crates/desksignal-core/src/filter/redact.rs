/// Strip OTPs and secrets from text before it is sent to a classifier.
/// Callers must not log the input or the output.

const REDACTED: &str = "[redacted]";

pub fn redact_for_classifier(subject: &str, body: &str) -> String {
    let combined = if subject.is_empty() {
        body.to_string()
    } else if body.is_empty() {
        subject.to_string()
    } else {
        format!("{subject}\n{body}")
    };
    redact_text(&combined)
}

pub fn redact_text(text: &str) -> String {
    let mut current = redact_google_codes(text);
    current = redact_labeled_codes(&current);
    current = redact_secret_assignments(&current);
    current = redact_bearer_tokens(&current);
    current = redact_long_tokens(&current);
    if let Some(code) = crate::mail::extract_otp("", text) {
        current = replace_standalone(&current, &code);
        current = replace_digit_code(&current, &code);
    }
    current
}

fn redact_google_codes(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if i + 8 <= text.len()
            && lower.as_bytes()[i] == b'g'
            && bytes[i + 1] == b'-'
            && bytes[i + 2..i + 8].iter().all(|b| b.is_ascii_digit())
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
            && (i + 8 == text.len() || !bytes[i + 8].is_ascii_alphanumeric())
        {
            out.push_str("G-");
            out.push_str(REDACTED);
            i += 8;
            continue;
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn redact_labeled_codes(text: &str) -> String {
    const LABELS: &[&str] = &[
        "verification code",
        "one-time code",
        "one time code",
        "one-time password",
        "security code",
        "login code",
        "passcode",
        "2fa code",
        "your 2fa",
        "2fa is",
        "2fa:",
        "two-factor",
        "pin code",
        "pin is",
        "pin:",
        "otp",
        "code is",
        "code:",
        "your code",
        "your pin",
    ];
    // Short labels need a word boundary so "shipping" is not treated as a PIN.
    const WORD_LABELS: &[&str] = &["2fa", "pin", "code"];
    let mut current = text.to_string();
    for label in LABELS.iter().chain(WORD_LABELS.iter()) {
        let bounded = WORD_LABELS.contains(label);
        let mut seen = 0;
        loop {
            let Some(label_at) = nth_label(&current, label, bounded, seen) else {
                break;
            };
            let at = label_at + label.len();
            current = redact_code_nearby(&current, at);
            current = redact_code_before(&current, label_at);
            seen += 1;
        }
    }
    current
}

fn nth_label(text: &str, label: &str, bounded: bool, n: usize) -> Option<usize> {
    let haystack = text.to_ascii_lowercase();
    let mut from = 0;
    let mut seen = 0;
    while from <= haystack.len() {
        let start = haystack.ceil_char_boundary(from.min(haystack.len()));
        if start >= haystack.len() {
            return None;
        }
        let Some(rel) = haystack[start..].find(label) else {
            return None;
        };
        let at = start + rel;
        let end = at + label.len();
        from = end;
        if bounded && !word_bounded(&haystack, at, end) {
            continue;
        }
        if seen == n {
            return Some(at);
        }
        seen += 1;
    }
    None
}

fn word_bounded(text: &str, start: usize, end: usize) -> bool {
    let before_ok = start == 0
        || !text[..start]
            .chars()
            .next_back()
            .is_some_and(|ch| ch.is_ascii_alphanumeric());
    let after_ok = end >= text.len()
        || !text[end..]
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_alphanumeric());
    before_ok && after_ok
}

fn is_code_char(ch: char) -> bool {
    ch.is_ascii_digit() || ch == '-' || ch == ' '
}

fn collect_code(text: &str) -> Option<(usize, usize)> {
    let mut start = None;
    let mut digits = 0;
    let mut end = 0;
    for (offset, ch) in text.char_indices() {
        if ch.is_ascii_digit() {
            if start.is_none() {
                start = Some(offset);
            }
            digits += 1;
            end = offset + ch.len_utf8();
            if digits > 8 {
                return None;
            }
        } else if start.is_none() {
            if ch.is_ascii_alphabetic() {
                return None;
            }
        } else if is_code_char(ch) {
            end = offset + ch.len_utf8();
        } else {
            break;
        }
    }
    if (4..=8).contains(&digits) {
        start.map(|at| (at, end))
    } else {
        None
    }
}

fn char_window(text: &str, start: usize, end: usize) -> (usize, &str) {
    let start = text.floor_char_boundary(start.min(text.len()));
    let end = text.ceil_char_boundary(end.min(text.len())).max(start);
    (start, &text[start..end])
}

fn redact_code_nearby(text: &str, start: usize) -> String {
    if start >= text.len() {
        return text.to_string();
    }
    let (start, window) = char_window(text, start, start.saturating_add(48));
    if let Some((rel_at, rel_end)) = collect_code(window) {
        replace_range(text, start + rel_at, start + rel_end)
    } else {
        text.to_string()
    }
}

fn redact_code_before(text: &str, end: usize) -> String {
    let end = text.floor_char_boundary(end.min(text.len()));
    let (start, window) = char_window(text, end.saturating_sub(48), end);
    if let Some((rel_at, rel_end)) = collect_code_from_end(window) {
        replace_range(text, start + rel_at, start + rel_end)
    } else {
        text.to_string()
    }
}

fn collect_code_from_end(window: &str) -> Option<(usize, usize)> {
    let mut digits = 0;
    let mut start = window.len();
    let mut end = window.len();
    let mut seen = false;
    for (offset, ch) in window.char_indices().rev() {
        if ch.is_ascii_digit() {
            digits += 1;
            start = offset;
            if !seen {
                end = offset + ch.len_utf8();
                seen = true;
            }
            if digits > 8 {
                return None;
            }
        } else if !seen {
            if ch.is_whitespace() || ch == ':' || ch == '-' {
                continue;
            }
            return None;
        } else if ch == '-' || ch == ' ' {
            start = offset;
        } else {
            break;
        }
    }
    if (4..=8).contains(&digits) {
        Some((start, end))
    } else {
        None
    }
}

fn redact_secret_assignments(text: &str) -> String {
    const KEYS: &[&str] = &[
        "password",
        "passwd",
        "secret",
        "api key",
        "api_key",
        "apikey",
        "token",
        "authorization",
    ];
    let mut current = text.to_string();
    for key in KEYS {
        let mut from = 0;
        loop {
            let lower = current.to_ascii_lowercase();
            let start = lower.ceil_char_boundary(from.min(lower.len()));
            if start >= lower.len() {
                break;
            }
            let Some(rel) = lower[start..].find(key) else {
                break;
            };
            let at = start + rel;
            let after = at + key.len();
            let rest = &current[after..];
            let skip = rest
                .chars()
                .take_while(|ch| ch.is_whitespace() || *ch == ':' || *ch == '=' || *ch == '"')
                .map(char::len_utf8)
                .sum::<usize>();
            let mut value_at = after + skip;
            if value_at >= current.len() {
                break;
            }
            // Authorization: Bearer <token> should drop the scheme and the secret.
            // A tab or newline between the scheme and the token is still a separator.
            let scheme = current[value_at..].to_ascii_lowercase();
            if scheme.starts_with("bearer") {
                let after_scheme = value_at + 6;
                let gap = current[after_scheme..]
                    .chars()
                    .take_while(|ch| ch.is_whitespace())
                    .map(char::len_utf8)
                    .sum::<usize>();
                if gap > 0 {
                    value_at = after_scheme + gap;
                }
            }
            let value_len = current[value_at..]
                .chars()
                .take_while(|ch| !ch.is_whitespace() && *ch != '"' && *ch != '\'')
                .map(char::len_utf8)
                .sum::<usize>();
            from = after;
            if value_len == 0 || current[value_at..].starts_with(REDACTED) {
                continue;
            }
            current = replace_range(&current, value_at, value_at + value_len);
        }
    }
    current
}

fn redact_bearer_tokens(text: &str) -> String {
    let mut current = text.to_string();
    let mut from = 0;
    loop {
        let lower = current.to_ascii_lowercase();
        let start = lower.ceil_char_boundary(from.min(lower.len()));
        if start >= lower.len() {
            break;
        }
        let Some(rel) = lower[start..].find("bearer") else {
            break;
        };
        let after_scheme = start + rel + 6;
        let gap = current
            .get(after_scheme..)
            .unwrap_or("")
            .chars()
            .take_while(|ch| ch.is_whitespace())
            .map(char::len_utf8)
            .sum::<usize>();
        from = after_scheme;
        if gap == 0 {
            continue;
        }
        let value_at = after_scheme + gap;
        let value_len = current[value_at..]
            .chars()
            .take_while(|ch| !ch.is_whitespace())
            .map(char::len_utf8)
            .sum::<usize>();
        from = value_at;
        if value_len == 0 || current[value_at..].starts_with(REDACTED) {
            continue;
        }
        current = replace_range(&current, value_at, value_at + value_len);
    }
    current
}

fn redact_long_tokens(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut token = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.' {
            token.push(ch);
        } else {
            flush_token(&mut out, &mut token);
            out.push(ch);
        }
    }
    flush_token(&mut out, &mut token);
    out
}

fn flush_token(out: &mut String, token: &mut String) {
    if token == REDACTED {
        out.push_str(token);
    } else if token.len() >= 24 && token.chars().any(|ch| ch.is_ascii_digit()) {
        out.push_str(REDACTED);
    } else {
        out.push_str(token);
    }
    token.clear();
}

fn replace_digit_code(text: &str, digits: &str) -> String {
    if digits.is_empty() {
        return text.to_string();
    }
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut spans = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].1.is_ascii_digit()
            && (i == 0 || !chars[i - 1].1.is_ascii_alphanumeric())
        {
            let mut collected = String::new();
            let mut j = i;
            while j < chars.len() {
                let ch = chars[j].1;
                if ch.is_ascii_digit() {
                    collected.push(ch);
                    j += 1;
                } else if (ch == '-' || ch == ' ')
                    && !collected.is_empty()
                    && j + 1 < chars.len()
                    && chars[j + 1].1.is_ascii_digit()
                {
                    j += 1;
                } else {
                    break;
                }
            }
            let end_ok = j >= chars.len() || !chars[j].1.is_ascii_alphanumeric();
            if collected == digits && end_ok {
                let start = chars[i].0;
                let end = if j < chars.len() {
                    chars[j].0
                } else {
                    text.len()
                };
                spans.push((start, end));
            }
            i = j.max(i + 1);
        } else {
            i += 1;
        }
    }
    let mut out = text.to_string();
    for (start, end) in spans.into_iter().rev() {
        out = replace_range(&out, start, end);
    }
    out
}

fn replace_standalone(text: &str, needle: &str) -> String {
    if needle.is_empty() {
        return text.to_string();
    }
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(needle) {
        let before_ok = at == 0
            || !rest[..at]
                .chars()
                .next_back()
                .is_some_and(|ch| ch.is_ascii_alphanumeric());
        let after = at + needle.len();
        let after_ok = after >= rest.len()
            || !rest[after..]
                .chars()
                .next()
                .is_some_and(|ch| ch.is_ascii_alphanumeric());
        out.push_str(&rest[..at]);
        if before_ok && after_ok {
            out.push_str(REDACTED);
        } else {
            out.push_str(needle);
        }
        rest = &rest[after..];
    }
    out.push_str(rest);
    out
}

fn replace_range(text: &str, start: usize, end: usize) -> String {
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..start]);
    out.push_str(REDACTED);
    out.push_str(&text[end..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn strips_a_labeled_verification_code() {
        let redacted = redact_for_classifier("Your code", "Your verification code is 482193.");
        assert!(!redacted.contains("482193"));
        assert!(redacted.contains(REDACTED));
    }

    #[test]
    fn strips_a_google_g_code() {
        let redacted = redact_for_classifier("G-551902 is your Google verification code", "");
        assert!(!redacted.contains("551902"));
    }

    #[test]
    fn strips_a_password_assignment() {
        let redacted = redact_for_classifier("", "password: hunter2-secret");
        assert!(!redacted.to_ascii_lowercase().contains("hunter2-secret"));
    }

    #[test]
    fn strips_authorization_bearer_without_hanging() {
        let started = Instant::now();
        let redacted = redact_text("Authorization: Bearer abcdef.ghijk.lmno");
        assert!(started.elapsed() < Duration::from_secs(1));
        assert!(!redacted.contains("abcdef.ghijk.lmno"));
        let started = Instant::now();
        let redacted = redact_text("Bearer abcdef.ghijk.lmno");
        assert!(started.elapsed() < Duration::from_secs(1));
        assert!(!redacted.contains("abcdef.ghijk.lmno"));
    }

    #[test]
    fn strips_a_hyphenated_pin() {
        let redacted = redact_text("Your PIN code is 12-3456");
        assert!(!redacted.contains("12-3456"));
        assert!(!redacted.contains("123456"));
        let spaced = redact_text("Your verification code is 482 193");
        assert!(!spaced.contains("482 193"));
        assert!(!spaced.contains("482193"));
        let pin = redact_text("Your PIN\nUse 482193 to continue");
        assert!(!pin.contains("482193"));
        let two_fa = redact_text("Your 2FA is 482193");
        assert!(!two_fa.contains("482193"));
        assert!(!redact_text("PIN is 482193").contains("482193"));
        assert!(!redact_text("2FA: 482193").contains("482193"));
        let body = format!("verification code{}é", "x".repeat(47));
        let redacted = redact_text(&body);
        assert!(redacted.contains('é'));
        let tab = redact_text("Authorization: Bearer\tabcdef.ghijk.lmno");
        assert!(!tab.contains("abcdef.ghijk.lmno"));
        assert!(!redact_text("PIN 482193").contains("482193"));
        assert!(!redact_text("2FA 482193").contains("482193"));
        let shifted = redact_text("12 34 56 78 otpé leftover");
        assert!(!shifted.contains("12 34 56 78"));
        assert!(shifted.contains('é'));
        assert!(!redact_text("code 482193").contains("482193"));
        assert!(!redact_text("Google code 482193").contains("482193"));
        assert!(!redact_text("482193 is the code").contains("482193"));
        assert!(redact_text("barcode 482193").contains("482193"));
    }

    #[test]
    fn keeps_ordinary_text() {
        let redacted = redact_for_classifier("Weekend sale", "Save on shoes this weekend.");
        assert!(redacted.contains("Weekend sale"));
        assert!(redacted.contains("shoes"));
    }
}
