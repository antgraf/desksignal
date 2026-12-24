//! DeskSignal core. This crate has no windowing or OS GUI dependency.

mod calendar;
mod db;
mod error;
mod events;
mod mail;
mod paths;
mod ports;
mod settings;
mod sms;

pub use calendar::{
    create_with_reminder, schedule_event_reminder, CalendarCreation,
    clear_tokens, complete_with_code, due_reminders, fire_due_reminders, insert_reminder,
    list_reminders, load_oauth_client, reminder_fire_at, save_oauth_client, stored_refresh_token,
    utc_now_rfc3339, CalendarEvent, CalendarProvider, CalendarReminder, GoogleCalendar,
    GoogleEndpoints, MemoryCalendar, NewCalendarEvent, NewReminder, OAuthClient,
    PendingGoogleConnect, CALENDAR_SCOPE,
};
pub use db::open_database;
pub use error::{Error, Result};
pub use events::{list_sms_events, record_sms_event, SmsStorage, StoredSmsEvent};
pub use mail::{
    delete_mail_rule, extract_otp, list_mail_messages, list_mail_rules, reapply_mail_rules, save_mail_rule,
    FakeMailConnector, GmailConnector, MailAuth, MailConnector, MailMessage, MailRule, MailRuleAction,
    MailRuntime, MailSnapshot, OAuthEndpoints, OauthWizard, StoredMailMessage, GMAIL_IMAP_HOST,
    GMAIL_IMAP_PORT,
};
pub use paths::{app_data_dir, database_path, helper_file_name, resolve_helper_path};
pub use ports::{Autostart, MemoryPorts, Notifier, SecretStore, Tray};
pub use settings::{load_settings, save_settings, Settings};
pub use sms::{
    tray_label, Conversation, HelperClient, HelperError, HelperEvent, HelperSnapshot, HelperStatus,
    HelperSupervisor, IncomingMessage, SendResult, SmsBridge, SmsMessage, HELPER_STATES,
};
