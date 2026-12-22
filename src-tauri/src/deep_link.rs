use std::sync::Mutex;

use serde::Serialize;
use tauri::{Emitter, Manager, Runtime, WindowEvent};

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeepLinkAction {
    pub kind: DeepLinkKind,
    pub payload: Option<String>,
}

#[derive(Default)]
pub struct PendingDeepLinks(Mutex<Vec<DeepLinkAction>>);

#[derive(Serialize, Clone, PartialEq, Eq, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum DeepLinkKind {
    Open,
    Add,
    App,
    Apps,
    Refresh,
    Search,
    Check,
    Review,
}

pub const SCHEME: &str = "updainium";

const MAX_PAYLOAD_BYTES: usize = 2 * 1024 * 1024;
/// Field-level caps for the extended operations; a deep link is user-facing
/// input from any application, so every field is bounded independently of the
/// overall payload limit.
const MAX_URL_CHARS: usize = 2048;
const MAX_QUERY_CHARS: usize = 256;
const MAX_ID_CHARS: usize = 512;

pub fn parse_deep_link(url: &str) -> Option<DeepLinkAction> {
    let parsed = url::Url::parse(url).ok()?;
    if parsed.scheme() != SCHEME {
        return None;
    }

    // The operation can be written in two grammatically equivalent forms:
    // canonical `updainium://add?url=...` (the URL authority is the operation,
    // how browsers and OS handlers deliver it) and the path form
    // `updainium:///add?url=...`. Both resolve to the same routes.
    let host = parsed.host_str().unwrap_or("").trim().to_ascii_lowercase();
    let path = parsed.path().to_string();
    let path_head = path.trim_start_matches('/');
    let path_head = path_head
        .split('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let (operation, remainder) = if host.is_empty() {
        (path_head, path.clone())
    } else if KNOWN_OPERATIONS.contains(&host.as_str()) {
        (host.clone(), path.clone())
    } else if KNOWN_OPERATIONS.contains(&path_head.as_str()) {
        (path_head, path.clone())
    } else {
        // Unknown operation: rejected, never silently opened.
        return None;
    };

    let payload_from_path = || {
        // Host form (`updainium://add/<payload>`) does not repeat the
        // operation in the path; the path form (`updainium:///add/<payload>`)
        // does. Both must land on the same payload.
        let rest = remainder.trim_start_matches('/');
        let rest = rest.strip_prefix(&operation).unwrap_or(rest);
        let rest = rest.trim_start_matches('/');
        (!rest.is_empty()).then(|| {
            percent_encoding::percent_decode_str(rest)
                .decode_utf8_lossy()
                .into_owned()
        })
    };

    match operation.as_str() {
        "open" | "" => Some(DeepLinkAction {
            kind: DeepLinkKind::Open,
            payload: None,
        }),
        "add" => query_value(&parsed, "url")
            .or_else(payload_from_path)
            .and_then(|value| repository_url_payload(&value))
            .map(|payload| DeepLinkAction {
                kind: DeepLinkKind::Add,
                payload: Some(payload),
            }),
        "search" => {
            let payload = query_value(&parsed, "query")
                .or_else(payload_from_path)
                .and_then(|value| text_payload(&value, MAX_QUERY_CHARS));
            Some(DeepLinkAction {
                kind: DeepLinkKind::Search,
                payload,
            })
        }
        "check" => {
            let payload = query_value(&parsed, "id")
                .or_else(payload_from_path)
                .and_then(|value| text_payload(&value, MAX_ID_CHARS));
            Some(DeepLinkAction {
                kind: DeepLinkKind::Check,
                payload,
            })
        }
        "review" => Some(DeepLinkAction {
            kind: DeepLinkKind::Review,
            payload: None,
        }),
        // Deprecated alias of `check` (issue #242); kept for compatibility.
        "refresh" => Some(DeepLinkAction {
            kind: DeepLinkKind::Refresh,
            payload: query_value(&parsed, "id"),
        }),
        "app" => {
            let payload = query_value(&parsed, "json").or_else(payload_from_path);
            Some(DeepLinkAction {
                kind: DeepLinkKind::App,
                payload,
            })
        }
        "apps" => {
            let payload = query_value(&parsed, "json").or_else(payload_from_path);
            Some(DeepLinkAction {
                kind: DeepLinkKind::Apps,
                payload,
            })
        }
        _ => None,
    }
}

