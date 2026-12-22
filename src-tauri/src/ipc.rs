//! Minimal local IPC server that lets the `upd` CLI and third-party tools
//! talk to the running instance. The transport is a newline-delimited JSON
//! protocol over a Unix domain socket (macOS/Linux) or a named pipe
//! (Windows), both scoped to the current user. Issue #241 hardens and
//! extends this channel; the protocol follows docs/integration/contract.md.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::Value;
use tauri::{Emitter, Manager, Runtime};

const MAX_REQUEST_BYTES: usize = 2 * 1024 * 1024;
/// Upper bound for waiting on the frontend; the CLI enforces its own deadline.
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(3600);
/// Session token written next to the socket; clients must present it on every
/// request. Rotated at every application start.
const TOKEN_FILE: &str = "ipc.token";

#[derive(serde::Deserialize, serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct IpcRequest {
    pub id: String,
    pub command: String,
    #[serde(default)]
    pub args: Option<Value>,
    #[serde(default)]
    pub token: Option<String>,
}

struct PendingResponses(Mutex<HashMap<String, tokio::sync::oneshot::Sender<Value>>>);

/// The session token the instance expects on every IPC request.
struct IpcAuth {
    token: String,
}

/// Registers the IPC server and the `ipc_respond` command. Called from setup.
/// The channel fails closed: if the session token cannot be prepared, the
/// server is not started at all.
pub fn install<R: Runtime>(app: &tauri::AppHandle<R>) {
    app.manage(PendingResponses(Mutex::new(HashMap::new())));
    let Some(auth) = prepare_auth(app) else {
        eprintln!("The local IPC channel stays disabled: the access token could not be prepared.");
        return;
    };
    app.manage(auth);
    #[cfg(unix)]
    std::thread::spawn({
        let app = app.clone();
        move || unix::serve(&app)
    });
    #[cfg(windows)]
    tauri::async_runtime::spawn(windows::serve(app.clone()));
}

/// Prepares the data directory and the 0600 session token file.
fn prepare_auth<R: Runtime>(app: &tauri::AppHandle<R>) -> Option<IpcAuth> {
    let directory = socket_directory(app)?;
    let token = write_token_file(&directory)?;
    Some(IpcAuth { token })
}

/// Generates a fresh random token and stores it in `directory` with
/// user-only permissions. Returns `None` when the token or the file could not
/// be created; callers must treat that as "IPC disabled".
fn write_token_file(directory: &Path) -> Option<String> {
    let token = generate_token()?;
    let path = directory.join(TOKEN_FILE);
    std::fs::write(&path, format!("{token}\n")).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Some(token)
}

