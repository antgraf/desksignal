use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub launch_at_login: bool,
    pub notifications_enabled: bool,
    /// Optional override. Empty means "look beside the app".
    pub helper_path: String,
    /// `cloud` uses TypeSafe Jev. `local` uses the on-device stub.
    pub classifier_backend: String,
    /// `cloud` is any OpenAI-compatible HTTP endpoint. `ollama` is the local option.
    pub chat_provider: String,
    /// User-supplied OpenAI-compatible base URL.
    pub chat_base_url: String,
    /// User-supplied model id. DeskSignal does not require a vendor.
    pub chat_model: String,
    /// First-run acknowledgment of Google Messages web automation risk.
    #[serde(default)]
    pub messages_risk_acknowledged: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            launch_at_login: false,
            notifications_enabled: true,
            helper_path: String::new(),
            classifier_backend: "cloud".into(),
            chat_provider: "cloud".into(),
            chat_base_url: String::new(),
            chat_model: String::new(),
            messages_risk_acknowledged: false,
        }
    }
}

impl Settings {
    pub fn normalized(mut self) -> Result<Self> {
        self.helper_path = self.helper_path.trim().to_string();
        if self.helper_path.contains('\0') {
            return Err(Error::msg("The helper path is not valid."));
        }
        self.classifier_backend = self.classifier_backend.trim().to_ascii_lowercase();
        if self.classifier_backend != "cloud" && self.classifier_backend != "local" {
            return Err(Error::msg("Choose cloud Jev or the local classifier."));
        }
        self.chat_provider = self.chat_provider.trim().to_ascii_lowercase();
        if self.chat_provider != "cloud" && self.chat_provider != "ollama" {
            return Err(Error::msg(
                "Choose an OpenAI-compatible cloud endpoint or Ollama.",
            ));
        }
        self.chat_base_url = self.chat_base_url.trim().to_string();
        self.chat_model = self.chat_model.trim().to_string();
        if self.chat_base_url.contains('\0') || self.chat_model.contains('\0') {
            return Err(Error::msg("The chat settings are not valid."));
        }
        Ok(self)
    }

    pub fn helper_override(&self) -> Option<&str> {
        let trimmed = self.helper_path.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    }
}

pub fn load_settings(conn: &Connection) -> Result<Settings> {
    let mut settings = Settings::default();
    settings.launch_at_login =
        read_bool(conn, "launch_at_login")?.unwrap_or(settings.launch_at_login);
    settings.notifications_enabled =
        read_bool(conn, "notifications_enabled")?.unwrap_or(settings.notifications_enabled);
    settings.helper_path = read_text(conn, "helper_path")?.unwrap_or_default();
    settings.classifier_backend =
        read_text(conn, "classifier_backend")?.unwrap_or_else(|| "cloud".into());
    settings.chat_provider = read_text(conn, "chat_provider")?.unwrap_or_else(|| "cloud".into());
    settings.chat_base_url = read_text(conn, "chat_base_url")?.unwrap_or_default();
    settings.chat_model = read_text(conn, "chat_model")?.unwrap_or_default();
    settings.messages_risk_acknowledged =
        read_bool(conn, "messages_risk_acknowledged")?.unwrap_or(false);
    settings.normalized()
}

pub fn save_settings(conn: &Connection, settings: &Settings) -> Result<Settings> {
    let settings = settings.clone().normalized()?;
    write_text(
        conn,
        "launch_at_login",
        if settings.launch_at_login {
            "true"
        } else {
            "false"
        },
    )?;
    write_text(
        conn,
        "notifications_enabled",
        if settings.notifications_enabled {
            "true"
        } else {
            "false"
        },
    )?;
    write_text(conn, "helper_path", &settings.helper_path)?;
    write_text(conn, "classifier_backend", &settings.classifier_backend)?;
    write_text(conn, "chat_provider", &settings.chat_provider)?;
    write_text(conn, "chat_base_url", &settings.chat_base_url)?;
    write_text(conn, "chat_model", &settings.chat_model)?;
    write_text(
        conn,
        "messages_risk_acknowledged",
        if settings.messages_risk_acknowledged {
            "true"
        } else {
            "false"
        },
    )?;
    Ok(settings)
}

fn read_text(conn: &Connection, key: &str) -> Result<Option<String>> {
    let value = conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .optional()?;
    Ok(value)
}

fn read_bool(conn: &Connection, key: &str) -> Result<Option<bool>> {
    Ok(match read_text(conn, key)?.as_deref() {
        Some("true") => Some(true),
        Some("false") => Some(false),
        Some(other) => {
            return Err(Error::msg(format!(
                "Setting {key} has an unexpected value: {other}"
            )))
        }
        None => None,
    })
}

fn write_text(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [key, value],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_database;

    #[test]
    fn defaults_then_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open_database(&dir.path().join("desksignal.db")).unwrap();
        assert_eq!(load_settings(&conn).unwrap(), Settings::default());

        let saved = save_settings(
            &conn,
            &Settings {
                launch_at_login: true,
                notifications_enabled: false,
                helper_path: "  C:\\Tools\\desksignal-messages.exe  ".into(),
                classifier_backend: "cloud".into(),
                chat_provider: "cloud".into(),
                chat_base_url: String::new(),
                chat_model: String::new(),
                messages_risk_acknowledged: true,
            },
        )
        .unwrap();
        assert_eq!(saved.helper_path, "C:\\Tools\\desksignal-messages.exe");
        assert!(saved.messages_risk_acknowledged);
        assert_eq!(load_settings(&conn).unwrap(), saved);
    }

    #[test]
    fn missing_risk_flag_stays_unacknowledged() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open_database(&dir.path().join("desksignal.db")).unwrap();
        assert!(!load_settings(&conn).unwrap().messages_risk_acknowledged);
    }
}
