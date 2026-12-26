mod chat;
mod filter;
mod mail;
mod platform;

use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use desksignal_core::{
    app_data_dir, database_path, fire_due_reminders, insert_reminder, list_reminders,
    list_sms_events, load_oauth_client, load_settings, reminder_fire_at, resolve_helper_path,
    save_oauth_client, save_settings, triage_sms, utc_now_rfc3339, AssistantRuntime, Autostart,
    CalendarEvent, CalendarProvider, CalendarReminder, Conversation, FilterEngine, GoogleCalendar,
    GoogleEndpoints, HelperEvent, HelperSnapshot, HelperSupervisor, MailRuntime, NewCalendarEvent,
    NewReminder, Notifier, SendResult, Settings, SmsMessage, StoredSmsEvent, Tray,
};
use rusqlite::Connection;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, State, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

use platform::{
    open_setup_link, open_url, register_windows_toast_identity, KeyringSecrets, TauriAutostart,
    TauriNotifier, TauriTray,
};

pub(crate) struct AppState {
    pub(crate) db: Mutex<Connection>,
    pub(crate) settings: Arc<Mutex<Settings>>,
    helper: HelperSupervisor,
    tray: TauriTray,
    autostart: TauriAutostart,
    pub(crate) notifier: TauriNotifier,
    pub(crate) secrets: Arc<KeyringSecrets>,
    calendar: Arc<GoogleCalendar>,
    pub(crate) mail: MailRuntime,
    pub(crate) filter: FilterEngine,
    pub(crate) assistant: AssistantRuntime,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct CalendarStatus {
    provider: String,
    has_client: bool,
    connected: bool,
    detail: Option<String>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    settings: Settings,
    helper: HelperSnapshot,
    launch_at_login: bool,
    data_dir: String,
    events: Vec<StoredSmsEvent>,
}

fn current_exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(PathBuf::from)
}

fn locate_helper(settings: &Settings) -> Option<PathBuf> {
    let cwd = std::env::current_dir().ok();
    resolve_helper_path(
        settings.helper_override(),
        current_exe_dir().as_deref(),
        cwd.as_deref(),
    )
}

fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn publish_tray(state: &AppState) {
    let label = state.helper.snapshot().tray_label;
    let _ = state.tray.set_status(&label);
}

#[tauri::command]
fn get_snapshot(state: State<AppState>) -> Result<Snapshot, String> {
    let settings = state
        .settings
        .lock()
        .map_err(|_| "Settings are unavailable.".to_string())?
        .clone();
    let launch_at_login = state
        .autostart
        .is_enabled()
        .unwrap_or(settings.launch_at_login);
    let data_dir = app_data_dir()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    let events = {
        let db = state
            .db
            .lock()
            .map_err(|_| "The database is unavailable.".to_string())?;
        list_sms_events(&db, 30).map_err(|err| err.to_string())?
    };
    publish_tray(&state);
    Ok(Snapshot {
        settings,
        helper: state.helper.snapshot(),
        launch_at_login,
        data_dir,
        events,
    })
}

#[tauri::command]
fn refresh_status(state: State<AppState>) -> Result<HelperSnapshot, String> {
    let snapshot = state
        .helper
        .refresh_status()
        .map_err(|err| err.to_string())?;
    let _ = state.tray.set_status(&snapshot.tray_label);
    Ok(snapshot)
}

#[tauri::command]
fn show_messages(state: State<AppState>) -> Result<(), String> {
    state.helper.show().map_err(|err| err.to_string())
}

#[tauri::command]
fn hide_messages(state: State<AppState>) -> Result<(), String> {
    state.helper.hide().map_err(|err| err.to_string())
}

#[tauri::command]
fn sign_out_messages(state: State<AppState>) -> Result<(), String> {
    state.helper.sign_out().map_err(|err| err.to_string())
}

#[tauri::command]
fn list_conversations(state: State<AppState>) -> Result<Vec<Conversation>, String> {
    state
        .helper
        .list_conversations(25)
        .map_err(|err| err.to_string())
}

