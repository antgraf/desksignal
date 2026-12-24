//! Reuse the core HTTP stack for token exchanges, including chunked responses.
use std::time::Duration;

use crate::error::{Error, Result};

pub fn post_form(url: &str, fields: &[(&str, &str)]) -> Result<String> {
    reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .build()
        .and_then(|client| client.post(url).form(fields).send())
        .and_then(|response| response.error_for_status()?.text())
        .map_err(|_| Error::msg("Could not exchange credentials with the sign-in server."))
}

#[cfg(test)]
pub fn get(url: &str) -> Result<String> {
    reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .and_then(|client| client.get(url).send())
        .and_then(|response| response.text())
        .map_err(|_| Error::msg("Could not reach the sign-in callback."))
}
