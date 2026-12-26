//! Fake Google token and Calendar servers. Live Google Calendar is not required.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use desksignal_core::{
    complete_with_code, fire_due_reminders, insert_reminder, reminder_fire_at, save_oauth_client,
    CalendarProvider, GoogleCalendar, GoogleEndpoints, MemoryPorts, NewCalendarEvent, NewReminder,
    SecretStore,
};
use serde_json::{json, Value};

struct FakeGoogle {
    base: String,
    events: Arc<Mutex<Vec<Value>>>,
}

impl FakeGoogle {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let stored = Arc::clone(&events);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut buf = vec![0u8; 16_384];
                let mut n = 0;
                while let Ok(bytes) = stream.read(&mut buf[n..]) {
                    if bytes == 0 {
                        break;
                    }
                    n += bytes;
                    let message = String::from_utf8_lossy(&buf[..n]);
                    if let Some((headers, body)) = message.split_once("\r\n\r\n") {
                        let length = headers
                            .to_ascii_lowercase()
                            .lines()
                            .find_map(|line| {
                                line.strip_prefix("content-length:")?
                                    .trim()
                                    .parse::<usize>()
                                    .ok()
                            })
                            .unwrap_or(0);
                        if body.len() >= length {
                            break;
                        }
                    }
                }
                let request = String::from_utf8_lossy(&buf[..n]).to_string();
                let (status, body) = handle(&request, &stored);
                if request.contains("drop-reply") {
                    continue;
                }
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        Self {
            base: format!("http://{addr}"),
            events,
        }
    }

    fn endpoints(&self) -> GoogleEndpoints {
        GoogleEndpoints {
            auth_url: format!("{}/auth", self.base),
            token_url: format!("{}/token", self.base),
            calendar_base: format!("{}/calendar/v3", self.base),
        }
    }
}

fn handle(request: &str, events: &Mutex<Vec<Value>>) -> (&'static str, String) {
    let mut lines = request.split("\r\n");
    let start = lines.next().unwrap_or("");
    let mut parts = start.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("/");
    let body = request.split("\r\n\r\n").nth(1).unwrap_or("");
    if method == "POST" && path.starts_with("/token") {
        if body.contains("grant_type=authorization_code") {
            if body.contains("code=account-b") {
                return (
                    "200 OK",
                    json!({"access_token":"other-account"}).to_string(),
                );
            }
            if !body.contains("code=test-code") || !body.contains("code_verifier=") {
                return (
                    "400 Bad Request",
                    json!({"error":"invalid_grant","error_description":"bad code"}).to_string(),
                );
            }
            return (
                "200 OK",
                json!({
                    "access_token": "access-1",
                    "refresh_token": "refresh-1",
                    "expires_in": 3600,
                    "token_type": "Bearer"
                })
                .to_string(),
            );
        }
        if body.contains("grant_type=refresh_token") && body.contains("refresh_token=refresh-1") {
            return (
                "200 OK",
                json!({
                    "access_token": "access-2",
                    "expires_in": 3600,
                    "token_type": "Bearer"
                })
                .to_string(),
            );
        }
        return (
            "400 Bad Request",
            json!({"error":"invalid_grant","error_description":"bad refresh"}).to_string(),
        );
    }
    if path.starts_with("/calendar/v3/calendars/primary/events") {
        let auth_ok = request.contains("Authorization: Bearer access-1")
            || request.contains("authorization: Bearer access-1")
            || request.contains("Authorization: Bearer access-2")
            || request.contains("authorization: Bearer access-2");
        if !auth_ok {
            return (
                "401 Unauthorized",
                json!({"error": {"message": "Invalid Credentials"}}).to_string(),
            );
        }
        if method == "POST" {
            let parsed: Value = serde_json::from_str(body).unwrap_or(json!({}));
            let created = json!({
                "id": format!("evt-{}", events.lock().unwrap().len() + 1),
                "summary": parsed.get("summary").cloned().unwrap_or(json!("")),
                "description": parsed.get("description").cloned().unwrap_or(json!("")),
                "start": parsed.get("start").cloned().unwrap_or(json!({})),
                "end": parsed.get("end").cloned().unwrap_or(json!({})),
                "htmlLink": "https://calendar.google.com/event?eid=evt"
            });
            events.lock().unwrap().push(created.clone());
            return ("200 OK", created.to_string());
        }
        if method == "GET" {
            return (
                "200 OK",
                json!({ "items": events.lock().unwrap().clone() }).to_string(),
            );
        }
    }
    ("404 Not Found", json!({"error":"missing"}).to_string())
}

