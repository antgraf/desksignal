//! OS ports. The core depends on these traits. Each desktop shell supplies the implementation.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::error::Result;

/// Tray presence. The shell owns the icon and menu; the core only publishes status text.
pub trait Tray: Send + Sync {
    fn set_status(&self, status: &str) -> Result<()>;
}

/// Start DeskSignal when the user signs in.
pub trait Autostart: Send + Sync {
    fn is_enabled(&self) -> Result<bool>;
    fn set_enabled(&self, enabled: bool) -> Result<()>;
}

/// Desktop notifications. Message text must not be passed here until a later milestone redacts it.
pub trait Notifier: Send + Sync {
    fn notify(&self, title: &str, body: &str) -> Result<()>;
}

/// Secret storage for later API keys. Values are never written to SQLite or logs.
pub trait SecretStore: Send + Sync {
    fn get(&self, name: &str) -> Result<Option<String>>;
    fn set(&self, name: &str, value: &str) -> Result<()>;
    fn delete(&self, name: &str) -> Result<()>;
}

/// In-memory ports for tests and for hosts that have not wired the OS yet.
#[derive(Default)]
pub struct MemoryPorts {
    pub tray_status: Mutex<String>,
    pub autostart: Mutex<bool>,
    pub notifications: Mutex<Vec<(String, String)>>,
    pub secrets: Mutex<HashMap<String, String>>,
}

impl Tray for MemoryPorts {
    fn set_status(&self, status: &str) -> Result<()> {
        *self.tray_status.lock().expect("tray lock") = status.to_string();
        Ok(())
    }
}

impl Autostart for MemoryPorts {
    fn is_enabled(&self) -> Result<bool> {
        Ok(*self.autostart.lock().expect("autostart lock"))
    }

    fn set_enabled(&self, enabled: bool) -> Result<()> {
        *self.autostart.lock().expect("autostart lock") = enabled;
        Ok(())
    }
}

impl Notifier for MemoryPorts {
    fn notify(&self, title: &str, body: &str) -> Result<()> {
        self.notifications
            .lock()
            .expect("notification lock")
            .push((title.to_string(), body.to_string()));
        Ok(())
    }
}

impl SecretStore for MemoryPorts {
    fn get(&self, name: &str) -> Result<Option<String>> {
        Ok(self.secrets.lock().expect("secret lock").get(name).cloned())
    }

    fn set(&self, name: &str, value: &str) -> Result<()> {
        self.secrets
            .lock()
            .expect("secret lock")
            .insert(name.to_string(), value.to_string());
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<()> {
        self.secrets.lock().expect("secret lock").remove(name);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_ports_round_trip() {
        let ports = MemoryPorts::default();
        ports.set_status("SMS: ready").unwrap();
        assert_eq!(&*ports.tray_status.lock().unwrap(), "SMS: ready");

        ports.set_enabled(true).unwrap();
        assert!(ports.is_enabled().unwrap());

        ports.notify("DeskSignal", "Skeleton is running").unwrap();
        assert_eq!(ports.notifications.lock().unwrap().len(), 1);

        ports.set("gateway", "placeholder").unwrap();
        assert_eq!(ports.get("gateway").unwrap().as_deref(), Some("placeholder"));
        ports.delete("gateway").unwrap();
        assert_eq!(ports.get("gateway").unwrap(), None);
    }
}
