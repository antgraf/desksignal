//! Stand-in for `desksignal-messages --stdio`. Used by core tests. It never opens a browser.

use std::io::{self, BufRead, Write};

use serde_json::{json, Value};

fn main() {
    let mut state = "signed_out".to_string();
    let mut version = "0.1.0-fake".to_string();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--stdio" => {}
            "--state" => state = args.next().unwrap_or(state),
            "--version" => version = args.next().unwrap_or(version),
            _ => {}
        }
    }
    let mut stdout = io::stdout();
    emit(&mut stdout, &json!({"event": "state", "state": state}));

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
        match parsed.get("method").and_then(Value::as_str) {
            Some("status") => emit(
                &mut stdout,
                &json!({"id": id, "result": {"state": state, "version": version}}),
            ),
            Some(_) => emit(
                &mut stdout,
                &json!({"id": id, "error": {"code": "invalid", "message": "Unknown method."}}),
            ),
            None => emit(
                &mut stdout,
                &json!({"id": id, "error": {"code": "invalid", "message": "Expected id and method."}}),
            ),
        }
    }
}

fn emit(stdout: &mut io::Stdout, value: &Value) {
    let _ = writeln!(stdout, "{value}");
    let _ = stdout.flush();
}
