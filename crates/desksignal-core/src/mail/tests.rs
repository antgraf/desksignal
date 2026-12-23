use std::sync::Arc;
use std::time::{Duration, Instant};

use super::connector::{GmailConnector, MailAuth, MailConnector};
use super::fake::{FakeImapMessage, FakeImapServer, FakeMailbox, FakeTokenServer};
use super::oauth::{OAuthEndpoints, OauthWizard};
use super::rules::MailRuleAction;
use super::runtime::MailRuntime;
use super::store::list_mail_messages;
use crate::db::open_database;
use crate::ports::{MemoryPorts, SecretStore};

fn otp_raw() -> String {
    "From: Bank <otp@bank.example>\r\nSubject: Sign-in\r\n\r\nYour verification code is 482193.\r\n".into()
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
    OauthWizard::save_client(secrets.as_ref(), "me@gmail.com", "client-id", "client-secret").unwrap();
    let wizard = OauthWizard::with_endpoints(OAuthEndpoints {
        auth_url: "http://127.0.0.1/auth".into(),
        token_url: tokens.url.clone(),
    });
    wizard
        .exchange(secrets.as_ref(), "auth-code", "http://127.0.0.1/", "verifier")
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
    let db = open_database(&dir.path().join("desksignal.db")).unwrap();
    let listed = runtime.refresh(&db).unwrap();
    assert_eq!(listed.len(), 2);
    let otp = listed.iter().find(|message| message.uid == 2).unwrap();
    assert_eq!(otp.otp.as_deref(), Some("482193"));
    assert_eq!(otp.action, "otp");

    runtime
        .add_one_click_rule(&db, "Deals <promo@shop.example>", MailRuleAction::Silence)
        .unwrap();
    let listed = list_mail_messages(&db, 10).unwrap();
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
    assert!(pending.auth_url.contains("https%3A%2F%2Fmail.google.com%2F"));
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
    runtime.connect_app_password("me@gmail.com", "app-pass").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = open_database(&dir.path().join("desksignal.db")).unwrap();
    let listed = runtime.refresh(&db).unwrap();
    assert_eq!(listed[0].otp.as_deref(), Some("482193"));
}
