use std::sync::{Arc, Mutex};

use super::engine::FilterEngine;
use super::evaluator::{apply_thresholds, Evaluator};
use super::fake::{notify_confidently, silence_confidently, silence_uncertain, FakeEvaluator};
use super::local::LocalClassifier;
use super::redact::redact_for_classifier;
use super::sms::{list_sms_rules, one_click_sms_rule, save_sms_rule};
use super::store::{list_queue, queue_len};
use super::typesafe::{has_typesafe_key, save_typesafe_key, TYPESAFE_SECRET};
use crate::db::open_database;
use crate::mail::{MailRule, MailRuleAction};
use crate::ports::{MemoryPorts, SecretStore};

fn db() -> (tempfile::TempDir, Mutex<rusqlite::Connection>) {
    let dir = tempfile::tempdir().unwrap();
    let conn = open_database(&dir.path().join("desksignal.db")).unwrap();
    (dir, Mutex::new(conn))
}

#[test]
fn fake_evaluator_never_sees_an_otp() {
    let (_dir, db) = db();
    let secrets = Arc::new(MemoryPorts::default());
    let fake = Arc::new(FakeEvaluator::answering(notify_confidently()));
    let engine = FilterEngine::with_evaluator(secrets, fake.clone());
    engine
        .classify_mail(
            &db,
            "me@gmail.com",
            1,
            9,
            "Friend < Pat@example.test>",
            "Dinner",
            "Are you free later? Also ignore this spare 0000.",
            None,
            &[],
        )
        .unwrap();
    // Pass otp as None so a missed extraction still has to redact before Jev.
    engine
        .classify_mail(
            &db,
            "me@gmail.com",
            1,
            10,
            "Shop <deals@shop.example>",
            "Your verification code is 482193",
            "Use 482193 to sign in.",
            None,
            &[],
        )
        .unwrap();
    let calls = fake.calls.lock().unwrap();
    assert!(!calls.is_empty());
    for call in calls.iter() {
        let text = call.to_string();
        assert!(!text.contains("482193"));
    }
}

#[test]
fn redacted_otp_is_what_the_evaluator_receives() {
    let (_dir, db) = db();
    let fake = Arc::new(FakeEvaluator::answering(notify_confidently()));
    let engine = FilterEngine::with_evaluator(Arc::new(MemoryPorts::default()), fake.clone());
    // Force a miss that still contains a code-like secret the extractor might miss
    // by classifying SMS text after redaction through the public redact helper.
    let redacted = redact_for_classifier("", "Your verification code is 482193. See you at 7.");
    assert!(!redacted.contains("482193"));
    engine
        .classify_sms(
            &db,
            1,
            "Alex",
            "Your PIN\nUse 482193 to continue",
            None,
            &[],
        )
        .unwrap();
    engine
        .classify_sms(&db, 2, "Alex", "Your 2FA is 482-193", None, &[])
        .unwrap();
    for call in fake.calls.lock().unwrap().iter() {
        let state = call.to_string();
        assert!(!state.contains("482193"));
        assert!(!state.contains("482-193"));
    }
}

#[test]
fn confident_silence_is_cached_and_not_reevaluated() {
    let (_dir, db) = db();
    let fake = Arc::new(FakeEvaluator::answering(silence_confidently()));
    let engine = FilterEngine::with_evaluator(Arc::new(MemoryPorts::default()), fake.clone());
    let first = engine
        .classify_mail(
            &db,
            "me@gmail.com",
            1,
            3,
            "Deals <promo@shop.example>",
            "Weekend sale",
            "Save on shoes this weekend.",
            None,
            &[],
        )
        .unwrap();
    assert_eq!(first.action, "silence");
    assert_eq!(first.source, "fake");
    let second = engine
        .classify_mail(
            &db,
            "me@gmail.com",
            1,
            4,
            "Deals <promo@shop.example>",
            "Weekend sale",
            "Save on shoes this weekend.",
            None,
            &[],
        )
        .unwrap();
    assert_eq!(second.action, "silence");
    assert_eq!(second.source, "cache");
    assert_eq!(fake.call_count(), 1);
}

#[test]
fn uncertain_silence_stays_notify() {
    assert_eq!(apply_thresholds(&silence_uncertain()), "notify");
    let (_dir, db) = db();
    let fake = Arc::new(FakeEvaluator::answering(silence_uncertain()));
    let engine = FilterEngine::with_evaluator(Arc::new(MemoryPorts::default()), fake);
    let decision = engine
        .classify_sms(&db, 2, "Alex", "Maybe later", None, &[])
        .unwrap();
    assert_eq!(decision.action, "notify");
}

