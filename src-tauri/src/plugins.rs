use crate::AppState;
use desksignal_core::{
    one_click_sms_rule,
    plugins::{storage, Event, View},
    MailRuleAction, Notifier, Settings,
};
use serde_json::{json, Value};
use std::sync::{atomic::Ordering, mpsc};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
type Result<T> = std::result::Result<T, &'static str>;
const DB: &str = "Plugin history unavailable.";
const CHANGED: &str = "Sharing changed. Review the current settings.";

// Never automatically start installed native extensions with administrator rights.
#[cfg(windows)]
pub fn elevated() -> bool {
    unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() }
}
#[cfg(not(windows))]
pub fn elevated() -> bool {
    false
}

pub fn destination(s: &Settings) -> Option<String> {
    let raw = desksignal_core::completions_url(&s.chat_base_url).ok()?;
    let url = url::Url::parse(&raw).ok()?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || s.chat_model.trim().is_empty()
    {
        return None;
    }
    Some(format!("{} · {} · {}", s.chat_provider, s.chat_model, url))
}

impl AppState {
    pub fn invalidate_sharing(&self) {
        self.config_revision.fetch_add(1, Ordering::SeqCst);
        self.plugins.reset_sharing();
        self.sync_chat();
    }
    pub fn sync_chat(&self) {
        let mut seen = self.chat_revision.lock().unwrap();
        let now = self.plugins.authority();
        if *seen != now {
            self.assistant.clear();
            *seen = now;
        }
    }
    pub fn scoped<T>(
        &self,
        h: &str,
        f: impl FnOnce(&rusqlite::Connection, i64, &View) -> desksignal_core::Result<T>,
    ) -> Result<T> {
        self.plugins.receive(h, |view, g, target| {
            let db = self.db.lock().map_err(|_| DB)?;
            let c = storage::ensure(&db, view, g, target).map_err(|_| DB)?;
            f(&db, c, view).map_err(|_| DB)
        })
    }
}
#[tauri::command]
pub fn plugin_data(state: State<AppState>, handle: String) -> Result<Value> {
    state.scoped(&handle, |db, c, _| {
        Ok(json!({"events":storage::recent(db,c)?,"rules":storage::rules(db,c)?}))
    })
}
#[tauri::command]
pub fn sms_one_click_rule(
    state: State<AppState>,
    handle: String,
    sender: String,
    action: String,
) -> Result<()> {
    let rule = one_click_sms_rule(
        &sender,
        MailRuleAction::parse(&action).map_err(|_| "Invalid action")?,
    )
    .map_err(|_| "Invalid sender")?;
    state.scoped(&handle, |db, c, _| storage::change(db, c, Ok(rule)))
}
#[tauri::command]
pub fn sms_delete_rule(state: State<AppState>, handle: String, id: i64) -> Result<()> {
    state.scoped(&handle, |db, c, _| storage::change(db, c, Err(id)))
}
#[tauri::command]
pub fn delete_plugin_data(state: State<AppState>, confirmed: bool) -> Result<()> {
    if !confirmed {
        return Err("Confirmation required.");
    }
    state.invalidate_sharing();
    let db = state.db.lock().map_err(|_| DB)?;
    storage::delete(&db).map_err(|_| DB)
}
#[tauri::command]
pub fn plugin_sharing(
    state: State<AppState>,
    handle: String,
    chat: bool,
    filtering: bool,
    revision: u64,
) -> Result<()> {
    let adding = state.plugins.receive(&handle, |v, _, _| {
        Ok(chat && !v.chat || filtering && !v.filtering)
    })?;
    let _guard = if adding {
        Some(state.configuration.try_lock().map_err(|_| CHANGED)?)
    } else {
        None
    };
    let s = state.settings.lock().map_err(|_| CHANGED)?;
    if revision != state.config_revision.load(Ordering::SeqCst)
        || chat && destination(&s.current).is_none()
        || filtering && s.current.classifier_backend != "cloud"
    {
        return Err(CHANGED);
    }
    state.plugins.share(&handle, chat, filtering)?;
    drop(s);
    state.sync_chat();
    state.scoped(&handle, |db, c, _| {
        db.execute(
            "UPDATE plugin_messages SET pending_grant=NULL WHERE connection_id=?",
            [c],
        )?;
        Ok(())
    })
}

