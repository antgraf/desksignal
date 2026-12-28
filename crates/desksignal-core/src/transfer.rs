//! Only portable settings and explicitly allowed API keys cross the file boundary.
use crate::{
    filter::GATEWAY_SECRET, save_settings, settings::validate_chat_url, Autostart, Error, Result,
    SecretStore, Settings, CHAT_SECRET,
};
use rusqlite::Connection;
use serde_json::{json, Value};

const KEYS: [&str; 2] = [CHAT_SECRET, GATEWAY_SECRET];

pub fn export(settings: &Settings, secrets: Option<&dyn SecretStore>) -> Result<Vec<u8>> {
    validate_chat_url(&settings.chat_base_url)?;
    let mut file = json!({"version": 1, "settings": settings});
    if let Some(store) = secrets {
        let mut keys = json!({});
        for name in KEYS {
            if let Some(value) = store.get(name)? {
                keys[name] = Value::String(value);
            }
        }
        file["secrets"] = keys;
    }
    Ok(serde_json::to_vec_pretty(&file)?)
}

// Never serialize the parsed file or include untrusted names/values in diagnostics.
pub struct Change {
    settings: Settings,
    keys: Vec<(&'static str, String)>,
    warnings: Vec<String>,
}

impl Change {
    pub fn preferences(settings: Settings) -> Self {
        Self {
            settings,
            keys: vec![],
            warnings: vec![],
        }
    }

    pub fn import(bytes: &[u8], current: &Settings, store: &dyn SecretStore) -> Result<Self> {
        let file: Value =
            serde_json::from_slice(bytes).map_err(|_| Error::msg("The file is not valid JSON."))?;
        let fields = file
            .get("settings")
            .and_then(Value::as_object)
            .ok_or_else(|| Error::msg("Expected a DeskSignal settings file."))?;
        let mut change = Self::preferences(Settings::default());
        let warnings = &mut change.warnings;
        if file.get("version").and_then(Value::as_u64) != Some(1) {
            warnings
                .push("Unrecognized file version. Only compatible settings were applied.".into());
        }
        if file
            .as_object()
            .unwrap()
            .keys()
            .any(|k| !matches!(k.as_str(), "version" | "settings" | "secrets"))
        {
            warnings.push("Skipped unknown file sections.".into());
        }

        // Test fields individually against the same schema and validation as Save.
        let mut merged = serde_json::to_value(Settings::default())?;
        let defaults = merged.as_object().unwrap();
        if fields.keys().any(|name| !defaults.contains_key(name)) {
            warnings.push("Skipped unknown settings.".into());
        }
        let mut valid = 0;
        for (name, value) in merged.as_object_mut().unwrap() {
            let Some(input) = fields.get(name) else {
                warnings.push(format!("Missing {name}. Used the default."));
                continue;
            };
            let mut candidate = serde_json::to_value(Settings::default())?;
            candidate[name] = input.clone();
            let parsed = serde_json::from_value::<Settings>(candidate)
                .ok()
                .and_then(|s| s.normalized().ok())
                .filter(|s| validate_chat_url(&s.chat_base_url).is_ok());
            if parsed.is_none() {
                warnings.push(format!("Invalid {name}. Used the default."));
                continue;
            }
            *value = input.clone();
            valid += 1;
        }
        change.settings = serde_json::from_value::<Settings>(merged)?.normalized()?;
        if !change.settings.helper_path.is_empty()
            && change.settings.helper_path != current.helper_path
        {
            change.settings.helper_path = current.helper_path.clone();
            valid -= 1;
            warnings.push("Skipped a different helper executable. Set its path manually.".into());
        }

        if let Some(section) = file.get("secrets") {
            if let Some(keys) = section.as_object() {
                if keys.keys().any(|name| !KEYS.contains(&name.as_str())) {
                    warnings.push("Skipped unknown credentials.".into());
                }
                for name in KEYS {
                    if let Some(input) = keys.get(name) {
                        match input.as_str().map(str::trim) {
                            Some(key) if !key.is_empty() && !key.chars().any(char::is_control) => {
                                change.keys.push((name, key.to_owned()))
                            }
                            _ => warnings.push(format!("Skipped invalid {name}.")),
                        }
                    }
                }
            } else {
                warnings.push("Skipped malformed secrets section.".into());
            }
        }
        if !change.settings.chat_base_url.is_empty()
            && change.settings.chat_base_url != current.chat_base_url
            && !change.keys.iter().any(|(name, _)| *name == CHAT_SECRET)
            && store.get(CHAT_SECRET)?.is_some()
        {
            change.settings.chat_base_url = current.chat_base_url.clone();
            valid -= 1;
            warnings.push(
                "Kept the current chat URL to protect your saved key. Change it manually.".into(),
            );
        }
        if valid == 0 && change.keys.is_empty() {
            return Err(Error::msg(
                "No compatible settings or keys found. Nothing changed.",
            ));
        }
        Ok(change)
    }

