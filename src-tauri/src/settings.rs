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

fn apply(state: &AppState, file: Option<&[u8]>, preferences: Settings) -> Result<Report, String> {
    let _guard = lock_configuration(state)?;
    let mut db = state
        .db
        .lock()
        .map_err(|_| "The database is unavailable.")?;
    let mut current = state
        .settings
        .lock()
        .map_err(|_| "Settings are unavailable.")?;
    let store = state.secrets.as_ref();
    let change = match file {
        Some(bytes) => Change::import(bytes, &current, store).map_err(|e| e.to_string())?,
        None => Change::preferences(preferences),
    };
    let (settings, warnings) = change
        .apply(&mut db, store, &state.autostart)
        .map_err(|e| e.to_string())?;
    if file.is_some() && current.chat_base_url != settings.chat_base_url {
        state.assistant.clear();
    }
    *current = settings.clone();
    state.assistant.configure(state.secrets.clone(), &settings);
    Ok(Report { settings, warnings })
}

#[tauri::command]
pub fn save_app_settings(state: State<AppState>, settings: Settings) -> Result<Settings, String> {
    Ok(apply(&state, None, settings)?.settings)
}

#[tauri::command]
pub fn reset_settings(app: tauri::AppHandle, state: State<AppState>) -> Result<Report, String> {
    let report = apply(&state, None, Settings::default())?;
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
        let data = transfer::export(&current, store).map_err(|e| e.to_string())?;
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
        let report = apply(&state, Some(&bytes), Settings::default())?;
        let _ = app.emit_to("assistant", "settings-replaced", ());
        Ok(Some(report))
    }
    #[cfg(not(windows))]
    Err("File dialogs require Windows.".into())
}
