//! TypeSafe API key and classifier status.

use desksignal_core::{clear_typesafe_key, save_typesafe_key, FilterStatus};
use tauri::State;

use crate::AppState;

#[tauri::command]
pub fn open_typesafe_console() -> Result<(), String> {
    crate::platform::open_url("https://console.typesafe.ai/keys").map_err(|err| err.to_string())
}

#[tauri::command]
pub fn filter_status(state: State<AppState>) -> Result<FilterStatus, String> {
    let db = state
        .db
        .lock()
        .map_err(|_| "The database is unavailable.")?;
    state.filter.status(&db).map_err(|err| err.to_string())
}

#[tauri::command]
pub fn filter_save_typesafe_key(
    state: State<AppState>,
    key: String,
) -> Result<FilterStatus, String> {
    let guard = crate::settings::lock_configuration(&state)?;
    state.invalidate_sharing();
    save_typesafe_key(state.secrets.as_ref(), &key).map_err(|err| err.to_string())?;
    drop(guard);
    // Only the mail worker may retry queued mail, after verifying the mailbox.
    filter_status(state)
}

#[tauri::command]
pub fn filter_clear_typesafe_key(state: State<AppState>) -> Result<FilterStatus, String> {
    let guard = crate::settings::lock_configuration(&state)?;
    state.invalidate_sharing();
    clear_typesafe_key(state.secrets.as_ref()).map_err(|err| err.to_string())?;
    drop(guard);
    filter_status(state)
}
