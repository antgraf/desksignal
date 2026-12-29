//! Gateway key, classifier status, and SMS one-click rules.

use desksignal_core::{clear_gateway_key, save_gateway_key, FilterStatus};
use tauri::State;

use crate::AppState;

#[tauri::command]
pub fn filter_status(state: State<AppState>) -> Result<FilterStatus, String> {
    let db = state
        .db
        .lock()
        .map_err(|_| "The database is unavailable.")?;
    state.filter.status(&db).map_err(|err| err.to_string())
}

#[tauri::command]
pub fn filter_save_gateway_key(
    state: State<AppState>,
    key: String,
) -> Result<FilterStatus, String> {
    let guard = crate::settings::lock_configuration(&state)?;
    state.invalidate_sharing();
    save_gateway_key(state.secrets.as_ref(), &key).map_err(|err| err.to_string())?;
    drop(guard);
    let _ = state.filter.retry_queue(&state.db);
    filter_status(state)
}

#[tauri::command]
pub fn filter_clear_gateway_key(state: State<AppState>) -> Result<FilterStatus, String> {
    let guard = crate::settings::lock_configuration(&state)?;
    state.invalidate_sharing();
    clear_gateway_key(state.secrets.as_ref()).map_err(|err| err.to_string())?;
    drop(guard);
    filter_status(state)
}
