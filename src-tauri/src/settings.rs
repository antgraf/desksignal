use crate::AppState;
use desksignal_core::{
    transfer::{self, Change},
    Settings,
};
use tauri::{Emitter, State};

#[derive(serde::Serialize)]
pub struct Report {
    settings: Settings,
    warnings: Vec<String>,
}

pub fn lock_configuration(state: &AppState) -> Result<std::sync::MutexGuard<'_, ()>, String> {
    state
        .configuration
        .try_lock()
        .map_err(|_| "Chat or settings are busy. Try again shortly.".into())
}

type Patch = serde_json::Map<String, serde_json::Value>;

enum Action<'a> {
    Save(Patch),
    Import(&'a [u8]),
    Reset,
}

fn apply(state: &AppState, action: Action<'_>) -> Result<Report, String> {
    let _guard = lock_configuration(state)?;
    let mut manager = state
        .settings
        .lock()
        .map_err(|_| "Settings are unavailable.")?;
    let store = state.secrets.as_ref();
    let previous_url = manager.current.chat_base_url.clone();
    let importing = matches!(action, Action::Import(_));
    let change = match action {
        Action::Import(bytes) => Change::import(bytes, &manager.current, store),
        Action::Save(changes) => Change::patch(&manager, changes),
        Action::Reset => Ok(Change::preferences(Settings::default())),
    }
    .map_err(|e| e.to_string())?;
    state.invalidate_sharing();
    let (settings, warnings) = change
        .apply(&mut manager, store, &state.autostart)
        .map_err(|e| e.to_string())?;
    if importing && previous_url != settings.chat_base_url {
        state.assistant.clear();
    }
    state.assistant.configure(state.secrets.clone(), &settings);
    Ok(Report { settings, warnings })
}

#[tauri::command]
pub fn get_theme(state: State<AppState>) -> Result<String, String> {
    state
        .settings
        .lock()
        .map(|manager| manager.current.theme.clone())
        .map_err(|_| "Settings are unavailable.".into())
}

#[tauri::command]
pub fn save_app_settings(
    app: tauri::AppHandle,
    state: State<AppState>,
    changes: Patch,
) -> Result<Settings, String> {
    let theme_changed = changes.contains_key("theme");
    let settings = apply(&state, Action::Save(changes))?.settings;
    if theme_changed {
        let _ = app.emit_to("assistant", "theme-changed", &settings.theme);
    }
    Ok(settings)
}

#[tauri::command]
pub fn reset_settings(app: tauri::AppHandle, state: State<AppState>) -> Result<Report, String> {
    let report = apply(&state, Action::Reset)?;
    let _ = app.emit_to("assistant", "theme-changed", &report.settings.theme);
    let _ = app.emit_to("assistant", "settings-replaced", ());
    Ok(report)
}

#[cfg(windows)]
fn dialog() -> rfd::AsyncFileDialog {
    rfd::AsyncFileDialog::new().add_filter("DeskSignal settings", &["json"])
}

#[tauri::command]
pub async fn export_settings(
    state: State<'_, AppState>,
    include_secrets: bool,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        let Some(file) = dialog()
            .set_file_name("desksignal-settings.json")
            .save_file()
            .await
        else {
            return Ok(());
        };
        if !file
            .path()
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        {
            return Err("Save settings with a .json extension.".into());
        }
        let current = state
            .settings
            .lock()
            .map_err(|_| "Settings are unavailable.")?;
        let store = if include_secrets {
            Some(state.secrets.as_ref() as &dyn desksignal_core::SecretStore)
        } else {
            None
        };
        if !current.path().is_file()
            || (file
                .path()
                .try_exists()
                .map_err(|_| "Cannot inspect the backup destination.")?
                && same_file::is_same_file(file.path(), current.path())
                    .map_err(|_| "Cannot verify the backup destination.")?)
        {
            return Err("Choose a backup file separate from live settings.json.".into());
        }
        let data = transfer::export(&current.current, store).map_err(|e| e.to_string())?;
        drop(current);
        std::fs::write(file.path(), data)
            .map_err(|_| "Could not write the settings file.".to_string())
    }
    #[cfg(not(windows))]
    Err("File dialogs require Windows.".into())
}

#[tauri::command]
pub async fn import_settings(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<Report>, String> {
    #[cfg(windows)]
    {
        use std::io::Read;
        let Some(file) = dialog().pick_file().await else {
            return Ok(None);
        };
        let mut bytes = vec![];
        const LIMIT: u64 = 1024 * 1024;
        std::fs::File::open(file.path())
            .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut bytes))
            .map_err(|_| "Could not read the settings file.")?;
        if bytes.len() as u64 > LIMIT {
            return Err("Settings files must be 1 MiB or smaller.".into());
        }
        let report = apply(&state, Action::Import(&bytes))?;
        let _ = app.emit_to("assistant", "theme-changed", &report.settings.theme);
        let _ = app.emit_to("assistant", "settings-replaced", ());
        Ok(Some(report))
    }
    #[cfg(not(windows))]
    Err("File dialogs require Windows.".into())
}
