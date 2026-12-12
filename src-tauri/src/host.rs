#[cfg(target_os = "linux")]
use futures_util::StreamExt;
use serde::Serialize;
#[cfg(target_os = "linux")]
use std::{
    collections::HashMap,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};
use tauri::Manager;
use tauri_plugin_autostart::ManagerExt;
#[cfg(target_os = "linux")]
use zbus::{
    message::Type,
    zvariant::{Fd, OwnedObjectPath, OwnedValue, Value},
    Connection, MatchRule, MessageStream, Proxy,
};

#[cfg(target_os = "linux")]
static PORTAL_TOKEN: AtomicU64 = AtomicU64::new(0);

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct HostCapabilities {
    pub flatpak: bool,
    pub tray: bool,
    pub autostart: bool,
    pub packages: bool,
}

pub fn is_flatpak() -> bool {
    std::env::var_os("FLATPAK_ID").is_some()
}

#[tauri::command]
pub async fn get_host_capabilities(app: tauri::AppHandle) -> HostCapabilities {
    let flatpak = is_flatpak();
    HostCapabilities {
        flatpak,
        tray: app.tray_by_id("main").is_some(),
        autostart: autostart_available().await,
        packages: cfg!(target_os = "linux"),
    }
}

async fn autostart_available() -> bool {
    if !is_flatpak() {
        return true;
    }
    #[cfg(target_os = "linux")]
    {
        return portal_available().await;
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

#[cfg(target_os = "linux")]
async fn portal_available() -> bool {
    let Ok(connection) = Connection::session().await else {
        return false;
    };
    let Ok(proxy) = Proxy::new(
        &connection,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
    )
    .await
    else {
        return false;
    };
    proxy
        .call("NameHasOwner", &"org.freedesktop.portal.Desktop")
        .await
        .unwrap_or(false)
}

fn autostart_marker(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|directory| directory.join("autostart-enabled"))
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn host_autostart_status(app: tauri::AppHandle) -> Result<bool, String> {
    if is_flatpak() {
        return Ok(autostart_marker(&app)?.is_file());
    }
    app.autolaunch()
        .is_enabled()
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn host_set_autostart(app: tauri::AppHandle, enabled: bool) -> Result<(), String> {
    if is_flatpak() {
        #[cfg(target_os = "linux")]
        {
            request_background(enabled).await?;
            let marker = autostart_marker(&app)?;
            if enabled {
                if let Some(parent) = marker.parent() {
                    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
                }
                std::fs::write(marker, b"enabled").map_err(|error| error.to_string())?;
            } else {
                let _ = std::fs::remove_file(marker);
            }
            return Ok(());
        }
        #[cfg(not(target_os = "linux"))]
        return Err("Autostart is not available.".into());
    }
    if enabled {
        app.autolaunch().enable()
    } else {
        app.autolaunch().disable()
    }
    .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn open_host_file(path: String) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        return open_file(Path::new(&path)).await;
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = path;
        Err("Opening files through the host is only available on Linux.".into())
    }
}

#[cfg(target_os = "linux")]
pub async fn open_file(path: &Path) -> Result<(), String> {
    let file = std::fs::File::open(path).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied => {
            "The selected file is not accessible from inside Flatpak. Choose it again with the file picker.".to_owned()
        }
        _ => format!("Could not open the file: {error}"),
    })?;
    open_through_portal("OpenFile", &file).await
}

#[cfg(target_os = "linux")]
pub async fn open_directory(path: &Path) -> Result<(), String> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| format!("Could not read the folder: {error}"))?;
    if !metadata.is_dir() {
        return Err("The path is not a folder.".into());
    }
    let directory = std::fs::File::open(path)
        .map_err(|error| format!("Could not open the folder: {error}"))?;
    open_through_portal("OpenDirectory", &directory).await
}