/// The operations a deep link can name. Anything else is rejected.
const KNOWN_OPERATIONS: &[&str] = &[
    "open", "add", "search", "check", "review", "refresh", "app", "apps",
];

fn query_value(parsed: &url::Url, key: &str) -> Option<String> {
    parsed
        .query_pairs()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.into_owned())
}

/// `add` payloads must be http(s) repository URLs, bounded in length; anything
/// else is rejected so no scheme (file:, javascript:, …) ever reaches the GUI.
fn repository_url_payload(value: &str) -> Option<String> {
    let parsed = url::Url::parse(value).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    if value.chars().count() > MAX_URL_CHARS {
        return None;
    }
    Some(value.to_string())
}

/// Free-text payloads (search query, identifier): control characters are
/// stripped, the value is trimmed, bounded and dropped when empty.
fn text_payload(value: &str, max_chars: usize) -> Option<String> {
    let cleaned: String = value.chars().filter(|c| !c.is_control()).collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(max_chars).collect())
}

pub fn validate_payload_size(payload: &str) -> Result<(), String> {
    if payload.len() > MAX_PAYLOAD_BYTES {
        return Err("The deep link payload is too large.".to_owned());
    }
    Ok(())
}

pub fn emit_deep_link<R: Runtime>(app: &tauri::AppHandle<R>, action: DeepLinkAction) {
    if let Some(pending) = app.try_state::<PendingDeepLinks>() {
        if let Ok(mut queue) = pending.0.lock() {
            queue.push(action.clone());
        }
    }
    let _ = app.emit("deep-link://action", action);
}

#[tauri::command]
pub fn take_pending_deep_links(pending: tauri::State<'_, PendingDeepLinks>) -> Vec<DeepLinkAction> {
    pending
        .0
        .lock()
        .map(|mut queue| std::mem::take(&mut *queue))
        .unwrap_or_default()
}

pub fn handle_urls<R: Runtime>(app: &tauri::AppHandle<R>, urls: &[String]) {
    for url in urls {
        let Some(action) = parse_deep_link(url) else {
            continue;
        };
        if let Some(payload) = action.payload.as_deref() {
            if let Err(error) = validate_payload_size(payload) {
                eprintln!("Ignoring deep link: {error}");
                continue;
            }
        }
        emit_deep_link(app, action);
    }
}

pub fn install<R: Runtime>(app: &mut tauri::App<R>) {
    if let Some(window) = app.get_webview_window("main") {
        let app_handle = app.app_handle().clone();
        let _ = window.on_window_event(move |event| {
            if let WindowEvent::Focused(true) = event {
                let _ = app_handle.emit("deep-link://focus", ());
            }
        });
    }
}

#[cfg(target_os = "linux")]
const URL_HANDLER_DESKTOP_FILE: &str = "updainium-url-handler.desktop";

#[cfg(target_os = "linux")]
pub(crate) fn xdg_home(variable: &str, fallback: &str) -> Result<std::path::PathBuf, String> {
    if let Some(value) = std::env::var_os(variable) {
        let path = std::path::PathBuf::from(value);
        if path.is_absolute() {
            return Ok(path);
        }
    }
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| "The home directory could not be found.".to_owned())?;
    Ok(home.join(fallback))
}

#[cfg(target_os = "linux")]
fn url_handler_desktop_path() -> Result<std::path::PathBuf, String> {
    Ok(xdg_home("XDG_DATA_HOME", ".local/share")?
        .join("applications")
        .join(URL_HANDLER_DESKTOP_FILE))
}

#[cfg(target_os = "linux")]
fn url_handler_executable() -> Result<std::path::PathBuf, String> {
    if let Some(appimage) = std::env::var_os("APPIMAGE") {
        if !appimage.is_empty() {
            return Ok(std::path::PathBuf::from(appimage));
        }
    }
    std::env::current_exe().map_err(|error| error.to_string())
}

