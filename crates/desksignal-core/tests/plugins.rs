use desksignal_core::plugins::{Event, Registry};
use std::{fs, sync::mpsc, time::Duration};
#[test]
fn optional_real_pipes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("plugins");
    let (tx, rx) = mpsc::sync_channel(256);
    assert!(Registry::start(&root, tx.clone()).snapshot().1.is_empty());
    fs::create_dir_all(root.join("broken")).unwrap();
    for data in [
        include_str!("../../../docs/plugins/examples/google-messages.json"),
        include_str!("../../../docs/plugins/examples/team-chat.json"),
    ] {
        let m: serde_json::Value = serde_json::from_str(data).unwrap();
        let package = root.join(m["id"].as_str().unwrap());
        fs::create_dir(&package).unwrap();
        fs::write(package.join("plugin.json"), data).unwrap();
        fs::copy(
            env!("CARGO_BIN_EXE_fake_messages_helper"),
            package.join(m["entry"].as_str().unwrap()),
        )
        .unwrap();
    }
    let registry = Registry::start(&root, tx);
    let mut incoming = None;
    for _ in 0..5 {
        if let Event::Incoming(h, _, None) = rx.recv_timeout(Duration::from_secs(10)).unwrap() {
            incoming = Some(h)
        }
    }
    let views = registry.snapshot().1;
    assert_eq!(views.len(), 3);
    assert_eq!(views[0].phase, "invalid");
    for v in &views[1..] {
        let h = v.connection_handle.as_deref().unwrap();
        let threads = registry.conversations(h).unwrap();
        assert_eq!(threads[0]["conversationId"], "42");
        let result = registry.messages(h, "42").unwrap();
        let key = result["selection"].as_str().unwrap();
        assert!(registry.selected(h).is_none());
        if v.id == "google.messages" {
            assert_eq!(incoming.as_deref(), Some(h));
            registry.share(h, true, false).unwrap();
            assert!(registry.selected(h).is_some());
            assert_eq!(registry.send(h, "42", key, "Yes").unwrap(), "accepted");
            let control = v.control_handle.as_deref().unwrap();
            registry.control(&v.id, control, "sign_out").unwrap();
            assert!(registry.control(&v.id, control, "sign_out").is_err());
            assert!(registry.conversations(h).is_err());
        } else {
            assert_eq!(v.features, vec!["threads.read"]);
            assert!(registry.share(h, true, true).is_err());
            assert_ne!(
                registry.send(h, "42", key, "No").unwrap_or_default(),
                "accepted"
            );
        }
    }
    registry.shutdown();
}
