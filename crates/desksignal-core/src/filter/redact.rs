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
    let mut text = redact_google_codes(&combined);
    text = redact_labeled_codes(&text);
    text = redact_secret_assignments(&text);
    text = redact_bearer_tokens(&text);
    text = redact_long_tokens(&text);
    if let Some(code) = crate::mail::extract_otp(subject, body) {
        text = replace_standalone(&text, &code);
    }
    text
}

fn redact_google_codes(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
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
        out.push(text[i..].chars().next().unwrap());
        i += text[i..].chars().next().unwrap().len_utf8();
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
        "otp",
        "code is",
        "code:",
        "your code",
    ];
    let mut current = text.to_string();
    let lower = current.to_ascii_lowercase();
    for label in LABELS {
        let mut from = 0;
        let haystack = current.to_ascii_lowercase();
        while let Some(rel) = haystack[from..].find(label) {
            let at = from + rel + label.len();
            current = redact_digits_nearby(&current, at);
            let before_end = from + rel;
            current = redact_digits_before(&current, before_end);
            from = at.min(current.len());
            if from >= current.len() {
                break;
            }
        }
        let _ = lower;
    }
    current
}

fn redact_digits_nearby(text: &str, start: usize) -> String {
    if start >= text.len() {
        return text.to_string();
    }
    let window_end = (start + 40).min(text.len());
    let window = &text[start..window_end];
    let mut digits = String::new();
    let mut digit_at = None;
    for (offset, ch) in window.char_indices() {
        if ch.is_ascii_digit() {
            if digit_at.is_none() {
                digit_at = Some(start + offset);
            }
            digits.push(ch);
            if digits.len() > 8 {
                return text.to_string();
            }
        } else if digits.is_empty() {
            continue;
        } else {
            break;
        }
    }
    if (4..=8).contains(&digits.len()) {
        if let Some(at) = digit_at {
            return replace_range(text, at, at + digits.len());
        }
    }
    text.to_string()
}

fn redact_digits_before(text: &str, end: usize) -> String {
    let start = end.saturating_sub(48);
    let window = &text[start..end];
    let mut last = None;
    let mut current = String::new();
    let mut current_at = 0;
    for (offset, ch) in window.char_indices() {
        if ch.is_ascii_digit() {
            if current.is_empty() {
                current_at = start + offset;
            }
            current.push(ch);
        } else {
            if (4..=8).contains(&current.len()) {
                last = Some((current_at, current.len()));
            }
            current.clear();
        }
    }
    if (4..=8).contains(&current.len()) {
        last = Some((current_at, current.len()));
    }
    if let Some((at, len)) = last {
        replace_range(text, at, at + len)
    } else {
        text.to_string()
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
        loop {
            let lower = current.to_ascii_lowercase();
            let Some(at) = lower.find(key) else {
                break;
            };
            let after = at + key.len();
            let rest = &current[after..];
            let skip = rest
                .chars()
                .take_while(|ch| ch.is_whitespace() || *ch == ':' || *ch == '=' || *ch == '"')
                .map(char::len_utf8)
                .sum::<usize>();
            let value_at = after + skip;
            if value_at >= current.len() {
                break;
            }
            let value_len = current[value_at..]
                .chars()
                .take_while(|ch| !ch.is_whitespace() && *ch != '"' && *ch != '\'')
                .map(char::len_utf8)
                .sum::<usize>();
            if value_len < 4 {
                // Avoid infinite loops on short leftovers.
                let next = after.max(at + 1);
                if next >= current.len() {
                    break;
                }
                // Search again after this key occurrence by temporarily masking it.
                current.replace_range(at..after, &"*".repeat(key.len()));
                continue;
            }
            current = replace_range(&current, value_at, value_at + value_len);
            current.replace_range(at..after, &"*".repeat(key.len()));
        }
        current = current.replace(&"*".repeat(key.len()), key);
    }
    current
}

fn redact_bearer_tokens(text: &str) -> String {
    let mut current = text.to_string();
    loop {
        let lower = current.to_ascii_lowercase();
        let Some(at) = lower.find("bearer ") else {
            break;
        };
        let value_at = at + 7;
        let value_len = current[value_at..]
            .chars()
            .take_while(|ch| !ch.is_whitespace())
            .map(char::len_utf8)
            .sum::<usize>();
        if value_len == 0 {
            break;
        }
        current = replace_range(&current, value_at, value_at + value_len);
    }
    current
}

fn redact_long_tokens(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut token = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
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
    if token.len() >= 24 && token.chars().any(|ch| ch.is_ascii_digit()) {
        out.push_str(REDACTED);
    } else {
        out.push_str(token);
    }
    token.clear();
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
    fn keeps_ordinary_text() {
        let redacted = redact_for_classifier("Weekend sale", "Save on shoes this weekend.");
        assert!(redacted.contains("Weekend sale"));
        assert!(redacted.contains("shoes"));
    }
}
