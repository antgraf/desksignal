//! Host-owned provider authority. Only typed operations cross the application boundary.
mod contract;
mod manifest;
pub mod storage;
mod transport;
use contract::*;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
};

#[derive(Clone, serde::Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub id: String,
    pub name: String,
    pub release: String,
    pub phase: &'static str,
    pub state: String,
    pub features: Vec<String>,
    pub connection_handle: Option<String>,
    pub control_handle: Option<String>,
    pub issue: Option<&'static str>,
    pub chat: bool,
    pub filtering: bool,
    #[serde(skip)]
    pub grant: Option<String>,
}
impl View {
    pub fn retained_grant<'a>(&self, observed: Option<&'a str>) -> Option<&'a str> {
        observed.filter(|key| Some(*key) == self.grant.as_deref())
    }
    pub fn has(&self, f: &str) -> bool {
        self.features.iter().any(|k| k == f)
    }
}
fn nonce() -> String {
    format!("{:032x}", rand::random::<u128>())
}
const STALE: &str = "Connection changed. Open the conversation again.";
const BUSY: &str = "Plugin busy. Try again later.";
pub enum Event {
    Changed,
    Incoming(String, Value, Option<String>),
}
#[derive(Default)]
struct Live {
    view: View,
    generation: String,
    target: Value,
    tx: Option<mpsc::SyncSender<transport::Input>>,
    threads: HashMap<String, String>,
    selected: Option<(String, String, String)>,
    retry: bool,
}
struct Provider {
    live: Mutex<Live>,
    stop: AtomicBool,
    events: mpsc::SyncSender<Event>,
    revision: Arc<AtomicU64>,
    authority: Arc<AtomicU64>,
}
impl Provider {
    fn changed(&self) {
        self.revision.fetch_add(1, Ordering::SeqCst);
        let _ = self.events.try_send(Event::Changed);
    }
    fn revoke(&self, l: &mut Live) {
        if l.view.chat || l.view.filtering {
            self.authority.fetch_add(1, Ordering::SeqCst);
        }
        l.view.chat = false;
        l.view.filtering = false;
        l.view.grant = None;
        l.view.connection_handle = None;
        l.view.control_handle = None;
        l.view.features.clear();
        l.threads.clear();
        l.selected = None;
        l.target = Value::Null;
    }
}
#[derive(Default)]
pub struct Registry {
    providers: Vec<Arc<Provider>>,
    workers: Mutex<Vec<thread::JoinHandle<()>>>,
    revision: Arc<AtomicU64>,
    authority: Arc<AtomicU64>,
}
impl Registry {
    pub fn start(root: &Path, events: mpsc::SyncSender<Event>) -> Self {
        let mut registry = Self::default();
        let packages = manifest::discover(root).unwrap_or_else(|_| {
            [(
                "plugins".into(),
                Err("Cannot read the plugins directory. Check the installation."),
            )]
            .into()
        });
        for (id, package) in packages {
            let mut view = View {
                id: id
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || ".-_".contains(*c))
                    .take(80)
                    .collect(),
                ..View::default()
            };
            match &package {
                Ok(pkg) => {
                    view.name = pkg.manifest["name"].as_str().unwrap().into();
                    view.release = pkg.manifest["release"].as_str().unwrap().into();
                    view.phase = "starting";
                }
                Err(e) => {
                    view.name = view.id.clone();
                    view.phase = "invalid";
                    view.issue = Some(e);
                }
            }
            let provider = Arc::new(Provider {
                live: Mutex::new(Live {
                    view,
                    ..Live::default()
                }),
                events: events.clone(),
                revision: registry.revision.clone(),
                authority: registry.authority.clone(),
                stop: AtomicBool::new(false),
            });
            registry.providers.push(provider.clone());
            if let Ok(pkg) = package {
                registry
                    .workers
                    .lock()
                    .unwrap()
                    .push(thread::spawn(move || transport::supervise(provider, pkg)));
            }
        }
        registry
    }
    pub fn shutdown(&self) {
        for p in &self.providers {
            p.stop.store(true, Ordering::Release);
            let mut l = p.live.lock().unwrap();
            p.revoke(&mut l);
            l.tx = None;
        }
        for worker in self.workers.lock().unwrap().drain(..) {
            let _ = worker.join();
        }
    }
    pub fn snapshot(&self) -> (u64, Vec<View>) {
        loop {
            let revision = self.revision.load(Ordering::SeqCst);
            let views = self
                .providers
                .iter()
                .map(|p| p.live.lock().unwrap().view.clone())
                .collect();
            if self.revision.load(Ordering::SeqCst) == revision {
                return (revision, views);
            }
        }
    }
    pub fn authority(&self) -> u64 {
        self.authority.load(Ordering::SeqCst)
    }
    fn access<T>(
        &self,
        handle: &str,
        feature: &str,
        f: impl FnOnce(&Provider, &mut Live) -> Result<T>,
    ) -> Result<T> {
        for p in &self.providers {
            let mut l = p.live.lock().unwrap();
            if l.view.connection_handle.as_deref() == Some(handle) && l.view.has(feature) {
                return f(p, &mut l);
            }
        }
        Err(STALE)
    }
    pub fn receive<T>(
        &self,
        handle: &str,
        f: impl FnOnce(&View, &str, &Value) -> Result<T>,
    ) -> Result<T> {
        self.access(handle, "inbox.receive", |_, l| {
            f(&l.view, &l.generation, &l.target)
        })
    }
    pub fn warn(&self, handle: &str) {
        let _ = self.access(handle, "inbox.receive", |p, l| {
            l.view.issue = Some("Some incoming messages could not be saved.");
            p.changed();
            Ok(())
        });
    }
    pub fn share(&self, h: &str, chat: bool, filtering: bool) -> Result<()> {
        self.access(h, "inbox.receive", |p, l| {
            l.view.chat = chat;
            l.view.filtering = filtering;
            l.view.grant = filtering.then(nonce);
            p.authority.fetch_add(1, Ordering::SeqCst);
            p.changed();
            Ok(())
        })
    }
    pub fn reset_sharing(&self) {
        for p in &self.providers {
            let mut l = p.live.lock().unwrap();
            if l.view.chat || l.view.filtering {
                l.view.chat = false;
                l.view.filtering = false;
                l.view.grant = None;
                p.authority.fetch_add(1, Ordering::SeqCst);
                p.changed();
            }
        }
    }
    pub fn control(&self, id: &str, h: &str, method: &'static str) -> Result<()> {
        for p in &self.providers {
            let mut l = p.live.lock().unwrap();
            if l.view.id != id || l.view.control_handle.as_deref() != Some(h) {
                continue;
            }
            if method == "retry" && l.view.phase == "failed" {
                l.retry = true;
                l.view.control_handle = None;
                p.changed();
                return Ok(());
            }
            if !l.view.has("connection.ui") || !matches!(method, "show" | "hide" | "sign_out") {
                return Err(STALE);
            }
            let mut params = json!({});
            if method == "sign_out" {
                if l.view.connection_handle.is_none() {
                    return Err(STALE);
                }
                params = l.target.clone();
            }
            let rx = transport::submit(&l, h, method, params, None)?;
            if method == "sign_out" {
                p.revoke(&mut l);
                l.view.phase = "signing_out";
                l.view.state.clear();
                p.changed();
            }
            drop(l);
            return transport::wait(rx, method).map(|_| ());
        }
        Err(STALE)
    }
    fn call(
        &self,
        h: &str,
        id: Option<&str>,
        body: Option<&str>,
        selection: Option<&str>,
    ) -> Result<Value> {
        let (method, feature) = match (id, body) {
            (_, Some(_)) => ("send", "threads.reply"),
            (Some(_), None) => ("messages.list", "threads.read"),
            _ => ("conversations.list", "threads.read"),
        };
        let rx = self
            .access(h, feature, |_, l| {
                let mut args = l.target.clone();
                if method == "messages.list" {
                    l.selected = None;
                }
                if let Some(id) = id {
                    if !l.threads.contains_key(id) {
                        return Err(STALE);
                    }
                    args["conversationId"] = json!(id);
                }
                if let Some(body) = body {
                    if !l.selected.as_ref().is_some_and(|(thread, _, key)| {
                        Some(thread.as_str()) == id && Some(key.as_str()) == selection
                    }) || body.trim().is_empty()
                    {
                        return Err(STALE);
                    }
                    args["text"] = json!(body);
                } else {
                    args["limit"] = json!(25);
                }
                check(
                    match method {
                        "send" => "send",
                        "messages.list" => "read",
                        _ => "list",
                    },
                    &args,
                )?;
                transport::submit(l, h, method, args, selection)
            })
            .map_err(|e| if e == STALE { transport::REFUSED } else { e })?;
        let result = transport::wait(rx, method)?;
        self.access(h, feature, |_, _| Ok(result))
    }
    pub fn conversations(&self, h: &str) -> Result<Value> {
        Ok(self.call(h, None, None, None)?["conversations"].take())
    }
    pub fn messages(&self, h: &str, id: &str) -> Result<Value> {
        self.call(h, Some(id), None, None)
    }
    pub fn send(&self, h: &str, id: &str, key: &str, text: &str) -> Result<String> {
        let r = self.call(h, Some(id), Some(text), Some(key));
        match r {
            Ok(v) => Ok(match v["status"].as_str() {
                Some(s @ ("sent" | "accepted" | "delivered" | "read" | "failed")) => s,
                _ => "unknown",
            }
            .into()),
            Err(e) if e == transport::REFUSED || e == BUSY || e == INVALID => Err(e),
            Err(_) => Ok("unknown".into()),
        }
    }
    pub fn selected(&self, h: &str) -> Option<(String, String, String)> {
        self.access(h, "threads.reply", |_, l| {
            if l.view.chat {
                l.selected.clone().ok_or(STALE)
            } else {
                Err(STALE)
            }
        })
        .ok()
    }
}
impl Drop for Registry {
    fn drop(&mut self) {
        self.shutdown()
    }
}

#[cfg(test)]
mod tests;
