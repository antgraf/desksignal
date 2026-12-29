mod chat;
mod filter;
mod mail;
mod plugins;
use desksignal_core::plugins::Registry;
use plugins::*;
mod platform;
mod settings;

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

use desksignal_core::{
    app_data_dir, create_with_reminder, database_path, fire_due_reminders, list_reminders,
    load_oauth_client, schedule_event_reminder, utc_now_rfc3339, AssistantRuntime, Autostart,
    CalendarCreation, CalendarEvent, CalendarProvider, CalendarReminder, FilterEngine,
    GoogleCalendar, GoogleEndpoints, MailRuntime, NewCalendarEvent, Notifier, Settings,
    SettingsManager, Tray, SETTINGS_SCHEMA,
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
    // A chat turn reads the vault on each tool round. Keep its endpoint and key together.
    configuration: Mutex<()>,
    pub(crate) db: Mutex<Connection>,
    pub(crate) settings: Arc<Mutex<SettingsManager>>,
    plugins: Registry,
    config_revision: AtomicU64,
    chat_revision: Mutex<u64>,
    tray: TauriTray,
    autostart: TauriAutostart,
    pub(crate) notifier: TauriNotifier,
    pub(crate) secrets: Arc<KeyringSecrets>,
    calendar: Arc<GoogleCalendar>,
    pub(crate) mail: MailRuntime,
    pub(crate) filter: Arc<FilterEngine>,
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
    schema: &'static serde_json::Value,
    settings_warnings: Vec<String>,
    settings: Settings,
    plugins: Vec<desksignal_core::plugins::View>,
    plugins_revision: u64,
    config_revision: u64,
    chat_destination: Option<String>,
    launch_at_login: bool,
    data_dir: String,
    messages_risk_acknowledged: bool,
}

fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn publish_tray(state: &AppState) {
    let (_, views) = state.plugins.snapshot();
    let mut label = "DeskSignal".to_string();
    for v in views.iter().filter(|v| v.connection_handle.is_some()) {
        label.push_str(&format!(" · {}", v.name));
    }
    label = label.chars().take(60).collect();
    let _ = state.tray.set_status(&label);
}

#[tauri::command]
fn get_snapshot(state: State<AppState>) -> Result<Snapshot, String> {
    let (settings, settings_warnings, config_revision) = state
        .settings
        .lock()
        .map(|m| {
            (
                m.current.clone(),
                m.warnings.clone(),
                state
                    .config_revision
                    .load(std::sync::atomic::Ordering::SeqCst),
            )
        })
        .map_err(|_| "Settings are unavailable.".to_string())?;
    let launch_at_login = state
        .autostart
        .is_enabled()
        .unwrap_or(settings.launch_at_login);
    let data_dir = app_data_dir()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    let (plugins_revision, plugins) = state.plugins.snapshot();
    let messages_risk_acknowledged = plugins
        .iter()
        .any(|p| p.id == "google.messages" && p.phase != "invalid")
        && state
            .db
            .lock()
            .ok()
            .and_then(|db| desksignal_core::messages_risk_acknowledged(&db).ok())
            .unwrap_or(false);
    let chat_destination = destination(&settings);
    publish_tray(&state);
    Ok(Snapshot {
        settings,
        schema: &SETTINGS_SCHEMA,
        settings_warnings,
        plugins,
        plugins_revision,
        config_revision,
        chat_destination,
        launch_at_login,
        data_dir,
        messages_risk_acknowledged,
    })
}

#[tauri::command]
fn acknowledge_messages_risk(state: State<AppState>) -> Result<(), String> {
    let db = state
        .db
        .lock()
        .map_err(|_| "The database is unavailable.".to_string())?;
    desksignal_core::acknowledge_messages_risk(&db).map_err(|err| err.to_string())
}

#[tauri::command]
fn test_notification(state: State<AppState>) -> Result<(), String> {
    let settings = state
        .settings
        .lock()
        .map_err(|_| "Settings are unavailable.".to_string())?
        .current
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
        } else if has_client || desksignal_core::google_setup::configured() {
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
    state
        .calendar
        .save_client(&client_id, &client_secret)
        .map_err(|err| err.to_string())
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
) -> Result<CalendarCreation, String> {
    create_with_reminder(
        state.calendar.as_ref(),
        &state.db,
        NewCalendarEvent {
            title,
            description,
            start,
            end,
        },
        reminder_minutes,
    )
    .map_err(|err| err.to_string())
}

#[tauri::command]
fn retry_calendar_reminder(
    state: State<AppState>,
    event: CalendarEvent,
    reminder_minutes: i64,
) -> Result<(), String> {
    schedule_event_reminder(&state.db, state.calendar.id(), &event, reminder_minutes)
        .map_err(|err| err.to_string())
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
            .map(|m| m.current.notifications_enabled)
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

fn stop_plugins(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        state.plugins.shutdown();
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
            let mut manager =
                SettingsManager::open(&data_dir, &db).map_err(|err| err.to_string())?;
            let handle = app.handle().clone();
            let autostart = TauriAutostart::new(handle.clone());
            manager.initialize_startup(&autostart);
            let settings = manager.current.clone();

            let (event_tx, event_rx) = std::sync::mpsc::sync_channel(256);
            let plugins = if plugins::elevated() {
                Registry::default()
            } else {
                std::env::current_exe()
                    .ok()
                    .and_then(|f| {
                        f.parent()
                            .map(|dir| Registry::start(&dir.join("plugins"), event_tx))
                    })
                    .unwrap_or_default()
            };
            let settings_handle = Arc::new(Mutex::new(manager));

            let show = MenuItem::with_id(app, "show", "Open DeskSignal", true, None::<&str>)?;
            let assistant =
                MenuItem::with_id(app, "assistant", "Open assistant", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &assistant, &quit])?;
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
                    "quit" => {
                        stop_plugins(app);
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
            let filter = Arc::new(
                FilterEngine::production(secrets.clone()).with_settings(settings_handle.clone()),
            );
            let assistant = AssistantRuntime::production(secrets.clone(), &settings);
            let state = AppState {
                configuration: Mutex::new(()),
                db: Mutex::new(db),
                settings: settings_handle,
                plugins,
                config_revision: AtomicU64::new(1),
                chat_revision: Mutex::new(0),
                tray: TauriTray::new(handle.clone()),
                autostart,
                notifier: TauriNotifier::new(handle.clone()),
                secrets: secrets.clone(),
                calendar: Arc::new(calendar),
                mail: MailRuntime::new(secrets).with_filter(filter.clone()),
                filter,
                assistant,
            };
            publish_tray(&state);
            app.manage(state);
            // Startup events queue until the database and notifier are ready.
            listen_plugins(handle.clone(), event_rx);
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
            settings::get_theme,
            plugin_control,
            plugin_data,
            plugin_sharing,
            delete_plugin_data,
            sms_one_click_rule,
            sms_delete_rule,
            list_conversations,
            list_messages,
            send_reply,
            acknowledge_messages_risk,
            settings::save_app_settings,
            settings::import_settings,
            settings::export_settings,
            settings::reset_settings,
            test_notification,
            open_google_setup_link,
            calendar_status,
            save_calendar_client,
            connect_google_calendar,
            disconnect_google_calendar,
            list_calendar_events,
            create_calendar_event,
            retry_calendar_reminder,
            list_calendar_reminders,
            mail::google_configured,
            mail::google_has_client_secret,
            mail::google_save_client_secret,
            mail::google_clear_client_secret,
            mail::connect_google,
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
                stop_plugins(app);
            }
        });
}