#[tauri::command]
fn list_messages(
    state: State<AppState>,
    conversation_id: String,
) -> Result<Vec<SmsMessage>, String> {
    state
        .helper
        .list_messages(&conversation_id, 25)
        .map_err(|err| err.to_string())
}

#[tauri::command]
fn send_reply(
    state: State<AppState>,
    conversation_id: String,
    text: String,
) -> Result<SendResult, String> {
    // One attempt only. An `unknown` result is returned to the UI and is not sent again here.
    state
        .helper
        .send(&conversation_id, &text)
        .map_err(|err| err.to_string())
}

#[tauri::command]
fn save_app_settings(state: State<AppState>, settings: Settings) -> Result<Settings, String> {
    let saved = {
        let db = state
            .db
            .lock()
            .map_err(|_| "The database is unavailable.".to_string())?;
        save_settings(&db, &settings).map_err(|err| err.to_string())?
    };
    state
        .autostart
        .set_enabled(saved.launch_at_login)
        .map_err(|err| err.to_string())?;
    *state
        .settings
        .lock()
        .map_err(|_| "Settings are unavailable.".to_string())? = saved.clone();
    state.assistant.configure(state.secrets.clone(), &saved);
    Ok(saved)
}

#[tauri::command]
fn test_notification(state: State<AppState>) -> Result<(), String> {
    let settings = state
        .settings
        .lock()
        .map_err(|_| "Settings are unavailable.".to_string())?
        .clone();
    if !settings.notifications_enabled {
        return Err("Notifications are turned off in settings.".into());
    }
    register_windows_toast_identity().map_err(|err| err.to_string())?;
    state
        .notifier
        .notify("DeskSignal", "Notifications are working.")
        .map_err(|err| err.to_string())
}

#[tauri::command]
fn open_google_setup_link(url: String) -> Result<(), String> {
    open_setup_link(&url).map_err(|err| err.to_string())
}

fn calendar_status_of(state: &AppState) -> Result<CalendarStatus, String> {
    let has_client = load_oauth_client(state.secrets.as_ref())
        .map_err(|err| err.to_string())?
        .is_some();
    let connected = state
        .calendar
        .is_connected()
        .map_err(|err| err.to_string())?;
    Ok(CalendarStatus {
        provider: state.calendar.id().to_string(),
        has_client,
        connected,
        detail: if connected {
            None
        } else if has_client {
            Some("Connect Google Calendar to create events.".into())
        } else {
            Some("Save a Google Desktop OAuth client, then connect.".into())
        },
    })
}

#[tauri::command]
fn calendar_status(state: State<AppState>) -> Result<CalendarStatus, String> {
    calendar_status_of(&state)
}

#[tauri::command]
fn save_calendar_client(
    state: State<AppState>,
    client_id: String,
    client_secret: String,
) -> Result<(), String> {
    let secret = if client_secret.trim().is_empty() {
        load_oauth_client(state.secrets.as_ref())
            .map_err(|err| err.to_string())?
            .map(|client| client.client_secret)
            .unwrap_or_default()
    } else {
        client_secret
    };
    save_oauth_client(state.secrets.as_ref(), &client_id, &secret).map_err(|err| err.to_string())
}

#[tauri::command]
async fn connect_google_calendar(state: State<'_, AppState>) -> Result<CalendarStatus, String> {
    let calendar = Arc::clone(&state.calendar);
    let pending = calendar.begin_connect().map_err(|err| err.to_string())?;
    open_url(&pending.authorization_url).map_err(|err| err.to_string())?;
    tauri::async_runtime::spawn_blocking(move || calendar.finish_connect(pending))
        .await
        .map_err(|_| "Google Calendar sign-in stopped.".to_string())?
        .map_err(|err| err.to_string())?;
    calendar_status_of(&state)
}

#[tauri::command]
fn disconnect_google_calendar(state: State<AppState>) -> Result<CalendarStatus, String> {
    state.calendar.disconnect().map_err(|err| err.to_string())?;
    calendar_status_of(&state)
}

