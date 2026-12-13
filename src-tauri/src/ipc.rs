//! Minimal local IPC server that lets the `upd` CLI and third-party tools
//! talk to the running instance. The transport is a newline-delimited JSON
//! protocol over a Unix domain socket (macOS/Linux) or a named pipe
//! (Windows), both scoped to the current user. Issue #241 hardens and
//! extends this channel; the protocol follows docs/integration/contract.md.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::Value;
use tauri::{Emitter, Manager, Runtime};

const MAX_REQUEST_BYTES: usize = 2 * 1024 * 1024;
/// Upper bound for waiting on the frontend; the CLI enforces its own deadline.
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(3600);

#[derive(serde::Deserialize, serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct IpcRequest {
    pub id: String,
    pub command: String,
    #[serde(default)]
    pub args: Option<Value>,
}

struct PendingResponses(Mutex<HashMap<String, tokio::sync::oneshot::Sender<Value>>>);

/// Registers the IPC server and the `ipc_respond` command. Called from setup.
pub fn install<R: Runtime>(app: &tauri::AppHandle<R>) {
    app.manage(PendingResponses(Mutex::new(HashMap::new())));
    #[cfg(unix)]
    std::thread::spawn({
        let app = app.clone();
        move || unix::serve(&app)
    });
    #[cfg(windows)]
    tauri::async_runtime::spawn(windows::serve(app.clone()));
}

/// Delivers the frontend's answer for a request id.
#[tauri::command]
pub fn ipc_respond<R: Runtime>(
    app: tauri::AppHandle<R>,
    id: String,
    response: Value,
) -> Result<(), String> {
    let sender = app
        .try_state::<PendingResponses>()
        .and_then(|pending| pending.0.lock().ok()?.remove(&id));
    if let Some(sender) = sender {
        let _ = sender.send(response);
    }
    Ok(())
}

fn kind_for_command(command: &str) -> &'static str {
    match command {
        "status" => "status.v1",
        "check" | "list" | "search" | "review" => "list.v1",
        "add" => "ack.v1",
        _ => "error.v1",
    }
}

fn envelope(kind: &str, ok: bool, data: Value, code: Option<&str>, message: Option<&str>) -> Value {
    let error = if ok {
        Value::Null
    } else {
        serde_json::json!({
            "code": code.unwrap_or("OPERATION_FAILED"),
            "message": message.unwrap_or("The operation failed."),
            "retriable": false,
        })
    };
    serde_json::json!({
        "schemaVersion": "1.0",
        "kind": kind,
        "ok": ok,
        "data": if ok { data } else { Value::Null },
        "error": error,
        "generatedAt": crate::rfc3339_now(),
    })
}

/// Handles a request: `add` is queued here through the existing deep-link
/// flow, everything else is forwarded to the frontend.
fn handle_request<R: Runtime>(app: &tauri::AppHandle<R>, request: &IpcRequest) -> Value {
    match request.command.as_str() {
        "add" => handle_add(app, request),
        "status" | "check" => forward_to_frontend(app, request),
        other => envelope(
            "error.v1",
            false,
            Value::Null,
            Some("USAGE_ERROR"),
            Some(&format!("Unknown command '{other}'.")),
        ),
    }
}

fn handle_add<R: Runtime>(app: &tauri::AppHandle<R>, request: &IpcRequest) -> Value {
    let Some(url) = request
        .args
        .as_ref()
        .and_then(|args| args.get("url"))
        .and_then(Value::as_str)
    else {
        return envelope(
            "ack.v1",
            false,
            Value::Null,
            Some("USAGE_ERROR"),
            Some("The add command requires a 'url' argument."),
        );
    };
    let parsed = match url::Url::parse(url) {
        Ok(parsed) if parsed.scheme() == "http" || parsed.scheme() == "https" => parsed,
        _ => {
            return envelope(
                "ack.v1",
                false,
                Value::Null,
                Some("INVALID_URL"),
                Some(&format!("'{url}' is not a valid http(s) repository URL.")),
            );
        }
    };
    let deep_link = url::Url::parse_with_params("updainium://add", &[("url", parsed.as_str())])
        .map(|link| link.to_string())
        .unwrap_or_else(|_| format!("updainium://add?url={url}"));
    crate::deep_link::handle_urls(app, &[format!("updainium://add?url={}", urlencode(url))]);
    envelope(
        "ack.v1",
        true,
        serde_json::json!({
            "status": "queued",
            "id": null,
            "deepLink": deep_link,
        }),
        None,
        None,
    )
}

