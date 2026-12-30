//! DeskSignal core. This crate has no windowing or OS GUI dependency.

mod calendar;
mod chat;
mod db;
mod error;
mod events;
mod filter;
pub mod google_setup;
mod mail;
mod paths;
pub mod plugins;
mod ports;
mod settings;
mod sms;
pub mod transfer;

pub use calendar::{
    clear_tokens, complete_with_code, create_with_reminder, due_reminders, fire_due_reminders,
    insert_reminder, list_reminders, load_oauth_client, reminder_fire_at, save_oauth_client,
    schedule_event_reminder, stored_refresh_token, utc_now_rfc3339, CalendarCreation,
    CalendarEvent, CalendarProvider, CalendarReminder, GoogleCalendar, GoogleEndpoints,
    MemoryCalendar, NewCalendarEvent, NewReminder, OAuthClient, PendingGoogleConnect,
    CALENDAR_SCOPE,
};
pub use chat::{
    clear_chat_key, completions_url, has_chat_key, save_chat_key, AssistantRuntime,
    AssistantSnapshot, AssistantStatus, ChatMessage, ChatProvider, ChatRequest, FakeChatProvider,
    OpenAiChat, PendingAction, SurfacedOtp, TextAccess, VisibleMessage, CHAT_SECRET,
    SUGGESTED_CLOUD_BASE_URL, SUGGESTED_OLLAMA_BASE_URL,
};
pub use db::{acknowledge_messages_risk, messages_risk_acknowledged, open_database};
pub use error::{Error, Result};
pub use events::{list_sms_events, record_sms_event, set_sms_filter, SmsStorage, StoredSmsEvent};
pub use filter::{
    clear_typesafe_key, delete_sms_rule, has_typesafe_key, list_sms_rules, one_click_sms_rule,
    reapply_sms_rules, redact_for_classifier, save_typesafe_key, save_sms_rule, sms_event_id,
    triage_sms, FakeEvaluator, FilterEngine, FilterStatus, SmsRule,
};
pub use mail::{
    delete_mail_rule, extract_otp, list_mail_messages, list_mail_rules, reapply_mail_rules,
    save_mail_rule, FakeMailConnector, GmailConnector, MailAuth, MailConnector, MailMessage,
    MailRule, MailRuleAction, MailRuntime, MailSnapshot, OAuthEndpoints, OauthWizard,
    StoredMailMessage, GMAIL_IMAP_HOST, GMAIL_IMAP_PORT,
};
pub use paths::{app_data_dir, database_path, helper_file_name, resolve_helper_path};
pub use ports::{Autostart, MemoryPorts, Notifier, SecretStore, Tray};
pub use settings::{Settings, SettingsManager, SETTINGS_SCHEMA};
pub use sms::{
    tray_label, Conversation, HelperClient, HelperError, HelperEvent, HelperSnapshot, HelperStatus,
    HelperSupervisor, IncomingMessage, SendResult, SmsBridge, SmsMessage, HELPER_STATES,
};
