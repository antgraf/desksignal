//! Assistant window commands. Chat bodies and keys are not logged.
//! Event create and SMS send run only after the user confirms.

use desksignal_core::{clear_chat_key, save_chat_key, AssistantSnapshot, Settings};
use tauri::{AppHandle, Manager, State};

use crate::AppState;

fn settings_of(state: &AppState) -> Result<Settings, String> {
    state
        .settings
        .lock()
        .map(|m| m.current.clone())
        .map_err(|_| "Settings are unavailable.".to_string())
}

fn snapshot(state: &AppState) -> Result<AssistantSnapshot, String> {
    state.sync_chat();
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
    state.invalidate_sharing();
    save_chat_key(state.secrets.as_ref(), &key).map_err(|err| err.to_string())?;
    snapshot(&state)
}

#[tauri::command]
pub fn assistant_clear_key(state: State<AppState>) -> Result<AssistantSnapshot, String> {
    let _guard = crate::settings::lock_configuration(&state)?;
    state.invalidate_sharing();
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
        let authority = state.plugins.authority();
        state.sync_chat();
        let mut texts = desksignal_core::TextAccess::default();
        let mut targets = vec![];
        for v in state.plugins.snapshot().1.into_iter().filter(|v| v.chat) {
            let Some(h) = v.connection_handle else {
                continue;
            };
            let events = state.scoped(&h, |db, c, _| {
                desksignal_core::plugins::storage::recent(db, c)
            })?;
            texts.events.get_or_insert_with(Vec::new).extend(events);
            if let Some((id, name, key)) = state.plugins.selected(&h) {
                targets.push((h, id, format!("{} · {}", v.name, name), key));
            }
        }
        if let Some(events) = texts.events.as_mut() {
            events.sort_by(|a, b| b.id.cmp(&a.id));
        }
        if targets.len() == 1 {
            texts.target = targets.pop();
        }
        let result = state.assistant.ask(
            &texts,
            || state.plugins.authority() == authority,
            &mail,
            state.calendar.as_ref(),
            &settings,
            &text,
        );
        if state.plugins.authority() != authority {
            state.assistant.clear();
            return Err("Sharing changed.".into());
        }
        result.map_err(|e| e.to_string())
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
        state.sync_chat();
        let (handle, selection, conversation_id, text) = state
            .assistant
            .pending_sms(&id)
            .map_err(|err| err.to_string())?;
        state.assistant.dismiss(&id).map_err(|e| e.to_string())?;
        if !state
            .plugins
            .selected(&handle)
            .is_some_and(|(thread, _, key)| thread == conversation_id && key == selection)
        {
            return Err("Selection changed. Open the conversation again.".into());
        }
        let result = state
            .plugins
            .send(&handle, &conversation_id, &selection, &text)?;
        let note = if result == "unknown" {
            "Not confirmed. It may have been sent. Check the conversation before sending again."
                .to_string()
        } else {
            format!("Send status: {}.", result)
        };
        state
            .assistant
            .record_send(&note)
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
