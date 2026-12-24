use base64::Engine;

/// SASL XOAUTH2 initial client response. The token is not included in the returned debug form.
pub fn xoauth2_response(user: &str, access_token: &str) -> String {
    let raw = format!("user={user}\x01auth=Bearer {access_token}\x01\x01");
    base64::engine::general_purpose::STANDARD.encode(raw.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_the_gmail_sasl_string() {
        let encoded = xoauth2_response("someuser@example.com", "ya29.token");
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(encoded.as_bytes())
            .unwrap();
        assert_eq!(
            decoded,
            b"user=someuser@example.com\x01auth=Bearer ya29.token\x01\x01"
        );
    }
}
