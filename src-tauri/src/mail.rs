//! Gmail commands share one background synchronization path.

use desksignal_core::{google_setup, MailRule, MailRuleAction, MailSnapshot, Notifier};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::AppState;

async fn worker<T: Send + 'static>(
    app: AppHandle,
    action: impl FnOnce(&AppState) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || action(&app.state::<AppState>()))
        .await
        .map_err(|_| "The Gmail worker stopped.".to_string())?
}

#[tauri::command]
pub fn google_configured() -> bool {
    google_setup::configured()
}

#[tauri::command]
pub fn google_has_client_secret(state: State<AppState>) -> Result<bool, String> {
    google_setup::has_client_secret(state.secrets.as_ref()).map_err(|err| err.to_string())
}

#[tauri::command]
pub fn google_save_client_secret(state: State<AppState>, secret: String) -> Result<(), String> {
    google_setup::save_client_secret(state.secrets.as_ref(), &secret).map_err(|err| err.to_string())
}

#[tauri::command]
pub fn google_clear_client_secret(state: State<AppState>) -> Result<(), String> {
    google_setup::clear_client_secret(state.secrets.as_ref()).map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn connect_google(
    app: AppHandle,
    gmail: bool,
    events: bool,
    cloud_mail: bool,
) -> Result<String, String> {
    let handle = app.clone();
    worker(app, move |state| {
        let report = google_setup::connect(
            state.secrets.as_ref(),
            &state.calendar,
            &state.mail,
            gmail,
            events,
            cloud_mail,
            crate::platform::open_url,
        )
        .map_err(|e| e.to_string())?;
        if gmail {
            tauri::async_runtime::spawn_blocking(move || {
                let _ = sync_mail(&handle.state::<AppState>());
            });
        }
        Ok(report)
    })
    .await
}

fn snapshot(state: &AppState) -> Result<MailSnapshot, String> {
    let db = state
        .db
        .lock()
        .map_err(|_| "The database is unavailable.")?;
    state.mail.snapshot(&db).map_err(|err| err.to_string())
}

#[tauri::command]
pub fn mail_snapshot(state: State<AppState>) -> Result<MailSnapshot, String> {
    snapshot(&state)
}

#[tauri::command]
pub async fn mail_save_client(
    app: AppHandle,
    email: String,
    client_id: String,
    client_secret: String,
) -> Result<(), String> {
    worker(app, move |state| {
        state
            .mail
            .save_client(&email, &client_id, &client_secret)
            .map_err(|err| err.to_string())
    })
    .await
}

#[tauri::command]
pub async fn mail_begin_oauth(app: AppHandle) -> Result<String, String> {
    worker(app, |state| {
        let url = state.mail.begin_oauth().map_err(|err| err.to_string())?;
        crate::platform::open_url(&url)
            .map_err(|_| "Could not open the browser for Google sign-in.".to_string())?;
        Ok(url)
    })
    .await
}

#[tauri::command]
pub async fn mail_connect_app_password(
    app: AppHandle,
    email: String,
    password: String,
) -> Result<(), String> {
    worker(app, move |state| {
        state
            .mail
            .connect_app_password(&email, &password)
            .map_err(|err| err.to_string())?;
        sync_mail(state)
    })
    .await
}

#[tauri::command]
pub async fn mail_refresh(app: AppHandle) -> Result<MailSnapshot, String> {
    worker(app, |state| {
        sync_mail(state)?;
        snapshot(state)
    })
    .await
}

#[tauri::command]
pub async fn mail_disconnect(app: AppHandle) -> Result<(), String> {
    worker(app.clone(), move |state| {
        // Serialize against the whole assistant turn, including tool rounds.
        let _guard = crate::settings::lock_configuration(state)?;
        state.assistant.clear();
        let _ = app.emit("assistant-cleared", ());
        state.mail.disconnect().map_err(|err| err.to_string())
    })
    .await
}

#[tauri::command]
pub fn mail_one_click_rule(
    state: State<AppState>,
    account: String,
    sender: String,
    action: String,
) -> Result<MailRule, String> {
    let action = MailRuleAction::parse(&action).map_err(|err| err.to_string())?;
    let db = state
        .db
        .lock()
        .map_err(|_| "The database is unavailable.")?;
    state
        .mail
        .add_one_click_rule(&db, &account, &sender, action)
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn mail_delete_rule(state: State<AppState>, account: String, id: i64) -> Result<(), String> {
    let db = state
        .db
        .lock()
        .map_err(|_| "The database is unavailable.")?;
    state
        .mail
        .delete_rule(&db, &account, id)
        .map_err(|err| err.to_string())
}

fn sync_mail(state: &AppState) -> Result<(), String> {
    state
        .mail
        .poll(&state.db, |message| {
            let enabled = state
                .settings
                .lock()
                .map(|m| m.current.notifications_enabled)
                .unwrap_or(false);
            if enabled {
                let prompt = if message.otp.is_some() {
                    "Open DeskSignal to copy the code."
                } else {
                    "Open DeskSignal to read a new message."
                };
                let _ = state.notifier.notify("Gmail", prompt);
            }
        })
        .map_err(|err| err.to_string())
}

pub fn start_poll(app: AppHandle) {
    std::thread::spawn(move || loop {
        let Some(state) = app.try_state::<AppState>() else {
            break;
        };
        let _ = sync_mail(&state); // Errors are exposed by mail_snapshot.
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            if state.mail.waiting_for_google() {
                break;
            }
        }
    });
}
