//! DeskSignal core. This crate has no windowing or OS GUI dependency.

mod db;
mod error;
mod events;
mod paths;
mod ports;
mod settings;
mod sms;

pub use db::open_database;
pub use error::{Error, Result};
pub use events::{list_sms_events, record_sms_event, StoredSmsEvent};
pub use paths::{app_data_dir, database_path, helper_file_name, resolve_helper_path};
pub use ports::{Autostart, MemoryPorts, Notifier, SecretStore, Tray};
pub use settings::{load_settings, save_settings, Settings};
pub use sms::{
    tray_label, Conversation, HelperClient, HelperError, HelperEvent, HelperSnapshot, HelperStatus,
    HelperSupervisor, IncomingMessage, SendResult, SmsBridge, SmsMessage, HELPER_STATES,
};
