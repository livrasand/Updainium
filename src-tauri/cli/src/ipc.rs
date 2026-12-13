use std::io::{BufRead, BufReader, Write};
use std::time::{Duration, Instant};

use crate::contract::{Envelope, ErrorBody, ErrorCode};
use crate::state;

/// A single newline-delimited JSON request sent over the local IPC channel.
/// The instance rejects every request whose token does not match its session
/// token (`ipc.token` next to the socket) with `IPC_FORBIDDEN`.
#[derive(Debug, serde::Serialize)]
pub struct IpcRequest {
    pub id: String,
    pub command: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

/// Sends a request to the running instance and waits for its envelope reply.
/// `launch` allows starting the instance through the system URL handler when
/// nothing is listening yet.
pub fn request(
    command: &str,
    args: Option<serde_json::Value>,
    timeout: Duration,
    launch: bool,
) -> Result<Envelope, ErrorBody> {
    let deadline = Instant::now() + timeout;
    let mut socket = connect_with_launch(deadline, launch)?;
    let Some(mut token) = wait_for_token(deadline, launch) else {
        return Err(ErrorBody::new(
            ErrorCode::IpcForbidden,
            "Updainium is running but did not publish an access token to authenticate with.",
        ));
    };
    let mut request = IpcRequest {
        id: next_request_id(),
        command: command.to_string(),
        args: args.clone(),
        token: Some(token.clone()),
    };
    let mut line = serde_json::to_string(&request)
        .map_err(|error| ErrorBody::new(ErrorCode::InternalError, error.to_string()))?;
    line.push('\n');

    loop {
        if socket.write_all(line.as_bytes()).is_err() {
            // The instance may have restarted between connecting and writing;
            // reconnect before giving up.
            socket = connect_with_launch(deadline, launch)?;
            continue;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        match read_envelope(&mut socket, remaining) {
            Ok(envelope) => {
                // The instance rotates its token on every start; a rejection
                // right after a restart is worth one refresh-and-retry. The
                // `fresh != token` check keeps this to a single extra attempt
                // unless someone keeps rotating the token file.
                let rejected = !envelope.ok
                    && envelope
                        .error
                        .as_ref()
                        .is_some_and(|error| error.code == ErrorCode::IpcForbidden);
                let fresh = if rejected { state::load_token() } else { None };
                match fresh {
                    Some(refreshed) if refreshed != token => {
                        token = refreshed;
                        request = IpcRequest {
                            id: next_request_id(),
                            command: command.to_string(),
                            args: args.clone(),
                            token: Some(token.clone()),
                        };
                        line = serde_json::to_string(&request).map_err(|error| {
                            ErrorBody::new(ErrorCode::InternalError, error.to_string())
                        })?;
                        line.push('\n');
                        socket = connect_with_launch(deadline, launch)?;
                        continue;
                    }
                    _ => return Ok(envelope),
                }
            }
            Err(error) if error.code == ErrorCode::IpcUnavailable => {
                socket = connect_with_launch(deadline, launch)?;
            }
            Err(error) => return Err(error),
        }
    }
}

/// Waits for the session token file to appear. When `launch` is set the
/// instance is started first (if needed) and the token appears shortly after
/// its IPC server comes up. `None` means no usable token within the deadline.
fn wait_for_token(deadline: Instant, launch: bool) -> Option<String> {
    let mut launched = false;
    loop {
        if let Some(token) = state::load_token() {
            return Some(token);
        }
        if !launch || launched || Instant::now() >= deadline {
            return None;
        }
        launch_instance().ok();
        launched = true;
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn connect_with_launch(deadline: Instant, launch: bool) -> Result<Connection, ErrorBody> {
    let mut launched = false;
    loop {
        match connect() {
            Ok(connection) => return Ok(connection),
            Err(_) if launch && !launched => {
                launch_instance()?;
                launched = true;
            }
            Err(_) if Instant::now() >= deadline => {
                return Err(ErrorBody::new(
                    ErrorCode::InstanceNotRunning,
                    "No running Updainium instance accepted the IPC connection.",
                )
                .retriable());
            }
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

// ---------------------------------------------------------------------------
// Platform transports. Unix uses a domain socket inside the data directory
// (user-only permissions); Windows uses a named pipe scoped to the
// application. Both speak the same newline-delimited JSON protocol.
// ---------------------------------------------------------------------------

#[cfg(unix)]
struct Connection(std::os::unix::net::UnixStream);

#[cfg(unix)]
impl Write for Connection {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.0.write(buffer)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

#[cfg(unix)]
fn connect() -> std::io::Result<Connection> {
    std::os::unix::net::UnixStream::connect(state::socket_path()).map(Connection)
}

#[cfg(unix)]
fn read_envelope(connection: &mut Connection, timeout: Duration) -> Result<Envelope, ErrorBody> {
    let _ = connection
        .0
        .set_read_timeout(Some(timeout.max(Duration::from_millis(100))));
    let mut reader = BufReader::new(connection.0.try_clone().map_err(|error| {
        ErrorBody::new(ErrorCode::IpcUnavailable, error.to_string()).retriable()
    })?);
    let mut line = String::new();
    match reader.read_line(&mut line) {
        Ok(0) => Err(ErrorBody::new(
            ErrorCode::IpcUnavailable,
            "The instance closed the IPC connection.",
        )
        .retriable()),
        Ok(_) => serde_json::from_str::<Envelope>(line.trim()).map_err(|error| {
            ErrorBody::new(
                ErrorCode::OperationFailed,
                "The instance returned a response that does not follow the contract.",
            )
            .with_details(serde_json::json!({ "parseError": error.to_string() }))
        }),
        Err(error)
            if error.kind() == std::io::ErrorKind::WouldBlock
                || error.kind() == std::io::ErrorKind::TimedOut =>
        {
            Err(
                ErrorBody::new(ErrorCode::Timeout, "The instance did not answer in time.")
                    .retriable(),
            )
        }
        Err(error) => Err(ErrorBody::new(ErrorCode::IpcUnavailable, error.to_string()).retriable()),
    }
}

#[cfg(windows)]
struct Connection(std::fs::File);

#[cfg(windows)]
impl Write for Connection {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.0.write(buffer)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

#[cfg(windows)]
fn connect() -> std::io::Result<Connection> {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(state::pipe_name())
        .map(Connection)
}

#[cfg(windows)]
fn read_envelope(connection: &mut Connection, _timeout: Duration) -> Result<Envelope, ErrorBody> {
    // std file handles on named pipes have no read timeout; the response wait
    // is bounded by the caller's deadline on the write path and issue #241
    // will move Windows onto a timeout-aware transport.
    let mut reader = BufReader::new(&mut connection.0);
    let mut line = String::new();
    match reader.read_line(&mut line) {
        Ok(0) => Err(ErrorBody::new(
            ErrorCode::IpcUnavailable,
            "The instance closed the IPC connection.",
        )
        .retriable()),
        Ok(_) => serde_json::from_str::<Envelope>(line.trim()).map_err(|error| {
            ErrorBody::new(
                ErrorCode::OperationFailed,
                "The instance returned a response that does not follow the contract.",
            )
            .with_details(serde_json::json!({ "parseError": error.to_string() }))
        }),
        Err(error) => Err(ErrorBody::new(ErrorCode::IpcUnavailable, error.to_string()).retriable()),
    }
}

#[cfg(not(any(unix, windows)))]
fn connect() -> std::io::Result<Connection> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "IPC is not supported on this platform",
    ))
}

#[cfg(not(any(unix, windows)))]
struct Connection;

#[cfg(not(any(unix, windows)))]
impl Write for Connection {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "IPC is not supported on this platform",
        ))
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(not(any(unix, windows)))]
fn read_envelope(_connection: &mut Connection, _timeout: Duration) -> Result<Envelope, ErrorBody> {
    Err(ErrorBody::new(
        ErrorCode::IpcUnavailable,
        "IPC is not supported on this platform.",
    ))
}

/// Opens `updainium://open` through the platform URL handler, which starts the
/// registered instance without the CLI needing to know where it is installed.
pub fn launch_instance() -> Result<(), ErrorBody> {
    if open_url("updainium://open") {
        Ok(())
    } else {
        Err(ErrorBody::new(
            ErrorCode::InstanceNotRunning,
            "Updainium could not be started through the system URL handler.",
        ))
    }
}

#[cfg(target_os = "macos")]
fn open_url(url: &str) -> bool {
    std::process::Command::new("open")
        .arg(url)
        .spawn()
        .and_then(|mut child| child.wait())
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn open_url(url: &str) -> bool {
    std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .and_then(|mut child| child.wait())
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
fn open_url(url: &str) -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("cmd")
        .args(["/c", "start", "", url])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .spawn()
        .and_then(|mut child| child.wait())
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn open_url(_url: &str) -> bool {
    false
}

/// A compact, best-effort unique id: monotonic counter plus time and pid.
fn next_request_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or(0);
    format!(
        "{:x}-{:x}-{:x}",
        nanos,
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn round_trips_a_request_over_a_local_socket() {
        use std::os::unix::net::UnixListener;

        let dir =
            std::env::temp_dir().join(format!("upd-ipc-{}-{:x}", std::process::id(), nanos()));
        std::fs::create_dir_all(&dir).expect("creates dir");
        let socket = dir.join("test.sock");
        let listener = UnixListener::bind(&socket).expect("binds");
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accepts");
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            reader.read_line(&mut line).expect("reads");
            let request: serde_json::Value = serde_json::from_str(line.trim()).expect("parses");
            assert_eq!(request["command"], "status");
            assert!(!request["id"].as_str().expect("id").is_empty());
            reader
                .get_mut()
                .write_all(br#"{"schemaVersion":"1.0","kind":"status.v1","ok":true,"data":{"instance":true},"error":null,"generatedAt":"2026-07-14T09:30:00Z"}"#)
                .and_then(|_| reader.get_mut().write_all(b"\n"))
                .expect("writes");
        });

        let mut connection =
            Connection(std::os::unix::net::UnixStream::connect(&socket).expect("connects"));
        let line = serde_json::to_string(&IpcRequest {
            id: next_request_id(),
            command: "status".to_string(),
            args: None,
            token: Some("session-token".to_string()),
        })
        .expect("serializes")
            + "\n";
        connection.0.write_all(line.as_bytes()).expect("writes");
        let envelope =
            read_envelope(&mut connection, Duration::from_secs(5)).expect("gets envelope");
        handle.join().expect("joins");
        std::fs::remove_dir_all(&dir).ok();
        assert!(envelope.ok);
        assert_eq!(envelope.kind, "status.v1");
    }

    #[cfg(unix)]
    #[test]
    fn requests_carry_the_session_token() {
        let request = IpcRequest {
            id: "id".into(),
            command: "status".to_string(),
            args: None,
            token: Some("session-token".to_string()),
        };
        let value: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&request).expect("serializes"))
                .expect("parses");

        assert_eq!(value["token"], "session-token");
        let anonymous: serde_json::Value = serde_json::from_str(
            &serde_json::to_string(&IpcRequest {
                id: "id".into(),
                command: "status".to_string(),
                args: None,
                token: None,
            })
            .expect("serializes"),
        )
        .expect("parses");
        assert!(anonymous.get("token").is_none());
    }

    #[cfg(unix)]
    fn nanos() -> u128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or(0)
    }

    #[test]
    fn request_ids_are_unique() {
        let first = next_request_id();
        let second = next_request_id();
        assert_ne!(first, second);
    }
}
