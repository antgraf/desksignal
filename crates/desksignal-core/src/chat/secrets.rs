//! Chat API keys live in the OS secret store. They are never written to SQLite or logs.

use crate::error::{Error, Result};
use crate::ports::SecretStore;

pub const CHAT_SECRET: &str = "chat.api_key";

pub fn save_chat_key(secrets: &dyn SecretStore, key: &str) -> Result<()> {
    let trimmed = key.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(Error::msg("Enter a chat API key."));
    }
    secrets.set(CHAT_SECRET, trimmed)
}

pub fn clear_chat_key(secrets: &dyn SecretStore) -> Result<()> {
    secrets.delete(CHAT_SECRET)
}

pub fn has_chat_key(secrets: &dyn SecretStore) -> Result<bool> {
    Ok(secrets
        .get(CHAT_SECRET)?
        .is_some_and(|value| !value.trim().is_empty()))
}

pub fn chat_api_key(secrets: &dyn SecretStore) -> Result<Option<String>> {
    Ok(secrets
        .get(CHAT_SECRET)?
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty()))
}
