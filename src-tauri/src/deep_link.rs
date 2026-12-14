use std::sync::Mutex;

use serde::Serialize;
use tauri::{Emitter, Manager, Runtime, WindowEvent};

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DeepLinkAction {
    pub kind: DeepLinkKind,
    pub payload: Option<String>,
}

#[derive(Default)]
pub struct PendingDeepLinks(Mutex<Vec<DeepLinkAction>>);

#[derive(Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum DeepLinkKind {
    Open,
    Add,
    App,
    Apps,
    Refresh,
}

pub const SCHEME: &str = "updainium";

const MAX_PAYLOAD_BYTES: usize = 2 * 1024 * 1024;

pub fn parse_deep_link(url: &str) -> Option<DeepLinkAction> {
    let parsed = url::Url::parse(url).ok()?;
    if parsed.scheme() != SCHEME {
        return None;
    }
    let host = parsed.host_str().unwrap_or("");
    let path = parsed.path();
    if host.is_empty() || path.is_empty() || path == "/" {
        return Some(DeepLinkAction {
            kind: DeepLinkKind::Open,
            payload: None,
        });
    }
    if path == "/add" {
        let payload = parsed
            .query_pairs()
            .find(|(key, _)| key == "url")
            .map(|(_, value)| value.into_owned());
        return Some(DeepLinkAction {
            kind: DeepLinkKind::Add,
            payload,
        });
    }
    if path == "/refresh" {
        let payload = parsed
            .query_pairs()
            .find(|(key, _)| key == "id")
            .map(|(_, value)| value.into_owned());
        return Some(DeepLinkAction {
            kind: DeepLinkKind::Refresh,
            payload,
        });
    }
    if path == "/app" {
        let payload = parsed
            .query_pairs()
            .find(|(key, _)| key == "json")
            .map(|(_, value)| value.into_owned());
        return Some(DeepLinkAction {
            kind: DeepLinkKind::App,
            payload,
        });
    }
    if path == "/apps" {
        let payload = parsed
            .query_pairs()
            .find(|(key, _)| key == "json")
            .map(|(_, value)| value.into_owned());
        return Some(DeepLinkAction {
            kind: DeepLinkKind::Apps,
            payload,
        });
    }
    if path.starts_with("/app/") {
        let payload = path.trim_start_matches("/app/").to_string();
        return Some(DeepLinkAction {
            kind: DeepLinkKind::App,
            payload: Some(payload),
        });
    }
    if path.starts_with("/apps/") {
        let payload = path.trim_start_matches("/apps/").to_string();
        return Some(DeepLinkAction {
            kind: DeepLinkKind::Apps,
            payload: Some(payload),
        });
    }
    if path.starts_with("/add/") {
        let payload = path.trim_start_matches("/add/").to_string();
        return Some(DeepLinkAction {
            kind: DeepLinkKind::Add,
            payload: Some(payload),
        });
    }
    None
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
            return Err("The app's links are registered by Flatpak and cannot be changed here.".into());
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
            let _ = Command::new("update-desktop-database").arg(&directory).status();
            return Ok(());
        }

        let executable = url_handler_executable()?;
        let executable = executable
            .to_str()
            .ok_or_else(|| "The app path is not valid text.".to_owned())?;
        if executable.chars().any(|c| "\"\\`$%".contains(c) || c.is_control()) {
            return Err("The app path contains characters that cannot be used in a launcher.".into());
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
        let _ = Command::new("update-desktop-database").arg(&directory).status();
        return Ok(());
    }
    #[allow(unreachable_code)]
    {
        let _ = enabled;
        Err("Registering updainium:// links is only available on Linux.".into())
    }
}
