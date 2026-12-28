//! Assistant window commands. Chat bodies and keys are not logged.
//! Event create and SMS send run only after the user confirms.

use desksignal_core::{clear_chat_key, save_chat_key, AssistantSnapshot, Settings};
use tauri::{AppHandle, Manager, State};

use crate::AppState;

fn settings_of(state: &AppState) -> Result<Settings, String> {
    state
        .settings
        .lock()
        .map(|settings| settings.clone())
        .map_err(|_| "Settings are unavailable.".to_string())
}

fn resolve_account_path(
    state: &AppState,
    account_path: &str,
    conversation_id: &str,
) -> Result<String, String> {
    if !account_path.trim().is_empty() {
        return Ok(account_path.trim().to_string());
    }
    let matches: Vec<_> = state
        .helper
        .list_conversations(50)
        .map_err(|err| err.to_string())?
        .into_iter()
        .filter(|conversation| conversation.conversation_id == conversation_id)
        .collect();
    match matches.as_slice() {
        [conversation] => Ok(conversation.account_path.clone()),
        [] => Err("That conversation is not available. Open it in DeskSignal and send from there.".into()),
        _ => Err("More than one account has that conversation. Open it in DeskSignal and send from there.".into()),
    }
}

fn snapshot(state: &AppState) -> Result<AssistantSnapshot, String> {
    let settings = settings_of(state)?;
    state
        .assistant
        .snapshot(&settings)
        .map_err(|err| err.to_string())
}

pub fn show_assistant_window(app: &AppHandle) -> Result<(), String> {
    let Some(window) = app.get_webview_window("assistant") else {
        return Err("The assistant window is not available.".into());
    };
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
    Ok(())
}

#[tauri::command]
pub fn assistant_snapshot(state: State<AppState>) -> Result<AssistantSnapshot, String> {
    snapshot(&state)
}

#[tauri::command]
pub fn assistant_save_key(
    state: State<AppState>,
    key: String,
) -> Result<AssistantSnapshot, String> {
    let _guard = crate::settings::lock_configuration(&state)?;
    save_chat_key(state.secrets.as_ref(), &key).map_err(|err| err.to_string())?;
    snapshot(&state)
}

#[tauri::command]
pub fn assistant_clear_key(state: State<AppState>) -> Result<AssistantSnapshot, String> {
    let _guard = crate::settings::lock_configuration(&state)?;
    clear_chat_key(state.secrets.as_ref()).map_err(|err| err.to_string())?;
    snapshot(&state)
}

#[tauri::command]
pub fn assistant_clear(state: State<AppState>) -> Result<AssistantSnapshot, String> {
    state.assistant.clear();
    snapshot(&state)
}

#[tauri::command]
pub async fn assistant_ask(app: AppHandle, text: String) -> Result<AssistantSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let _guard = crate::settings::lock_configuration(&state)?;
        let settings = settings_of(&state)?;
        state.assistant.configure(state.secrets.clone(), &settings);
        let mail = {
            let db = state
                .db
                .lock()
                .map_err(|_| "The database is unavailable.".to_string())?;
            state
                .mail
                .assistant_mail(&db, 20)
                .map_err(|err| err.to_string())?
        };
        state
            .assistant
            .ask(&state.db, &mail, state.calendar.as_ref(), &settings, &text)
            .map_err(|err| err.to_string())
    })
    .await
    .map_err(|_| "The assistant worker stopped.".to_string())?
}

#[tauri::command]
pub fn assistant_dismiss(state: State<AppState>, id: String) -> Result<AssistantSnapshot, String> {
    state
        .assistant
        .dismiss(&id)
        .map_err(|err| err.to_string())?;
    snapshot(&state)
}

#[tauri::command]
pub fn assistant_confirm_event(
    state: State<AppState>,
    id: String,
) -> Result<AssistantSnapshot, String> {
    let _guard = crate::settings::lock_configuration(&state)?;
    state
        .assistant
        .confirm_event(&id, &state.db, state.calendar.as_ref())
        .map_err(|err| err.to_string())?;
    snapshot(&state)
}

#[tauri::command]
pub async fn assistant_confirm_sms(
    app: AppHandle,
    id: String,
) -> Result<AssistantSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let _guard = crate::settings::lock_configuration(&state)?;
        let (account_path, conversation_id, text) = state
            .assistant
            .pending_sms(&id)
            .map_err(|err| err.to_string())?;
        let account_path = resolve_account_path(&state, &account_path, &conversation_id)?;
        // One attempt only. An `unknown` result is not sent again here.
        let result = state
            .helper
            .send(&account_path, &conversation_id, &text)
            .map_err(|err| err.to_string())?;
        let note = if result.status == "unknown" {
            "Not confirmed. It may have been sent. Check the conversation before sending again."
                .to_string()
        } else {
            format!("Send status: {}.", result.status)
        };
        state
            .assistant
            .finish_sms(&id, &note)
            .map_err(|err| err.to_string())?;
        snapshot(&state)
    })
    .await
    .map_err(|_| "The assistant worker stopped.".to_string())?
}

#[tauri::command]
pub fn open_assistant(app: AppHandle) -> Result<(), String> {
    show_assistant_window(&app)
}
