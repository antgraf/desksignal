//! Gateway key, classifier status, and SMS one-click rules.

use desksignal_core::{
    clear_gateway_key, delete_sms_rule, list_sms_rules, one_click_sms_rule, reapply_sms_rules,
    save_gateway_key, save_sms_rule, FilterStatus, MailRuleAction, SmsRule,
};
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
pub fn filter_save_gateway_key(state: State<AppState>, key: String) -> Result<FilterStatus, String> {
    let guard = crate::settings::lock_configuration(&state)?;
    save_gateway_key(state.secrets.as_ref(), &key).map_err(|err| err.to_string())?;
    drop(guard);
    let _ = state.filter.retry_queue(&state.db);
    filter_status(state)
}

#[tauri::command]
pub fn filter_clear_gateway_key(state: State<AppState>) -> Result<FilterStatus, String> {
    let guard = crate::settings::lock_configuration(&state)?;
    clear_gateway_key(state.secrets.as_ref()).map_err(|err| err.to_string())?;
    drop(guard);
    filter_status(state)
}

#[tauri::command]
pub fn sms_list_rules(state: State<AppState>) -> Result<Vec<SmsRule>, String> {
    let db = state
        .db
        .lock()
        .map_err(|_| "The database is unavailable.")?;
    list_sms_rules(&db).map_err(|err| err.to_string())
}

#[tauri::command]
pub fn sms_one_click_rule(
    state: State<AppState>,
    sender: String,
    action: String,
) -> Result<SmsRule, String> {
    let action = MailRuleAction::parse(&action).map_err(|err| err.to_string())?;
    let rule = one_click_sms_rule(&sender, action).map_err(|err| err.to_string())?;
    let db = state
        .db
        .lock()
        .map_err(|_| "The database is unavailable.")?;
    let saved = save_sms_rule(&db, &rule).map_err(|err| err.to_string())?;
    reapply_sms_rules(&db).map_err(|err| err.to_string())?;
    Ok(saved)
}

#[tauri::command]
pub fn sms_delete_rule(state: State<AppState>, id: i64) -> Result<(), String> {
    let db = state
        .db
        .lock()
        .map_err(|_| "The database is unavailable.")?;
    delete_sms_rule(&db, id).map_err(|err| err.to_string())?;
    reapply_sms_rules(&db).map_err(|err| err.to_string())
}
