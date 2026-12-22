use serde::Deserialize;
use std::path::{Path, PathBuf};

use crate::contract::{App, ErrorBody, ErrorCode};
use crate::version;

/// Identifier of the Tauri application; the config directory is derived from
/// it the same way Tauri's `app_config_dir` does.
pub const APP_IDENTIFIER: &str = "com.livrasand.updainium";
pub const DATA_DIR_VARIABLE: &str = "UPDAINIUM_DATA_DIR";
pub const SETTINGS_FILE: &str = "settings.json";
#[cfg(unix)]
pub const SOCKET_FILE: &str = "ipc.sock";
/// Session token written by the running instance next to the socket.
pub const TOKEN_FILE: &str = "ipc.token";
#[cfg(windows)]
pub const WINDOWS_PIPE_NAME_PREFIX: &str = r"\\.\pipe\com.livrasand.updainium";

/// The directory holding `settings.json` and the IPC socket. `UPDAINIUM_DATA_DIR`
/// overrides the default, which also gives portable distributions their
/// self-contained location.
pub fn data_dir() -> PathBuf {
    if let Some(value) = std::env::var_os(DATA_DIR_VARIABLE) {
        if !value.is_empty() {
            return PathBuf::from(value);
        }
    }
    default_config_dir()
}

pub fn settings_path() -> PathBuf {
    data_dir().join(SETTINGS_FILE)
}

#[cfg(unix)]
pub fn socket_path() -> PathBuf {
    data_dir().join(SOCKET_FILE)
}

pub fn token_path() -> PathBuf {
    data_dir().join(TOKEN_FILE)
}

/// The session token the running instance expects on every request. The
/// instance rotates it at every start, so callers must re-read the file after
/// an authorization rejection instead of caching it.
pub fn load_token() -> Option<String> {
    load_token_from(&token_path())
}

pub fn load_token_from(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|token| token.trim().to_string())
        .filter(|token| !token.is_empty())
}

#[cfg(windows)]
pub fn pipe_name() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    let suffix: String = user
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .take(32)
        .collect();
    if suffix.is_empty() {
        WINDOWS_PIPE_NAME_PREFIX.to_string()
    } else {
        format!("{WINDOWS_PIPE_NAME_PREFIX}-{suffix}")
    }
}

fn default_config_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join(APP_IDENTIFIER);
        }
        PathBuf::from(format!("/tmp/{APP_IDENTIFIER}"))
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join(APP_IDENTIFIER);
        }
        PathBuf::from(format!(r"\\.\pipe\{APP_IDENTIFIER}"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let base = match std::env::var_os("XDG_CONFIG_HOME") {
            Some(value) if Path::new(&value).is_absolute() => PathBuf::from(value),
            _ => {
                let home = std::env::var_os("HOME").unwrap_or_default();
                PathBuf::from(home).join(".config")
            }
        };
        base.join(APP_IDENTIFIER)
    }
}

/// Whether the CLI is running from an AppImage-style portable distribution.
pub fn is_portable() -> bool {
    std::env::var_os("APPIMAGE").is_some_and(|value| !value.is_empty())
}

pub fn distribution() -> &'static str {
    if is_portable() {
        "portable"
    } else {
        "installed"
    }
}

#[derive(Debug, Clone, Deserialize)]
struct SettingsFile {
    #[serde(default)]
    sources: Vec<SavedSource>,
}

/// The subset of the persisted `TrackedSource` model the projection needs.
/// Unknown fields are ignored, matching the contract's tolerance rule.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedSource {
    id: String,
    #[serde(default)]
    repo: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    last_known_installed_version: Option<String>,
    #[serde(default)]
    update_channel: Option<String>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    checked_at: Option<String>,
    #[serde(default)]
    check_failed: Option<bool>,
    #[serde(default)]
    check_failure: Option<bool>,
    #[serde(default)]
    disabled: Option<bool>,
    #[serde(default)]
    favorite: Option<bool>,
    #[serde(default)]
    is_favorite: Option<bool>,
    #[serde(default)]
    favourited: Option<bool>,
    #[serde(default)]
    discontinued: Option<bool>,
    #[serde(default)]
    archived: Option<bool>,
    #[serde(default)]
    is_discontinued: Option<bool>,
    #[serde(default)]
    asset_name: Option<String>,
}

/// Reads the catalog from disk and projects it onto the contract's `app`
/// objects. Read-only commands use this so they never need a running
/// instance, a GUI or network access.
pub fn load_apps() -> Result<Vec<App>, ErrorBody> {
    load_apps_from(&settings_path())
}

