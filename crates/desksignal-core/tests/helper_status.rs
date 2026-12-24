use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use desksignal_core::{record_sms_event, HelperClient, HelperEvent, HelperSupervisor};

fn fake_helper() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_fake_messages_helper"))
}

#[test]
fn status_request_round_trip() {
    let client = HelperClient::spawn(&fake_helper(), &["--stdio", "--state", "ready"]).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while client.state() == "starting" && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(client.state(), "ready");

    let status = client.status().unwrap();
    assert_eq!(status.state, "ready");
    assert_eq!(status.version.as_deref(), Some("0.1.0-fake"));

    client.shutdown();
    let deadline = Instant::now() + Duration::from_secs(5);
    while client.is_alive() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!client.is_alive());
}

#[test]
fn supervisor_reports_missing_helper_then_status() {
    let missing = HelperSupervisor::start(|| None, vec![]);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let snap = missing.snapshot();
        if snap.state == "helper_missing" {
            break;
        }
        if Instant::now() > deadline {
            panic!("supervisor stayed in {}", snap.state);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    missing.shutdown();

    let path = fake_helper();
    let supervisor = HelperSupervisor::start(move || Some(path.clone()), vec!["--stdio".into()]);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let snap = supervisor.snapshot();
        if snap.state == "signed_out" && snap.version.as_deref() == Some("0.1.0-fake") {
            assert!(snap.running);
            assert!(snap.tray_label.contains("signed out"));
            break;
        }
        if Instant::now() > deadline {
            panic!("supervisor stayed in {} ({:?})", snap.state, snap.detail);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let refreshed = supervisor.refresh_status().unwrap();
    assert_eq!(refreshed.state, "signed_out");
    supervisor.shutdown();
}

#[test]
fn lists_reads_and_sends_once() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("sends.log");
    let log_arg = log.to_string_lossy().into_owned();
    let client = HelperClient::spawn(
        &fake_helper(),
        &["--stdio", "--state", "ready", "--send-log", &log_arg],
    )
    .unwrap();

    let conversations = client.list_conversations(10).unwrap();
    assert_eq!(conversations[0].name, "Alex");
    assert_eq!(conversations[0].account_path, "/web/u/0");
    assert!(client.list_messages("/web/u/1", "42", 10).is_err());
    assert!(client.send("/web/u/1", "42", "wrong account").is_err());
    let messages = client.list_messages("/web/u/0", "42", 10).unwrap();
    assert_eq!(messages[0].text, "hello from the phone");
    // The fixture always returns conversation 42. Never open its contents as 77.
    assert!(client.list_messages("/web/u/0", "77", 10).is_err());

    let sent = client.send("/web/u/0", "42", "On my way").unwrap();
    assert_eq!(sent.status, "sent");

    let unknown = client.send("/web/u/0", "42", "unknown").unwrap();
    assert!(unknown.is_unknown());
    // The client returns unknown and does not send the same text again.
    let sends = std::fs::read_to_string(&log).unwrap();
    assert_eq!(sends.lines().collect::<Vec<_>>(), ["On my way", "unknown"]);

    let refused = client.send("/web/u/0", "42", "refuse").unwrap_err().to_string();
    assert!(refused.contains("not_sent"));
    client.shutdown();
}

#[test]
fn ambiguous_sends_retain_the_requested_conversation_and_never_retry() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("attempts.log");
    let client = HelperClient::spawn(
        &fake_helper(),
        &["--stdio", "--state", "ready", "--send-log", log.to_str().unwrap()],
    )
    .unwrap();
    client.status().unwrap();
    let cases = ["empty", "internal", "wrong conversation", "silent", "exit"];
    for text in cases {
        let result = client.send_with_timeout("/web/u/0", "77", text, Duration::from_secs(1)).unwrap();
        assert!(result.is_unknown(), "{text}");
        assert_eq!(result.conversation_id.as_deref(), Some("77"));
    }
    client.shutdown();
    assert_eq!(std::fs::read_to_string(log).unwrap().lines().collect::<Vec<_>>(), cases);
    assert!(client.send("/web/u/0", "77", "stopped").is_err());
}

#[test]
fn incoming_event_survives_delayed_consumer_startup() {
    let (tx, rx) = std::sync::mpsc::channel();
    let client = HelperClient::spawn_with_events(
        &fake_helper(),
        &["--stdio", "--emit-message"],
        move |event| tx.send(event).unwrap(),
    )
    .unwrap();
    // The fake writes its incoming message before replying to status.
    client.status().unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    let dir = tempfile::tempdir().unwrap();
    let db = Mutex::new(desksignal_core::open_database(&dir.path().join("events.db")).unwrap());
    let storage = desksignal_core::SmsStorage::default();
    let mut notifications = 0;
    for event in rx.try_iter() {
        if let HelperEvent::Message(message) = event {
            if storage.store(&db, &message) {
                notifications += 1;
            }
        }
    }
    assert_eq!(notifications, 1);
    assert_eq!(desksignal_core::list_sms_events(&db.lock().unwrap(), 10).unwrap().len(), 1);
    client.shutdown();
}

#[test]
fn stores_an_incoming_message_event() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    let client = HelperClient::spawn_with_events(
        &fake_helper(),
        &["--stdio", "--state", "ready", "--emit-message"],
        move |event| {
            if let HelperEvent::Message(message) = event {
                sink.lock().unwrap().push(message);
            }
        },
    )
    .unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    while seen.lock().unwrap().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    let message = seen.lock().unwrap()[0].clone();
    assert_eq!(message.from, "Alex");
    assert_eq!(message.text, "hello from the phone");

    let dir = tempfile::tempdir().unwrap();
    let conn = desksignal_core::open_database(&dir.path().join("desksignal.db")).unwrap();
    assert!(record_sms_event(&conn, &message).unwrap());
    client.shutdown();
}
