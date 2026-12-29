use std::sync::Arc;

use std::sync::Mutex;

use rusqlite::Connection;

use super::{
    clear_chat_key, completions_url, has_chat_key, save_chat_key, AssistantRuntime,
    FakeChatProvider, CHAT_SECRET,
};
use crate::calendar::{list_reminders, CalendarProvider, MemoryCalendar};
use crate::db::open_database;
use crate::events::record_sms_event;
use crate::mail::StoredMailMessage;
use crate::ports::{MemoryPorts, SecretStore};
use crate::settings::Settings;
use crate::sms::IncomingMessage;

fn db() -> (tempfile::TempDir, Mutex<Connection>) {
    let dir = tempfile::tempdir().unwrap();
    let conn = open_database(&dir.path().join("desksignal.db")).unwrap();
    (dir, Mutex::new(conn))
}

fn settings() -> Settings {
    Settings {
        chat_provider: "cloud".into(),
        chat_base_url: "https://chat.example/v1".into(),
        chat_model: "user-model".into(),
        ..Settings::default()
    }
}

fn mail_with_otp() -> StoredMailMessage {
    StoredMailMessage {
        uid: 9,
        sender: "Bank <otp@bank.example>".into(),
        subject: "Your verification code is 482193".into(),
        snippet: "Use 482193 to sign in.".into(),
        otp: Some("482193".into()),
        action: "otp".into(),
        classified_action: "otp".into(),
        received_at: "2026-12-26T12:00:00Z".into(),
    }
}

fn texts(db: &Mutex<Connection>) -> crate::TextAccess {
    crate::TextAccess {
        events: Some(crate::list_sms_events(&db.lock().unwrap(), 40).unwrap()),
        target: Some((
            "connection".into(),
            "c1".into(),
            "Alex".into(),
            "key".into(),
        )),
    }
}

fn insert_sms(db: &Mutex<Connection>, text: &str) {
    let conn = db.lock().unwrap();
    record_sms_event(
        &conn,
        &IncomingMessage {
            conversation_id: "c1".into(),
            from: "Alex".into(),
            text: text.into(),
            source: "notification".into(),
            received_at: "2026-12-26T12:05:00Z".into(),
        },
    )
    .unwrap();
}

fn sqlite_dump(db: &Mutex<Connection>) -> String {
    let conn = db.lock().unwrap();
    let mut dump = String::new();
    let mut tables = conn
        .prepare("SELECT name FROM sqlite_master WHERE type='table'")
        .unwrap();
    let names: Vec<String> = tables
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(|row| row.unwrap())
        .collect();
    for name in names {
        let mut stmt = conn.prepare(&format!("SELECT * FROM {name}")).unwrap();
        let cols = stmt.column_count();
        let mut rows = stmt.query([]).unwrap();
        while let Some(row) = rows.next().unwrap() {
            for i in 0..cols {
                dump.push_str(&format!(
                    "{:?} ",
                    row.get::<_, rusqlite::types::Value>(i).ok()
                ));
            }
        }
    }
    dump
}

#[test]
fn chat_key_stays_in_the_secret_store() {
    let (_dir, db) = db();
    let ports = MemoryPorts::default();
    save_chat_key(&ports, "  chat-secret-key  ").unwrap();
    assert!(has_chat_key(&ports).unwrap());
    assert_eq!(
        ports.get(CHAT_SECRET).unwrap().as_deref(),
        Some("chat-secret-key")
    );
    let dump = sqlite_dump(&db);
    assert!(!dump.contains("chat-secret-key"));
    clear_chat_key(&ports).unwrap();
    assert!(!has_chat_key(&ports).unwrap());
}

#[test]
fn settings_keep_a_user_model_id() {
    let saved = Settings {
        chat_provider: "ollama".into(),
        chat_base_url: " http://127.0.0.1:11434/v1 ".into(),
        chat_model: "  llama-custom  ".into(),
        ..Settings::default()
    }
    .normalized()
    .unwrap();
    assert_eq!(saved.chat_provider, "ollama");
    assert_eq!(saved.chat_base_url, "http://127.0.0.1:11434/v1");
    assert_eq!(saved.chat_model, "llama-custom");
}

#[test]
fn user_text_is_redacted_before_the_provider() {
    let (_dir, db) = db();
    let fake = Arc::new(FakeChatProvider::scripted(vec![FakeChatProvider::text(
        "I will not repeat a code.",
    )]));
    let runtime = AssistantRuntime::with_provider(Arc::new(MemoryPorts::default()), fake.clone());
    runtime
        .ask(
            &texts(&db),
            || true,
            &[],
            &MemoryCalendar::new(),
            &settings(),
            "My verification code is 482193",
        )
        .unwrap();
    let recorded = fake.recorded_json();
    assert!(!recorded.contains("482193"));
    assert!(recorded.contains("[redacted]"));
}

