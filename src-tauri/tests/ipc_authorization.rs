//! Authorization and malformed-message tests for the local IPC channel
//! (issue #241). They drive the real request pipeline over a real Unix
//! socket: a listener accepts connections, feeds each line through
//! `ipc::respond_to_line` (the same function both transports use) and writes
//! the envelope back. The Windows named pipe transport shares this pipeline
//! and is covered by the unit tests in `src/ipc.rs`; spinning a named pipe
//! server inside CI requires a Windows runner with pipe-creation rights.

#![cfg(unix)]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use updainium_lib::ipc;

const TOKEN: &str = "integration-test-token";

struct Server {
    path: PathBuf,
    dispatched: Arc<AtomicBool>,
}

impl Server {
    fn start() -> Self {
        let directory = std::env::temp_dir().join(format!(
            "upd-ipc-auth-{}-{:x}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).expect("creates dir");
        let path = directory.join("test.sock");
        let listener = UnixListener::bind(&path).expect("binds");
        let dispatched = Arc::new(AtomicBool::new(false));
        let worker_dispatched = Arc::clone(&dispatched);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let dispatched = Arc::clone(&worker_dispatched);
                std::thread::spawn(move || {
                    let Ok(mut writer) = stream.try_clone() else {
                        return;
                    };
                    let mut reader = BufReader::new(stream);
                    let mut line = String::new();
                    if reader.read_line(&mut line).is_err() {
                        return;
                    }
                    let response = ipc::respond_to_line(&line, TOKEN, |_request| {
                        dispatched.store(true, Ordering::SeqCst);
                        serde_json::json!({
                            "schemaVersion": "1.0",
                            "kind": "status.v1",
                            "ok": true,
                            "data": { "instance": true },
                            "error": null,
                            "generatedAt": "2026-07-14T09:30:00Z"
                        })
                    });
                    let _ = writer.write_all(response.to_string().as_bytes());
                    let _ = writer.write_all(b"\n");
                });
            }
        });
        Self { path, dispatched }
    }

    fn send(&self, line: &str) -> Option<serde_json::Value> {
        let mut stream = UnixStream::connect(&self.path).expect("connects");
        stream
            .write_all(line.as_bytes())
            .and_then(|_| stream.write_all(b"\n"))
            .expect("writes");
        let mut reader = BufReader::new(stream);
        let mut response = String::new();
        reader.read_line(&mut response).expect("reads");
        if response.trim().is_empty() {
            None
        } else {
            Some(serde_json::from_str(response.trim()).expect("parses envelope"))
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let directory = self.path.parent().expect("has parent");
        std::fs::remove_dir_all(directory).ok();
    }
}

fn request_with_token(token: Option<&str>) -> String {
    let mut request = serde_json::json!({ "id": "test-1", "command": "status" });
    if let Some(token) = token {
        request["token"] = serde_json::Value::String(token.to_string());
    }
    request.to_string()
}

#[test]
fn authorized_requests_reach_the_dispatcher() {
    let server = Server::start();
    let response = server
        .send(&request_with_token(Some(TOKEN)))
        .expect("envelope");

    assert_eq!(response["ok"], true);
    assert_eq!(response["kind"], "status.v1");
    assert_eq!(response["data"]["instance"], true);
    assert!(server.dispatched.load(Ordering::SeqCst));
}

#[test]
fn wrong_tokens_are_rejected_and_never_dispatched() {
    let server = Server::start();
    let response = server
        .send(&request_with_token(Some("not-the-token")))
        .expect("envelope");

    assert_eq!(response["ok"], false);
    assert_eq!(response["error"]["code"], "IPC_FORBIDDEN");
    assert_eq!(response["data"], serde_json::Value::Null);
    assert!(!server.dispatched.load(Ordering::SeqCst));
}

#[test]
fn missing_tokens_are_rejected() {
    let server = Server::start();
    let response = server.send(&request_with_token(None)).expect("envelope");

    assert_eq!(response["error"]["code"], "IPC_FORBIDDEN");
    assert!(!server.dispatched.load(Ordering::SeqCst));
}

#[test]
fn malformed_messages_get_usage_errors() {
    let server = Server::start();
    for line in ["", "not json at all", r#"{"id": 12}"#, "[]", "null"] {
        let response = server.send(line).expect("envelope");
        assert_eq!(response["ok"], false, "line: {line}");
        assert_eq!(response["error"]["code"], "USAGE_ERROR", "line: {line}");
    }
    assert!(!server.dispatched.load(Ordering::SeqCst));
}

#[test]
fn oversized_payloads_get_payload_too_large() {
    let server = Server::start();
    let line = format!(
        r#"{{"id":"1","command":"status","token":"{TOKEN}","fill":"{}"}}"#,
        "x".repeat(2 * 1024 * 1024)
    );
    let response = server.send(&line).expect("envelope");

    assert_eq!(response["error"]["code"], "PAYLOAD_TOO_LARGE");
    assert!(!server.dispatched.load(Ordering::SeqCst));
}
