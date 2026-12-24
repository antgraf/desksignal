use std::sync::{Arc, Barrier, Mutex};
use std::time::{Duration, Instant};

use super::connector::{GmailConnector, MailAuth, MailConnector};
use super::fake::{FakeImapMessage, FakeImapServer, FakeMailbox, FakeTokenServer};
use super::oauth::{OAuthEndpoints, OauthWizard};
use super::rules::MailRuleAction;
use super::runtime::MailRuntime;

use crate::db::open_database;
use crate::filter::{silence_confidently, FakeEvaluator, FilterEngine};
use crate::ports::{MemoryPorts, SecretStore};

fn otp_raw() -> String {
    "From: Bank <otp@bank.example>\r\nSubject: Sign-in\r\n\r\nYour verification code is 482193.\r\n"
        .into()
}

fn promo_raw() -> String {
    "From: Deals <promo@shop.example>\r\nSubject: Weekend sale\r\n\r\nSave on shoes this weekend.\r\n".into()
}

#[test]
fn fake_connector_lists_without_gmail() {
    let mut connector = super::FakeMailConnector::with_messages(vec![super::MailMessage {
        uid: 3,
        from: "Bank <otp@bank.example>".into(),
        subject: "Code".into(),
        body: "Your verification code is 111222.".into(),
        received_at: "now".into(),
    }]);
    connector
        .connect(&MailAuth::Xoauth2 {
            user: "me@gmail.com".into(),
            access_token: "token".into(),
        })
        .unwrap();
    let listed = connector.list_recent(10).unwrap();
    assert_eq!(listed[0].uid, 3);
    assert_eq!(
        super::extract_otp(&listed[0].subject, &listed[0].body).as_deref(),
        Some("111222")
    );
}

#[test]
fn gmail_connector_reads_fake_imap_with_xoauth2() {
    let server = FakeImapServer::start(FakeMailbox {
        user: "me@gmail.com".into(),
        access_token: "access-token".into(),
        password: None,
        messages: vec![FakeImapMessage {
            uid: 11,
            raw: otp_raw(),
        }],
    });
    let mut connector = GmailConnector::at("127.0.0.1", server.port, false);
    connector
        .connect(&MailAuth::Xoauth2 {
            user: "me@gmail.com".into(),
            access_token: "access-token".into(),
        })
        .unwrap();
    let messages = connector.list_recent(10).unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].from, "Bank <otp@bank.example>");
    assert!(messages[0].body.contains("482193"));
    connector.disconnect();
}