#[test]
fn fake_google_oauth_creates_an_event_and_a_local_reminder() {
    let fake = FakeGoogle::start();
    let secrets = Arc::new(MemoryPorts::default());
    save_oauth_client(
        secrets.as_ref(),
        "desk-client.apps.googleusercontent.com",
        "desk-secret",
    )
    .unwrap();
    let calendar = GoogleCalendar::new(secrets.clone(), fake.endpoints()).unwrap();
    complete_with_code(
        calendar.http(),
        calendar.endpoints(),
        secrets.as_ref(),
        &desksignal_core::load_oauth_client(secrets.as_ref())
            .unwrap()
            .unwrap(),
        "http://127.0.0.1:9",
        "test-code",
        "verifier-value-that-is-long-enough-for-pkce-check",
    )
    .unwrap();
    assert!(calendar.is_connected().unwrap());
    assert_eq!(
        secrets
            .get("calendar.google.refresh_token")
            .unwrap()
            .as_deref(),
        Some("refresh-1")
    );

    let created = calendar
        .create_event(&NewCalendarEvent {
            title: "Project review".into(),
            description: "Bring notes".into(),
            start: "2026-12-24T15:00:00Z".into(),
            end: "2026-12-24T16:00:00Z".into(),
        })
        .unwrap();
    assert_eq!(created.title, "Project review");
    assert_eq!(created.id, "evt-1");
    assert_eq!(calendar.list_upcoming(10).unwrap().len(), 1);
    assert_eq!(fake.events.lock().unwrap().len(), 1);

    let dir = tempfile::tempdir().unwrap();
    let conn = desksignal_core::open_database(&dir.path().join("desksignal.db")).unwrap();
    let fire_at = reminder_fire_at(&created.start, 0).unwrap();
    insert_reminder(
        &conn,
        &NewReminder {
            provider: calendar.id().into(),
            event_id: created.id,
            title: created.title,
            fire_at,
        },
    )
    .unwrap();
    let fired = fire_due_reminders(&conn, secrets.as_ref(), true, "2026-12-24T15:00:00Z").unwrap();
    assert_eq!(fired, 1);
    let notes = secrets.notifications.lock().unwrap().clone();
    assert_eq!(
        notes,
        vec![("Calendar reminder".into(), "Project review".into())]
    );
}

fn authorize(calendar: &GoogleCalendar, code: &str) -> desksignal_core::Result<()> {
    let pending = calendar.begin_connect()?;
    assert!(pending
        .authorization_url
        .contains("code_challenge_method=S256"));
    let state = url::Url::parse(&pending.authorization_url)
        .unwrap()
        .query_pairs()
        .find(|(key, _)| key == "state")
        .unwrap()
        .1
        .into_owned();
    let redirect = format!("{}?code={code}&state={state}", pending.redirect_uri());
    thread::spawn(move || {
        let _ = reqwest::blocking::get(&redirect);
    });
    calendar.finish_connect(pending)
}