#[tauri::command]
fn list_calendar_events(state: State<AppState>) -> Result<Vec<CalendarEvent>, String> {
    state
        .calendar
        .list_upcoming(20)
        .map_err(|err| err.to_string())
}

#[tauri::command]
fn create_calendar_event(
    state: State<AppState>,
    title: String,
    description: String,
    start: String,
    end: String,
    reminder_minutes: i64,
) -> Result<CalendarEvent, String> {
    let created = state
        .calendar
        .create_event(&NewCalendarEvent {
            title,
            description,
            start,
            end,
        })
        .map_err(|err| err.to_string())?;
    let fire_at =
        reminder_fire_at(&created.start, reminder_minutes).map_err(|err| err.to_string())?;
    let db = state
        .db
        .lock()
        .map_err(|_| "The database is unavailable.".to_string())?;
    insert_reminder(
        &db,
        &NewReminder {
            provider: state.calendar.id().to_string(),
            event_id: created.id.clone(),
            title: created.title.clone(),
            fire_at,
        },
    )
    .map_err(|err| err.to_string())?;
    Ok(created)
}

#[tauri::command]
fn list_calendar_reminders(state: State<AppState>) -> Result<Vec<CalendarReminder>, String> {
    let db = state
        .db
        .lock()
        .map_err(|_| "The database is unavailable.".to_string())?;
    list_reminders(&db, 30).map_err(|err| err.to_string())
}

fn start_reminder_loop(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(5));
        let Some(state) = app.try_state::<AppState>() else {
            continue;
        };
        let enabled = state
            .settings
            .lock()
            .map(|settings| settings.notifications_enabled)
            .unwrap_or(false);
        if enabled {
            let _ = register_windows_toast_identity();
        }
        let now = utc_now_rfc3339();
        let db = state.db.lock();
        if let Ok(db) = db {
            let _ = fire_due_reminders(&db, &state.notifier, enabled, &now);
        }
    });
}

fn stop_helper(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        state.helper.shutdown();
    }
}