#[cfg(target_os = "linux")]
fn remove_url_handler_association() -> Result<(), String> {
    let path = xdg_home("XDG_CONFIG_HOME", ".config")?.join("mimeapps.list");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok(());
    };
    let key = format!("x-scheme-handler/{SCHEME}=");
    let mut changed = false;
    let lines: Vec<String> = text
        .lines()
        .filter_map(|line| match line.strip_prefix(&key) {
            Some(value) => {
                changed = true;
                let remaining: Vec<&str> = value
                    .split(';')
                    .filter(|entry| !entry.is_empty() && *entry != URL_HANDLER_DESKTOP_FILE)
                    .collect();
                (!remaining.is_empty()).then(|| format!("{key}{};", remaining.join(";")))
            }
            None => Some(line.to_owned()),
        })
        .collect();
    if changed {
        let mut content = lines.join("\n");
        content.push('\n');
        std::fs::write(&path, content).map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn get_url_handler_status() -> Result<bool, String> {
    #[cfg(target_os = "linux")]
    {
        if crate::host::is_flatpak() {
            return Ok(false);
        }
        return Ok(url_handler_desktop_path()?.exists());
    }
    #[allow(unreachable_code)]
    Ok(false)
}

#[tauri::command]
pub fn set_url_handler(enabled: bool) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        use std::process::Command;

        if crate::host::is_flatpak() {
            return Err(
                "The app's links are registered by Flatpak and cannot be changed here.".into(),
            );
        }

        let desktop_path = url_handler_desktop_path()?;
        let directory = desktop_path
            .parent()
            .ok_or_else(|| "The applications directory could not be found.".to_owned())?
            .to_path_buf();

        if !enabled {
            if desktop_path.exists() {
                std::fs::remove_file(&desktop_path).map_err(|error| error.to_string())?;
            }
            remove_url_handler_association()?;
            let _ = Command::new("update-desktop-database")
                .arg(&directory)
                .status();
            return Ok(());
        }

        let executable = url_handler_executable()?;
        let executable = executable
            .to_str()
            .ok_or_else(|| "The app path is not valid text.".to_owned())?;
        if executable
            .chars()
            .any(|c| "\"\\`$%".contains(c) || c.is_control())
        {
            return Err(
                "The app path contains characters that cannot be used in a launcher.".into(),
            );
        }

        std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=Updainium\nComment=Open Updainium links\n\
             Exec=\"{executable}\" %u\nTerminal=false\nNoDisplay=true\n\
             MimeType=x-scheme-handler/{SCHEME};\n"
        );
        std::fs::write(&desktop_path, entry).map_err(|error| error.to_string())?;

        let mime_type = format!("x-scheme-handler/{SCHEME}");
        let status = Command::new("xdg-mime")
            .args(["default", URL_HANDLER_DESKTOP_FILE, mime_type.as_str()])
            .status()
            .map_err(|error| format!("xdg-mime could not be started: {error}"))?;
        if !status.success() {
            return Err(format!("xdg-mime exited with status {status}."));
        }
        let _ = Command::new("update-desktop-database")
            .arg(&directory)
            .status();
        return Ok(());
    }
    #[allow(unreachable_code)]
    {
        let _ = enabled;
        Err("Registering updainium:// links is only available on Linux.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind_of(url: &str) -> Option<DeepLinkKind> {
        parse_deep_link(url).map(|action| action.kind)
    }

    fn payload_of(url: &str) -> Option<String> {
        parse_deep_link(url).and_then(|action| action.payload)
    }

    #[test]
    fn existing_links_keep_their_meaning() {
        assert_eq!(kind_of("updainium://"), Some(DeepLinkKind::Open));
        assert_eq!(kind_of("updainium://open"), Some(DeepLinkKind::Open));
        assert_eq!(
            payload_of("updainium://add?url=https%3A%2F%2Fgithub.com%2Fowner%2Frepo"),
            Some("https://github.com/owner/repo".to_string())
        );
        assert_eq!(
            payload_of("updainium://add/https://github.com/owner/repo"),
            Some("https://github.com/owner/repo".to_string())
        );
        assert_eq!(
            payload_of("updainium://refresh?id=abc"),
            Some("abc".to_string())
        );
        assert_eq!(kind_of("updainium://review"), Some(DeepLinkKind::Review));
        assert_eq!(
            kind_of("https://github.com/owner/repo"),
            None,
            "foreign schemes are not deep links"
        );
    }

    #[test]
    fn add_rejects_non_http_schemes_and_garbage() {
        for url in [
            "updainium://add?url=file:///etc/passwd",
            "updainium://add?url=javascript:alert(1)",
            "updainium://add?url=updainium://add?url=x",
            "updainium://add?url=not a url",
            "updainium://add?url=",
            "updainium://add?url",
        ] {
            assert_eq!(parse_deep_link(url), None, "must reject: {url}");
        }
        assert_eq!(
            parse_deep_link("updainium://add"),
            None,
            "add without a url is not actionable"
        );
    }

    #[test]
    fn add_rejects_oversized_urls() {
        let long = format!("https://github.com/{}", "a".repeat(MAX_URL_CHARS));
        assert_eq!(
            parse_deep_link(&format!("updainium://add?url={long}")),
            None
        );
        let ok = format!("https://github.com/{}", "a".repeat(MAX_URL_CHARS - 20));
        assert!(parse_deep_link(&format!("updainium://add?url={ok}")).is_some());
    }

    #[test]
    fn search_parses_query_and_path_forms() {
        assert_eq!(
            payload_of("updainium://search?query=wakeful"),
            Some("wakeful".to_string())
        );
        assert_eq!(
            payload_of("updainium://search/wakeful%20app"),
            Some("wakeful app".to_string())
        );
        assert_eq!(kind_of("updainium://search"), Some(DeepLinkKind::Search));
        assert_eq!(
            payload_of("updainium://search"),
            None,
            "empty query is ok but payloadless"
        );
    }

    #[test]
    fn search_query_is_sanitized_and_bounded() {
        assert_eq!(
            payload_of("updainium://search?query=%00%1F%20padded%20"),
            Some("padded".to_string()),
            "control characters are stripped"
        );
        let long = "a".repeat(MAX_QUERY_CHARS + 10);
        let payload = payload_of(&format!("updainium://search?query={long}")).expect("parses");
        assert_eq!(payload.chars().count(), MAX_QUERY_CHARS);
    }

    #[test]
    fn check_accepts_an_optional_identifier() {
        assert_eq!(kind_of("updainium://check"), Some(DeepLinkKind::Check));
        assert_eq!(payload_of("updainium://check"), None);
        assert_eq!(
            payload_of("updainium://check?id=abc123"),
            Some("abc123".to_string())
        );
        assert_eq!(
            payload_of("updainium://check/https://github.com/owner/repo"),
            Some("https://github.com/owner/repo".to_string())
        );
        assert_eq!(
            payload_of("updainium://check?id=%20%20"),
            None,
            "whitespace-only ids are dropped"
        );
    }

    #[test]
    fn unknown_or_malformed_links_are_rejected_safely() {
        for url in [
            "updainium://unknown",
            "updainium://unknown?payload=x",
            "updainium:///not-a-path",
            "not a url at all",
            "",
        ] {
            assert_eq!(parse_deep_link(url), None, "must reject: {url}");
        }
    }

    #[test]
    fn oversized_payloads_hit_the_global_limit() {
        let json = "x".repeat(MAX_PAYLOAD_BYTES + 1);
        let action = parse_deep_link(&format!("updainium://apps?json={json}")).expect("parses");
        assert!(validate_payload_size(action.payload.as_deref().expect("payload")).is_err());
        let json = "x".repeat(MAX_PAYLOAD_BYTES - 1);
        let action = parse_deep_link(&format!("updainium://apps?json={json}")).expect("parses");
        assert!(validate_payload_size(action.payload.as_deref().expect("payload")).is_ok());
    }
}