fn generate_token() -> Option<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).ok()?;
    Some(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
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

/// Request pipeline shared by both transports and exercised directly by the
/// integration tests: size limit, JSON syntax, token authorization, then
/// dispatch. Returns the envelope to write back to the peer.
#[doc(hidden)]
pub fn respond_to_line(
    line: &str,
    expected_token: &str,
    dispatch: impl FnOnce(&IpcRequest) -> Value,
) -> Value {
    if line.len() > MAX_REQUEST_BYTES {
        return envelope(
            "error.v1",
            false,
            Value::Null,
            Some("PAYLOAD_TOO_LARGE"),
            Some("The request payload is too large."),
        );
    }
    let Ok(request) = serde_json::from_str::<IpcRequest>(line.trim()) else {
        return envelope(
            "error.v1",
            false,
            Value::Null,
            Some("USAGE_ERROR"),
            Some("The request is not a valid IPC request."),
        );
    };
    if request.token.as_deref() != Some(expected_token) {
        return envelope(
            "error.v1",
            false,
            Value::Null,
            Some("IPC_FORBIDDEN"),
            Some("The request was rejected: a valid access token is required."),
        );
    }
    dispatch(&request)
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
            // Kernel-level same-user check: drop foreign connections before
            // reading a single byte from them.
            if !connection_is_local_user(&stream) {
                continue;
            }
            let Some(token) = app.try_state::<IpcAuth>().map(|auth| auth.token.clone()) else {
                continue;
            };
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
                let response =
                    respond_to_line(&line, &token, |request| handle_request(&app, request));
                let _ = writer.write_all(response.to_string().as_bytes());
                let _ = writer.write_all(b"\n");
            });
        }
    }

    /// Verifies through the kernel that the connected peer runs as the same
    /// user as this process. SO_PEERCRED on Linux, getpeereid elsewhere.
    #[cfg(unix)]
    fn connection_is_local_user(stream: &std::os::unix::net::UnixStream) -> bool {
        use std::os::unix::io::AsRawFd;
        let fd = stream.as_raw_fd();
        #[cfg(target_os = "linux")]
        unsafe {
            let mut cred = libc::ucred {
                pid: 0,
                uid: 0,
                gid: 0,
            };
            let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
            libc::getsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                &mut cred as *mut libc::ucred as *mut libc::c_void,
                &mut length,
            ) == 0
                && cred.uid == libc::geteuid()
        }
        #[cfg(not(target_os = "linux"))]
        unsafe {
            let mut uid: libc::uid_t = 0;
            let mut gid: libc::gid_t = 0;
            libc::getpeereid(fd, &mut uid, &mut gid) == 0 && uid == libc::geteuid()
        }
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    use tokio::net::windows::named_pipe::ServerOptions;

    const PIPE_NAME_PREFIX: &str = r"\\.\pipe\com.livrasand.updainium";

    /// Named pipes live in a machine-wide namespace; the user name suffix
    /// keeps sessions of different users from colliding. The session token
    /// remains the actual authorization control.
    pub fn pipe_name() -> String {
        let user = std::env::var("USERNAME").unwrap_or_default();
        let suffix: String = user
            .chars()
            .filter(|character| character.is_ascii_alphanumeric())
            .take(32)
            .collect();
        if suffix.is_empty() {
            PIPE_NAME_PREFIX.to_string()
        } else {
            format!("{PIPE_NAME_PREFIX}-{suffix}")
        }
    }

    pub async fn serve<R: Runtime>(app: tauri::AppHandle<R>) {
        let Some(token) = app.try_state::<IpcAuth>().map(|auth| auth.token.clone()) else {
            return;
        };
        loop {
            let server = match ServerOptions::new().create(&pipe_name()) {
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
            let token = token.clone();
            tauri::async_runtime::spawn(async move {
                let (reader, mut writer) = tokio::io::split(server);
                let mut lines = tokio::io::BufReader::new(reader).lines();
                let Ok(Some(line)) = lines.next_line().await else {
                    return;
                };
                let response =
                    respond_to_line(&line, &token, |request| handle_request(&app, request));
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

    #[test]
    fn token_file_is_private_and_rotates() {
        let directory = std::env::temp_dir().join(format!("upd-token-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("creates dir");
        let first = write_token_file(&directory).expect("writes token");
        let second = write_token_file(&directory).expect("rewrites token");
        let stored = std::fs::read_to_string(directory.join(TOKEN_FILE)).expect("reads file");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(directory.join(TOKEN_FILE))
                .expect("metadata")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        std::fs::remove_dir_all(&directory).ok();

        assert_ne!(first, second, "tokens must rotate");
        assert_eq!(stored.trim(), second);
        assert_eq!(second.len(), 64, "32 random bytes, hex encoded");
    }

    #[test]
    fn pipeline_dispatches_authorized_requests() {
        let dispatched = std::sync::atomic::AtomicBool::new(false);
        let response = respond_to_line(
            r#"{"id":"1","command":"status","token":"secret"}"#,
            "secret",
            |request| {
                dispatched.store(true, std::sync::atomic::Ordering::SeqCst);
                envelope(
                    "status.v1",
                    true,
                    serde_json::json!({ "id": request.id }),
                    None,
                    None,
                )
            },
        );
        assert!(dispatched.load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!(response["ok"], true);
        assert_eq!(response["data"]["id"], "1");
    }

    #[test]
    fn pipeline_rejects_missing_or_wrong_tokens() {
        for line in [
            r#"{"id":"1","command":"status"}"#.to_string(),
            r#"{"id":"1","command":"status","token":"wrong"}"#.to_string(),
            r#"{"id":"1","command":"status","token":null}"#.to_string(),
        ] {
            let dispatched = std::sync::atomic::AtomicBool::new(false);
            let response = respond_to_line(&line, "secret", |_| {
                dispatched.store(true, std::sync::atomic::Ordering::SeqCst);
                Value::Null
            });
            assert!(!dispatched.load(std::sync::atomic::Ordering::SeqCst));
            assert_eq!(response["ok"], false, "line: {line}");
            assert_eq!(response["error"]["code"], "IPC_FORBIDDEN");
        }
    }

    #[test]
    fn pipeline_rejects_malformed_messages() {
        for line in ["", "not json", r#"{"id":1}"#, r#"[1,2,3]"#] {
            let response = respond_to_line(line, "secret", |_| Value::Null);
            assert_eq!(response["ok"], false, "line: {line}");
            assert_eq!(response["error"]["code"], "USAGE_ERROR");
        }
    }

    #[test]
    fn pipeline_enforces_the_payload_limit() {
        let line = "x".repeat(MAX_REQUEST_BYTES + 1);
        let response = respond_to_line(&line, "secret", |_| Value::Null);
        assert_eq!(response["error"]["code"], "PAYLOAD_TOO_LARGE");
    }
}
