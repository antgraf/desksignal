mod platform;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use desksignal_core::{
    app_data_dir, database_path, load_settings, resolve_helper_path, save_settings, Autostart,
    HelperSnapshot, HelperSupervisor, Notifier, Settings, Tray,
};
use rusqlite::Connection;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, State, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

use platform::{KeyringSecrets, TauriAutostart, TauriNotifier, TauriTray};

struct AppState {
    db: Mutex<Connection>,
    settings: Arc<Mutex<Settings>>,
    helper: HelperSupervisor,
    tray: TauriTray,
    autostart: TauriAutostart,
    notifier: TauriNotifier,
    // Held so the secrets port stays part of the running app. M1 does not store keys yet.
    _secrets: KeyringSecrets,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    settings: Settings,
    helper: HelperSnapshot,
    launch_at_login: bool,
    data_dir: String,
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
    let launch_at_login = state.autostart.is_enabled().unwrap_or(settings.launch_at_login);
    let data_dir = app_data_dir()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    publish_tray(&state);
    Ok(Snapshot {
        settings,
        helper: state.helper.snapshot(),
        launch_at_login,
        data_dir,
    })
}

#[tauri::command]
fn refresh_status(state: State<AppState>) -> Result<HelperSnapshot, String> {
    let snapshot = state.helper.refresh_status().map_err(|err| err.to_string())?;
    let _ = state.tray.set_status(&snapshot.tray_label);
    Ok(snapshot)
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
    state
        .notifier
        .notify("DeskSignal", "Notifications are working.")
        .map_err(|err| err.to_string())
}

fn stop_helper(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        state.helper.shutdown();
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
            let data_dir = app_data_dir().map_err(|err| err.to_string())?;
            std::fs::create_dir_all(&data_dir).map_err(|err| err.to_string())?;
            let db = desksignal_core::open_database(&database_path(&data_dir)).map_err(|err| err.to_string())?;
            let settings = load_settings(&db).map_err(|err| err.to_string())?;

            let handle = app.handle().clone();
            let autostart = TauriAutostart::new(handle.clone());
            // Keep the OS launch setting aligned with what SQLite already stored.
            let _ = autostart.set_enabled(settings.launch_at_login);

            let settings_handle = Arc::new(Mutex::new(settings.clone()));
            let settings_lookup = Arc::clone(&settings_handle);
            let helper = HelperSupervisor::start(
                move || {
                    let settings = settings_lookup.lock().ok()?.clone();
                    locate_helper(&settings)
                },
                vec!["--stdio".into()],
            );

            let show = MenuItem::with_id(app, "show", "Open DeskSignal", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;
            let icon = app.default_window_icon().cloned();
            let mut tray = TrayIconBuilder::with_id("main")
                .menu(&menu)
                .tooltip("DeskSignal")
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => show_main(app),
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

            let state = AppState {
                db: Mutex::new(db),
                settings: settings_handle,
                helper,
                tray: TauriTray::new(handle.clone()),
                autostart,
                notifier: TauriNotifier::new(handle),
                _secrets: KeyringSecrets,
            };
            publish_tray(&state);
            app.manage(state);

            if let Some(window) = app.get_webview_window("main") {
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
            save_app_settings,
            test_notification
        ])
        .build(tauri::generate_context!())
        .expect("DeskSignal failed to start")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                stop_helper(app);
            }
        });
}
