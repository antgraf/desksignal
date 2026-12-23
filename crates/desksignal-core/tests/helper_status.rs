use std::path::PathBuf;
use std::time::{Duration, Instant};

use desksignal_core::{HelperClient, HelperSupervisor};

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