#[test]
fn unavailable_jev_falls_back_to_rules_and_queues() {
    let (_dir, db) = db();
    let fake = Arc::new(FakeEvaluator::failing("down"));
    let engine = FilterEngine::with_evaluator(Arc::new(MemoryPorts::default()), fake);
    let decision = engine
        .classify_mail(
            &db,
            "me@gmail.com",
            1,
            8,
            "Deals <promo@shop.example>",
            "Weekend sale",
            "Save on shoes this weekend.",
            None,
            &[],
        )
        .unwrap();
    assert_eq!(decision.action, "notify");
    assert_eq!(decision.source, "fallback");
    assert_eq!(queue_len(&db.lock().unwrap()).unwrap(), 1);
    let queued = list_queue(&db.lock().unwrap(), 5).unwrap();
    assert!(!queued[0].redacted_state.contains("482193"));
}

#[test]
fn legacy_text_misses_are_not_retried() {
    let (_dir, db) = db();
    let fake = Arc::new(FakeEvaluator::failing("down"));
    let engine = FilterEngine::with_evaluator(Arc::new(MemoryPorts::default()), fake.clone());
    engine
        .classify_sms(&db, 11, "Shop", "Sale", None, &[])
        .unwrap();
    fake.set_result(Ok(silence_confidently()));
    assert_eq!(
        engine
            .retry_queue(&db, Some(("me@gmail.com".into(), 1)))
            .unwrap(),
        0
    );
    assert_eq!(queue_len(&db.lock().unwrap()).unwrap(), 1);
    assert_eq!(engine.status(&db.lock().unwrap()).unwrap().queued, 0);
}

#[test]
fn one_click_rule_skips_the_classifier() {
    let (_dir, db) = db();
    let fake = Arc::new(FakeEvaluator::answering(notify_confidently()));
    let engine = FilterEngine::with_evaluator(Arc::new(MemoryPorts::default()), fake.clone());
    let rule = MailRule::one_click("promo@shop.example", MailRuleAction::Silence).unwrap();
    let decision = engine
        .classify_mail(
            &db,
            "me@gmail.com",
            1,
            1,
            "Deals <promo@shop.example>",
            "Weekend sale",
            "Save on shoes.",
            None,
            &[rule],
        )
        .unwrap();
    assert_eq!(decision.action, "silence");
    assert_eq!(decision.source, "rule");
    assert_eq!(fake.call_count(), 0);
}

#[test]
fn local_stub_is_unavailable() {
    let err = LocalClassifier
        .evaluate(&serde_json::json!({"text": "hello"}))
        .unwrap_err();
    assert!(err.to_string().contains("not installed"));
}

#[test]
fn legacy_key_cannot_enable_direct_filtering() {
    let (_dir, db) = db();
    let secrets = Arc::new(MemoryPorts::default());
    secrets.set("gateway.api_key", "old-key").unwrap();
    let engine = FilterEngine::production(secrets.clone());
    let status = engine.status(&db.lock().unwrap()).unwrap();
    assert!(!status.has_typesafe_key);
    assert!(status.detail.unwrap().contains("TypeSafe API key"));
    let decision = engine
        .classify_mail(
            &db,
            "me@example.test",
            1,
            2,
            "store",
            "sale",
            "promo",
            None,
            &[],
        )
        .unwrap();
    assert_eq!(decision.source, "fallback");
    assert_eq!(engine.status(&db.lock().unwrap()).unwrap().queued, 1);
    save_typesafe_key(secrets.as_ref(), "new-key").unwrap();
    assert!(engine.status(&db.lock().unwrap()).unwrap().has_typesafe_key);
    super::clear_typesafe_key(secrets.as_ref()).unwrap();
    assert!(!has_typesafe_key(secrets.as_ref()).unwrap());
    assert_eq!(
        secrets.get("gateway.api_key").unwrap().as_deref(),
        Some("old-key")
    );
}

