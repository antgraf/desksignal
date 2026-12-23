//! Tauri commands for Gmail. Shared app setup only starts this module and registers the commands.

use desksignal_core::{delete_mail_rule, MailRule, MailRuleAction, MailSnapshot, Notifier};
use tauri::{Manager, State};

use crate::AppState;

#[tauri::command]
pub fn mail_snapshot(state: State<AppState>) -> Result<MailSnapshot, String> {
    let db = state
        .db
        .lock()
        .map_err(|_| "The database is unavailable.".to_string())?;
    state.mail.snapshot(&db).map_err(|err| err.to_string())
}

#[tauri::command]
pub fn mail_save_client(
    state: State<AppState>,
    email: String,
    client_id: String,
    client_secret: String,
) -> Result<(), String> {
    state
        .mail
        .save_client(&email, &client_id, &client_secret)
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn mail_begin_oauth(state: State<AppState>) -> Result<String, String> {
    let url = state.mail.begin_oauth().map_err(|err| err.to_string())?;
    crate::platform::open_url(&url).map_err(|_| "Could not open the browser for Google sign-in.".to_string())?;
    Ok(url)
}

#[tauri::command]
pub fn mail_connect_app_password(state: State<AppState>, email: String, password: String) -> Result<(), String> {
    state
        .mail
        .connect_app_password(&email, &password)
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn mail_refresh(state: State<AppState>) -> Result<MailSnapshot, String> {
    let db = state
        .db
        .lock()
        .map_err(|_| "The database is unavailable.".to_string())?;
    state.mail.refresh(&db).map_err(|err| err.to_string())?;
    state.mail.snapshot(&db).map_err(|err| err.to_string())
}

#[tauri::command]
pub fn mail_disconnect(state: State<AppState>) -> Result<(), String> {
    state.mail.disconnect().map_err(|err| err.to_string())
}

#[tauri::command]
pub fn mail_one_click_rule(
    state: State<AppState>,
    sender: String,
    action: String,
) -> Result<MailRule, String> {
    let action = MailRuleAction::parse(&action).map_err(|err| err.to_string())?;
    let db = state
        .db
        .lock()
        .map_err(|_| "The database is unavailable.".to_string())?;
    state
        .mail
        .add_one_click_rule(&db, &sender, action)
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn mail_delete_rule(state: State<AppState>, id: i64) -> Result<(), String> {
    let db = state
        .db
        .lock()
        .map_err(|_| "The database is unavailable.".to_string())?;
    delete_mail_rule(&db, id).map_err(|err| err.to_string())?;
    desksignal_core::reapply_mail_rules(&db).map_err(|err| err.to_string())?;
    Ok(())
}

pub fn start_poll(app: tauri::AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(20));
        let Some(state) = app.try_state::<AppState>() else {
            continue;
        };
        let fresh = {
            let Ok(db) = state.db.lock() else {
                continue;
            };
            state.mail.poll(&db).unwrap_or_default()
        };
        let notifications = state
            .settings
            .lock()
            .map(|settings| settings.notifications_enabled)
            .unwrap_or(false);
        if !notifications {
            continue;
        }
        for message in fresh {
            if message.action == "silence" {
                continue;
            }
            // Notifications use the sender and subject, or a copy prompt. The body is not logged or shown here.
            if message.action == "otp" {
                let _ = state.notifier.notify("Gmail code", "Open DeskSignal to copy the code.");
            } else {
                let _ = state.notifier.notify(&message.sender, &message.subject);
            }
        }
    });
}