pub fn load_apps_from(path: &Path) -> Result<Vec<App>, ErrorBody> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        ErrorBody::new(
            ErrorCode::IpcUnavailable,
            format!(
                "The Updainium catalog could not be read from {}.",
                path.display()
            ),
        )
        .with_details(serde_json::json!({ "osError": error.to_string() }))
    })?;
    let settings: SettingsFile = serde_json::from_str(&text).map_err(|error| {
        ErrorBody::new(
            ErrorCode::OperationFailed,
            format!(
                "The Updainium catalog at {} is not valid JSON.",
                path.display()
            ),
        )
        .with_details(serde_json::json!({ "parseError": error.to_string() }))
    })?;
    Ok(settings.sources.iter().map(project_source).collect())
}

fn project_source(source: &SavedSource) -> App {
    let latest = non_empty(&source.version);
    let installed = non_empty_opt(source.last_known_installed_version.as_deref());
    App {
        id: source.id.clone(),
        repo: source.repo.clone(),
        url: source.url.clone(),
        provider: version::provider_for_url(&source.url),
        latest_version: latest.map(str::to_string),
        installed_version: installed.map(str::to_string),
        update_available: version::has_update(installed, latest, source.disabled.unwrap_or(false)),
        update_channel: version::update_channel(source.update_channel.as_deref()).to_string(),
        release_date: source.release_date.clone(),
        checked_at: source.checked_at.clone(),
        check_failed: source.check_failed.unwrap_or(false) || source.check_failure.unwrap_or(false),
        disabled: source.disabled.unwrap_or(false),
        favorite: source.favorite.unwrap_or(false)
            || source.is_favorite.unwrap_or(false)
            || source.favourited.unwrap_or(false),
        discontinued: source.discontinued.unwrap_or(false)
            || source.is_discontinued.unwrap_or(false)
            || source.archived.unwrap_or(false),
        asset_name: non_empty_opt(source.asset_name.as_deref()).map(|value| value.to_string()),
    }
}

fn non_empty(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn non_empty_opt(value: Option<&str>) -> Option<&str> {
    value.and_then(non_empty)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "sources": [
            {
                "id": "abc123",
                "repo": "owner/repo",
                "url": "https://github.com/owner/repo",
                "version": "2.1.0",
                "lastKnownInstalledVersion": "2.0.1",
                "releaseDate": "2026-07-01T18:04:00Z",
                "checkedAt": "2026-07-14T09:00:00Z",
                "assetName": "app-2.1.0.AppImage"
            },
            {
                "id": "def456",
                "repo": "owner/old",
                "url": "https://codeberg.org/owner/old",
                "version": "1.0.0",
                "disabled": true,
                "favorite": true,
                "archived": true,
                "futureField": { "ignored": true }
            }
        ],
        "settings": { "theme": "dark" }
    }"#;

    fn sample_path(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("upd-test-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("creates dir");
        std::fs::write(dir.join(SETTINGS_FILE), SAMPLE).expect("writes sample");
        dir.join(SETTINGS_FILE)
    }

    #[test]
    fn projects_sources_onto_contract_apps() {
        let path = sample_path("project");
        let apps = load_apps_from(&path).expect("loads");
        std::fs::remove_dir_all(path.parent().expect("has parent")).ok();

        assert_eq!(apps.len(), 2);
        let first = &apps[0];
        assert_eq!(first.id, "abc123");
        assert_eq!(first.provider, "github");
        assert_eq!(first.latest_version.as_deref(), Some("2.1.0"));
        assert_eq!(first.installed_version.as_deref(), Some("2.0.1"));
        assert!(first.update_available);
        assert_eq!(first.update_channel, "stable");
        assert!(!first.check_failed);
        assert_eq!(first.asset_name.as_deref(), Some("app-2.1.0.AppImage"));

        let second = &apps[1];
        assert_eq!(second.provider, "gitea");
        assert!(second.disabled);
        assert!(second.favorite);
        assert!(second.discontinued);
        assert!(!second.update_available);
    }

    #[test]
    fn missing_catalog_is_an_ipc_unavailable_error() {
        let path = std::env::temp_dir()
            .join(format!("upd-missing-{}", std::process::id()))
            .join(SETTINGS_FILE);
        std::fs::remove_file(&path).ok();
        let error = load_apps_from(&path).expect_err("fails");
        assert_eq!(error.code, ErrorCode::IpcUnavailable);
    }

    #[test]
    fn tokens_are_trimmed_and_absent_files_yield_none() {
        let path = std::env::temp_dir().join(format!("upd-token-{}.tok", std::process::id()));
        std::fs::write(&path, "  deadbeef\n").expect("writes token");
        let token = load_token_from(&path).expect("loads");
        std::fs::remove_file(&path).ok();

        assert_eq!(token, "deadbeef");
        assert_eq!(load_token_from(&path), None);
        assert_eq!(load_token_from(&path.with_extension("absent")), None);
    }
}