fn urlencode(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(*byte as char)
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

fn forward_to_frontend<R: Runtime>(app: &tauri::AppHandle<R>, request: &IpcRequest) -> Value {
    let (sender, receiver) = tokio::sync::oneshot::channel::<Value>();
    if let Some(pending) = app.try_state::<PendingResponses>() {
        if let Ok(mut map) = pending.0.lock() {
            map.insert(request.id.clone(), sender);
        }
    }
    if app.emit("ipc://request", request).is_err() {
        return envelope(
            "error.v1",
            false,
            Value::Null,
            Some("IPC_UNAVAILABLE"),
            Some("The request could not be delivered to the interface."),
        );
    }
    match wait_for_response(receiver) {
        Some(response) => {
            let ok = response.get("ok").and_then(Value::as_bool).unwrap_or(false);
            if ok {
                envelope(
                    kind_for_command(&request.command),
                    true,
                    response["data"].clone(),
                    None,
                    None,
                )
            } else {
                envelope(
                    "error.v1",
                    false,
                    Value::Null,
                    response.get("code").and_then(Value::as_str),
                    response.get("message").and_then(Value::as_str),
                )
            }
        }
        None => envelope(
            kind_for_command(&request.command),
            false,
            Value::Null,
            Some("TIMEOUT"),
            Some("The interface did not answer in time."),
        ),
    }
}

/// Waits for the frontend's answer with an overall deadline. `None` means the
/// sender disappeared or the deadline passed.
fn wait_for_response(mut receiver: tokio::sync::oneshot::Receiver<Value>) -> Option<Value> {
    let deadline = std::time::Instant::now() + RESPONSE_TIMEOUT;
    loop {
        match receiver.try_recv() {
            Ok(value) => return Some(value),
            Err(tokio::sync::oneshot::error::TryRecvError::Closed) => return None,
            Err(tokio::sync::oneshot::error::TryRecvError::Empty) => {
                if std::time::Instant::now() >= deadline {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

fn socket_directory<R: Runtime>(app: &tauri::AppHandle<R>) -> Option<std::path::PathBuf> {
    let directory = app.path().app_config_dir().ok()?;
    std::fs::create_dir_all(&directory).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700));
    }
    Some(directory)
}

#[cfg(unix)]
mod unix {
    use super::*;

    pub fn serve<R: Runtime>(app: &tauri::AppHandle<R>) {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::fs::PermissionsExt;
        use std::os::unix::net::UnixListener;

        let Some(directory) = socket_directory(app) else {
            eprintln!("The IPC socket directory could not be prepared.");
            return;
        };
        let path = directory.join("ipc.sock");
        let _ = std::fs::remove_file(&path);
        let listener = match UnixListener::bind(&path) {
            Ok(listener) => listener,
            Err(error) => {
                eprintln!("The IPC socket could not be opened: {error}");
                return;
            }
        };
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));

        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let app = app.clone();
            std::thread::spawn(move || {
                let mut writer = match stream.try_clone() {
                    Ok(writer) => writer,
                    Err(_) => return,
                };
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => return,
                    Ok(_) => {}
                }
                let response = if line.len() > MAX_REQUEST_BYTES {
                    envelope(
                        "error.v1",
                        false,
                        Value::Null,
                        Some("PAYLOAD_TOO_LARGE"),
                        Some("The request payload is too large."),
                    )
                } else {
                    match serde_json::from_str::<IpcRequest>(line.trim()) {
                        Ok(request) => handle_request(&app, &request),
                        Err(_) => envelope(
                            "error.v1",
                            false,
                            Value::Null,
                            Some("USAGE_ERROR"),
                            Some("The request is not a valid IPC request."),
                        ),
                    }
                };
                let _ = writer.write_all(response.to_string().as_bytes());
                let _ = writer.write_all(b"\n");
            });
        }
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};

    pub async fn serve<R: Runtime>(app: tauri::AppHandle<R>) {
        use tokio::net::windows::named_pipe::ServerOptions;
        const PIPE_NAME: &str = r"\\.\pipe\com.livrasand.updainium";

        loop {
            let server = match ServerOptions::new().create(PIPE_NAME) {
                Ok(server) => server,
                Err(error) => {
                    eprintln!("The IPC pipe could not be opened: {error}");
                    return;
                }
            };
            if server.connect().await.is_err() {
                continue;
            }
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let (reader, mut writer) = tokio::io::split(server);
                let mut lines = tokio::io::BufReader::new(reader).lines();
                let Ok(Some(line)) = lines.next_line().await else {
                    return;
                };
                let response = if line.len() > MAX_REQUEST_BYTES {
                    envelope(
                        "error.v1",
                        false,
                        Value::Null,
                        Some("PAYLOAD_TOO_LARGE"),
                        Some("The request payload is too large."),
                    )
                } else {
                    match serde_json::from_str::<IpcRequest>(line.trim()) {
                        Ok(request) => handle_request(&app, &request),
                        Err(_) => envelope(
                            "error.v1",
                            false,
                            Value::Null,
                            Some("USAGE_ERROR"),
                            Some("The request is not a valid IPC request."),
                        ),
                    }
                };
                let _ = writer.write_all(response.to_string().as_bytes()).await;
                let _ = writer.write_all(b"\n").await;
                let _ = writer.flush().await;
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urlencoding_is_percent_safe() {
        assert_eq!(
            urlencode("https://github.com/a b"),
            "https%3A%2F%2Fgithub.com%2Fa%20b"
        );
        assert_eq!(urlencode("abc-._~"), "abc-._~");
    }

    #[test]
    fn kinds_map_to_contract_responses() {
        assert_eq!(kind_for_command("status"), "status.v1");
        assert_eq!(kind_for_command("check"), "list.v1");
        assert_eq!(kind_for_command("add"), "ack.v1");
        assert_eq!(kind_for_command("nonsense"), "error.v1");
    }

    #[test]
    fn envelope_shape_follows_the_contract() {
        let ok = envelope(
            "ack.v1",
            true,
            serde_json::json!({ "status": "queued" }),
            None,
            None,
        );
        assert_eq!(ok["ok"], true);
        assert_eq!(ok["error"], Value::Null);
        assert_eq!(ok["data"]["status"], "queued");
        assert!(ok["generatedAt"]
            .as_str()
            .expect("timestamp")
            .ends_with('Z'));

        let failed = envelope(
            "error.v1",
            false,
            Value::Null,
            Some("APP_NOT_FOUND"),
            Some("No match."),
        );
        assert_eq!(failed["ok"], false);
        assert_eq!(failed["data"], Value::Null);
        assert_eq!(failed["error"]["code"], "APP_NOT_FOUND");
    }
}
