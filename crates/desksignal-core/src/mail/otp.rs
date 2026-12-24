/// Pull a one-time code out of a subject and body. Returns the first confident match.
/// The source text is not logged by this function.
pub fn extract_otp(subject: &str, body: &str) -> Option<String> {
    let text = format!("{subject}\n{body}");
    if let Some(code) = google_style(&text) {
        return Some(code);
    }
    if let Some(code) = labeled_code(&text) {
        return Some(code);
    }
    None
}

fn google_style(text: &str) -> Option<String> {
    // G-123456 is a common Google verification shape.
    let bytes = text.as_bytes();
    let lower = text.to_ascii_lowercase();
    let mut search = 0;
    while let Some(rel) = lower[search..].find("g-") {
        let start = search + rel + 2;
        let digits: String = text[start..]
            .chars()
            .take_while(|ch| ch.is_ascii_digit())
            .collect();
        if digits.len() == 6 {
            let end = start + 6;
            let before_ok = start == 2 || !bytes[start - 3].is_ascii_alphanumeric();
            let after_ok = end >= text.len() || !text.as_bytes()[end].is_ascii_alphanumeric();
            if before_ok && after_ok {
                return Some(digits);
            }
        }
        search = start;
    }
    None
}

fn labeled_code(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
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
        "your pin",
        "pin is",
        "pin:",
        "otp",
        "code is",
        "code:",
        "your code",
    ];
    // "code" is word-bounded so "passcode" and "barcode" stay unmatched here.
    const WORD_LABELS: &[&str] = &["2fa", "pin", "code"];
    for label in LABELS.iter().chain(WORD_LABELS.iter()) {
        let bounded = WORD_LABELS.contains(label);
        let mut from = 0;
        while from < lower.len() {
            let start = lower.ceil_char_boundary(from);
            if start >= lower.len() {
                break;
            }
            let Some(rel) = lower[start..].find(label) else {
                break;
            };
            let label_at = start + rel;
            let at = label_at + label.len();
            from = at;
            if bounded && !word_bounded(&lower, label_at, at) {
                continue;
            }
            if let Some(code) = digits_nearby(&text[at..]) {
                return Some(code);
            }
            // The digits sometimes come before the label: "482193 is your verification code".
            let before = &text[..label_at];
            if let Some(code) = digits_before(before) {
                return Some(code);
            }
        }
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

fn digits_nearby(text: &str) -> Option<String> {
    // Skip a short lead-in such as "Use " so a code on the next line still counts.
    let window: String = text.chars().take(48).collect();
    let chars: Vec<char> = window.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let (digits, next) = take_digit_group(&chars, i);
            if digits.len() > 8 {
                return None;
            }
            if (4..=8).contains(&digits.len()) {
                return Some(digits);
            }
            i = next.max(i + 1);
        } else {
            i += 1;
        }
    }
    None
}

fn digits_before(text: &str) -> Option<String> {
    let window: String = text
        .chars()
        .rev()
        .take(48)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    let chars: Vec<char> = window.chars().collect();
    let mut last = None;
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let (digits, next) = take_digit_group(&chars, i);
            if (4..=8).contains(&digits.len()) {
                last = Some(digits);
            }
            i = next.max(i + 1);
        } else {
            i += 1;
        }
    }
    last
}

fn take_digit_group(chars: &[char], start: usize) -> (String, usize) {
    let mut digits = String::new();
    let mut i = start;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_ascii_digit() {
            digits.push(ch);
            i += 1;
        } else if (ch == '-' || ch == ' ')
            && !digits.is_empty()
            && i + 1 < chars.len()
            && chars[i + 1].is_ascii_digit()
        {
            i += 1;
        } else {
            break;
        }
    }
    (digits, i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_labeled_verification_code() {
        assert_eq!(
            extract_otp("Your code", "Your verification code is 482193.").as_deref(),
            Some("482193")
        );
    }

    #[test]
    fn reads_a_google_g_code() {
        assert_eq!(
            extract_otp("G-551902 is your Google verification code", "").as_deref(),
            Some("551902")
        );
    }

    #[test]
    fn reads_code_before_the_label() {
        assert_eq!(
            extract_otp("", "908174 is your verification code").as_deref(),
            Some("908174")
        );
    }

    #[test]
    fn ignores_a_year_without_a_code_label() {
        assert_eq!(extract_otp("Sale ends 2026", "Thanks for shopping"), None);
    }

    #[test]
    fn reads_pin_and_spaced_codes() {
        assert_eq!(
            extract_otp("", "Your PIN\nUse 482193 to continue").as_deref(),
            Some("482193")
        );
        assert_eq!(
            extract_otp("", "Your 2FA is 482193").as_deref(),
            Some("482193")
        );
        assert_eq!(
            extract_otp("", "Your verification code is 482-193").as_deref(),
            Some("482193")
        );
        assert_eq!(
            extract_otp("", "Your verification code is 482 193").as_deref(),
            Some("482193")
        );
        assert_eq!(extract_otp("", "PIN is 482193").as_deref(), Some("482193"));
        assert_eq!(extract_otp("", "2FA: 482193").as_deref(), Some("482193"));
        assert_eq!(extract_otp("", "PIN 482193").as_deref(), Some("482193"));
        assert_eq!(extract_otp("", "2FA 482193").as_deref(), Some("482193"));
        assert_eq!(extract_otp("", "shipping 482193"), None);
        assert_eq!(extract_otp("", "code 482193").as_deref(), Some("482193"));
        assert_eq!(
            extract_otp("", "Google code 482193").as_deref(),
            Some("482193")
        );
        assert_eq!(
            extract_otp("", "confirmation code 482193").as_deref(),
            Some("482193")
        );
        assert_eq!(
            extract_otp("", "482193 is the code").as_deref(),
            Some("482193")
        );
        assert_eq!(extract_otp("", "barcode 482193"), None);
    }
}
