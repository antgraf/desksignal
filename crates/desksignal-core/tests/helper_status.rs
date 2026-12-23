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
    let messages = client.list_messages("42", 10).unwrap();
    assert_eq!(messages[0].text, "hello from the phone");

    let sent = client.send("42", "On my way").unwrap();
    assert_eq!(sent.status, "sent");

    let unknown = client.send("42", "unknown").unwrap();
    assert!(unknown.is_unknown());
    // The client returns unknown and does not send the same text again.
    let sends = std::fs::read_to_string(&log).unwrap();
    assert_eq!(sends.lines().collect::<Vec<_>>(), ["On my way", "unknown"]);

    let refused = client.send("42", "refuse").unwrap_err().to_string();
    assert!(refused.contains("not_sent"));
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
