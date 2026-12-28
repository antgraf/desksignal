use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::LazyLock,
};

use rusqlite::Connection;
use serde_json::{json, Map, Value};
use tempfile::NamedTempFile;

use crate::error::{Error, Result};

include!(concat!(env!("OUT_DIR"), "/preferences.rs"));

pub static SETTINGS_SCHEMA: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../settings.schema.json"))
        .expect("validated settings schema")
});

fn fields() -> impl Iterator<Item = &'static Value> {
    SETTINGS_SCHEMA["groups"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| g["settings"].as_array().unwrap())
}

fn normalize(field: &Value, input: &Value) -> Result<Value> {
    let id = field["id"].as_str().unwrap();
    let invalid = || Error::msg(format!("Invalid value for {id}."));
    if field["type"] == "bool" {
        return Ok(Value::Bool(input.as_bool().ok_or_else(invalid)?));
    }
    let text = input.as_str().ok_or_else(invalid)?.trim();
    if text.contains('\0') {
        return Err(invalid());
    }
    if field["type"] == "choice" {
        return field["options"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["value"].as_str().unwrap().eq_ignore_ascii_case(text))
            .map(|o| o["value"].clone())
            .ok_or_else(invalid);
    }
    if id == "chatBaseUrl" {
        validate_chat_url(text)?;
    }
    Ok(Value::String(text.into()))
}

impl Settings {
    pub fn normalized(self) -> Result<Self> {
        let mut values = serde_json::to_value(self)?;
        for field in fields() {
            let id = field["id"].as_str().unwrap();
            values[id] = normalize(field, &values[id])?;
        }
        Ok(serde_json::from_value(values)?)
    }

    pub fn helper_override(&self) -> Option<&str> {
        let trimmed = self.helper_path.trim();
        (!trimmed.is_empty()).then_some(trimmed)
    }

    // Import files contain complete preferences. Local preferences omit default values.
    pub(crate) fn decode(
        input: &Map<String, Value>,
        complete: bool,
        warnings: &mut Vec<String>,
    ) -> Result<(Self, usize)> {
        let mut values = serde_json::to_value(Self::default())?;
        let mut valid = 0;
        for field in fields() {
            let id = field["id"].as_str().unwrap();
            if let Some(raw) = input.get(id) {
                match normalize(field, raw) {
                    Ok(value) => {
                        values[id] = value;
                        valid += 1;
                    }
                    Err(_) if !complete && id == "classifierBackend" => {
                        values[id] = json!("local");
                        warnings
                            .push("Invalid classifier. Using local filtering for privacy.".into());
                    }
                    Err(_) => warnings.push(format!("Invalid {id}. Used the default.")),
                }
            } else if complete {
                warnings.push(format!("Missing {id}. Used the default."));
            }
        }
        if complete && input.keys().any(|key| values.get(key).is_none()) {
            warnings.push("Skipped unknown settings.".into());
        }
        Ok((serde_json::from_value(values)?, valid))
    }
}

pub(crate) fn validate_chat_url(value: &str) -> Result<()> {
    if value.is_empty() {
        return Ok(());
    }
    let url = url::Url::parse(value).map_err(|_| Error::msg("Invalid chat base URL."))?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::msg("Use an HTTP(S) chat base URL without credentials, query or fragment. Save keys separately."));
    }
    Ok(())
}

// Only these seven preferences ever lived in SQLite. Leave runtime state alone.
const LEGACY: [(&str, &str); 7] = [
    ("launch_at_login", "launchAtLogin"),
    ("notifications_enabled", "notificationsEnabled"),
    ("helper_path", "helperPath"),
    ("classifier_backend", "classifierBackend"),
    ("chat_provider", "chatProvider"),
    ("chat_base_url", "chatBaseUrl"),
    ("chat_model", "chatModel"),
];

pub struct SettingsManager {
    path: PathBuf,
    preserve_startup: bool,
    pub current: Settings,
    unknown: Map<String, Value>,
    pub warnings: Vec<String>,
}

