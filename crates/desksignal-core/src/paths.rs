use std::path::{Path, PathBuf};

use crate::error::{Error, Result};

/// Local app data for DeskSignal. On Windows this is `%LOCALAPPDATA%\DeskSignal`.
/// The Messages helper keeps its own browser profile in `MessagesProfile` under the same folder.
pub fn app_data_dir() -> Result<PathBuf> {
    let base = dirs::data_local_dir().ok_or_else(|| Error::msg("Could not find the local app data folder."))?;
    Ok(base.join("DeskSignal"))
}

pub fn database_path(app_dir: &Path) -> PathBuf {
    app_dir.join("desksignal.db")
}

pub fn helper_file_name() -> &'static str {
    if cfg!(windows) {
        "desksignal-messages.exe"
    } else {
        "desksignal-messages"
    }
}

/// Where the desktop app looks for `desksignal-messages`.
///
/// Order: `DESKSIGNAL_MESSAGES_HELPER`, the saved settings path, the folder of this executable, then the working directory.
pub fn resolve_helper_path(
    settings_path: Option<&str>,
    exe_dir: Option<&Path>,
    cwd: Option<&Path>,
) -> Option<PathBuf> {
    if let Ok(from_env) = std::env::var("DESKSIGNAL_MESSAGES_HELPER") {
        let path = PathBuf::from(from_env);
        if path.is_file() {
            return Some(path);
        }
    }
    if let Some(saved) = settings_path.map(str::trim).filter(|value| !value.is_empty()) {
        let path = PathBuf::from(saved);
        if path.is_file() {
            return Some(path);
        }
    }
    let name = helper_file_name();
    for dir in [exe_dir, cwd].into_iter().flatten() {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        // A Linux checkout can keep a Windows helper name beside the app during packaging checks.
        let windows_name = dir.join("desksignal-messages.exe");
        if windows_name.is_file() {
            return Some(windows_name);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn finds_helper_beside_the_executable() {
        let dir = tempfile::tempdir().unwrap();
        let helper = dir.path().join(helper_file_name());
        fs::write(&helper, b"helper").unwrap();
        let found = resolve_helper_path(None, Some(dir.path()), None).unwrap();
        assert_eq!(found, helper);
    }

    #[test]
    fn prefers_a_saved_path_that_exists() {
        let dir = tempfile::tempdir().unwrap();
        let saved = dir.path().join("custom-helper");
        fs::write(&saved, b"helper").unwrap();
        let found = resolve_helper_path(saved.to_str(), None, None).unwrap();
        assert_eq!(found, saved);
    }
}