#[cfg(target_os = "linux")]
async fn open_through_portal(method: &str, target: &std::fs::File) -> Result<(), String> {
    let connection = Connection::session()
        .await
        .map_err(|error| format!("Could not connect to the session bus: {error}"))?;
    let proxy = Proxy::new(
        &connection,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.OpenURI",
    )
    .await
    .map_err(|error| format!("Could not reach the OpenURI portal: {error}"))?;
    let token = next_token("open");
    let stream = subscribe(&connection, &token).await?;
    let mut options: HashMap<&str, Value> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    if method == "OpenFile" {
        options.insert("ask", Value::from(false));
    }
    proxy
        .call::<_, _, OwnedObjectPath>(method, &("", Fd::from(target), options))
        .await
        .map_err(|error| format!("Could not ask the desktop to open it: {error}"))?;
    wait_for_response(stream).await.map(|_| ())
}

#[cfg(target_os = "linux")]
async fn request_background(autostart: bool) -> Result<(), String> {
    let connection = Connection::session()
        .await
        .map_err(|error| format!("Could not connect to the session bus: {error}"))?;
    let proxy = Proxy::new(
        &connection,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Background",
    )
    .await
    .map_err(|error| format!("Could not reach the Background portal: {error}"))?;
    let token = next_token("background");
    let stream = subscribe(&connection, &token).await?;
    let mut options: HashMap<&str, Value> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    options.insert("reason", Value::from("Launch Updainium when you sign in."));
    options.insert("autostart", Value::from(autostart));
    proxy
        .call::<_, _, OwnedObjectPath>("RequestBackground", &("", options))
        .await
        .map_err(|error| format!("Could not ask the desktop to change autostart: {error}"))?;
    let results = wait_for_response(stream).await?;
    if autostart
        && matches!(
            results.get("autostart"),
            Some(value) if bool::try_from(value).ok() == Some(false)
        )
    {
        return Err("The desktop did not enable autostart.".into());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn next_token(prefix: &str) -> String {
    format!(
        "updainium_{prefix}_{}",
        PORTAL_TOKEN.fetch_add(1, Ordering::Relaxed)
    )
}

#[cfg(target_os = "linux")]
fn request_path(connection: &Connection, token: &str) -> Result<OwnedObjectPath, String> {
    let unique = connection
        .unique_name()
        .ok_or_else(|| "The session bus has no unique name.".to_owned())?;
    let sender = unique.as_str().trim_start_matches(':').replace('.', "_");
    OwnedObjectPath::try_from(format!(
        "/org/freedesktop/portal/desktop/request/{sender}/{token}"
    ))
    .map_err(|error| format!("Could not create the portal request path: {error}"))
}

#[cfg(target_os = "linux")]
async fn subscribe(connection: &Connection, token: &str) -> Result<MessageStream, String> {
    let path = request_path(connection, token)?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .path(path.as_str())
        .map_err(|error| format!("Could not create the portal response rule: {error}"))?
        .interface("org.freedesktop.portal.Request")
        .map_err(|error| format!("Could not create the portal response rule: {error}"))?
        .member("Response")
        .map_err(|error| format!("Could not create the portal response rule: {error}"))?
        .build();
    MessageStream::for_match_rule(rule, connection, Some(1))
        .await
        .map_err(|error| format!("Could not listen for the portal response: {error}"))
}

#[cfg(target_os = "linux")]
async fn wait_for_response(
    mut stream: MessageStream,
) -> Result<HashMap<String, OwnedValue>, String> {
    let message = tokio::time::timeout(Duration::from_secs(300), stream.next())
        .await
        .map_err(|_| "The desktop portal did not respond.".to_owned())?
        .ok_or_else(|| "The desktop portal closed the request without responding.".to_owned())?
        .map_err(|error| format!("Could not read the portal response: {error}"))?;
    let (response, results): (u32, HashMap<String, OwnedValue>) = message
        .body()
        .deserialize()
        .map_err(|error| format!("Could not decode the portal response: {error}"))?;
    if response == 0 {
        Ok(results)
    } else {
        Err("The desktop portal request was cancelled or denied.".into())
    }
}