impl SettingsManager {
    pub fn open(dir: &Path, db: &Connection) -> Result<Self> {
        let path = dir.join("settings.json");
        let mut warnings = Vec::new();
        let mut preserve_startup = false;
        let local = match fs::read(&path) {
            Ok(data) => {
                let file = serde_json::from_slice::<Value>(&data).unwrap_or_default();
                // Earlier versions allowed users to choose this path for an export.
                // Preserve it and never apply backup fields outside the import guards.
                if file.get("settings").is_some() || file.get("secrets").is_some() {
                    let mut backup = tempfile::Builder::new()
                        .prefix("settings-backup-")
                        .suffix(".json")
                        .tempfile_in(dir)?;
                    backup.write_all(&data)?;
                    backup.as_file().sync_all()?;
                    let (_, saved) = backup.keep().map_err(|e| e.error)?;
                    warnings.push(format!("Found a backup instead of local preferences. Preserved it as {}. Use Import settings to restore it.",saved.display()));
                    None
                } else if let Some(values) = file["preferences"].as_object() {
                    Some(values.clone())
                } else {
                    preserve_startup = true;
                    warnings.push("Could not read settings.json. Using local filtering and keeping Windows startup unchanged. Review preferences before saving.".into());
                    Some(Map::from_iter([(
                        "classifierBackend".into(),
                        json!("local"),
                    )]))
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        let migrate = local.is_none();
        let mut input = if let Some(values) = local {
            values
        } else {
            let mut input = Map::new();
            let mut stmt = db.prepare("SELECT key,value FROM settings")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let key: String = row.get(0)?;
                if let Some((_, id)) = LEGACY.iter().find(|(old, _)| *old == key) {
                    let value: String = row.get(1)?;
                    let value = match *id {
                        "launchAtLogin" | "notificationsEnabled" => {
                            value.parse::<bool>().map(Value::Bool).unwrap_or_default()
                        }
                        _ => Value::String(value),
                    };
                    input.insert(id.to_string(), value);
                }
            }
            input
        };
        if input.get("launchAtLogin").is_some_and(|v| !v.is_boolean()) {
            preserve_startup = true;
            input.remove("launchAtLogin");
            warnings.push("Invalid launchAtLogin. Keeping Windows startup unchanged.".into());
        }
        let (current, _) = Settings::decode(&input, false, &mut warnings)?;
        for field in fields() {
            input.remove(field["id"].as_str().unwrap());
        }
        let manager = Self {
            path,
            preserve_startup,
            current,
            unknown: input,
            warnings,
        };
        if migrate {
            manager
                .prepare(&manager.current, true)?
                .persist(&manager.path)
                .map_err(|e| e.error)?;
            let tx = db.unchecked_transaction()?;
            for (key, _) in LEGACY {
                tx.execute("DELETE FROM settings WHERE key=?1", [key])?;
            }
            tx.commit()?;
        }
        Ok(manager)
    }

    pub fn initialize_startup(&mut self, startup: &dyn crate::Autostart) {
        if self.preserve_startup {
            if let Ok(enabled) = startup.is_enabled() {
                self.current.launch_at_login = enabled;
            }
        } else if startup.set_enabled(self.current.launch_at_login).is_err() {
            self.warnings
                .push("Could not apply launch at login. Check Windows startup settings.".into());
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn patch(&self, changes: Map<String, Value>) -> Result<Settings> {
        let mut values = serde_json::to_value(&self.current)?;
        for (id, value) in changes {
            *values
                .get_mut(&id)
                .ok_or_else(|| Error::msg("Unknown setting."))? = value;
        }
        serde_json::from_value::<Settings>(values)
            .map_err(|_| Error::msg("Invalid setting type."))?
            .normalized()
    }

    // Stage beside the destination so persist replaces it on the same filesystem.
    pub(crate) fn prepare(&self, settings: &Settings, replace: bool) -> Result<NamedTempFile> {
        let mut values = serde_json::to_value(settings)?;
        let map = values.as_object_mut().unwrap();
        for field in fields() {
            let id = field["id"].as_str().unwrap();
            if map[id] == field["default"] {
                map.remove(id);
            }
        }
        if !replace {
            map.extend(self.unknown.clone());
        }
        let mut file = NamedTempFile::new_in(self.path.parent().unwrap())?;
        serde_json::to_writer_pretty(
            &mut file,
            &json!({"version": SETTINGS_SCHEMA["version"],"preferences":values}),
        )?;
        file.write_all(b"\n")?;
        file.as_file().sync_all()?;
        Ok(file)
    }

    pub(crate) fn commit(
        &mut self,
        file: NamedTempFile,
        saved: Settings,
        replace: bool,
    ) -> Result<()> {
        file.persist(&self.path).map_err(|e| e.error)?;
        self.current = saved;
        if replace {
            self.unknown.clear();
        }
        self.warnings.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        open_database, transfer::Change, Autostart, FilterEngine, MemoryPorts, SecretStore,
        CHAT_SECRET,
    };
    use std::sync::{Arc, Mutex};

    #[test]
    fn migrate_only_known_preferences_then_use_json() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_database(&dir.path().join("test.db")).unwrap();
        db.execute_batch(
            "INSERT INTO settings(key,value) VALUES
            ('launch_at_login','true'),('notifications_enabled','false'),
            ('helper_path','  helper.exe  '),('classifier_backend',' LOCAL '),
            ('chat_provider','ollama'),('chat_base_url','http://localhost:11434/v1'),
            ('chat_model','user-model'),('window_width','820')",
        )
        .unwrap();
        let manager = SettingsManager::open(dir.path(), &db).unwrap();
        assert!(manager.warnings.is_empty());
        let prefs = manager.current;
        assert_eq!(prefs.theme, "system");
        assert!(prefs.launch_at_login);
        assert!(!prefs.notifications_enabled);
        assert_eq!(prefs.helper_path, "helper.exe");
        assert_eq!(prefs.classifier_backend, "local");
        assert_eq!(prefs.chat_provider, "ollama");
        assert_eq!(prefs.chat_base_url, "http://localhost:11434/v1");
        assert_eq!(prefs.chat_model, "user-model");
        assert_eq!(
            db.query_row("SELECT group_concat(key) FROM settings", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "window_width"
        );
        db.execute(
            "INSERT INTO settings(key,value) VALUES('chat_model','stale')",
            [],
        )
        .unwrap();
        assert_eq!(
            SettingsManager::open(dir.path(), &db).unwrap().current,
            prefs
        );
    }

    #[test]
    fn previous_backup_at_live_path_is_preserved_and_never_applied() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_database(&dir.path().join("test.db")).unwrap();
        db.execute(
            "INSERT INTO settings(key,value) VALUES('classifier_backend','local')",
            [],
        )
        .unwrap();
        let backup =
            br#"{"settings":{"helperPath":"other.exe"},"secrets":{"chat.api_key":"private"}}"#;
        fs::write(dir.path().join("settings.json"), backup).unwrap();
        let m = SettingsManager::open(dir.path(), &db).unwrap();
        assert_eq!(m.current.classifier_backend, "local");
        assert_eq!(m.current.helper_path, "");
        assert!(!fs::read_to_string(m.path()).unwrap().contains("private"));
        let preserved = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .find(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("settings-backup-")
            })
            .unwrap();
        assert_eq!(fs::read(preserved.path()).unwrap(), backup);
        assert!(!m.warnings.is_empty());
    }

    #[test]
    fn patches_merge_and_filter_reads_the_live_backend() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_database(&dir.path().join("test.db")).unwrap();
        let manager = Arc::new(Mutex::new(SettingsManager::open(dir.path(), &db).unwrap()));
        let ports = Arc::new(MemoryPorts::default());
        let filter = FilterEngine::production(ports.clone()).with_settings(manager.clone());
        assert_eq!(filter.status(&db).unwrap().backend, "cloud");
        for patch in [
            json!({"chatModel":"my-model"}),
            json!({"classifierBackend":"local","notificationsEnabled":true}),
        ] {
            let mut m = manager.lock().unwrap();
            Change::patch(&m, patch.as_object().unwrap().clone())
                .unwrap()
                .apply(&mut m, ports.as_ref(), ports.as_ref())
                .unwrap();
        }
        assert_eq!(filter.status(&db).unwrap().backend, "local");
        let fresh = SettingsManager::open(dir.path(), &db).unwrap();
        assert_eq!(fresh.current.chat_model, "my-model");
        let file: Value = serde_json::from_slice(&fs::read(fresh.path()).unwrap()).unwrap();
        assert_eq!(
            file,
            json!({"version":1,"preferences":{"classifierBackend":"local","chatModel":"my-model"}})
        );
        for bad in [
            json!({"theme":"unknown"}),
            json!({"chatProvider":"unknown"}),
            json!({"notificationsEnabled":"false"}),
            json!({"gateway.api_key":"no"}),
        ] {
            assert!(Change::patch(&fresh, bad.as_object().unwrap().clone()).is_err());
        }
    }

    #[test]
    fn local_recovery_keeps_unknown_fields_only_on_ordinary_saves() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_database(&dir.path().join("test.db")).unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{").unwrap();
        let mut broken = SettingsManager::open(dir.path(), &db).unwrap();
        let startup = MemoryPorts::default();
        startup.set_enabled(true).unwrap();
        broken.initialize_startup(&startup);
        assert!(startup.is_enabled().unwrap());
        assert!(broken.current.launch_at_login);
        assert_eq!(broken.current.classifier_backend, "local");
        assert!(!broken.warnings.is_empty());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{");
        fs::write(&path, r#"{"preferences":{"classifierBackend":"typo"}}"#).unwrap();
        let invalid = SettingsManager::open(dir.path(), &db).unwrap();
        assert_eq!(invalid.current.classifier_backend, "local");
        assert!(!invalid.warnings.is_empty());
        fs::write(&path,json!({"version":2,"preferences":{"chatModel":"m","notificationsEnabled":1,"future":true}}).to_string()).unwrap();
        let mut m = SettingsManager::open(dir.path(), &db).unwrap();
        assert!(m.current.notifications_enabled);
        assert_eq!(m.current.chat_model, "m");
        assert_eq!(m.warnings.len(), 1);
        let ports = MemoryPorts::default();
        Change::patch(&m, Map::new())
            .unwrap()
            .apply(&mut m, &ports, &ports)
            .unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("future"));
        Change::preferences(Settings::default())
            .apply(&mut m, &ports, &ports)
            .unwrap();
        assert!(!fs::read_to_string(&path).unwrap().contains("future"));
    }

    #[test]
    fn failed_publish_preserves_memory_and_rolls_back_external_changes() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_database(&dir.path().join("test.db")).unwrap();
        let mut m = SettingsManager::open(dir.path(), &db).unwrap();
        let path = m.path.clone();
        m.path = dir.path().join("blocked");
        fs::create_dir(&m.path).unwrap();
        let ports = MemoryPorts::default();
        let file =
            json!({"version":1,"settings":{"launchAtLogin":true},"secrets":{"chat.api_key":"new"}});
        let change = Change::import(file.to_string().as_bytes(), &m.current, &ports).unwrap();
        assert!(change.apply(&mut m, &ports, &ports).is_err());
        assert_eq!(ports.get(CHAT_SECRET).unwrap(), None);
        assert!(!ports.is_enabled().unwrap());
        assert_eq!(m.current, Settings::default());
        assert!(path.is_file());
    }
}
