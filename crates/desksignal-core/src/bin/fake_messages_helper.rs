//! Stand-in for `desksignal-messages --stdio`. Used by core tests. It never opens a browser.

use std::fs::OpenOptions;
use std::io::{self, BufRead, Write};

use serde_json::{json, Value};

fn main() {
    let mut state = "signed_out".to_string();
    let mut version = "0.1.0-fake".to_string();
    let mut send_log = None;
    let mut emit_message = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--desksignal-plugin" => return plugin(),
            "--stdio" => {}
            "--state" => state = args.next().unwrap_or(state),
            "--version" => version = args.next().unwrap_or(version),
            "--send-log" => send_log = args.next(),
            "--emit-message" => emit_message = true,
            _ => {}
        }
    }
    let mut stdout = io::stdout();
    emit(&mut stdout, &json!({"event": "state", "state": state}));
    if emit_message {
        emit(
            &mut stdout,
            &json!({
                "event": "message",
                "conversationId": "42",
                "from": "Alex",
                "text": "hello from the phone",
                "source": "notification",
                "receivedAt": "2026-12-22T22:24:00.000Z"
            }),
        );
    }

    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let parsed: Value = match serde_json::from_str(&line) {
            Ok(value) => value,
            Err(_) => {
                emit(
                    &mut stdout,
                    &json!({"id": null, "error": {"code": "invalid", "message": "Expected one JSON object per line."}}),
                );
                continue;
            }
        };
        let id = parsed.get("id").cloned().unwrap_or(Value::Null);
        let method = parsed.get("method").and_then(Value::as_str).unwrap_or("");
        match method {
            "status" => emit(
                &mut stdout,
                &json!({"id": id, "result": {"state": state, "version": version}}),
            ),
            "show" | "hide" | "sign_out" => emit(&mut stdout, &json!({"id": id, "result": {}})),
            "conversations.list" => emit(
                &mut stdout,
                &json!({"id": id, "result": {"conversations": [{
                    "accountPath": "/web/u/0",
                    "conversationId": "42",
                    "name": "Alex",
                    "snippet": "hello",
                    "unread": true,
                    "muted": false,
                    "time": "9:41 PM"
                }]}}),
            ),
            "messages.list" | "send"
                if parsed
                    .pointer("/params/accountPath")
                    .and_then(Value::as_str)
                    != Some("/web/u/0") =>
            {
                emit(
                    &mut stdout,
                    &json!({"id": id, "error": {"code": "interrupted", "message": "Account changed."}}),
                )
            }
            "messages.list" => emit(
                &mut stdout,
                &json!({"id": id, "result": {"conversationId": "42", "messages": [{
                    "messageId": "m1",
                    "outgoing": false,
                    "text": "hello from the phone",
                    "kind": "rcs",
                    "status": null,
                    "time": "9:41 PM"
                }]}}),
            ),
            "send" => {
                let text = parsed
                    .pointer("/params/text")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if let Some(path) = &send_log {
                    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
                        let _ = writeln!(file, "{text}");
                    }
                }
                if text == "exit" {
                    return;
                } else if text == "silent" {
                    continue;
                } else if text == "empty" {
                    emit(&mut stdout, &json!({"id": id, "result": {}}));
                } else if text == "internal" {
                    emit(
                        &mut stdout,
                        &json!({"id": id, "error": {"code":"internal", "message":"Error"}}),
                    );
                } else if text == "unknown" {
                    emit(
                        &mut stdout,
                        &json!({"id": id, "result": {"status": "unknown", "messageId": null, "kind": null, "conversationId": "42"}}),
                    );
                } else if text == "refuse" {
                    emit(
                        &mut stdout,
                        &json!({"id": id, "error": {"code": "not_sent", "message": "Nothing was sent."}}),
                    );
                } else {
                    emit(
                        &mut stdout,
                        &json!({"id": id, "result": {"status": "sent", "messageId": "m2", "kind": "sms", "conversationId": "42"}}),
                    );
                }
            }
            "" => emit(
                &mut stdout,
                &json!({"id": id, "error": {"code": "invalid", "message": "Expected id and method."}}),
            ),
            _ => emit(
                &mut stdout,
                &json!({"id": id, "error": {"code": "invalid", "message": "Unknown method."}}),
            ),
        }
    }
}

fn emit(stdout: &mut io::Stdout, value: &Value) {
    let _ = writeln!(stdout, "{value}");
    let _ = stdout.flush();
}

fn plugin() {
    let mut out = io::stdout();
    let frames: Vec<Value> = include_str!("../../../../docs/plugins/examples/session.jsonl")
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let mut ready = true;
    let mut receive = false;
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        let req: Value = serde_json::from_str(&line).unwrap();
        let method = req["method"].as_str().unwrap();
        let result = match method {
            "hello" => {
                receive = req["params"]["capabilities"].get("inbox.receive").is_some();
                req["params"].clone()
            }
            "status" if !ready => json!({"state":"signed_out"}),
            "status" => frames[3]["result"].clone(),
            "conversations.list" => frames[6]["result"].clone(),
            "messages.list" => frames[8]["result"].clone(),
            "send" => frames[10]["result"].clone(),
            "sign_out" => {
                ready = false;
                json!({})
            }
            _ => panic!("unexpected method"),
        };
        emit(&mut out, &json!({"id":req["id"],"result":result}));
        if receive && ready && method == "status" {
            emit(&mut out, &frames[4]);
        }
    }
}
