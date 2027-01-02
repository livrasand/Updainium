use serde::Deserialize;
use std::path::{Path, PathBuf};

use crate::contract::{App, ErrorBody, ErrorCode};
use crate::version;

pub const APP_IDENTIFIER: &str = "com.livrasand.updainium";
pub const DATA_DIR_VARIABLE: &str = "UPDAINIUM_DATA_DIR";
pub const SETTINGS_FILE: &str = "settings.json";
const PORTABLE_DATA_DIR: &str = "app-data";
#[cfg(unix)]
pub const SOCKET_FILE: &str = "ipc.sock";
pub const TOKEN_FILE: &str = "ipc.token";
#[cfg(windows)]
pub const WINDOWS_PIPE_NAME_PREFIX: &str = r"\\.\pipe\com.livrasand.updainium";

pub fn data_dir() -> PathBuf {
    if let Some(value) = std::env::var_os(DATA_DIR_VARIABLE) {
        if !value.is_empty() {
            return PathBuf::from(value);
        }
    }
    if let Some(portable) = portable_data_dir() {
        return portable;
    }
    default_config_dir()
}

fn portable_data_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let mut roots = vec![exe.parent()?.to_path_buf()];
    #[cfg(target_os = "macos")]
    if let Some(bundle_parent) = exe
        .ancestors()
        .find(|path| path.extension().is_some_and(|ext| ext == "app"))
        .and_then(|bundle| bundle.parent())
    {
        roots.push(bundle_parent.to_path_buf());
    }
    #[cfg(target_os = "linux")]
    if let Some(appimage_parent) = std::env::var_os("APPIMAGE")
        .and_then(|path| Path::new(&path).parent().map(Path::to_path_buf))
    {
        roots.push(appimage_parent);
    }
    roots
        .into_iter()
        .map(|root| root.join(PORTABLE_DATA_DIR))
        .find(|directory| directory.is_dir())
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

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedInstalledVersionDetection {
    source: String,
    confidence: String,
}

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
    installed_version_source: Option<String>,
    #[serde(default)]
    installed_version_detection: Option<SavedInstalledVersionDetection>,
    #[serde(default)]
    installed_version_detected_at: Option<String>,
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

pub fn load_apps() -> Result<Vec<App>, ErrorBody> {
    match load_active_profile_apps() {
        Some(apps) => Ok(apps),
        None => load_apps_from(&settings_path()),
    }
}

fn load_active_profile_apps() -> Option<Vec<App>> {
    load_active_profile_apps_from(&data_dir().join(CATALOG_FILE))
}

fn load_active_profile_apps_from(path: &Path) -> Option<Vec<App>> {
    let text = std::fs::read_to_string(path).ok()?;
    let catalog: CatalogFile = serde_json::from_str(&text).ok()?;
    let profile = catalog.profiles.get(&catalog.active_profile?)?;
    Some(profile.apps.iter().map(project_source).collect())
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

pub const CATALOG_FILE: &str = "catalog.json";

#[derive(Debug, Clone, Deserialize)]
struct CatalogFile {
    #[serde(default)]
    profiles: std::collections::BTreeMap<String, ProfileEntry>,
    #[serde(default, rename = "activeProfile")]
    active_profile: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct ProfileEntry {
    name: String,
    #[serde(default)]
    apps: Vec<SavedSource>,
}

pub fn load_profile_apps(name: &str) -> Result<Vec<App>, ErrorBody> {
    let path = data_dir().join(CATALOG_FILE);
    let text = std::fs::read_to_string(&path).map_err(|error| {
        ErrorBody::new(
            ErrorCode::IpcUnavailable,
            format!(
                "The Updainium catalog could not be read from {}.",
                path.display()
            ),
        )
        .with_details(serde_json::json!({ "osError": error.to_string() }))
    })?;
    let catalog: CatalogFile = serde_json::from_str(&text).map_err(|error| {
        ErrorBody::new(
            ErrorCode::OperationFailed,
            format!(
                "The Updainium catalog at {} is not valid JSON.",
                path.display()
            ),
        )
        .with_details(serde_json::json!({ "parseError": error.to_string() }))
    })?;
    let profile = catalog
        .profiles
        .values()
        .find(|profile| profile.name == name)
        .ok_or_else(|| {
            ErrorBody::new(
                ErrorCode::UsageError,
                format!("Profile '{name}' was not found."),
            )
        })?;
    Ok(profile.apps.iter().map(project_source).collect())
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
        installed_version_source: source.installed_version_source.clone(),
        installed_version_detection_source: source
            .installed_version_detection
            .as_ref()
            .map(|detection| detection.source.clone()),
        installed_version_detection_confidence: source
            .installed_version_detection
            .as_ref()
            .map(|detection| detection.confidence.clone()),
        installed_version_detected_at: source.installed_version_detected_at.clone(),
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
                "installedVersionSource": "detected",
                "installedVersionDetection": { "source": "homebrew", "confidence": "high" },
                "installedVersionDetectedAt": "2026-07-14T08:00:00Z",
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
        assert_eq!(first.installed_version_source.as_deref(), Some("detected"));
        assert_eq!(
            first.installed_version_detection_source.as_deref(),
            Some("homebrew")
        );
        assert_eq!(
            first.installed_version_detection_confidence.as_deref(),
            Some("high")
        );
        assert_eq!(
            first.installed_version_detected_at.as_deref(),
            Some("2026-07-14T08:00:00Z")
        );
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

    #[test]
    fn reads_apps_from_the_active_profile() {
        let dir = std::env::temp_dir().join(format!("upd-test-active-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("creates dir");
        let path = dir.join(CATALOG_FILE);
        std::fs::write(
            &path,
            r#"{
                "version": 2,
                "activeProfile": "p2",
                "profiles": {
                    "p1": { "name": "Dev", "apps": [{ "id": "a", "repo": "o/a", "url": "https://github.com/o/a" }] },
                    "p2": { "name": "Prod", "apps": [{ "id": "b", "repo": "o/b", "url": "https://github.com/o/b" }] }
                }
            }"#,
        )
        .expect("writes catalog");

        let apps = load_active_profile_apps_from(&path).expect("loads active profile");

        assert_eq!(apps.iter().map(|app| app.id.as_str()).collect::<Vec<_>>(), vec!["b"]);
    }
}
