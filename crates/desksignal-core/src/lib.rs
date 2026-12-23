//! DeskSignal core. This crate has no windowing or OS GUI dependency.

mod db;
mod error;
mod paths;
mod ports;
mod settings;
mod sms;

pub use db::open_database;
pub use error::{Error, Result};
pub use paths::{app_data_dir, database_path, helper_file_name, resolve_helper_path};
pub use ports::{Autostart, MemoryPorts, Notifier, SecretStore, Tray};
pub use settings::{load_settings, save_settings, Settings};
pub use sms::{tray_label, HelperClient, HelperSnapshot, HelperStatus, HelperSupervisor, SmsBridge, HELPER_STATES};