#[test]
fn oauth_refresh_and_rules_run_against_fakes() {
    let tokens = FakeTokenServer::start("access-token", "refresh-token");
    let imap = FakeImapServer::start(FakeMailbox {
        user: "me@gmail.com".into(),
        access_token: "access-token".into(),
        password: Some("app-pass".into()),
        messages: vec![
            FakeImapMessage {
                uid: 1,
                raw: promo_raw(),
            },
            FakeImapMessage {
                uid: 2,
                raw: otp_raw(),
            },
        ],
    });
    let secrets = Arc::new(MemoryPorts::default());
    OauthWizard::save_client(
        secrets.as_ref(),
        "me@gmail.com",
        "client-id",
        "client-secret",
    )
    .unwrap();
    let wizard = OauthWizard::with_endpoints(OAuthEndpoints {
        auth_url: "http://127.0.0.1/auth".into(),
        token_url: tokens.url.clone(),
    });
    wizard
        .exchange(
            secrets.as_ref(),
            "auth-code",
            "http://127.0.0.1/",
            "verifier",
        )
        .unwrap();
    assert_eq!(
        secrets.get("gmail.refresh_token").unwrap().as_deref(),
        Some("refresh-token")
    );

    let runtime = MailRuntime::with_fakes(
        secrets,
        "127.0.0.1".into(),
        imap.port,
        OAuthEndpoints {
            auth_url: "http://127.0.0.1/auth".into(),
            token_url: tokens.url.clone(),
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let db = Mutex::new(open_database(&dir.path().join("desksignal.db")).unwrap());
    runtime
        .poll(&db, |_| panic!("baseline should be silent"))
        .unwrap();
    let listed = runtime.snapshot(&db.lock().unwrap()).unwrap().messages;
    assert_eq!(listed.len(), 2);
    let otp = listed.iter().find(|message| message.uid == 2).unwrap();
    assert_eq!(otp.otp.as_deref(), Some("482193"));
    assert_eq!(otp.action, "otp");

    runtime
        .add_one_click_rule(
            &db.lock().unwrap(),
            "me@gmail.com",
            "Deals <promo@shop.example>",
            MailRuleAction::Silence,
        )
        .unwrap();
    let listed = runtime.snapshot(&db.lock().unwrap()).unwrap().messages;
    let promo = listed.iter().find(|message| message.uid == 1).unwrap();
    assert_eq!(promo.action, "silence");
}

#[test]
fn oauth_loopback_receives_the_code() {
    let secrets = MemoryPorts::default();
    OauthWizard::save_client(&secrets, "me@gmail.com", "client-id", "client-secret").unwrap();
    let wizard = OauthWizard::new();
    let pending = wizard.begin(&secrets).unwrap();
    assert!(pending.auth_url.contains("code_challenge"));
    assert!(pending
        .auth_url
        .contains("https%3A%2F%2Fmail.google.com%2F"));
    let state = pending
        .auth_url
        .split("state=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap()
        .to_string();
    let redirect = pending.redirect_uri.clone();
    std::thread::spawn(move || {
        let url = format!("{redirect}?code=abc&state={state}");
        let _ = crate::mail::http::get(&url);
    });
    let deadline = Instant::now() + Duration::from_secs(3);
    let code = loop {
        if let Some(result) = pending.try_code() {
            break result.unwrap();
        }
        if Instant::now() > deadline {
            panic!("loopback did not receive the code");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(code, "abc");
}

#[test]
fn app_password_fallback_reads_fake_imap() {
    let imap = FakeImapServer::start(FakeMailbox {
        user: "me@gmail.com".into(),
        access_token: "unused".into(),
        password: Some("app-pass".into()),
        messages: vec![FakeImapMessage {
            uid: 4,
            raw: otp_raw(),
        }],
    });
    let secrets = Arc::new(MemoryPorts::default());
    let runtime = MailRuntime::with_fakes(
        secrets,
        "127.0.0.1".into(),
        imap.port,
        OAuthEndpoints::default(),
    );
    runtime
        .connect_app_password("me@gmail.com", "app-pass")
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = Mutex::new(open_database(&dir.path().join("desksignal.db")).unwrap());
    runtime
        .poll(&db, |_| panic!("baseline should be silent"))
        .unwrap();
    let listed = runtime.snapshot(&db.lock().unwrap()).unwrap().messages;
    assert_eq!(listed[0].otp.as_deref(), Some("482193"));
}

fn account_server() -> FakeImapServer {
    FakeImapServer::start(FakeMailbox {
        user: "me@gmail.com".into(),
        access_token: "unused".into(),
        password: Some("app-pass".into()),
        messages: vec![FakeImapMessage {
            uid: 7,
            raw: otp_raw(),
        }],
    })
}

fn account_runtime(secrets: Arc<MemoryPorts>, server: &FakeImapServer) -> MailRuntime {
    MailRuntime::with_fakes(
        secrets,
        "127.0.0.1".into(),
        server.port,
        OAuthEndpoints::default(),
    )
}

#[test]
fn authentication_and_snapshots_are_scoped_to_verified_mailbox() {
    let server = account_server();
    let secrets = Arc::new(MemoryPorts::default());
    let dir = tempfile::tempdir().unwrap();
    let db = Mutex::new(open_database(&dir.path().join("desksignal.db")).unwrap());
    let runtime = account_runtime(secrets.clone(), &server);
    assert!(runtime
        .connect_app_password("me@gmail.com", "rejected")
        .is_err());
    assert!(secrets.get("gmail.app_password").unwrap().is_none());
    let runtime = account_runtime(secrets, &server);
    let snapshot = || runtime.snapshot(&db.lock().unwrap()).unwrap();
    assert!(!snapshot().connected);
    runtime
        .connect_app_password("me@gmail.com", "app-pass")
        .unwrap();
    runtime.poll(&db, |_| panic!("baseline")).unwrap();
    runtime
        .add_one_click_rule(
            &db.lock().unwrap(),
            "me@gmail.com",
            "otp@bank.example",
            MailRuleAction::Silence,
        )
        .unwrap();
    assert_eq!(snapshot().messages[0].action, "silence");
    runtime
        .add_one_click_rule(
            &db.lock().unwrap(),
            "me@gmail.com",
            "otp@bank.example",
            MailRuleAction::Notify,
        )
        .unwrap();
    assert_eq!(snapshot().rules.len(), 1);
    assert_eq!(snapshot().messages[0].action, "notify");
    runtime.disconnect().unwrap();
    assert!(!snapshot().connected);
    assert!(snapshot().messages.is_empty() && snapshot().rules.is_empty());

    server.set_user("other@gmail.com");
    server.set_messages(vec![FakeImapMessage {
        uid: 7,
        raw: promo_raw(),
    }]);
    runtime
        .connect_app_password("other@gmail.com", "app-pass")
        .unwrap();
    assert!(snapshot().messages.is_empty() && snapshot().rules.is_empty());
    runtime
        .poll(&db, |_| panic!("new account baseline"))
        .unwrap();
    assert_eq!(snapshot().messages[0].subject, "Weekend sale");
    assert!(runtime
        .add_one_click_rule(
            &db.lock().unwrap(),
            "me@gmail.com",
            "otp@bank.example",
            MailRuleAction::Silence
        )
        .is_err());

    server.set_uid_validity(2);
    server.set_messages(vec![FakeImapMessage {
        uid: 7,
        raw: otp_raw(),
    }]);
    runtime
        .poll(&db, |_| panic!("new generation baseline"))
        .unwrap();
    assert_eq!(snapshot().messages[0].action, "otp");
}

#[test]
fn all_new_mail_is_delivered_once_across_pages_and_restart() {
    let server = account_server();
    let secrets = Arc::new(MemoryPorts::default());
    let dir = tempfile::tempdir().unwrap();
    let db = Mutex::new(open_database(&dir.path().join("desksignal.db")).unwrap());
    let runtime = account_runtime(secrets.clone(), &server);
    runtime
        .connect_app_password("me@gmail.com", "app-pass")
        .unwrap();
    runtime.poll(&db, |_| panic!("baseline")).unwrap();
    runtime
        .add_one_click_rule(
            &db.lock().unwrap(),
            "me@gmail.com",
            "promo@shop.example",
            MailRuleAction::Silence,
        )
        .unwrap();
    server.set_messages(
        (8..=39)
            .map(|uid| FakeImapMessage {
                uid,
                raw: if uid == 10 { promo_raw() } else { otp_raw() },
            })
            .collect(),
    );
    let restarted = account_runtime(secrets, &server);
    let delivered = Mutex::new(Vec::new());
    // A failed second page must roll back as a unit, without replaying page one.
    db.lock()
        .unwrap()
        .execute_batch(
            "CREATE TEMP TRIGGER fail_page BEFORE INSERT ON inbox_messages
         WHEN NEW.uid = 39 BEGIN SELECT RAISE(ABORT, 'write failure'); END;",
        )
        .unwrap();
    assert!(restarted
        .poll(&db, |row| delivered.lock().unwrap().push(row.uid))
        .is_err());
    assert_eq!(delivered.lock().unwrap().len(), 29);
    db.lock()
        .unwrap()
        .execute_batch("DROP TRIGGER fail_page")
        .unwrap();
    restarted
        .poll(&db, |row| delivered.lock().unwrap().push(row.uid))
        .unwrap();
    assert_eq!(
        *delivered.lock().unwrap(),
        (8..=39).filter(|uid| *uid != 10).collect::<Vec<_>>()
    );
    restarted
        .poll(&db, |_| panic!("duplicate notification"))
        .unwrap();
}

#[test]
fn delayed_fetch_leaves_shared_database_and_snapshot_available() {
    let server = account_server();
    let dir = tempfile::tempdir().unwrap();
    let db = Mutex::new(open_database(&dir.path().join("desksignal.db")).unwrap());
    let runtime = account_runtime(Arc::new(MemoryPorts::default()), &server);
    runtime
        .connect_app_password("me@gmail.com", "app-pass")
        .unwrap();
    let barrier = Arc::new(Barrier::new(2));
    server.set_fetch_barrier(barrier.clone());
    std::thread::scope(|scope| {
        let worker = scope.spawn(|| runtime.poll(&db, |_| {}));
        barrier.wait();
        let result = db.try_lock().ok().map(|conn| runtime.snapshot(&conn));
        barrier.wait();
        assert!(result.unwrap().unwrap().connected);
        worker.join().unwrap().unwrap();
    });
}

#[test]
fn jev_silences_a_rule_miss_and_rules_still_win() {
    let server = account_server();
    server.set_messages(vec![
        FakeImapMessage {
            uid: 7,
            raw: otp_raw(),
        },
        FakeImapMessage {
            uid: 8,
            raw: promo_raw(),
        },
    ]);
    let secrets = Arc::new(MemoryPorts::default());
    let fake = Arc::new(FakeEvaluator::answering(silence_confidently()));
    let runtime = account_runtime(secrets.clone(), &server).with_filter(Arc::new(
        FilterEngine::with_evaluator(secrets, fake.clone()),
    ));
    runtime
        .connect_app_password("me@gmail.com", "app-pass")
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = Mutex::new(open_database(&dir.path().join("desksignal.db")).unwrap());
    runtime.poll(&db, |_| panic!("baseline")).unwrap();
    let listed = runtime.snapshot(&db.lock().unwrap()).unwrap().messages;
    let promo = listed.iter().find(|message| message.uid == 8).unwrap();
    let otp = listed.iter().find(|message| message.uid == 7).unwrap();
    assert_eq!(promo.action, "silence");
    assert_eq!(otp.action, "otp");
    assert_eq!(otp.otp.as_deref(), Some("482193"));
    for call in fake.calls.lock().unwrap().iter() {
        assert!(!call.to_string().contains("482193"));
    }
    runtime
        .add_one_click_rule(
            &db.lock().unwrap(),
            "me@gmail.com",
            "promo@shop.example",
            MailRuleAction::Notify,
        )
        .unwrap();
    let listed = runtime.snapshot(&db.lock().unwrap()).unwrap().messages;
    let promo = listed.iter().find(|message| message.uid == 8).unwrap();
    assert_eq!(promo.action, "notify");
}
