use super::*;
use std::io::Cursor;
fn google() -> Value {
    serde_json::from_str(include_str!(
        "../../../../docs/plugins/examples/google-messages.json"
    ))
    .unwrap()
}
#[test]
fn versions() {
    let ranges = |a, b, c| json!({"major":a,"minMinor":b,"maxMinor":c});
    let local = [ranges(1, 1, 4), ranges(2, 0, 0)];
    assert_eq!(
        choose(&local, &[ranges(1, 0, 2), ranges(2, 1, 1)]),
        Some((1, 2))
    );
    assert_eq!(
        choose(&local, &[ranges(1, 0, 2), ranges(2, 0, 1)]),
        Some((2, 0))
    );
    let mut m = google();
    m["release"] = json!("999.4");
    m["description"] = json!("future");
    assert_eq!(
        select(&m).unwrap()["capabilities"]
            .as_object()
            .unwrap()
            .len(),
        4
    );
    m["capabilities"]["vendor.typing"]["required"] = json!(true);
    assert!(select(&m).is_err());
    let mut m = google();
    m["capabilities"]
        .as_object_mut()
        .unwrap()
        .remove("threads.read");
    assert!(select(&m).unwrap()["capabilities"]["threads.reply"].is_null());
    m["capabilities"]
        .as_object_mut()
        .unwrap()
        .remove("inbox.receive");
    assert!(select(&m).is_err());
    for wire in [
        vec![ranges(2, 0, 0)],
        vec![ranges(1, 2, 1)],
        vec![ranges(1, 0, 1), ranges(1, 2, 2)],
    ] {
        let mut m = google();
        m["wire"] = json!(wire);
        assert!(select(&m).is_err());
    }
}
#[test]
fn strict_wire() {
    let mut input = Cursor::new(
        include_str!("../../../../docs/plugins/examples/session.jsonl").replace('\n', "\r\n"),
    );
    for _ in 0..14 {
        read(&mut input).unwrap();
    }
    for data in [
        b"{\"event\":\"x\",\"a\":{\"a\":1,\"a\":2}}\n".to_vec(),
        vec![255, 10],
        vec![32; MAX + 2],
        b"{\"event\":\"x\"}".to_vec(),
        b"{\"id\":1,\"result\":{},\"error\":{\"code\":\"x\"}}\n".to_vec(),
    ] {
        assert!(read(&mut Cursor::new(data)).is_err());
    }
}
#[test]
fn scoped_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let db = crate::open_database(&path).unwrap();
    let msg: Value = serde_json::from_str(
        include_str!("../../../../docs/plugins/examples/session.jsonl")
            .lines()
            .nth(4)
            .unwrap(),
    )
    .unwrap();
    for id in ["a", "b"] {
        let v = View {
            id: id.into(),
            connection_handle: Some(id.into()),
            ..Default::default()
        };
        let c = storage::ensure(&db, &v, "g", &msg).unwrap();
        assert!(storage::insert(&db, c, &msg, None).unwrap().is_some());
        assert!(storage::insert(&db, c, &msg, None).unwrap().is_none());
        assert_eq!(storage::recent(&db, c).unwrap().len(), 1);
        assert!(storage::rules(&db, c).unwrap().is_empty());
        storage::change(
            &db,
            c,
            Ok(crate::one_click_sms_rule("Alex", crate::MailRuleAction::Silence).unwrap()),
        )
        .unwrap();
        assert_eq!(storage::recent(&db, c).unwrap()[0].action, "silence");
    }
    drop(db);
    let db = crate::open_database(&path).unwrap();
    storage::delete(&db).unwrap();
    assert!(storage::recent(&db, 1).unwrap().is_empty());
}

#[test]
fn delayed_event_never_inherits_a_new_grant() {
    let view = View {
        grant: Some("new".into()),
        ..Default::default()
    };
    assert_eq!(view.retained_grant(None), None);
    assert_eq!(view.retained_grant(Some("old")), None);
    assert_eq!(view.retained_grant(Some("new")), Some("new"));
}