#[test]
fn loopback_connect_exchanges_the_code() {
    let fake = FakeGoogle::start();
    let secrets = Arc::new(MemoryPorts::default());
    save_oauth_client(
        secrets.as_ref(),
        "desk-client.apps.googleusercontent.com",
        "",
    )
    .unwrap();
    let calendar = GoogleCalendar::new(secrets.clone(), fake.endpoints()).unwrap();
    authorize(&calendar, "test-code").unwrap();
    assert!(calendar.is_connected().unwrap());
    calendar.disconnect().unwrap();
    assert!(!calendar.is_connected().unwrap());
}

#[test]
fn reconnect_never_mixes_accounts_or_clients() {
    let fake = FakeGoogle::start();
    let store = Arc::new(MemoryPorts::default());
    let calendar = GoogleCalendar::new(store.clone(), fake.endpoints()).unwrap();
    calendar.save_client("client-a", "secret-a").unwrap();
    authorize(&calendar, "test-code").unwrap();
    calendar.save_client("client-a", "").unwrap();
    assert_eq!(
        store
            .get("calendar.google.client_secret")
            .unwrap()
            .as_deref(),
        Some("secret-a")
    );
    assert!(authorize(&calendar, "account-b")
        .unwrap_err()
        .to_string()
        .contains("refresh token"));
    assert_eq!(
        store
            .get("calendar.google.access_token")
            .unwrap()
            .as_deref(),
        Some("access-1")
    );
    store.set("calendar.google.expires_at", "0").unwrap();
    calendar.list_upcoming(1).unwrap();
    assert_eq!(
        store
            .get("calendar.google.access_token")
            .unwrap()
            .as_deref(),
        Some("access-2")
    );
    assert_eq!(
        store
            .get("calendar.google.refresh_token")
            .unwrap()
            .as_deref(),
        Some("refresh-1")
    );
    calendar.save_client("client-b", "").unwrap();
    assert!(!calendar.is_connected().unwrap());
    assert!(calendar.list_upcoming(1).is_err());
    for key in [
        "client_secret",
        "access_token",
        "expires_at",
        "refresh_token",
    ] {
        assert!(store
            .get(&format!("calendar.google.{key}"))
            .unwrap()
            .is_none());
    }
}

#[test]
fn creation_validates_before_post_and_retries_only_the_reminder() {
    use desksignal_core::{create_with_reminder, list_reminders, schedule_event_reminder};
    let fake = FakeGoogle::start();
    let calendar = GoogleCalendar::new(Arc::new(MemoryPorts::default()), fake.endpoints()).unwrap();
    calendar.save_client("client-a", "").unwrap();
    authorize(&calendar, "test-code").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = Mutex::new(desksignal_core::open_database(&dir.path().join("db")).unwrap());
    let mut event = NewCalendarEvent {
        title: "Demo".into(),
        description: String::new(),
        start: "2026-12-24T15:00:00Z".into(),
        end: "2026-12-24T16:00:00Z".into(),
    };
    for invalid in [-1, 10081] {
        assert!(create_with_reminder(&calendar, &db, event.clone(), invalid).is_err());
    }
    assert!(fake.events.lock().unwrap().is_empty());
    db.lock()
        .unwrap()
        .execute_batch("PRAGMA query_only=ON")
        .unwrap();
    let created = create_with_reminder(&calendar, &db, event.clone(), 5).unwrap();
    assert!(!created.reminder_scheduled);
    db.lock()
        .unwrap()
        .execute_batch("PRAGMA query_only=OFF")
        .unwrap();
    for _ in 0..2 {
        schedule_event_reminder(&db, calendar.id(), &created.event, 5).unwrap();
    }
    assert_eq!(fake.events.lock().unwrap().len(), 1);
    assert_eq!(list_reminders(&db.lock().unwrap(), 5).unwrap().len(), 1);
    event.title = "drop-reply".into();
    let err = create_with_reminder(&calendar, &db, event, 5).unwrap_err();
    assert!(err.to_string().contains("Check Google Calendar"));
    assert_eq!(fake.events.lock().unwrap().len(), 2);
    assert_eq!(list_reminders(&db.lock().unwrap(), 5).unwrap().len(), 1);
}