#[test]
fn list_mail_and_sms_use_stored_data_without_codes() {
    let (_dir, db) = db();
    insert_sms(&db, "Your verification code is 482193");
    let fake = Arc::new(FakeChatProvider::scripted(vec![
        FakeChatProvider::tool("1", "list_recent_mail", "{}"),
        FakeChatProvider::tool("2", "list_recent_sms", "{}"),
        FakeChatProvider::text("You have a bank message and a text from Alex."),
    ]));
    let runtime = AssistantRuntime::with_provider(Arc::new(MemoryPorts::default()), fake.clone());
    let snapshot = runtime
        .ask(
            &texts(&db),
            || true,
            &[mail_with_otp()],
            &MemoryCalendar::new(),
            &settings(),
            "What arrived?",
        )
        .unwrap();
    let recorded = fake.recorded_json();
    assert!(!recorded.contains("482193"));
    assert!(recorded.contains("Bank"));
    assert!(recorded.contains("Alex"));
    assert!(recorded.contains("hasCode"));
    assert_eq!(
        snapshot.messages.last().unwrap().content,
        "You have a bank message and a text from Alex."
    );
}

#[test]
fn surface_otp_stays_local() {
    let (_dir, db) = db();
    insert_sms(&db, "Your verification code is 482193");
    let fake = Arc::new(FakeChatProvider::scripted(vec![
        FakeChatProvider::tool("1", "surface_otp", "{}"),
        FakeChatProvider::text("The code is on screen."),
    ]));
    let runtime = AssistantRuntime::with_provider(Arc::new(MemoryPorts::default()), fake.clone());
    let snapshot = runtime
        .ask(
            &texts(&db),
            || true,
            &[],
            &MemoryCalendar::new(),
            &settings(),
            "Show my latest code",
        )
        .unwrap();
    assert_eq!(snapshot.surfaced_otp.unwrap().code, "482193");
    let recorded = fake.recorded_json();
    assert!(!recorded.contains("482193"));
    assert!(recorded.contains("not included"));
}

#[test]
fn failed_turn_does_not_duplicate_on_retry() {
    let (_dir, db) = db();
    let fake = Arc::new(FakeChatProvider::fail_then(
        "The chat provider is unavailable.",
        FakeChatProvider::text("Hello."),
    ));
    let runtime = AssistantRuntime::with_provider(Arc::new(MemoryPorts::default()), fake.clone());
    let err = runtime
        .ask(
            &texts(&db),
            || true,
            &[],
            &MemoryCalendar::new(),
            &settings(),
            "Hello there",
        )
        .unwrap_err();
    assert!(err.to_string().contains("unavailable"));
    assert!(runtime.snapshot(&settings()).unwrap().messages.is_empty());
    let snapshot = runtime
        .ask(
            &texts(&db),
            || true,
            &[],
            &MemoryCalendar::new(),
            &settings(),
            "Hello there",
        )
        .unwrap();
    let user_lines = snapshot
        .messages
        .iter()
        .filter(|message| message.role == "user")
        .count();
    assert_eq!(user_lines, 1);
    assert_eq!(snapshot.messages.last().unwrap().content, "Hello.");
}

#[test]
fn create_event_waits_for_confirmation() {
    let (_dir, db) = db();
    let calendar = MemoryCalendar::new();
    let fake = Arc::new(FakeChatProvider::scripted(vec![
        FakeChatProvider::tool(
            "1",
            "create_calendar_event",
            r#"{"title":"Dentist","start":"2026-12-27T15:00:00Z","end":"2026-12-27T15:30:00Z"}"#,
        ),
        FakeChatProvider::text("Confirm the dentist visit in DeskSignal."),
    ]));
    let runtime = AssistantRuntime::with_provider(Arc::new(MemoryPorts::default()), fake.clone());
    let snapshot = runtime
        .ask(
            &texts(&db),
            || true,
            &[],
            &calendar,
            &settings(),
            "Book the dentist",
        )
        .unwrap();
    assert_eq!(calendar.list_upcoming(10).unwrap().len(), 0);
    assert_eq!(snapshot.pending.len(), 1);
    let id = match &snapshot.pending[0] {
        super::PendingAction::CreateEvent { id, title, .. } => {
            assert_eq!(title, "Dentist");
            id.clone()
        }
        other => panic!("unexpected pending action {other:?}"),
    };
    let created = runtime.confirm_event(&id, &db, &calendar).unwrap();
    assert_eq!(created.title, "Dentist");
    assert_eq!(calendar.list_upcoming(10).unwrap().len(), 1);
    assert_eq!(list_reminders(&db.lock().unwrap(), 10).unwrap().len(), 1);
    assert!(runtime.snapshot(&settings()).unwrap().pending.is_empty());
}