async fn worker<T: Send + 'static>(
    app: AppHandle,
    f: impl FnOnce(&AppState) -> Result<T> + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(move || f(&app.state::<AppState>()))
        .await
        .map_err(|_| "Plugin worker stopped.")?
}
#[tauri::command]
pub async fn plugin_control(
    app: AppHandle,
    id: String,
    control: String,
    action: String,
) -> Result<()> {
    let method = match action.as_str() {
        "show" => "show",
        "hide" => "hide",
        "sign_out" => "sign_out",
        "retry" => "retry",
        _ => return Err("Unknown control"),
    };
    worker(app, move |s| s.plugins.control(&id, &control, method)).await
}
#[tauri::command]
pub async fn list_conversations(app: AppHandle, handle: String) -> Result<Value> {
    worker(app, move |s| s.plugins.conversations(&handle)).await
}
#[tauri::command]
pub async fn list_messages(
    app: AppHandle,
    handle: String,
    conversation_id: String,
) -> Result<Value> {
    worker(app, move |s| s.plugins.messages(&handle, &conversation_id)).await
}
#[tauri::command]
pub async fn send_reply(
    app: AppHandle,
    handle: String,
    conversation_id: String,
    selection: String,
    text: String,
) -> Result<Value> {
    worker(app, move |s| {
        Ok(json!({"status":s.plugins.send(&handle,&conversation_id,&selection,&text)?}))
    })
    .await
}

fn classify(s: &AppState, h: &str) {
    let Ok(_guard) = s.configuration.try_lock() else {
        return;
    };
    let Ok(Some(grant)) = s.plugins.receive(h, |v, _, _| Ok(v.grant.clone())) else {
        return;
    };
    let Ok(items) = s.scoped(h, |db, c, v| {
        if v.grant.as_ref() == Some(&grant) {
            storage::pending(db, c, &grant)
        } else {
            Ok(vec![])
        }
    }) else {
        return;
    };
    for (id, sender, body) in items {
        let allowed = || {
            s.plugins
                .receive(h, |v, _, _| Ok(v.grant.as_ref() == Some(&grant)))
                .unwrap_or(false)
        };
        if !allowed() {
            break;
        }
        let Ok(action) = s.filter.evaluate_plugin(&sender, &body, &allowed) else {
            break;
        };
        let _ = s.scoped(h, |db, c, v| {
            if v.grant.as_ref() == Some(&grant) {
                storage::classified(db, c, &grant, id, &action)?;
            }
            Ok(())
        });
    }
}
fn incoming(app: &AppHandle, h: &str, message: &Value, observed: Option<&str>) {
    let s = app.state::<AppState>();
    for delay in [0, 200, 800] {
        std::thread::sleep(Duration::from_millis(delay));
        match s.scoped(h, |db, c, v| {
            storage::insert(db, c, message, v.retained_grant(observed))
        }) {
            Ok(None) => return,
            Ok(Some(id)) => {
                classify(&s, h);
                let enabled = s
                    .settings
                    .lock()
                    .is_ok_and(|m| m.current.notifications_enabled);
                let _ = s.scoped(h, |db, c, _| {
                    if enabled
                        && storage::recent(db, c)?
                            .iter()
                            .any(|row| row.id == id && row.action != "silence")
                    {
                        let _ = s.notifier.notify("DeskSignal", "New message");
                    }
                    Ok(())
                });
                let _ = app.emit("plugins-changed", s.plugins.snapshot().0);
                return;
            }
            Err(DB) => continue,
            Err(_) => return,
        }
    }
    s.plugins.warn(h);
}
pub fn listen_plugins(app: AppHandle, events: mpsc::Receiver<Event>) {
    let (tx, rx) = mpsc::sync_channel::<(String, Value, Option<String>)>(256);
    let consumer = app.clone();
    std::thread::spawn(move || {
        while let Ok((h, v, grant)) = rx.recv() {
            incoming(&consumer, &h, &v, grant.as_deref());
        }
    });
    std::thread::spawn(move || loop {
        let s = app.state::<AppState>();
        match events.recv_timeout(Duration::from_secs(60)) {
            Ok(Event::Changed) => {
                s.sync_chat();
                crate::publish_tray(&s);
                let _ = app.emit("plugins-changed", s.plugins.snapshot().0);
            }
            Ok(Event::Incoming(h, v, grant)) => {
                if tx.try_send((h.clone(), v, grant)).is_err() {
                    s.plugins.warn(&h);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                for v in s.plugins.snapshot().1.into_iter().filter(|v| v.filtering) {
                    if let Some(h) = v.connection_handle {
                        classify(&s, &h);
                    }
                }
            }
            Err(_) => break,
        }
    });
}