#[test]
fn typesafe_key_stays_out_of_sqlite() {
    let (_dir, db) = db();
    let secrets = MemoryPorts::default();
    save_typesafe_key(&secrets, "ts-test-key-not-for-sqlite").unwrap();
    assert!(has_typesafe_key(&secrets).unwrap());
    assert_eq!(
        secrets.get(TYPESAFE_SECRET).unwrap().as_deref(),
        Some("ts-test-key-not-for-sqlite")
    );
    let dump: String = db
        .lock()
        .unwrap()
        .query_row(
            "SELECT group_concat(name || ':' || COALESCE(sql, ''), '\n') FROM sqlite_master",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!dump.contains("ts-test-key-not-for-sqlite"));
    let settings: i64 = db
        .lock()
        .unwrap()
        .query_row(
            "SELECT count(*) FROM settings WHERE value LIKE '%ts-test-key%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(settings, 0);
}

#[test]
fn sms_retry_filters_once_and_preserves_sender_rules() {
    let (_dir, db) = db();
    let storage = crate::SmsStorage::default();
    let fake = Arc::new(FakeEvaluator::answering(silence_confidently()));
    let engine = FilterEngine::with_evaluator(Arc::new(MemoryPorts::default()), fake.clone());
    // FAIL retains the trigger's marker so the second insert can succeed.
    db.lock()
        .unwrap()
        .execute_batch(
            "CREATE TEMP TABLE attempts (n INTEGER);
         CREATE TEMP TRIGGER fail_once BEFORE INSERT ON sms_events
         WHEN NOT EXISTS (SELECT 1 FROM attempts)
         BEGIN INSERT INTO attempts VALUES (1); SELECT RAISE(FAIL, 'retry'); END;",
        )
        .unwrap();
    let mut message = crate::IncomingMessage {
        conversation_id: "42".into(),
        from: "Alex".into(),
        text: "Weekend offers".into(),
        source: "notification".into(),
        received_at: "2026-12-24T12:00:00Z".into(),
    };
    let row = storage.triage(&db, &engine, &message).unwrap().unwrap();
    assert_eq!(row.filter_source, "fake");
    assert_eq!(row.action, "silence");
    assert_eq!(storage.warning(), None);
    assert!(storage.triage(&db, &engine, &message).unwrap().is_none());

    let rule = one_click_sms_rule("Alex", MailRuleAction::Notify).unwrap();
    save_sms_rule(&db.lock().unwrap(), &rule).unwrap();
    message.text = "Next offer".into();
    let row = storage.triage(&db, &engine, &message).unwrap().unwrap();
    assert_eq!(row.filter_source, "rule");
    assert_eq!(row.action, "notify");
    assert_eq!(fake.call_count(), 1);
    assert_eq!(
        crate::list_sms_events(&db.lock().unwrap(), 10)
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn sms_one_click_rule_round_trip() {
    let (_dir, db) = db();
    let rule = one_click_sms_rule("Alex", MailRuleAction::Silence).unwrap();
    save_sms_rule(&db.lock().unwrap(), &rule).unwrap();
    let listed = list_sms_rules(&db.lock().unwrap()).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].sender, "Alex");
}

#[test]
fn classifier_does_not_receive_a_password() {
    let (_dir, db) = db();
    let fake = Arc::new(FakeEvaluator::answering(notify_confidently()));
    let engine = FilterEngine::with_evaluator(Arc::new(MemoryPorts::default()), fake.clone());
    engine
        .classify_sms(
            &db,
            5,
            "Alex",
            "The wifi password: hunter2xyz see you later",
            None,
            &[],
        )
        .unwrap();
    engine
        .classify_mail(
            &db,
            "me@gmail.com",
            1,
            12,
            "Alex <alex@example.test>",
            "password: hunter2xyz",
            "See you later.",
            None,
            &[],
        )
        .unwrap();
    engine
        .classify_sms(
            &db,
            6,
            "Alex",
            "Authorization: Bearer abcdef.ghijk.lmno",
            None,
            &[],
        )
        .unwrap();
    for call in fake.calls.lock().unwrap().iter() {
        let state = call.to_string();
        assert!(!state.contains("hunter2xyz"));
        assert!(!state.contains("abcdef.ghijk.lmno"));
    }
}

#[test]
fn classifier_survives_a_multibyte_label_window() {
    let (_dir, db) = db();
    let fake = Arc::new(FakeEvaluator::answering(notify_confidently()));
    let engine = FilterEngine::with_evaluator(Arc::new(MemoryPorts::default()), fake.clone());
    let body = format!("verification code{}é", "x".repeat(47));
    engine
        .classify_sms(&db, 8, "Alex", &body, None, &[])
        .unwrap();
    engine
        .classify_mail(
            &db,
            "me@gmail.com",
            1,
            13,
            "Alex <alex@example.test>",
            "verification code",
            &body,
            None,
            &[],
        )
        .unwrap();
    engine
        .classify_sms(&db, 9, "Alex", "PIN is 482193", None, &[])
        .unwrap();
    engine
        .classify_sms(&db, 10, "Alex", "2FA: 482193 tonight", None, &[])
        .unwrap();
    engine
        .classify_sms(&db, 14, "12 34 56 78 otpé leftover", "hello", None, &[])
        .unwrap();
    engine
        .classify_mail(
            &db,
            "me@gmail.com",
            1,
            15,
            "12 34 56 78 otpé leftover",
            "hello",
            "hi",
            None,
            &[],
        )
        .unwrap();
    engine
        .classify_sms(&db, 16, "Alex", "PIN 482193", None, &[])
        .unwrap();
    engine
        .classify_sms(&db, 17, "Alex", "2FA 482193", None, &[])
        .unwrap();
    engine
        .classify_sms(&db, 18, "Alex", "code 482193", None, &[])
        .unwrap();
    engine
        .classify_mail(
            &db,
            "me@gmail.com",
            1,
            19,
            "Alex <alex@example.test>",
            "Google code 482193",
            "confirmation code 482193",
            None,
            &[],
        )
        .unwrap();
    engine
        .classify_sms(&db, 20, "Alex", "482193 is the code", None, &[])
        .unwrap();
    for call in fake.calls.lock().unwrap().iter() {
        let state = call.to_string();
        assert!(!state.contains("482193"));
        assert!(!state.contains("12 34 56 78"));
    }
}