#[test]
fn sms_reply_is_not_sent_until_confirmed() {
    let (_dir, db) = db();
    insert_sms(&db, "Are you free later?");
    let fake = Arc::new(FakeChatProvider::scripted(vec![
        FakeChatProvider::tool("1", "propose_sms_reply", r#"{"text":"Yes, after 4."}"#),
        FakeChatProvider::text("Confirm the reply before it is sent."),
    ]));
    let runtime = AssistantRuntime::with_provider(Arc::new(MemoryPorts::default()), fake);
    let snapshot = runtime
        .ask(
            &texts(&db),
            || true,
            &[],
            &MemoryCalendar::new(),
            &settings(),
            "Reply that I am free after 4",
        )
        .unwrap();
    let id = match &snapshot.pending[0] {
        super::PendingAction::SendSms {
            id,
            conversation_id,
            text,
            ..
        } => {
            assert_eq!(conversation_id, "c1");
            assert_eq!(text, "Yes, after 4.");
            id.clone()
        }
        other => panic!("unexpected pending action {other:?}"),
    };
    let (_account, _key, conversation, text) = runtime.pending_sms(&id).unwrap();
    assert_eq!(conversation, "c1");
    assert_eq!(text, "Yes, after 4.");
    runtime.finish_sms(&id, "Send status: sent.").unwrap();
    assert!(runtime.snapshot(&settings()).unwrap().pending.is_empty());
}

#[test]
fn list_calendar_events_reads_the_provider() {
    let (_dir, db) = db();
    let calendar = MemoryCalendar::new();
    calendar
        .create_event(&crate::calendar::NewCalendarEvent {
            title: "Standup".into(),
            description: String::new(),
            start: "2026-12-27T14:00:00Z".into(),
            end: "2026-12-27T14:15:00Z".into(),
        })
        .unwrap();
    let fake = Arc::new(FakeChatProvider::scripted(vec![
        FakeChatProvider::tool("1", "list_calendar_events", "{}"),
        FakeChatProvider::text("Standup is next."),
    ]));
    let runtime = AssistantRuntime::with_provider(Arc::new(MemoryPorts::default()), fake.clone());
    runtime
        .ask(
            &texts(&db),
            || true,
            &[],
            &calendar,
            &settings(),
            "What is on my calendar?",
        )
        .unwrap();
    assert!(fake.recorded_json().contains("Standup"));
}

#[test]
fn surface_otp_compares_mail_and_sms_times() {
    let (_dir, db) = db();
    insert_sms(&db, "Your verification code is 111111");
    let mut mail = mail_with_otp();
    mail.otp = Some("222222".into());
    mail.subject = "Your verification code is 222222".into();
    mail.received_at = " 26-Dec-2026 12:00:00 +0000".into();
    let fake = Arc::new(FakeChatProvider::scripted(vec![
        FakeChatProvider::tool("1", "surface_otp", "{}"),
        FakeChatProvider::text("The code is on screen."),
    ]));
    let runtime = AssistantRuntime::with_provider(Arc::new(MemoryPorts::default()), fake.clone());
    let snapshot = runtime
        .ask(
            &texts(&db),
            || true,
            &[mail],
            &MemoryCalendar::new(),
            &settings(),
            "Show my latest code",
        )
        .unwrap();
    assert_eq!(snapshot.surfaced_otp.unwrap().code, "111111");
    let recorded = fake.recorded_json();
    assert!(!recorded.contains("111111"));
    assert!(!recorded.contains("222222"));
}

#[test]
fn completions_url_accepts_cloud_and_ollama_bases() {
    assert_eq!(
        completions_url("https://api.openai.com/v1").unwrap(),
        "https://api.openai.com/v1/chat/completions"
    );
    assert_eq!(
        completions_url("http://127.0.0.1:11434").unwrap(),
        "http://127.0.0.1:11434/v1/chat/completions"
    );
    assert_eq!(
        completions_url("https://chat.example/v1/chat/completions").unwrap(),
        "https://chat.example/v1/chat/completions"
    );
}

#[test]
fn missing_plugin_hides_and_refuses_text_tools() {
    let fake = Arc::new(FakeChatProvider::scripted(vec![
        FakeChatProvider::tool("1", "list_recent_sms", "{}"),
        FakeChatProvider::tool("2", "send_sms", r#"{"text":"Hi"}"#),
        FakeChatProvider::tool("3", "copy_otp", "{}"),
        FakeChatProvider::text("Done"),
    ]));
    let runtime = AssistantRuntime::with_provider(Arc::new(MemoryPorts::default()), fake.clone());
    let snap = runtime
        .ask(
            &crate::TextAccess::default(),
            || true,
            &[mail_with_otp()],
            &MemoryCalendar::new(),
            &settings(),
            "check",
        )
        .unwrap();
    assert!(snap.pending.is_empty());
    assert_eq!(snap.surfaced_otp.unwrap().source, "mail");
    for request in fake.requests.lock().unwrap().iter() {
        assert!(request.tools.iter().all(|tool| !tool.name.contains("sms")));
    }
}