fn handle_helper_event(app: &AppHandle, event: HelperEvent) {
    // The helper can emit before setup finishes managing state.
    let mut state = app.try_state::<AppState>();
    for _ in 0..50 {
        if state.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        state = app.try_state::<AppState>();
    }
    let Some(state) = state else {
        return;
    };
    match event {
        HelperEvent::Message(message) => {
            let triaged = triage_sms(&state.db, &state.filter, &message)
                .ok()
                .flatten();
            let _ = state.filter.retry_queue(&state.db);
            let notifications = state
                .settings
                .lock()
                .map(|settings| settings.notifications_enabled)
                .unwrap_or(false);
            if let Some(event) = triaged {
                let action = state
                    .db
                    .lock()
                    .ok()
                    .and_then(|db| desksignal_core::list_sms_events(&db, 50).ok())
                    .and_then(|events| events.into_iter().find(|row| row.id == event.id))
                    .map(|row| row.action)
                    .unwrap_or(event.action);
                if notifications && action != "silence" {
                    // The notification shows the sender and text. Message text is not written to logs.
                    let _ = state.notifier.notify(&message.from, &message.text);
                }
            }
        }
        HelperEvent::State(_) | HelperEvent::Fatal(_) | HelperEvent::Stopped => {
            publish_tray(&state)
        }
        HelperEvent::Warning { .. } => {}
    }
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![]),
        ))
        .setup(|app| {
            let _ = register_windows_toast_identity();
            let data_dir = app_data_dir().map_err(|err| err.to_string())?;
            std::fs::create_dir_all(&data_dir).map_err(|err| err.to_string())?;
            let db = desksignal_core::open_database(&database_path(&data_dir))
                .map_err(|err| err.to_string())?;
            let settings = load_settings(&db).map_err(|err| err.to_string())?;

            let handle = app.handle().clone();
            let autostart = TauriAutostart::new(handle.clone());
            let _ = autostart.set_enabled(settings.launch_at_login);

            let (event_tx, event_rx) = mpsc::channel::<HelperEvent>();
            let event_app = handle.clone();
            std::thread::spawn(move || {
                while let Ok(event) = event_rx.recv() {
                    handle_helper_event(&event_app, event);
                }
            });

            let settings_handle = Arc::new(Mutex::new(settings.clone()));
            let settings_lookup = Arc::clone(&settings_handle);
            let helper = HelperSupervisor::start_with_events(
                move || {
                    let settings = settings_lookup.lock().ok()?.clone();
                    locate_helper(&settings)
                },
                vec!["--stdio".into()],
                move |event| {
                    let _ = event_tx.send(event);
                },
            );

            let show = MenuItem::with_id(app, "show", "Open DeskSignal", true, None::<&str>)?;
            let assistant =
                MenuItem::with_id(app, "assistant", "Open assistant", true, None::<&str>)?;
            let sign_in =
                MenuItem::with_id(app, "sign-in", "Open Google Messages", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &assistant, &sign_in, &quit])?;
            let icon = app.default_window_icon().cloned();
            let mut tray = TrayIconBuilder::with_id("main")
                .menu(&menu)
                .tooltip("DeskSignal")
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => show_main(app),
                    "assistant" => {
                        let _ = chat::show_assistant_window(app);
                    }
                    "sign-in" => {
                        show_main(app);
                        if let Some(state) = app.try_state::<AppState>() {
                            let _ = state.helper.show();
                        }
                    }
                    "quit" => {
                        stop_helper(app);
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main(tray.app_handle());
                    }
                });
            if let Some(icon) = icon {
                tray = tray.icon(icon);
            }
            tray.build(app)?;

            let secrets = Arc::new(KeyringSecrets);
            let calendar = GoogleCalendar::new(secrets.clone(), GoogleEndpoints::production())
                .map_err(|err| err.to_string())?;
            let filter = FilterEngine::production(secrets.clone());
            let assistant = AssistantRuntime::production(secrets.clone(), &settings);
            let state = AppState {
                db: Mutex::new(db),
                settings: settings_handle,
                helper,
                tray: TauriTray::new(handle.clone()),
                autostart,
                notifier: TauriNotifier::new(handle.clone()),
                secrets: secrets.clone(),
                calendar: Arc::new(calendar),
                mail: MailRuntime::new(secrets),
                filter,
                assistant,
            };
            publish_tray(&state);
            app.manage(state);
            start_reminder_loop(handle.clone());
            mail::start_poll(handle);

            if let Some(window) = app.get_webview_window("main") {
                let window_handle = window.clone();
                window.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = window_handle.hide();
                    }
                });
            }
            if let Some(window) = app.get_webview_window("assistant") {
                let window_handle = window.clone();
                window.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = window_handle.hide();
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            refresh_status,
            show_messages,
            hide_messages,
            sign_out_messages,
            list_conversations,
            list_messages,
            send_reply,
            save_app_settings,
            test_notification,
            open_google_setup_link,
            calendar_status,
            save_calendar_client,
            connect_google_calendar,
            disconnect_google_calendar,
            list_calendar_events,
            create_calendar_event,
            list_calendar_reminders,
            mail::mail_snapshot,
            mail::mail_save_client,
            mail::mail_begin_oauth,
            mail::mail_connect_app_password,
            mail::mail_refresh,
            mail::mail_disconnect,
            mail::mail_one_click_rule,
            mail::mail_delete_rule,
            filter::filter_status,
            filter::filter_save_gateway_key,
            filter::filter_clear_gateway_key,
            filter::sms_list_rules,
            filter::sms_one_click_rule,
            filter::sms_delete_rule,
            chat::assistant_snapshot,
            chat::assistant_save_key,
            chat::assistant_clear_key,
            chat::assistant_clear,
            chat::assistant_ask,
            chat::assistant_dismiss,
            chat::assistant_confirm_event,
            chat::assistant_confirm_sms,
            chat::open_assistant
        ])
        .build(tauri::generate_context!())
        .expect("DeskSignal failed to start")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                stop_helper(app);
            }
        });
}
