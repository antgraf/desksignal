//! OS adapters for the core ports. Tray, autostart, and notifications go through Tauri,
//! which already covers Windows and the Linux build used for checks. Secrets use the OS keyring.

use desksignal_core::{Autostart, Error, Notifier, Result, SecretStore, Tray};
use tauri::AppHandle;
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_notification::NotificationExt;

const KEYRING_SERVICE: &str = "DeskSignal";
#[cfg(windows)]
const WINDOWS_TOAST_ID: &str = "app.desksignal";

/// Portable zip builds have no installer shortcut, so Windows drops toasts unless the
/// AppUserModelID is registered for this user.
pub fn register_windows_toast_identity() -> Result<()> {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        use windows::core::HSTRING;
        use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let path = format!(r"Software\Classes\AppUserModelId\{WINDOWS_TOAST_ID}");
        let (key, _) = hkcu
            .create_subkey(&path)
            .map_err(|err| Error::msg(format!("Could not register Windows notifications ({err}).")))?;
        key.set_value("DisplayName", &"DeskSignal")
            .map_err(|err| Error::msg(format!("Could not register Windows notifications ({err}).")))?;
        unsafe {
            SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(WINDOWS_TOAST_ID)).map_err(|err| {
                Error::msg(format!("Could not register Windows notifications ({err})."))
            })?;
        }
    }
    Ok(())
}

/// Open a Google setup page in the system browser.
pub fn open_setup_link(url: &str) -> Result<()> {
    let parsed = url::Url::parse(url).map_err(|_| Error::msg("That setup link is not valid."))?;
    let host = parsed.host_str().unwrap_or("");
    let allowed = parsed.scheme() == "https"
        && matches!(
            host,
            "console.cloud.google.com" | "developers.google.com" | "support.google.com"
        );
    if !allowed {
        return Err(Error::msg("DeskSignal only opens Google setup pages."));
    }
    open_url(parsed.as_str())
}

pub struct TauriTray {
    app: AppHandle,
}

impl TauriTray {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl Tray for TauriTray {
    fn set_status(&self, status: &str) -> Result<()> {
        let Some(tray) = self.app.tray_by_id("main") else {
            return Err(Error::msg("The tray icon is not available."));
        };
        tray.set_tooltip(Some(status))
            .map_err(|err| Error::msg(format!("Could not update the tray ({err}).")))?;
        Ok(())
    }
}

pub struct TauriAutostart {
    app: AppHandle,
}

impl TauriAutostart {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl Autostart for TauriAutostart {
    fn is_enabled(&self) -> Result<bool> {
        self.app
            .autolaunch()
            .is_enabled()
            .map_err(|err| Error::msg(format!("Could not read launch-at-login ({err}).")))
    }

    fn set_enabled(&self, enabled: bool) -> Result<()> {
        let launcher = self.app.autolaunch();
        let result = if enabled {
            launcher.enable()
        } else {
            launcher.disable()
        };
        result.map_err(|err| Error::msg(format!("Could not change launch-at-login ({err}).")))
    }
}

pub struct TauriNotifier {
    app: AppHandle,
}

impl TauriNotifier {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl Notifier for TauriNotifier {
    fn notify(&self, title: &str, body: &str) -> Result<()> {
        self.app
            .notification()
            .builder()
            .title(title)
            .body(body)
            .show()
            .map_err(|err| Error::msg(format!("Could not show a notification ({err}).")))
    }
}

/// Open a URL in the system browser. Used for Google Calendar sign-in.
pub fn open_url(url: &str) -> Result<()> {
    #[cfg(windows)]
    let mut command = {
        let mut command = std::process::Command::new("rundll32");
        command.args(["url.dll,FileProtocolHandler", url]);
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(url);
        command
    };
    command
        .spawn()
        .map_err(|err| Error::msg(format!("Could not open the browser ({err}).")))?;
    Ok(())
}

#[derive(Clone, Copy)]
pub struct KeyringSecrets;

impl SecretStore for KeyringSecrets {
    fn get(&self, name: &str) -> Result<Option<String>> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, name)
            .map_err(|err| Error::msg(format!("Could not open the secret store ({err}).")))?;
        match entry.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(Error::msg(format!("Could not read a secret ({err})."))),
        }
    }

    fn set(&self, name: &str, value: &str) -> Result<()> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, name)
            .map_err(|err| Error::msg(format!("Could not open the secret store ({err}).")))?;
        entry
            .set_password(value)
            .map_err(|err| Error::msg(format!("Could not save a secret ({err}).")))
    }

    fn delete(&self, name: &str) -> Result<()> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, name)
            .map_err(|err| Error::msg(format!("Could not open the secret store ({err}).")))?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(Error::msg(format!("Could not delete a secret ({err})."))),
        }
    }
}