    // SQLite cannot transact with the OS. Restore previous values if a later step fails.
    pub fn apply(
        self,
        db: &mut Connection,
        store: &dyn SecretStore,
        startup: &dyn Autostart,
    ) -> Result<(Settings, Vec<String>)> {
        let tx = db.transaction()?;
        let saved = save_settings(&tx, &self.settings)?;
        let previous = startup.is_enabled()?;
        let mut undo = vec![];
        let mut changed_startup = false;
        let result = (|| -> Result<()> {
            for (name, key) in self.keys {
                let old = store.get(name)?;
                store.set(name, &key)?;
                undo.push((name, old));
            }
            if previous != saved.launch_at_login {
                changed_startup = true;
                startup.set_enabled(saved.launch_at_login)?;
            }
            tx.commit()?;
            Ok(())
        })();
        if let Err(error) = result {
            let mut failed = changed_startup && startup.set_enabled(previous).is_err();
            for (name, old) in undo {
                failed |= match old {
                    Some(value) => store.set(name, &value),
                    None => store.delete(name),
                }
                .is_err();
            }
            if failed {
                return Err(Error::msg(
                    "Could not fully restore settings. Check API keys and launch at login.",
                ));
            }
            return Err(error);
        }
        Ok((saved, self.warnings))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{load_settings, open_database, MemoryPorts};

    #[test]
    fn optional_keys_round_trip_only_through_vault() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = open_database(&dir.path().join("test.db")).unwrap();
        let source = MemoryPorts::default();
        source.set(CHAT_SECRET, "private-chat").unwrap();
        source.set(GATEWAY_SECRET, "private-gateway").unwrap();
        source
            .set("gmail.refresh_token", "private-account")
            .unwrap();
        let prefs = Settings {
            launch_at_login: true,
            chat_model: "model".into(),
            ..Default::default()
        };
        let plain = export(&prefs, None).unwrap();
        assert!(!String::from_utf8_lossy(&plain).contains("secrets"));
        let backup = export(&prefs, Some(&source)).unwrap();
        assert!(!String::from_utf8_lossy(&backup).contains("private-account"));
        let target = MemoryPorts::default();
        for bytes in [backup, plain] {
            let change = Change::import(&bytes, &Settings::default(), &target).unwrap();
            assert!(change
                .apply(&mut db, &target, &target)
                .unwrap()
                .1
                .is_empty());
            assert_eq!(load_settings(&db).unwrap(), prefs);
            assert!(target.is_enabled().unwrap());
            for name in KEYS {
                assert_eq!(target.get(name).unwrap(), source.get(name).unwrap());
            }
            let count: i64 = db
                .query_row(
                    "SELECT count(*) FROM settings WHERE value LIKE '%private-%'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(count, 0);
        }
        Change::preferences(Settings::default())
            .apply(&mut db, &target, &target)
            .unwrap();
        assert_eq!(load_settings(&db).unwrap(), Settings::default());
        assert!(!target.is_enabled().unwrap());
        assert!(target.get(CHAT_SECRET).unwrap().is_some());
    }

    #[test]
    fn mixed_versions_default_per_field_and_guard_local_resources() {
        let store = MemoryPorts::default();
        store.set(CHAT_SECRET, "existing").unwrap();
        let file = json!({"version":42,"settings":{
            "notificationsEnabled":false,"chatProvider":"future","classifierBackend":" LOCAL ",
            "helperPath":"untrusted.exe","chatBaseUrl":"https://other.test","launchAtLogin":1,
            "future":"private-data"},"secrets":{"chat.api_key":false,"private-name":"private-value"}});
        let change =
            Change::import(file.to_string().as_bytes(), &Settings::default(), &store).unwrap();
        assert_eq!(
            change.settings,
            Settings {
                notifications_enabled: false,
                classifier_backend: "local".into(),
                ..Default::default()
            }
        );
        let report = change.warnings.join(" ");
        assert!(!report.contains("private"));
        assert!(report.contains("Missing chatModel"));
        assert!(report.contains("Invalid chatProvider"));
        assert!(change.keys.is_empty());
        for bad in [
            "{",
            "{}",
            r#"{"settings":{"unknown":1}}"#,
            r#"{"settings":{"helperPath":"other.exe"}}"#,
            r#"{"settings":{"chatBaseUrl":"https://other.test"}}"#,
        ] {
            assert!(Change::import(bad.as_bytes(), &Settings::default(), &store).is_err());
        }
        for url in [
            "https://user:password@example.org",
            "https://example.org/?key=private",
        ] {
            assert!(export(
                &Settings {
                    chat_base_url: url.into(),
                    ..Default::default()
                },
                None
            )
            .is_err());
        }
    }

    #[test]
    fn startup_failure_restores_database_and_keys() {
        struct Denied;
        impl Autostart for Denied {
            fn is_enabled(&self) -> Result<bool> {
                Ok(false)
            }
            fn set_enabled(&self, enabled: bool) -> Result<()> {
                if enabled {
                    Err(Error::msg("denied"))
                } else {
                    Ok(())
                }
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let mut db = open_database(&dir.path().join("test.db")).unwrap();
        let store = MemoryPorts::default();
        store.set(CHAT_SECRET, "previous").unwrap();
        let file = json!({"settings":{"launchAtLogin":true},"secrets":{"chat.api_key":"new","gateway.api_key":"new"}});
        let change =
            Change::import(file.to_string().as_bytes(), &Settings::default(), &store).unwrap();
        assert!(change.apply(&mut db, &store, &Denied).is_err());
        assert_eq!(load_settings(&db).unwrap(), Settings::default());
        assert_eq!(store.get(CHAT_SECRET).unwrap().as_deref(), Some("previous"));
        assert_eq!(store.get(GATEWAY_SECRET).unwrap(), None);
    }
}
