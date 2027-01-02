#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    sync::Arc,
    time::Duration,
};
mod backup;
mod cache_permissions;
pub mod cli_tool;
mod deep_link;
mod github;
mod host;
pub mod ipc;
pub mod logging;
mod packagekit;
mod package_managers;
mod portable;
mod process;
use sha2::{Digest, Sha256};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    webview::PageLoadEvent,
    Emitter, Manager,
};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_deep_link::DeepLinkExt;
use tokio::sync::Mutex;

#[derive(serde::Serialize)]
struct Platform {
    os: &'static str,
    arch: &'static str,
    #[serde(rename = "packageFormat", skip_serializing_if = "Option::is_none")]
    package_format: Option<String>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct DownloadedAsset {
    path: String,
    sha256: String,
    verified: bool,
    size_bytes: u64,
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct InstalledVersionDetection {
    version: String,
    source: String,
    confidence: &'static str,
}

impl InstalledVersionDetection {
    fn new(version: String, source: &'static str, confidence: &'static str) -> Self {
        Self {
            version,
            source: source.to_owned(),
            confidence,
        }
    }
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct CachedInstaller {
    file_name: String,
    path: String,
    size: u64,
    source_id: Option<String>,
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct InstallerCacheInfo {
    directory: String,
    installers: Vec<CachedInstaller>,
    total_size: u64,
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct InstallerCacheCleanup {
    removed_count: usize,
    freed_bytes: u64,
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct DownloadProgress {
    download_id: String,
    phase: &'static str,
    received: u64,
    total: Option<u64>,
}

#[derive(Clone)]
struct DownloadControl {
    cancelled: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
}

#[derive(Default)]
struct DownloadsState {
    downloads: Mutex<HashMap<String, DownloadControl>>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct DownloadMeta {
    etag: Option<String>,
    last_modified: Option<String>,
    received: u64,
    #[serde(default)]
    source_id: Option<String>,
}

fn emit_download_progress(
    app: &tauri::AppHandle,
    download_id: &str,
    phase: &'static str,
    received: u64,
    total: Option<u64>,
) {
    let _ = app.emit(
        "download-progress",
        DownloadProgress {
            download_id: download_id.to_owned(),
            phase,
            received,
            total,
        },
    );
}

#[cfg(target_os = "linux")]
fn prepare_linux_rendering() {
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
}

#[cfg(not(target_os = "linux"))]
fn prepare_linux_rendering() {}

#[tauri::command]
async fn download_and_decompress_model(
    _app: tauri::AppHandle,
    url: String,
    expected_hash: Option<String>,
) -> Result<tauri::ipc::Response, String> {
    let client = reqwest::Client::new();
    let response = client.get(&url).send().await.map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status()));
    }
    let compressed = response.bytes().await.map_err(|e| e.to_string())?;
    eprintln!("Downloaded {} bytes from {}", compressed.len(), url);

    let decompressed = zstd::stream::decode_all(&compressed[..])
        .map_err(|e| format!("zstd decompression failed: {}", e))?;
    eprintln!(
        "Decompressed {} -> {} bytes",
        compressed.len(),
        decompressed.len()
    );

    if let Some(hash) = expected_hash {
        let mut hasher = Sha256::new();
        hasher.update(&decompressed);
        let result = hasher.finalize();
        let hex = format!("{:x}", result);
        if hex != hash {
            return Err(format!("SHA-256 mismatch: expected {}, got {}", hash, hex));
        }
    }

    Ok(tauri::ipc::Response::new(decompressed))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    prepare_linux_rendering();
    tauri::Builder::default()
        .manage(github::GithubState::default())
        .manage(github::ApiTokenState::default())
        .manage(deep_link::PendingDeepLinks::default())
        .manage(logging::LoggingState::default())
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            deep_link::handle_urls(app, &argv);
            show_main_window(app);
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .on_page_load(|webview, payload| {
            if webview.label() != "main" || !matches!(payload.event(), PageLoadEvent::Finished) {
                return;
            }
            let window = webview.window();
            let _ = window.show();
            let _ = window.unminimize();
            let _ = window.set_focus();
            #[cfg(target_os = "macos")]
            let _ = webview.app_handle().set_dock_visibility(true);
        })
        .setup(|app| {
            #[cfg(target_os = "macos")]
            {
                app.set_menu(default_macos_menu(app.handle())?)?;
                #[cfg(all(target_os = "macos", debug_assertions))]
                apply_macos_application_icon(app.handle());
            }
            deep_link::install(app);
            ipc::install(app.handle());

            let app_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                if let Ok(data_dir) = app_handle.path().app_data_dir() {
                    if let Some(state) = app_handle.try_state::<logging::LoggingState>() {
                        let _ = state.initialize(data_dir, 5_000_000, 5, None).await;
                    }
                }
            });

            #[cfg(target_os = "linux")]
            if running_as_appimage() {
                install_appimage_host_integration();
            }

            let startup_urls: Vec<String> = app
                .deep_link()
                .get_current()
                .ok()
                .flatten()
                .unwrap_or_default()
                .into_iter()
                .map(|url| url.to_string())
                .collect();
            deep_link::handle_urls(app.handle(), &startup_urls);

            let open_url_handle = app.handle().clone();
            app.deep_link().on_open_url(move |event| {
                let urls: Vec<String> = event
                    .urls()
                    .into_iter()
                    .map(|url| url.to_string())
                    .collect();
                deep_link::handle_urls(&open_url_handle, &urls);
                show_main_window(&open_url_handle);
            });

            let tray =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> tauri::Result<()> {
                    let status = MenuItem::with_id(
                        app,
                        "update-status",
                        "No update checks yet",
                        false,
                        None::<&str>,
                    )?;
                    let show_updates = MenuItem::with_id(
                        app,
                        "show-updates",
                        "Show available updates",
                        true,
                        None::<&str>,
                    )?;
                    let check_now = MenuItem::with_id(
                        app,
                        "check-now",
                        "Check for updates now",
                        true,
                        None::<&str>,
                    )?;
                    let open =
                        MenuItem::with_id(app, "open", "Open Updainium", true, None::<&str>)?;
                    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
                    let separator = PredefinedMenuItem::separator(app)?;
                    let menu = Menu::with_items(
                        app,
                        &[&status, &show_updates, &check_now, &separator, &open, &quit],
                    )?;
                    app.manage(TrayStatusItem(status));
                    let icon = app
                        .default_window_icon()
                        .cloned()
                        .expect("default window icon is configured");

                    let mut tray_builder = TrayIconBuilder::with_id("main");
                    if let Some(icon_dir) = flatpak_tray_icon_dir(app) {
                        tray_builder = tray_builder.temp_dir_path(icon_dir);
                    }
                    tray_builder
                        .icon(icon)
                        .menu(&menu)
                        .show_menu_on_left_click(false)
                        .on_menu_event(|app, event| match event.id().as_ref() {
                            "open" => show_main_window(app),
                            "show-updates" => {
                                show_main_window(app);
                                let _ = app.emit("tray-show-updates", ());
                            }
                            "check-now" => {
                                show_main_window(app);
                                let _ = app.emit("tray-check-updates", ());
                            }
                            "quit" => app.exit(0),
                            _ => {}
                        })
                        .on_tray_icon_event(|tray, event| {
                            if let TrayIconEvent::Click {
                                button: MouseButton::Left,
                                button_state: MouseButtonState::Up,
                                ..
                            } = event
                            {
                                show_main_window(tray.app_handle());
                            }
                        })
                        .build(app)?;
                    app.tray_by_id("main")
                        .expect("tray icon was just created")
                        .set_visible(false)?;
                    Ok(())
                }));
            match tray {
                Ok(Ok(())) => {}
                Ok(Err(error)) => eprintln!("The system tray is unavailable: {error}"),
                Err(_) => eprintln!("The system tray is unavailable."),
            }
            Ok(())
        })
        .manage(StartupCheckUpdates(std::sync::atomic::AtomicBool::new(
            std::env::args().any(|argument| argument == "--check-updates"),
        )))
        .invoke_handler(tauri::generate_handler![
            deep_link::take_pending_deep_links,
            ipc::ipc_respond,
            cli_tool::get_cli_tool_info,
            cli_tool::set_cli_tool_installed,
            download_and_decompress_model,
            backup::export_settings_file,
            backup::import_settings_file,
            github::github_status,
            github::github_disconnect,
            github::github_connect_token,
            github::github_cancel_request,
            github::github_list_backups,
            github::github_backup_info,
            github::github_backup_history,
            github::github_read_backup,
            github::github_write_backup,
            github::github_api_token_status,
            github::github_api_token_save,
            github::github_api_token_clear,
            github::github_api_token_validate,
            get_platform,
            get_system_appearance,
            host::get_host_capabilities,
            host::host_autostart_status,
            host::host_set_autostart,
            host::open_host_file,
            set_background_mode,
            set_tray_update_status,
            process::get_running_app_state,
            process::quit_running_app,
            process::open_installed_app,
            identify_installed_app_identifier,
            identify_app_identifier_from_path,
            get_installed_app_version,
            get_installed_app_version_details,
            get_installed_app_cache_fingerprint,
            get_installed_package_format,
            deep_link::get_url_handler_status,
            take_check_updates_request,
            deep_link::set_url_handler,
            install_deb_package,
            uninstall_app,
            install_appimage,
            remove_installed_appimage,
            portable_default_directory,
            install_portable_app,
            uninstall_portable_app,
            download_release_asset,
            download_release_asset_resilient,
            cancel_download,
            pause_download,
            resume_download,
            hash_file,
            fetch_release_metadata,
            fetch_repository_icon,
            open_cached_installer,
            open_in_editor,
            get_installer_cache_info,
            open_installer_cache_folder,
            clear_installer_cache,
            packagekit::packagekit_available,
            packagekit::packagekit_roles,
            packagekit::packagekit_resolve,
            packagekit::packagekit_installed_version,
            packagekit::packagekit_install_files,
            packagekit::packagekit_remove_packages,
            packagekit::packagekit_update_packages,
            package_managers::detect_package_manager,
            package_managers::update_package_manager,
            logging::ipc::log,
            logging::ipc::log_global,
            logging::ipc::log_export,
            logging::ipc::log_clear,
            logging::ipc::log_app_event,
            logging::ipc::log_configure
        ])
        .manage(DownloadsState::default())
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[tauri::command]
async fn open_cached_installer(
    app: tauri::AppHandle,
    path: String,
    directory: Option<String>,
) -> Result<(), String> {
    let cache = fs::canonicalize(
        app.path()
            .app_cache_dir()
            .map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    let installer = fs::canonicalize(&path).map_err(|error| error.to_string())?;
    #[cfg(target_os = "linux")]
    let allowed_directories = {
        let mut directories = vec![cache];
        if let Ok(directory) = app_images_directory(&app) {
            if let Ok(directory) = fs::canonicalize(directory) {
                directories.push(directory);
            }
        }
        directories
    };
    #[cfg(not(target_os = "linux"))]
    let allowed_directories = vec![cache];
    if !allowed_directories
        .iter()
        .any(|directory| installer.starts_with(directory))
    {
        return Err("The installer is not managed by Updainium.".into());
    }
    if let Some(directory) = directory.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        #[cfg(target_os = "windows")]
        {
            let target =
                portable::clean_path(fs::canonicalize(directory).map_err(|error| error.to_string())?);
            if !target.is_dir() {
                return Err("The selected installation folder does not exist.".into());
            }
            if installer
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
            {
                use std::os::windows::process::CommandExt;
                Command::new(&installer)
                    .raw_arg(format!("/D={}", target.display()))
                    .spawn()
                    .map_err(|error| error.to_string())?;
                return Ok(());
            }
        }
        #[cfg(not(target_os = "windows"))]
        let _ = directory;
    }
    #[cfg(target_os = "linux")]
    {
        if host::is_flatpak() {
            if has_appimage_extension(&installer) {
                ensure_executable(&installer)?;
            }
            return host::open_file(&installer).await;
        }
        if has_appimage_extension(&installer) || is_executable(&installer) {
            ensure_executable(&installer)?;
            return launch_executable(&installer);
        }
        if running_as_appimage() {
            return open_with_host_environment(&path);
        }
    }
    tauri_plugin_opener::open_path(path, None::<&str>).map_err(|error| error.to_string())
}

#[cfg(target_os = "linux")]
fn app_images_directory(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let directory = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?
        .join("apps");
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    cache_permissions::tighten_private_directory(&directory)?;
    Ok(directory)
}

#[cfg(target_os = "linux")]
fn install_appimage_file(
    app: &tauri::AppHandle,
    path: &str,
    source_id: &str,
) -> Result<String, String> {
    let cache = fs::canonicalize(
        app.path()
            .app_cache_dir()
            .map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    let source = fs::canonicalize(path).map_err(|error| error.to_string())?;
    if !source.starts_with(&cache) {
        return Err("The AppImage is not in the download cache.".into());
    }
    if !has_appimage_extension(&source) {
        return Err("The downloaded file is not an AppImage.".into());
    }
    let file_name = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "The AppImage file name is not valid.".to_owned())?;
    let directory = app_images_directory(app)?.join(sanitize_download_file_name(source_id)?);
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let destination = directory.join(file_name);

    let temporary = directory.join(format!("{file_name}.installing"));
    let _ = fs::remove_file(&temporary);
    fs::copy(&source, &temporary).map_err(|error| error.to_string())?;
    ensure_executable(&temporary)?;
    let _ = fs::remove_file(&destination);
    fs::rename(&temporary, &destination).map_err(|error| error.to_string())?;
    let _ = fs::remove_file(&source);

    if let Ok(entries) = fs::read_dir(&directory) {
        for entry in entries.flatten() {
            if entry.path() != destination {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    register_appimage_integration(&destination, source_id);

    destination
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| "The installed AppImage path is not valid.".to_owned())
}

#[tauri::command]
async fn install_deb_package(app: tauri::AppHandle, path: String) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        if host::is_flatpak() {
            return Err(
                "Installing packages with a command is not available inside Flatpak.".into(),
            );
        }
        let cache = fs::canonicalize(cache_directory(&app)?).map_err(|error| error.to_string())?;
        let package = fs::canonicalize(&path).map_err(|error| error.to_string())?;
        if !package.starts_with(&cache) {
            return Err("The package is not managed by Updainium.".into());
        }
        if !has_deb_extension(&package) {
            return Err("The downloaded file is not a .deb package.".into());
        }
        return tauri::async_runtime::spawn_blocking(move || {
            let status = Command::new("pkexec")
                .args(["apt-get", "install", "-y", "--"])
                .arg(&package)
                .status()
                .map_err(|error| error.to_string())?;
            if status.success() {
                Ok(())
            } else {
                Err(format!("The package manager exited with status {status}."))
            }
        })
        .await
        .map_err(|error| error.to_string())?;
    }
    #[allow(unreachable_code)]
    {
        let _ = (app, path);
        Err("Installing packages with a command is only supported on Linux.".into())
    }
}

#[cfg(target_os = "linux")]
fn has_deb_extension(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("deb"))
}

#[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
#[tauri::command]
fn install_appimage(
    app: tauri::AppHandle,
    path: String,
    source_id: String,
) -> Result<String, String> {
    #[cfg(target_os = "linux")]
    {
        if host::is_flatpak() {
            return Ok(path);
        }
        return install_appimage_file(&app, &path, &source_id);
    }
    #[allow(unreachable_code)]
    Err("AppImage installation is only supported on Linux.".into())
}

#[cfg(target_os = "linux")]
fn remove_installed_appimage_file(app: &tauri::AppHandle, path: &str) -> Result<(), String> {
    let root = if host::is_flatpak() {
        fs::canonicalize(
            app.path()
                .app_cache_dir()
                .map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?
    } else {
        fs::canonicalize(app_images_directory(app)?).map_err(|error| error.to_string())?
    };
    let target = std::path::PathBuf::from(path);
    let parent = fs::canonicalize(
        target
            .parent()
            .ok_or_else(|| "The installed AppImage path is not valid.".to_owned())?,
    )
    .map_err(|error| error.to_string())?;
    if !parent.starts_with(&root) {
        return Err("The AppImage is not managed by Updainium.".into());
    }
    if target.exists() {
        fs::remove_file(&target).map_err(|error| error.to_string())?;
    }
    let _ = fs::remove_dir(&parent);
    if let Some(source_id) = parent.file_name().and_then(|name| name.to_str()) {
        unregister_appimage_integration(source_id);
    }
    Ok(())
}

#[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
#[tauri::command]
fn remove_installed_appimage(app: tauri::AppHandle, path: String) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        return remove_installed_appimage_file(&app, &path);
    }
    #[allow(unreachable_code)]
    Err("AppImage removal is only supported on Linux.".into())
}

#[tauri::command]
fn portable_default_directory(app: tauri::AppHandle) -> Result<String, String> {
    let directory = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?
        .join("portable-apps");
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    directory
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| "The portable applications folder path is not valid.".into())
}

#[tauri::command]
async fn install_portable_app(
    app: tauri::AppHandle,
    path: String,
    directory: String,
    source_id: String,
    version: String,
    asset_name: String,
    app_name: String,
) -> Result<portable::PortableInstallResult, String> {
    let cache = portable::clean_path(
        fs::canonicalize(cache_directory(&app)?).map_err(|error| error.to_string())?,
    );
    let config = portable::clean_path(
        fs::canonicalize(
            app.path()
                .app_config_dir()
                .map_err(|error| error.to_string())?,
        )
        .unwrap_or_else(|_| cache.clone()),
    );
    tauri::async_runtime::spawn_blocking(move || {
        portable::install_from_cache(
            &cache,
            &path,
            &directory,
            &source_id,
            &version,
            &asset_name,
            &app_name,
            &[cache.clone(), config],
        )
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
fn uninstall_portable_app(directory: String) -> Result<(), String> {
    portable::uninstall_directory(&directory)
}

#[cfg_attr(not(unix), allow(dead_code))]
fn has_appimage_extension(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("appimage"))
}

#[cfg(target_os = "linux")]
fn appimage_integration_stem(source_id: &str) -> Result<String, String> {
    Ok(format!(
        "updainium-app-{}",
        sanitize_download_file_name(source_id)?
    ))
}

#[cfg(target_os = "linux")]
fn desktop_entry_executable(path: &Path) -> Option<String> {
    let text = path.to_str()?;
    (!text.is_empty()
        && !text
            .chars()
            .any(|c| c == '"' || c == '\\' || c.is_control()))
    .then(|| text.to_owned())
}

#[cfg(target_os = "linux")]
fn refresh_desktop_database(directory: &Path) {
    let _ = Command::new("update-desktop-database")
        .arg(directory)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(target_os = "linux")]
fn refresh_icon_cache() {
    if let Ok(data_directory) = deep_link::xdg_home("XDG_DATA_HOME", ".local/share") {
        let _ = Command::new("gtk-update-icon-cache")
            .args(["-f", "-t"])
            .arg(data_directory.join("icons/hicolor"))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

#[cfg(target_os = "linux")]
fn extract_appimage_icon(appimage: &Path, stem: &str) -> Result<Option<PathBuf>, String> {
    let temporary =
        std::env::temp_dir().join(format!("updainium-icon-{}-{}", stem, std::process::id()));
    let result = extract_appimage_icon_into(appimage, stem, &temporary);
    let _ = fs::remove_dir_all(&temporary);
    result
}

#[cfg(target_os = "linux")]
fn extract_appimage_icon_into(
    appimage: &Path,
    stem: &str,
    temporary: &Path,
) -> Result<Option<PathBuf>, String> {
    let _ = fs::remove_dir_all(temporary);
    fs::create_dir_all(temporary).map_err(|error| error.to_string())?;
    let status = Command::new(appimage)
        .arg("--appimage-extract")
        .arg(".DirIcon")
        .current_dir(temporary)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|error| error.to_string())?;
    if !status.success() {
        return Ok(None);
    }
    let dir_icon = temporary.join("squashfs-root").join(".DirIcon");
    let icon_path = match fs::read_link(&dir_icon) {
        Ok(link) if link.is_absolute() => link,
        Ok(link) => temporary.join("squashfs-root").join(link),
        Err(_) => dir_icon,
    };
    let mut header = [0u8; 8];
    let mut file = fs::File::open(&icon_path).map_err(|error| error.to_string())?;
    let read = file.read(&mut header).map_err(|error| error.to_string())?;
    let header = &header[..read];
    let extension = if header.starts_with(&[0x89, b'P', b'N', b'G']) {
        "png"
    } else if header.starts_with(b"<svg") || header.starts_with(b"<?xm") {
        "svg"
    } else {
        return Ok(None);
    };
    let data_directory = deep_link::xdg_home("XDG_DATA_HOME", ".local/share")?;
    let destination_directory = if extension == "svg" {
        data_directory.join("icons/hicolor/scalable/apps")
    } else {
        data_directory.join("icons/hicolor/256x256/apps")
    };
    fs::create_dir_all(&destination_directory).map_err(|error| error.to_string())?;
    let destination = destination_directory.join(format!("{stem}.{extension}"));
    let _ = fs::remove_file(
        data_directory
            .join("icons/hicolor/256x256/apps")
            .join(format!("{stem}.png")),
    );
    let _ = fs::remove_file(
        data_directory
            .join("icons/hicolor/scalable/apps")
            .join(format!("{stem}.svg")),
    );
    fs::copy(&icon_path, &destination).map_err(|error| error.to_string())?;
    Ok(Some(destination))
}

#[cfg(target_os = "linux")]
fn register_appimage_integration(appimage: &Path, source_id: &str) {
    let result = register_appimage_integration_inner(appimage, source_id);
    if let Err(error) = result {
        eprintln!("The AppImage system integration could not be registered: {error}");
    }
}

#[cfg(target_os = "linux")]
fn register_appimage_integration_inner(appimage: &Path, source_id: &str) -> Result<(), String> {
    if host::is_flatpak() {
        return Ok(());
    }
    let Some(executable) = desktop_entry_executable(appimage) else {
        return Err("The AppImage path cannot be used in a launcher entry.".into());
    };
    let stem = appimage_integration_stem(source_id)?;
    let display_name = appimage
        .file_stem()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("App");
    let data_directory = deep_link::xdg_home("XDG_DATA_HOME", ".local/share")?;
    let applications = data_directory.join("applications");
    fs::create_dir_all(&applications).map_err(|error| error.to_string())?;

    let icon = match extract_appimage_icon(appimage, &stem) {
        Ok(Some(_)) => stem.clone(),
        Ok(None) => executable.clone(),
        Err(error) => {
            eprintln!("The AppImage icon could not be extracted: {error}");
            executable.clone()
        }
    };

    let entry = format!(
        "[Desktop Entry]\nType=Application\nName={display_name}\n\
         Comment=Installed by Updainium\nExec=\"{executable}\"\nTerminal=false\n\
         Icon={icon}\nCategories=Utility;\n"
    );
    let desktop_path = applications.join(format!("{stem}.desktop"));
    fs::write(&desktop_path, entry).map_err(|error| error.to_string())?;
    refresh_desktop_database(&applications);
    refresh_icon_cache();
    Ok(())
}

#[cfg(target_os = "linux")]
fn unregister_appimage_integration(source_id: &str) {
    if host::is_flatpak() {
        return;
    }
    let Ok(stem) = appimage_integration_stem(source_id) else {
        return;
    };
    let Ok(data_directory) = deep_link::xdg_home("XDG_DATA_HOME", ".local/share") else {
        return;
    };
    let _ = fs::remove_file(
        data_directory
            .join("applications")
            .join(format!("{stem}.desktop")),
    );
    for icon in [
        data_directory
            .join("icons/hicolor/256x256/apps")
            .join(format!("{stem}.png")),
        data_directory
            .join("icons/hicolor/scalable/apps")
            .join(format!("{stem}.svg")),
    ] {
        let _ = fs::remove_file(icon);
    }
    if let Ok(applications) = fs::canonicalize(data_directory.join("applications")) {
        refresh_desktop_database(&applications);
    }
    refresh_icon_cache();
}

#[cfg(target_os = "linux")]
fn install_appimage_host_integration() {
    let result = install_appimage_host_integration_inner();
    if let Err(error) = result {
        eprintln!("The Updainium AppImage integration could not be registered: {error}");
    }
}

#[cfg(target_os = "linux")]
fn install_appimage_host_integration_inner() -> Result<(), String> {
    let appimage = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|path| !path.is_empty())
        .ok_or("The APPIMAGE environment variable is not set.")?;
    let appdir = std::env::var_os("APPDIR")
        .map(PathBuf::from)
        .filter(|path| !path.is_empty())
        .ok_or("The APPDIR environment variable is not set.")?;
    let Some(executable) = desktop_entry_executable(&appimage) else {
        return Err("The AppImage path cannot be used in a launcher entry.".into());
    };
    let data_directory = deep_link::xdg_home("XDG_DATA_HOME", ".local/share")?;
    let applications = data_directory.join("applications");
    fs::create_dir_all(&applications).map_err(|error| error.to_string())?;

    let mut icon = executable.clone();
    if let Some(bundle_icon) = find_bundle_icon(&appdir) {
        let destination_directory = if bundle_icon.extension == "svg" {
            data_directory.join("icons/hicolor/scalable/apps")
        } else {
            data_directory.join("icons/hicolor/256x256/apps")
        };
        fs::create_dir_all(&destination_directory).map_err(|error| error.to_string())?;
        let destination = destination_directory
            .join(format!("com.livrasand.updainium.{}", bundle_icon.extension));
        fs::copy(&bundle_icon.path, &destination).map_err(|error| error.to_string())?;
        icon = "com.livrasand.updainium".to_owned();
    }

    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Updainium\n\
         Comment=Get desktop app updates straight from the source\n\
         Exec=\"{executable}\" %u\nTerminal=false\nIcon={icon}\n\
         Categories=Utility;\nMimeType=x-scheme-handler/updainium;\n\
         StartupWMClass=com.livrasand.updainium\n"
    );
    let desktop_path = applications.join("com.livrasand.updainium.desktop");
    fs::write(&desktop_path, entry).map_err(|error| error.to_string())?;
    refresh_desktop_database(&applications);
    refresh_icon_cache();
    let _ = Command::new("xdg-mime")
        .args([
            "default",
            "com.livrasand.updainium.desktop",
            "x-scheme-handler/updainium",
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    Ok(())
}

#[cfg(target_os = "linux")]
struct BundleIcon {
    path: PathBuf,
    extension: &'static str,
}

#[cfg(target_os = "linux")]
fn find_bundle_icon(appdir: &Path) -> Option<BundleIcon> {
    let mut candidates = Vec::new();
    collect_icon_files(&appdir.join("usr/share/icons/hicolor"), &mut candidates);
    let mut best_svg: Option<BundleIcon> = None;
    let mut best_png: Option<(u64, BundleIcon)> = None;
    for path in candidates {
        let Some(extension) = path.extension().and_then(|extension| extension.to_str()) else {
            continue;
        };
        let size = fs::metadata(&path)
            .map(|metadata| metadata.len())
            .unwrap_or(0);
        if extension.eq_ignore_ascii_case("svg") {
            if best_svg.is_none() {
                best_svg = Some(BundleIcon {
                    path,
                    extension: "svg",
                });
            }
        } else if best_png.as_ref().is_none_or(|(largest, _)| size > *largest) {
            best_png = Some((
                size,
                BundleIcon {
                    path,
                    extension: "png",
                },
            ));
        }
    }
    best_svg.or_else(|| best_png.map(|(_, icon)| icon))
}

#[cfg(target_os = "linux")]
fn collect_icon_files(directory: &Path, icons: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_icon_files(&path, icons);
        } else if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"))
        {
            icons.push(path);
        } else if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
        {
            icons.push(path);
        }
    }
}

#[cfg(unix)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(unix)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn ensure_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    if is_executable(path) {
        return Ok(());
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).map_err(|error| error.to_string())
}

#[cfg(target_os = "linux")]
fn running_as_appimage() -> bool {
    std::env::var_os("APPIMAGE").is_some() && std::env::var_os("APPDIR").is_some()
}

#[cfg(target_os = "linux")]
fn launch_executable(path: &Path) -> Result<(), String> {
    let mut command = Command::new(path);
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Some(parent) = path.parent() {
        command.current_dir(parent);
    }
    strip_appdir_environment(&mut command);
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(target_os = "linux")]
fn open_with_host_environment(path: &str) -> Result<(), String> {
    let mut last_error = "No program was available to open the installer.".to_owned();
    for program in ["xdg-open", "gio", "kde-open"] {
        let mut command = Command::new(program);
        if program == "gio" {
            command.arg("open");
        }
        command.arg(path);
        command
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        strip_appdir_environment(&mut command);
        match command.spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                return Ok(());
            }
            Err(error) => last_error = error.to_string(),
        }
    }
    Err(last_error)
}

#[cfg(target_os = "linux")]
fn strip_appdir_environment(command: &mut Command) {
    let appdir = std::env::var("APPDIR").unwrap_or_default();
    if !appdir.is_empty() {
        let appdir_prefix = format!("{appdir}/");
        for (key, value) in std::env::vars_os() {
            let value = value.to_string_lossy();
            if !value.contains(appdir.as_str()) {
                continue;
            }
            let kept: Vec<&str> = value
                .split(':')
                .filter(|entry| {
                    !entry.is_empty()
                        && *entry != appdir.as_str()
                        && !entry.starts_with(appdir_prefix.as_str())
                })
                .collect();
            if kept.is_empty() {
                command.env_remove(&key);
            } else {
                command.env(&key, kept.join(":"));
            }
        }
    }
    for key in ["APPIMAGE", "APPDIR", "ARGV0"] {
        command.env_remove(key);
    }
}

#[tauri::command]
async fn open_in_editor(path: String) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if host::is_flatpak() {
        return host::open_file(Path::new(&path)).await;
    }
    #[cfg(target_os = "macos")]
    {
        let status = Command::new("open")
            .arg("-t")
            .arg(&path)
            .status()
            .map_err(|error| error.to_string())?;
        if status.success() {
            return Ok(());
        }
        Command::new("open")
            .arg("-e")
            .arg(&path)
            .status()
            .map_err(|error| error.to_string())?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/c", "start", "notepad", &path])
            .status()
            .map_err(|error| error.to_string())?;
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(editor) = std::env::var("VISUAL").or_else(|_| std::env::var("EDITOR")) {
            if Command::new(editor).arg(&path).spawn().is_ok() {
                return Ok(());
            }
        }
        for editor in [
            "xdg-open",
            "gnome-text-editor",
            "gedit",
            "kate",
            "xed",
            "mousepad",
            "nano",
        ] {
            if Command::new(editor).arg(&path).spawn().is_ok() {
                return Ok(());
            }
        }
        Ok(())
    }
}

pub fn rfc3339_now() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_secs() as i64)
        .unwrap_or(0);
    let days = seconds.div_euclid(86_400);
    let time = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        time / 3600,
        (time % 3600) / 60,
        time % 60
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

fn show_main_window<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    #[cfg(target_os = "macos")]
    let _ = app.set_dock_visibility(true);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

struct TrayStatusItem(MenuItem<tauri::Wry>);

fn flatpak_tray_icon_dir(app: &tauri::App) -> Option<PathBuf> {
    if !host::is_flatpak() {
        return None;
    }
    app.path()
        .app_cache_dir()
        .ok()
        .map(|dir| dir.join("tray-icon"))
}

#[tauri::command]
fn set_tray_update_status(
    app: tauri::AppHandle,
    status: tauri::State<'_, TrayStatusItem>,
    count: usize,
) -> Result<(), String> {
    if app.tray_by_id("main").is_none() {
        return Ok(());
    }
    let text = match count {
        0 => "Everything is up to date".to_string(),
        1 => "1 update available".to_string(),
        n => format!("{n} updates available"),
    };
    status.0.set_text(text).map_err(|error| error.to_string())
}

#[tauri::command]
fn set_background_mode(app: tauri::AppHandle, enabled: bool) -> Result<(), String> {
    app.tray_by_id("main")
        .ok_or_else(|| "The system tray is unavailable.".to_string())?
        .set_visible(enabled)
        .map_err(|error| error.to_string())
}

fn https_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let url = attempt.url();
            if url.scheme() == "https" && url.host_str().is_some() {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|error| error.to_string())
}

fn parse_https_url(url: &str, rejection: &'static str) -> Result<reqwest::Url, String> {
    let parsed = reqwest::Url::parse(url).map_err(|error| error.to_string())?;
    if parsed.scheme() != "https" || parsed.host_str().is_none() {
        return Err(rejection.into());
    }
    Ok(parsed)
}

async fn github_api_token_or_anonymous(state: &github::ApiTokenState) -> Option<String> {
    github::api_token(state.clone()).await.ok().flatten()
}

fn token_for_host<'a>(url: &reqwest::Url, token: Option<&'a str>) -> Option<&'a str> {
    (url.host_str() == Some("api.github.com"))
        .then_some(token)
        .flatten()
}

async fn api_get(
    client: &reqwest::Client,
    url: reqwest::Url,
    token: Option<&str>,
) -> Result<reqwest::Response, String> {
    let mut request = client
        .get(url)
        .header(reqwest::header::USER_AGENT, "Updainium")
        .header(reqwest::header::ACCEPT, "application/json");
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    request.send().await.map_err(|error| error.to_string())
}

async fn api_get_with_anonymous_fallback(
    client: &reqwest::Client,
    url: reqwest::Url,
    token: Option<&str>,
) -> Result<reqwest::Response, String> {
    let response = api_get(client, url.clone(), token).await?;
    if response.status() == reqwest::StatusCode::UNAUTHORIZED && token.is_some() {
        api_get(client, url, None).await
    } else {
        Ok(response)
    }
}

#[tauri::command]
async fn fetch_release_metadata(
    api_urls: Vec<String>,
    token_state: tauri::State<'_, github::ApiTokenState>,
) -> Result<serde_json::Value, String> {
    if api_urls.is_empty() {
        return Err("No release API endpoint could be derived from the URL.".into());
    }

    let client = https_client()?;
    let api_token = github_api_token_or_anonymous(&token_state).await;
    let mut not_found = false;
    let mut last_error: Option<String> = None;

    for api_url in api_urls {
        let parsed_url =
            match parse_https_url(&api_url, "The release API must be reached over HTTPS.") {
                Ok(parsed_url) => parsed_url,
                Err(error) => {
                    last_error = last_error.or(Some(error));
                    continue;
                }
            };

        let token = token_for_host(&parsed_url, api_token.as_deref());
        let response =
            match api_get_with_anonymous_fallback(&client, parsed_url.clone(), token).await {
                Ok(response) => response,
                Err(error) => {
                    last_error = last_error.or(Some(error));
                    continue;
                }
            };

        let status = response.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            not_found = true;
            continue;
        }
        if !status.is_success() {
            last_error = last_error
                .or_else(|| Some(format!("The release API responded with status {status}.")));
            continue;
        }

        let payload: serde_json::Value = response
            .json()
            .await
            .map_err(|error| format!("The release API returned unreadable data: {error}"))?;
        return Ok(payload);
    }

    if not_found && last_error.is_none() {
        return Err("The repository has no published releases or is not accessible.".into());
    }
    Err(last_error.unwrap_or_else(|| "The release API could not be reached.".into()))
}

#[tauri::command]
async fn fetch_repository_icon(
    api_url: String,
    token_state: tauri::State<'_, github::ApiTokenState>,
) -> Result<Option<String>, String> {
    let parsed_url = parse_https_url(&api_url, "The repository API must be reached over HTTPS.")?;
    let api_token = github_api_token_or_anonymous(&token_state).await;
    let client = https_client()?;
    let response = api_get_with_anonymous_fallback(
        &client,
        parsed_url.clone(),
        token_for_host(&parsed_url, api_token.as_deref()),
    )
    .await?;
    let payload: serde_json::Value = response
        .error_for_status()
        .map_err(|error| error.to_string())?
        .json()
        .await
        .map_err(|error| format!("The repository API returned unreadable data: {error}"))?;

    let icon_url = payload
        .get("avatar_url")
        .and_then(serde_json::Value::as_str)
        .or_else(|| {
            payload
                .get("owner")
                .and_then(|owner| owner.get("avatar_url"))
                .and_then(serde_json::Value::as_str)
        });
    match icon_url {
        Some(url) => parse_https_url(url, "The repository icon must come from an HTTPS source.")
            .map(|url| Some(url.to_string())),
        None => Ok(None),
    }
}

struct StartupCheckUpdates(std::sync::atomic::AtomicBool);

#[tauri::command]
fn take_check_updates_request(state: tauri::State<'_, StartupCheckUpdates>) -> bool {
    state.0.swap(false, std::sync::atomic::Ordering::SeqCst)
}

#[tauri::command]
fn get_platform() -> Platform {
    Platform {
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        package_format: linux_package_format(),
    }
}

#[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
#[tauri::command]
async fn get_system_appearance() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        if let Some(appearance) = portal_color_scheme().await {
            return Some(appearance);
        }
        if let Some(appearance) = gsettings_color_scheme() {
            return Some(appearance);
        }
        return gtk_theme_appearance();
    }
    #[allow(unreachable_code)]
    None
}

#[cfg(target_os = "linux")]
async fn portal_color_scheme() -> Option<String> {
    let connection = zbus::Connection::session().await.ok()?;
    let proxy = zbus::Proxy::new(
        &connection,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )
    .await
    .ok()?;
    let value: zbus::zvariant::OwnedValue = proxy
        .call("ReadOne", &("org.freedesktop.appearance", "color-scheme"))
        .await
        .ok()?;
    let scheme = zvariant_u32(value).ok()?;
    match scheme {
        1 => Some("dark".to_owned()),
        2 => Some("light".to_owned()),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn zvariant_u32(value: zbus::zvariant::OwnedValue) -> Result<u32, String> {
    let value: zbus::zvariant::Value = value.into();
    let value: zbus::zvariant::Value = value
        .downcast()
        .map_err(|error| format!("The portal value is not a variant: {error}"))?;
    let scheme = u32::try_from(value)
        .map_err(|error| format!("The portal value is not a number: {error}"))?;
    Ok(scheme)
}

#[cfg(target_os = "linux")]
fn gsettings_color_scheme() -> Option<String> {
    let output = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let text = text.trim().trim_matches('\'').trim_matches('"');
    match text {
        "prefer-dark" => Some("dark".to_owned()),
        "prefer-light" | "default" => Some("light".to_owned()),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn gtk_theme_appearance() -> Option<String> {
    let output = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "gtk-theme"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let theme = text.trim().trim_matches('\'').trim_matches('"');
    if theme.is_empty() {
        return None;
    }
    if theme.to_lowercase().contains("dark") {
        Some("dark".to_owned())
    } else {
        Some("light".to_owned())
    }
}

fn linux_package_format() -> Option<String> {
    #[cfg(not(target_os = "linux"))]
    return None;
    #[cfg(target_os = "linux")]
    {
        let content = std::fs::read_to_string("/run/host/os-release")
            .or_else(|_| std::fs::read_to_string("/etc/os-release"))
            .ok()?;
        let ids = content
            .lines()
            .filter_map(|line| {
                let value = line
                    .strip_prefix("ID=")
                    .or_else(|| line.strip_prefix("ID_LIKE="))?;
                Some(value.trim_matches('"').to_lowercase())
            })
            .collect::<Vec<_>>()
            .join(" ");
        let matches_any = |families: &[&str]| families.iter().any(|family| ids.contains(family));
        if matches_any(&[
            "debian",
            "ubuntu",
            "mint",
            "apt",
            "pop",
            "elementary",
            "zorin",
            "deepin",
            "kali",
            "mx",
            "antix",
            "voyager",
            "pardus",
            "trisquel",
        ]) {
            return Some(".deb".to_owned());
        }
        if matches_any(&[
            "fedora",
            "rhel",
            "redhat",
            "centos",
            "rocky",
            "alma",
            "suse",
            "mageia",
            "mandriva",
            "amzn",
            "azurelinux",
            "nobara",
            "ultramarine",
        ]) {
            return Some(".rpm".to_owned());
        }
        None
    }
}

#[tauri::command]
async fn identify_installed_app_identifier(app_name: String) -> Result<Option<String>, String> {
    let normalized_name = normalized_app_name(&app_name);
    if normalized_name.is_empty() {
        return Err("Enter a repository name to identify the installed app.".into());
    }

    #[cfg(target_os = "macos")]
    {
        return identify_macos_app_identifier(&app_name, &normalized_name);
    }
    #[cfg(target_os = "windows")]
    {
        return identify_windows_app_identifier(&normalized_name);
    }
    #[cfg(target_os = "linux")]
    {
        if host::is_flatpak() {
            return identify_linux_app_identifier_packagekit(&normalized_name).await;
        }
        return identify_linux_app_identifier(&normalized_name);
    }
    #[allow(unreachable_code)]
    Err("Installed app identification is not supported on this operating system.".into())
}

#[tauri::command]
fn identify_app_identifier_from_path(path: String) -> Result<String, String> {
    let path = std::path::Path::new(&path);
    if !path.exists() {
        return Err("The selected app file does not exist.".into());
    }

    #[cfg(target_os = "macos")]
    {
        return identify_macos_app_identifier_from_path(path);
    }
    #[cfg(target_os = "windows")]
    {
        return identify_windows_app_identifier_from_path(path);
    }
    #[cfg(target_os = "linux")]
    {
        return identify_linux_app_identifier_from_path(path);
    }
    #[allow(unreachable_code)]
    Err("App identification from a file is not supported on this operating system.".into())
}

fn normalized_app_name(name: &str) -> String {
    name.chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .map(|character| character.to_ascii_lowercase())
        .collect()
}

fn unique_identifier(mut identifiers: Vec<String>) -> Option<String> {
    identifiers.sort();
    identifiers.dedup();
    (identifiers.len() == 1).then(|| identifiers.remove(0))
}

#[cfg(target_os = "macos")]
fn default_macos_menu(app: &tauri::AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    use tauri::menu::{AboutMetadata, Submenu};

    let package_info = app.package_info().clone();
    let about_icon = if cfg!(debug_assertions) {
        load_largest_configured_icon(app).or_else(|| app.default_window_icon().cloned())
    } else {
        None
    };
    let about_metadata = AboutMetadata {
        name: Some(package_info.name.clone()),
        version: Some(package_info.version.to_string()),
        icon: about_icon,
        ..Default::default()
    };

    Menu::with_items(
        app,
        &[
            &Submenu::with_items(
                app,
                "Updainium",
                true,
                &[
                    &PredefinedMenuItem::about(app, None, Some(about_metadata))?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::services(app, None)?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::hide(app, None)?,
                    &PredefinedMenuItem::hide_others(app, None)?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::quit(app, None)?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "Edit",
                true,
                &[
                    &PredefinedMenuItem::undo(app, None)?,
                    &PredefinedMenuItem::redo(app, None)?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::cut(app, None)?,
                    &PredefinedMenuItem::copy(app, None)?,
                    &PredefinedMenuItem::paste(app, None)?,
                    &PredefinedMenuItem::select_all(app, None)?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "View",
                true,
                &[&PredefinedMenuItem::fullscreen(app, None)?],
            )?,
            &Submenu::with_items(
                app,
                "Window",
                true,
                &[
                    &PredefinedMenuItem::minimize(app, None)?,
                    &PredefinedMenuItem::maximize(app, None)?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::close_window(app, None)?,
                ],
            )?,
        ],
    )
}

fn load_largest_configured_icon(app: &tauri::AppHandle) -> Option<tauri::image::Image<'static>> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut best: Option<(u64, PathBuf)> = None;
    for entry in &app.config().bundle.icon {
        if !entry.ends_with(".png") {
            continue;
        }
        let Some((width, height, scale)) = parse_icon_dimensions(entry) else {
            continue;
        };
        let path = manifest_dir.join(entry);
        if fs::metadata(&path).is_err() {
            continue;
        }
        let pixels = u64::from(width * height) * u64::from(scale * scale);
        if best.as_ref().is_none_or(|(best_pixels, _)| pixels > *best_pixels) {
            best = Some((pixels, path));
        }
    }
    let (_, path) = best?;
    let bytes = fs::read(path).ok()?;
    tauri::image::Image::from_bytes(&bytes).ok()
}

fn parse_icon_dimensions(entry: &str) -> Option<(u32, u32, u32)> {
    let file_name = entry.rsplit('/').next()?;
    let base = file_name.strip_suffix(".png")?;
    let (size, scale) = match base.split_once('@') {
        Some((size, factor)) => (size, factor.strip_suffix('x')?.parse::<u32>().ok()?),
        None => (base, 1),
    };
    let (width, height) = size.split_once('x')?;
    Some((width.parse().ok()?, height.parse().ok()?, scale))
}

#[cfg(all(target_os = "macos", debug_assertions))]
fn apply_macos_application_icon(app: &tauri::AppHandle) {
    use objc2::AnyThread;
    use objc2_app_kit::{NSApplication, NSBitmapImageRep, NSDeviceRGBColorSpace, NSImage};
    use objc2::MainThreadMarker;

    let icon = load_largest_configured_icon(app).or_else(|| app.default_window_icon().cloned());
    let Some(icon) = icon else {
        return;
    };
    let (width, height) = (icon.width() as isize, icon.height() as isize);
    let rgba = icon.rgba();

    let representation = unsafe {
        Some(NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            width,
            height,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            width * 4,
            32,
        ))
    }
    .flatten();
    let Some(representation) = representation else {
        return;
    };
    let bitmap = representation.bitmapData();
    if bitmap.is_null() {
        return;
    }
    unsafe { std::ptr::copy_nonoverlapping(rgba.as_ptr(), bitmap, rgba.len()) };

    let image = {
        let image = NSImage::initWithSize(
            NSImage::alloc(),
            objc2_foundation::NSSize::new(width as f64, height as f64),
        );
        image.addRepresentation(&representation);
        image
    };
    let main_thread = MainThreadMarker::new().expect("setup runs on the main thread");
    unsafe {
        NSApplication::sharedApplication(main_thread).setApplicationIconImage(Some(&image));
    }
}

#[cfg(target_os = "macos")]
fn identify_macos_app_identifier_from_path(path: &std::path::Path) -> Result<String, String> {
    let app_path = path
        .ancestors()
        .find(|ancestor| {
            ancestor
                .extension()
                .is_some_and(|extension| extension == "app")
        })
        .ok_or_else(|| "Select an installed .app bundle or a file inside it.".to_owned())?;
    let info = app_path.join("Contents/Info.plist");
    read_macos_plist_value(
        info.to_str()
            .ok_or_else(|| "The selected app path is not valid.".to_owned())?,
        "CFBundleIdentifier",
    )
    .ok_or_else(|| "The selected app does not contain a bundle identifier.".to_owned())
}

#[cfg(target_os = "windows")]
fn identify_windows_app_identifier_from_path(path: &std::path::Path) -> Result<String, String> {
    let selected_path = normalized_windows_path(path.to_string_lossy().as_ref());
    let roots = [
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    ];
    let mut identifiers = Vec::new();
    for root in roots {
        let output = Command::new("reg")
            .args(["query", root, "/s"])
            .creation_flags(0x08000000)
            .output()
            .map_err(|error| error.to_string())?;
        let mut key = String::new();
        let mut install_location = String::new();
        let mut display_icon = String::new();
        let mut matches_path = false;
        let mut collect_entry = |key: &str, matches_path: bool| {
            if matches_path {
                if let Some(identifier) = key.rsplit('\\').next() {
                    identifiers.push(identifier.to_owned());
                }
            }
        };
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("HKEY_") {
                collect_entry(&key, matches_path);
                key = trimmed.to_owned();
                install_location.clear();
                display_icon.clear();
                matches_path = false;
                continue;
            }
            let fields: Vec<&str> = trimmed.split_whitespace().collect();
            if fields.len() < 3 || !fields[1].starts_with("REG_") {
                continue;
            }
            let value = fields[2..].join(" ");
            match fields[0] {
                "InstallLocation" => {
                    install_location = value;
                    let candidate = normalized_windows_path(&install_location);
                    matches_path |= !candidate.is_empty()
                        && (selected_path == candidate
                            || selected_path.starts_with(&format!("{candidate}\\")));
                }
                "DisplayIcon" => {
                    display_icon = value;
                    let candidate = normalized_windows_path(&display_icon);
                    matches_path |= selected_path == candidate;
                }
                _ => {}
            }
        }
        collect_entry(&key, matches_path);
        drop(collect_entry);
    }
    unique_identifier(identifiers)
        .ok_or_else(|| "The selected executable did not match a unique installed app entry.".into())
}

#[cfg(target_os = "windows")]
fn normalized_windows_path(path: &str) -> String {
    let path = path.trim().trim_matches('"');
    let path = path
        .rsplit_once(',')
        .filter(|(_, suffix)| suffix.trim().parse::<u32>().is_ok())
        .map_or(path, |(path, _)| path);
    path.trim()
        .trim_matches('"')
        .replace('/', "\\")
        .to_lowercase()
}

#[cfg(target_os = "linux")]
const PROTECTED_LINUX_PACKAGES: &[&str] = &[
    "apt",
    "bash",
    "coreutils",
    "dnf",
    "dpkg",
    "flatpak",
    "glibc",
    "libc6",
    "pacman",
    "polkit",
    "polkitd",
    "rpm",
    "sudo",
    "systemd",
];

#[cfg(target_os = "linux")]
fn is_protected_linux_package(name: &str) -> bool {
    let name = name
        .split(':')
        .next()
        .unwrap_or(name)
        .trim()
        .to_ascii_lowercase();
    PROTECTED_LINUX_PACKAGES.contains(&name.as_str())
}

#[cfg(target_os = "linux")]
fn identify_linux_app_identifier_from_path(path: &std::path::Path) -> Result<String, String> {
    if host::is_flatpak() {
        return Err(
            "Identifying an app from a file is not available inside Flatpak. Enter or identify the repository name instead."
                .into(),
        );
    }
    let path = path
        .canonicalize()
        .map_err(|error| format!("Could not resolve the selected app file: {error}"))?;
    let path = path
        .to_str()
        .ok_or_else(|| "The selected app path is not valid.".to_owned())?;

    let mut identifiers = Vec::new();
    match Command::new("dpkg-query")
        .args(["--search", "--", path])
        .output()
    {
        Ok(output) if output.status.success() => {
            identifiers.extend(
                String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .filter_map(|line| line.split_once(": ").map(|(package, _)| package))
                    .map(|package| package.split(':').next().unwrap_or(package).to_owned()),
            );
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.to_string()),
    }

    match Command::new("rpm")
        .args(["-qf", "--qf", "%{NAME}\n", "--", path])
        .output()
    {
        Ok(output) if output.status.success() => {
            identifiers.extend(
                String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .map(str::to_owned),
            );
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.to_string()),
    }

    identifiers.retain(|identifier| !is_protected_linux_package(identifier));
    unique_identifier(identifiers)
        .ok_or_else(|| "The selected file is not owned by a unique installed package.".into())
}

#[cfg(target_os = "macos")]
fn macos_app_directories() -> Vec<PathBuf> {
    let mut directories = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Applications/Utilities"),
        PathBuf::from("/opt"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        directories.push(PathBuf::from(home).join("Applications"));
    }
    directories
}

#[cfg(target_os = "macos")]
fn resolve_macos_app_path(path: &Path) -> Option<PathBuf> {
    let path = fs::canonicalize(path).ok()?;
    (path.extension().is_some_and(|extension| extension == "app") && path.is_dir()).then_some(path)
}

#[cfg(target_os = "macos")]
fn identify_macos_app_identifier(
    _app_name: &str,
    normalized_name: &str,
) -> Result<Option<String>, String> {
    let mut identifiers = Vec::new();
    for directory in macos_app_directories() {
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let Some(path) = resolve_macos_app_path(&entry.path()) else {
                continue;
            };
            let info = path
                .join("Contents/Info.plist")
                .to_string_lossy()
                .into_owned();
            let names = [
                path.file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                read_macos_plist_value(&info, "CFBundleDisplayName").unwrap_or_default(),
                read_macos_plist_value(&info, "CFBundleName").unwrap_or_default(),
            ];
            if names
                .iter()
                .any(|name| normalized_app_name(name) == normalized_name)
            {
                if let Some(identifier) = read_macos_plist_value(&info, "CFBundleIdentifier") {
                    identifiers.push(identifier);
                }
            }
        }
    }

    if let Ok(packages) = Command::new("pkgutil").arg("--pkgs").output() {
        for identifier in String::from_utf8_lossy(&packages.stdout).lines() {
            if normalized_app_name(identifier).ends_with(normalized_name) {
                identifiers.push(identifier.to_owned());
            }
        }
    }
    Ok(unique_identifier(identifiers))
}

#[cfg(target_os = "macos")]
fn read_macos_plist_value(info: &str, key: &str) -> Option<String> {
    let argv = vec![
        "defaults".to_owned(),
        "read".to_owned(),
        info.to_owned(),
        key.to_owned(),
    ];
    let output = crate::package_managers::run_command(&argv, Some(Duration::from_secs(1))).ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!value.is_empty()).then_some(value)
}

#[cfg(windows)]
const WINDOWS_UNINSTALL_ROOTS: &[&str] = &[
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
];

#[cfg(any(windows, test))]
struct WindowsUninstallEntry {
    key: String,
    display_name: Option<String>,
    display_version: Option<String>,
}

#[cfg(any(windows, test))]
fn parse_windows_uninstall_entries(output: &str) -> Vec<WindowsUninstallEntry> {
    let mut entries = Vec::new();
    let mut current: Option<WindowsUninstallEntry> = None;
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("HKEY_") {
            if let Some(entry) = current.take() {
                entries.push(entry);
            }
            current = Some(WindowsUninstallEntry {
                key: trimmed.to_owned(),
                display_name: None,
                display_version: None,
            });
            continue;
        }
        let Some(entry) = current.as_mut() else {
            continue;
        };
        let fields: Vec<&str> = trimmed.split_whitespace().collect();
        if fields.len() < 3 || !fields[1].starts_with("REG_") {
            continue;
        }
        let value = fields[2..].join(" ");
        if fields[0].eq_ignore_ascii_case("DisplayName") {
            entry.display_name = Some(value);
        } else if fields[0].eq_ignore_ascii_case("DisplayVersion") {
            entry.display_version = Some(value);
        }
    }
    if let Some(entry) = current {
        entries.push(entry);
    }
    entries
}

#[cfg(any(windows, test))]
fn windows_entry_matches(entry: &WindowsUninstallEntry, identifier: &str) -> bool {
    let key_name = entry.key.rsplit('\\').next().unwrap_or(&entry.key);
    let normalized_identifier = normalized_app_name(identifier);
    key_name.eq_ignore_ascii_case(identifier)
        || normalized_app_name(key_name) == normalized_identifier
        || entry
            .display_name
            .as_deref()
            .is_some_and(|name| normalized_app_name(name) == normalized_identifier)
}

#[cfg(target_os = "windows")]
fn identify_windows_app_identifier(app_name: &str) -> Result<Option<String>, String> {
    let mut identifiers = Vec::new();
    for &root in WINDOWS_UNINSTALL_ROOTS {
        let argv = vec![
            "reg".to_owned(),
            "query".to_owned(),
            root.to_owned(),
            "/s".to_owned(),
        ];
        let output = match crate::package_managers::run_command(&argv, Some(Duration::from_secs(2)))
        {
            Ok(output) => output,
            Err(_) => continue,
        };
        if !output.status.success() {
            continue;
        }
        for entry in parse_windows_uninstall_entries(&String::from_utf8_lossy(&output.stdout)) {
            if windows_entry_matches(&entry, app_name) {
                if let Some(identifier) = entry.key.rsplit('\\').next() {
                    identifiers.push(identifier.to_owned());
                }
            }
        }
    }
    Ok(unique_identifier(identifiers))
}

#[cfg(target_os = "linux")]
async fn identify_linux_app_identifier_packagekit(
    app_name: &str,
) -> Result<Option<String>, String> {
    let names = crate::packagekit::installed_package_names().await?;
    let identifiers: Vec<String> = names
        .into_iter()
        .filter(|name| !is_protected_linux_package(name) && normalized_app_name(name) == app_name)
        .collect();
    Ok(unique_identifier(identifiers))
}

#[cfg(target_os = "linux")]
fn identify_linux_app_identifier(app_name: &str) -> Result<Option<String>, String> {
    let mut package_manager_found = false;
    let mut identifiers = Vec::new();

    let dpkg = Command::new("dpkg-query")
        .args([
            "--show",
            "--showformat=${binary:Package}\t${db:Status-Status}\n",
        ])
        .output();
    match dpkg {
        Ok(output) => {
            package_manager_found = true;
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                let Some((package, status)) = line.split_once('\t') else {
                    continue;
                };
                let package_name = package.split(':').next().unwrap_or(package);
                if status == "installed"
                    && !is_protected_linux_package(package_name)
                    && normalized_app_name(package_name) == app_name
                {
                    identifiers.push(package_name.to_owned());
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.to_string()),
    }

    let rpm = Command::new("rpm")
        .args(["-qa", "--qf", "%{NAME}\n"])
        .output();
    match rpm {
        Ok(output) => {
            package_manager_found = true;
            for package in String::from_utf8_lossy(&output.stdout).lines() {
                if !is_protected_linux_package(package) && normalized_app_name(package) == app_name
                {
                    identifiers.push(package.to_owned());
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.to_string()),
    }

    if package_manager_found {
        Ok(unique_identifier(identifiers))
    } else {
        Err("No supported package manager is available for app identification.".into())
    }
}

#[tauri::command]
async fn get_installed_app_version(identifier: String) -> Result<Option<String>, String> {
    Ok(get_installed_app_version_details(identifier)
        .await?
        .map(|detection| detection.version))
}

fn parse_executable_version_from_line(line: &str) -> Option<String> {
    line.split_whitespace().find_map(|token| {
        let token = token.trim_matches(|character: char| {
            !character.is_ascii_alphanumeric() && !matches!(character, '.' | '-' | '+' | '_')
        });
        let numeric = token
            .strip_prefix('v')
            .or_else(|| token.strip_prefix('V'))
            .unwrap_or(token);
        let first = numeric.split(['.', '-', '+']).next().unwrap_or("");
        (!first.is_empty() && first.chars().all(|character| character.is_ascii_digit()))
            .then(|| token.to_owned())
    })
}

fn parse_executable_version(output: &str) -> Option<String> {
    output
        .lines()
        .find_map(|line| {
            if line.to_ascii_lowercase().contains("version") {
                parse_executable_version_from_line(line)
            } else {
                None
            }
        })
        .or_else(|| output.lines().find_map(parse_executable_version_from_line))
}

fn parse_executable_help_version(output: &str) -> Option<String> {
    output.lines().find_map(|line| {
        if line.to_ascii_lowercase().contains("version") {
            parse_executable_version_from_line(line)
        } else {
            None
        }
    })
}

fn installed_executable_version(path: &str) -> Result<Option<InstalledVersionDetection>, String> {
    validate_executable_path_identifier(path)?;
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    for arguments in [
        &["--version"][..],
        &["-v"][..],
        &["--help"][..],
        &["version"][..],
    ] {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        let mut argv = vec![path.to_owned()];
        argv.extend(arguments.iter().map(|argument| (*argument).to_owned()));
        let output = match crate::package_managers::run_command(&argv, Some(remaining)) {
            Ok(output) => output,
            Err(_) => continue,
        };
        if !output.status.success() {
            continue;
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let version = if arguments.first() == Some(&"--help") {
            parse_executable_help_version(&stdout)
                .or_else(|| parse_executable_help_version(&stderr))
        } else {
            parse_executable_version(&stdout).or_else(|| parse_executable_version(&stderr))
        };
        if let Some(version) = version {
            return Ok(Some(InstalledVersionDetection::new(
                version,
                "executable",
                "medium",
            )));
        }
    }
    Ok(None)
}

fn file_cache_fingerprint(path: &Path) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    Some(format!(
        "{}:{}:{}",
        canonical.display(),
        metadata.len(),
        modified
    ))
}

#[cfg(target_os = "macos")]
fn installed_macos_cache_fingerprint(identifier: &str) -> Option<String> {
    for directory in macos_app_directories() {
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let Some(path) = resolve_macos_app_path(&entry.path()) else {
                continue;
            };
            let info = path.join("Contents/Info.plist");
            if read_macos_plist_value(&info.to_string_lossy(), "CFBundleIdentifier").as_deref()
                == Some(identifier)
            {
                return file_cache_fingerprint(&info);
            }
        }
    }
    None
}

#[tauri::command]
async fn get_installed_app_cache_fingerprint(
    identifier: String,
) -> Result<Option<String>, String> {
    validate_identifier(&identifier)?;
    if let Some(fingerprint) = portable::cache_fingerprint(&identifier) {
        return Ok(Some(fingerprint));
    }
    if is_executable_path_identifier(&identifier) {
        return Ok(file_cache_fingerprint(Path::new(identifier.trim())));
    }

    #[cfg(target_os = "macos")]
    {
        return Ok(installed_macos_cache_fingerprint(&identifier));
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = identifier;
    }
    #[allow(unreachable_code)]
    Ok(None)
}

#[tauri::command]
async fn get_installed_app_version_details(
    identifier: String,
) -> Result<Option<InstalledVersionDetection>, String> {
    validate_identifier(&identifier)?;
    if let Some(version) = portable::installed_version(&identifier) {
        return Ok(
            version.map(|version| InstalledVersionDetection::new(version, "portable", "high"))
        );
    }
    if is_executable_path_identifier(&identifier) {
        return installed_executable_version(&identifier);
    }

    #[cfg(target_os = "macos")]
    {
        return installed_macos_version(&identifier);
    }
    #[cfg(target_os = "windows")]
    {
        return Ok(installed_windows_version(&identifier)?
            .map(|version| InstalledVersionDetection::new(version, "windows-registry", "high")));
    }
    #[cfg(target_os = "linux")]
    {
        if is_protected_linux_package(&identifier) {
            return Ok(None);
        }
        if host::is_flatpak() {
            return crate::packagekit::installed_package_version(&identifier)
                .await
                .map(|version| {
                    version.map(|version| {
                        InstalledVersionDetection::new(version, "packagekit", "high")
                    })
                });
        }
        return installed_linux_version(&identifier);
    }
    #[allow(unreachable_code)]
    Err("Installed app detection is not supported on this operating system.".into())
}

#[tauri::command]
fn get_installed_package_format(identifier: String) -> Result<Option<String>, String> {
    validate_identifier(&identifier)?;
    if is_executable_path_identifier(&identifier) {
        return Ok(None);
    }

    #[cfg(target_os = "linux")]
    {
        return installed_linux_package_format(&identifier);
    }
    #[allow(unreachable_code)]
    {
        let _ = identifier;
        Ok(None)
    }
}

#[cfg(target_os = "linux")]
fn installed_linux_package_format(identifier: &str) -> Result<Option<String>, String> {
    if host::is_flatpak() {
        return Ok(linux_package_format().map(|format| format.trim_start_matches('.').to_owned()));
    }
    match Command::new("dpkg-query")
        .args([
            "--show",
            "--showformat=${db:Status-Status}",
            "--",
            identifier,
        ])
        .output()
    {
        Ok(output) => {
            if output.status.success()
                && String::from_utf8_lossy(&output.stdout).trim() == "installed"
            {
                return Ok(Some("deb".to_owned()));
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.to_string()),
    }
    match Command::new("rpm").args(["-q", "--", identifier]).output() {
        Ok(output) => {
            if output.status.success() {
                return Ok(Some("rpm".to_owned()));
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.to_string()),
    }
    Ok(None)
}

pub(crate) fn validate_identifier(identifier: &str) -> Result<(), String> {
    let identifier = identifier.trim();
    if identifier.is_empty() {
        return Err("The app/package identifier contains unsupported characters.".into());
    }
    if is_executable_path_identifier(identifier) {
        return validate_executable_path_identifier(identifier);
    }
    if !identifier
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || " .-_{}+~:@".contains(character))
    {
        return Err("The app/package identifier contains unsupported characters.".into());
    }
    Ok(())
}

pub(crate) fn is_executable_path_identifier(identifier: &str) -> bool {
    let identifier = identifier.trim();
    identifier.starts_with('/')
        || (identifier.len() >= 3
            && identifier.as_bytes()[0].is_ascii_alphabetic()
            && identifier.as_bytes()[1] == b':'
            && matches!(identifier.as_bytes()[2], b'\\' | b'/'))
}

fn validate_executable_path_identifier(path: &str) -> Result<(), String> {
    let rejects_shell_input = |character: char| {
        character.is_control()
            || matches!(character, ';' | '|' | '&' | '$' | '>' | '<' | '`' | '"' | '\'')
            || (character == '\\' && !cfg!(target_os = "windows"))
    };
    if path.chars().any(rejects_shell_input)
        || path.split(['/', '\\']).any(|segment| segment == "..")
    {
        return Err("The executable path contains unsupported characters.".into());
    }
    Ok(())
}

#[tauri::command]
async fn uninstall_app(identifier: String) -> Result<(), String> {
    validate_identifier(&identifier)?;
    if is_executable_path_identifier(&identifier) {
        return Err(
            "Updainium cannot uninstall apps by executable path; remove them with your package manager instead.".into(),
        );
    }

    #[cfg(target_os = "macos")]
    {
        return uninstall_macos_app(&identifier);
    }
    #[cfg(target_os = "windows")]
    {
        return uninstall_windows_app(&identifier);
    }
    #[cfg(target_os = "linux")]
    {
        if host::is_flatpak() {
            return uninstall_linux_app_packagekit(&identifier).await;
        }
        return uninstall_linux_app(&identifier);
    }
    #[allow(unreachable_code)]
    Err("Uninstalling apps is not supported on this operating system.".into())
}

#[cfg(target_os = "linux")]
async fn uninstall_linux_app_packagekit(identifier: &str) -> Result<(), String> {
    if is_protected_linux_package(identifier) {
        return Err(
            "This system package is protected and cannot be uninstalled by Updainium.".into(),
        );
    }
    let outcome =
        crate::packagekit::packagekit_remove_packages(vec![identifier.to_owned()]).await?;
    if outcome.success {
        Ok(())
    } else {
        Err(outcome
            .error
            .unwrap_or_else(|| "The package manager could not remove the package.".to_owned()))
    }
}

#[cfg(target_os = "macos")]
fn uninstall_macos_app(identifier: &str) -> Result<(), String> {
    let query = format!("kMDItemCFBundleIdentifier == '{identifier}'");
    let mut app_directories = vec!["/Applications".to_owned()];
    if let Some(home) = std::env::var_os("HOME") {
        app_directories.push(
            std::path::PathBuf::from(home)
                .join("Applications")
                .to_string_lossy()
                .into_owned(),
        );
    }
    let mut app_path: Option<String> = None;
    for directory in app_directories {
        let matches = Command::new("mdfind")
            .args(["-onlyin", &directory, &query])
            .output()
            .map_err(|error| error.to_string())?;
        for path in String::from_utf8_lossy(&matches.stdout).lines() {
            if path.ends_with(".app") && std::path::Path::new(path).is_dir() {
                app_path = Some(path.to_owned());
                break;
            }
        }
        if app_path.is_some() {
            break;
        }
    }
    let app_path = app_path.ok_or_else(|| {
        "No installed app bundle matched this identifier, so it could not be uninstalled."
            .to_owned()
    })?;

    let script = format!("tell application \"Finder\" to delete POSIX file \"{app_path}\"");
    let output = Command::new("osascript")
        .args(["-e", &script])
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "Could not move the app to the Trash: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

#[cfg(target_os = "windows")]
fn uninstall_windows_app(identifier: &str) -> Result<(), String> {
    let roots = [
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    ];
    for root in roots {
        let key = format!(r"{root}\{identifier}");
        let value = Command::new("reg")
            .args(["query", &key, "/v", "UninstallString"])
            .creation_flags(0x08000000)
            .output()
            .map_err(|error| error.to_string())?;
        if !value.status.success() {
            continue;
        }
        let uninstall_string = String::from_utf8_lossy(&value.stdout)
            .lines()
            .find(|line| line.contains("UninstallString"))
            .and_then(|line| line.splitn(2, "REG_SZ").nth(1))
            .unwrap_or("")
            .trim()
            .to_owned();
        if uninstall_string.is_empty() {
            continue;
        }
        let status = Command::new("cmd")
            .args(["/C", &uninstall_string])
            .creation_flags(0x08000000)
            .status()
            .map_err(|error| error.to_string())?;
        if status.success() {
            return Ok(());
        }
        return Err(format!(
            "The app's uninstaller exited with status {status}."
        ));
    }
    Err("No installed app matched this identifier in the Windows uninstall registry.".into())
}

#[cfg(target_os = "linux")]
fn uninstall_linux_app(identifier: &str) -> Result<(), String> {
    if is_protected_linux_package(identifier) {
        return Err(
            "This system package is protected and cannot be uninstalled by Updainium.".into(),
        );
    }
    if host::is_flatpak() {
        return Err("Package manager commands are not available inside Flatpak.".into());
    }
    let dpkg = Command::new("dpkg-query")
        .args([
            "--show",
            "--showformat=${db:Status-Status}",
            "--",
            identifier,
        ])
        .output();
    if let Ok(output) = dpkg {
        if output.status.success() && String::from_utf8_lossy(&output.stdout).trim() == "installed"
        {
            let status = Command::new("pkexec")
                .args(["apt-get", "remove", "-y", "--", identifier])
                .status()
                .map_err(|error| error.to_string())?;
            if status.success() {
                return Ok(());
            }
            return Err(format!("The package manager exited with status {status}."));
        }
    }
    let rpm = Command::new("rpm").args(["-q", "--", identifier]).output();
    if let Ok(output) = rpm {
        if output.status.success() {
            let status = Command::new("pkexec")
                .args(["rpm", "-e", "--", identifier])
                .status()
                .map_err(|error| error.to_string())?;
            if status.success() {
                return Ok(());
            }
            return Err(format!("The package manager exited with status {status}."));
        }
    }
    Err("No installed package matched this identifier, so it could not be uninstalled.".into())
}

#[cfg(target_os = "macos")]
fn installed_macos_version(identifier: &str) -> Result<Option<InstalledVersionDetection>, String> {
    for directory in macos_app_directories() {
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let Some(path) = resolve_macos_app_path(&entry.path()) else {
                continue;
            };
            let info = path
                .join("Contents/Info.plist")
                .to_string_lossy()
                .into_owned();
            if read_macos_plist_value(&info, "CFBundleIdentifier").as_deref() != Some(identifier) {
                continue;
            }
            for key in ["CFBundleShortVersionString", "CFBundleVersion"] {
                if let Some(version) = read_macos_plist_value(&info, key) {
                    return Ok(Some(InstalledVersionDetection::new(
                        version,
                        "macos-app-bundle",
                        "high",
                    )));
                }
            }
        }
    }

    let argv = vec![
        "pkgutil".to_owned(),
        "--pkg-info".to_owned(),
        identifier.to_owned(),
    ];
    let package = match crate::package_managers::run_command(&argv, Some(Duration::from_secs(2))) {
        Ok(output) => output,
        Err(_) => return Ok(None),
    };
    if package.status.success() {
        let version = String::from_utf8_lossy(&package.stdout)
            .lines()
            .find_map(|line| line.strip_prefix("version:"))
            .unwrap_or("")
            .trim()
            .to_owned();
        return Ok(Some(version)
            .filter(|version| !version.is_empty())
            .map(|version| InstalledVersionDetection::new(version, "macos-package", "high")));
    }
    Ok(None)
}

#[cfg(target_os = "windows")]
fn installed_windows_version(identifier: &str) -> Result<Option<String>, String> {
    for &root in WINDOWS_UNINSTALL_ROOTS {
        let argv = vec![
            "reg".to_owned(),
            "query".to_owned(),
            root.to_owned(),
            "/s".to_owned(),
        ];
        let output = match crate::package_managers::run_command(&argv, Some(Duration::from_secs(2)))
        {
            Ok(output) => output,
            Err(_) => continue,
        };
        if !output.status.success() {
            continue;
        }
        for entry in parse_windows_uninstall_entries(&String::from_utf8_lossy(&output.stdout)) {
            if !windows_entry_matches(&entry, identifier) {
                continue;
            }
            if let Some(version) = entry
                .display_version
                .filter(|version| !version.trim().is_empty())
            {
                return Ok(Some(version.trim().to_owned()));
            }
        }
    }
    Ok(None)
}

#[cfg(target_os = "linux")]
fn installed_linux_version(
    identifier: &str,
) -> Result<Option<InstalledVersionDetection>, String> {
    if host::is_flatpak() {
        return Ok(None);
    }
    let mut package_manager_found = false;
    let dpkg = crate::package_managers::run_command(
        &[
            "dpkg-query".to_owned(),
            "--show".to_owned(),
            "--showformat=${Version}".to_owned(),
            "--".to_owned(),
            identifier.to_owned(),
        ],
        Some(Duration::from_secs(2)),
    );
    match dpkg {
        Ok(output) => {
            package_manager_found = true;
            if output.status.success() {
                let version = String::from_utf8_lossy(&output.stdout).trim().to_owned();
                let version = version
                    .rsplit_once(':')
                    .map_or(version.as_str(), |(_, v)| v);
                let version = version
                    .rsplit_once('-')
                    .map_or(version, |(v, _)| v)
                    .to_owned();
                return Ok(Some(InstalledVersionDetection::new(
                    version, "dpkg", "high",
                )));
            }
        }
        Err(_) => {}
    }
    let rpm = crate::package_managers::run_command(
        &[
            "rpm".to_owned(),
            "-q".to_owned(),
            "--qf".to_owned(),
            "%{VERSION}".to_owned(),
            "--".to_owned(),
            identifier.to_owned(),
        ],
        Some(Duration::from_secs(2)),
    );
    match rpm {
        Ok(output) => {
            package_manager_found = true;
            if output.status.success() {
                return Ok(Some(InstalledVersionDetection::new(
                    String::from_utf8_lossy(&output.stdout).trim().to_owned(),
                    "rpm",
                    "high",
                )));
            }
        }
        Err(_) => {}
    }
    if crate::package_managers::valid_package_name(identifier) {
        let pacman = crate::package_managers::run_command(
            &[
                "pacman".to_owned(),
                "-Q".to_owned(),
                identifier.to_owned(),
            ],
            Some(Duration::from_secs(2)),
        );
        match pacman {
            Ok(output) => {
                package_manager_found = true;
                if output.status.success() {
                    if let Some(version) = crate::package_managers::second_field_of_line(
                        &String::from_utf8_lossy(&output.stdout),
                        identifier,
                    ) {
                        return Ok(Some(InstalledVersionDetection::new(
                            version, "pacman", "high",
                        )));
                    }
                }
            }
            Err(_) => {}
        }
        let apk = crate::package_managers::run_command(
            &[
                "apk".to_owned(),
                "info".to_owned(),
                "-v".to_owned(),
                identifier.to_owned(),
            ],
            Some(Duration::from_secs(2)),
        );
        match apk {
            Ok(output) => {
                package_manager_found = true;
                if output.status.success() {
                    if let Some(version) = crate::package_managers::version_after_name(
                        &String::from_utf8_lossy(&output.stdout),
                        identifier,
                    ) {
                        return Ok(Some(InstalledVersionDetection::new(
                            version, "apk", "high",
                        )));
                    }
                }
            }
            Err(_) => {}
        }
    }
    if package_manager_found {
        Ok(None)
    } else {
        Err("No supported package manager is available for app detection.".into())
    }
}

pub(crate) fn sanitize_download_file_name(file_name: &str) -> Result<String, String> {
    let safe_name: String = file_name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect();
    if safe_name.is_empty() || safe_name.starts_with('.') {
        return Err("The installer file name is not valid.".into());
    }
    Ok(safe_name)
}

fn normalize_expected_sha256(expected_sha256: Option<String>) -> Result<Option<String>, String> {
    expected_sha256
        .map(|digest| {
            let normalized = digest.strip_prefix("sha256:").unwrap_or(&digest);
            if normalized.len() == 64 && normalized.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                Ok(normalized.to_ascii_lowercase())
            } else {
                Err("The published SHA-256 checksum is invalid.".to_owned())
            }
        })
        .transpose()
}

fn cache_directory(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let directory = app
        .path()
        .app_cache_dir()
        .map_err(|error| error.to_string())?;
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    cache_permissions::tighten_private_directory(&directory)?;
    Ok(directory)
}

#[tauri::command]
async fn download_release_asset(
    app: tauri::AppHandle,
    url: String,
    file_name: String,
    expected_sha256: Option<String>,
    download_id: String,
    source_id: Option<String>,
    previous_path: Option<String>,
) -> Result<DownloadedAsset, String> {
    let parsed_url = parse_https_url(&url, "The download must come from an HTTPS source.")?;
    let expected_sha256 = normalize_expected_sha256(expected_sha256)?;

    let safe_name = sanitize_download_file_name(&file_name)?;

    let client = https_client()?;
    let mut response = client
        .get(parsed_url)
        .header(reqwest::header::USER_AGENT, "Updainium")
        .send()
        .await
        .map_err(|error| error.to_string())?
        .error_for_status()
        .map_err(|error| error.to_string())?;

    let directory = cache_directory(&app)?;
    let destination = directory.join(&safe_name);
    let temporary = destination.with_extension("download");
    let mut file = fs::File::create(&temporary).map_err(|error| error.to_string())?;
    let mut hasher = Sha256::new();
    let total = response.content_length();
    let mut received: u64 = 0;
    let mut last_emit = std::time::Instant::now();
    emit_download_progress(&app, &download_id, "downloading", received, total);
    while let Some(chunk) = response.chunk().await.map_err(|error| error.to_string())? {
        hasher.update(&chunk);
        file.write_all(&chunk).map_err(|error| error.to_string())?;
        received += chunk.len() as u64;
        if last_emit.elapsed() >= std::time::Duration::from_millis(100) {
            emit_download_progress(&app, &download_id, "downloading", received, total);
            last_emit = std::time::Instant::now();
        }
    }
    emit_download_progress(&app, &download_id, "downloading", received, total);
    file.sync_all().map_err(|error| error.to_string())?;
    emit_download_progress(&app, &download_id, "verifying", received, total);
    let sha256 = format!("{:x}", hasher.finalize());
    if let Some(expected_sha256) = expected_sha256.as_deref() {
        if sha256 != expected_sha256 {
            let _ = fs::remove_file(&temporary);
            return Err(format!(
                "The downloaded file failed SHA-256 verification. Expected {expected_sha256}, got {sha256}."
            ));
        }
    }
    if destination.exists() {
        fs::remove_file(&destination).map_err(|error| error.to_string())?;
    }
    fs::rename(&temporary, &destination).map_err(|error| error.to_string())?;

    #[cfg(unix)]
    if has_appimage_extension(&destination) {
        ensure_executable(&destination)?;
    }

    if let Some(previous_path) = previous_path.as_deref() {
        cleanup_previous_installer_path(&directory, previous_path, &safe_name);
    }
    if let Some(source_id) = source_id.as_deref() {
        cleanup_previous_installers_for_source(&directory, &safe_name, source_id);
    }

    let path = destination
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| "The local installer path is not valid.".to_owned())?;
    Ok(DownloadedAsset {
        path,
        sha256,
        verified: expected_sha256.is_some(),
        size_bytes: fs::metadata(&destination).map_err(|e| e.to_string())?.len(),
    })
}

fn backoff_delay(attempt: u32) -> Duration {
    let delay_ms = (2u64.pow(attempt.min(6)) * 500).min(30_000);
    Duration::from_millis(delay_ms)
}

fn meta_path_for(directory: &std::path::Path, safe_name: &str) -> std::path::PathBuf {
    directory.join(format!("{safe_name}.meta"))
}

fn load_download_meta(directory: &std::path::Path, safe_name: &str) -> Option<DownloadMeta> {
    let path = meta_path_for(directory, safe_name);
    let content = fs::read_to_string(&path).ok()?;
    serde_json::from_str(&content).ok()
}

fn save_download_meta(
    directory: &std::path::Path,
    safe_name: &str,
    meta: &DownloadMeta,
) -> Result<(), String> {
    let path = meta_path_for(directory, safe_name);
    let content = serde_json::to_string(meta).map_err(|error| error.to_string())?;
    fs::write(&path, content).map_err(|error| error.to_string())?;
    Ok(())
}

#[tauri::command]
async fn cancel_download(app: tauri::AppHandle, download_id: String) -> Result<(), String> {
    let state = app.state::<DownloadsState>();
    let downloads = state.downloads.lock().await;
    if let Some(control) = downloads.get(&download_id) {
        control.cancelled.store(true, Ordering::SeqCst);
        control.paused.store(false, Ordering::SeqCst);
    }
    Ok(())
}

#[tauri::command]
async fn pause_download(app: tauri::AppHandle, download_id: String) -> Result<(), String> {
    let state = app.state::<DownloadsState>();
    let downloads = state.downloads.lock().await;
    if let Some(control) = downloads.get(&download_id) {
        control.paused.store(true, Ordering::SeqCst);
    }
    Ok(())
}

#[tauri::command]
async fn resume_download(app: tauri::AppHandle, download_id: String) -> Result<(), String> {
    let state = app.state::<DownloadsState>();
    let downloads = state.downloads.lock().await;
    if let Some(control) = downloads.get(&download_id) {
        control.paused.store(false, Ordering::SeqCst);
    }
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn download_release_asset_resilient(
    app: tauri::AppHandle,
    url: String,
    file_name: String,
    expected_sha256: Option<String>,
    download_id: String,
    max_retries: Option<u32>,
    source_id: Option<String>,
    previous_path: Option<String>,
) -> Result<DownloadedAsset, String> {
    let max_retries = max_retries.unwrap_or(5);
    let parsed_url = parse_https_url(&url, "The download must come from an HTTPS source.")?;
    let expected_sha256 = normalize_expected_sha256(expected_sha256)?;
    let safe_name = sanitize_download_file_name(&file_name)?;

    let state = app.state::<DownloadsState>();

    let control = {
        let mut downloads = state.downloads.lock().await;
        let new_control = DownloadControl {
            cancelled: Arc::new(AtomicBool::new(false)),
            paused: Arc::new(AtomicBool::new(false)),
        };
        downloads.insert(download_id.clone(), new_control.clone());
        new_control
    };

    let directory = cache_directory(&app)?;

    let destination = directory.join(&safe_name);
    let temporary = destination.with_extension("download");

    let mut received: u64 = 0;
    let mut etag: Option<String> = None;
    let mut last_modified: Option<String> = None;

    if let Some(meta) = load_download_meta(&directory, &safe_name) {
        if meta.received > 0 && temporary.exists() {
            received = fs::metadata(&temporary)
                .map_err(|error| error.to_string())?
                .len();
            if received != meta.received {
                received = received.min(meta.received);
            }
        }
        etag = meta.etag;
        last_modified = meta.last_modified;
    } else if temporary.exists() {
        received = fs::metadata(&temporary)
            .map_err(|error| error.to_string())?
            .len();
    }

    let mut attempt = 0;

    loop {
        if control.cancelled.load(Ordering::SeqCst) {
            cleanup_partial(&directory, &safe_name);
            return Err("Download cancelled".into());
        }

        while control.paused.load(Ordering::SeqCst) {
            if control.cancelled.load(Ordering::SeqCst) {
                cleanup_partial(&directory, &safe_name);
                return Err("Download cancelled".into());
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }

        attempt += 1;

        let client = https_client()?;
        let mut request = client
            .get(parsed_url.clone())
            .header(reqwest::header::USER_AGENT, "Updainium");

        if received > 0 {
            request = request.header(reqwest::header::RANGE, format!("bytes={}-", received));
            if let Some(etag_val) = &etag {
                request = request.header(reqwest::header::IF_RANGE, etag_val);
            } else if let Some(lm) = &last_modified {
                request = request.header(reqwest::header::IF_RANGE, lm);
            }
        }

        let mut response = match request.send().await {
            Ok(resp) => resp,
            Err(error) => {
                if attempt >= max_retries {
                    return Err(format!(
                        "Download failed after {max_retries} attempts: {error}"
                    ));
                }
                let delay = backoff_delay(attempt);
                emit_download_progress(&app, &download_id, "downloading", received, None);
                tokio::time::sleep(delay).await;
                continue;
            }
        };

        let status = response.status();
        let total = response.content_length();

        let is_resumable = matches!(
            status,
            reqwest::StatusCode::PARTIAL_CONTENT | reqwest::StatusCode::OK
        );

        if !is_resumable {
            match status {
                reqwest::StatusCode::RANGE_NOT_SATISFIABLE => {
                    received = 0;
                    let _ = fs::File::create(&temporary).map_err(|error| error.to_string())?;
                    etag = None;
                    last_modified = None;
                    let _ = fs::remove_file(&meta_path_for(&directory, &safe_name));
                    continue;
                }
                _ => {
                    if attempt >= max_retries {
                        return Err(format!(
                            "Download failed with status {status} after {max_retries} attempts"
                        ));
                    }
                    let delay = backoff_delay(attempt);
                    emit_download_progress(&app, &download_id, "downloading", received, total);
                    tokio::time::sleep(delay).await;
                    continue;
                }
            }
        }

        let response_etag = response
            .headers()
            .get(reqwest::header::ETAG)
            .and_then(|v| v.to_str().ok().map(|s| s.to_owned()));
        let response_last_modified = response
            .headers()
            .get(reqwest::header::LAST_MODIFIED)
            .and_then(|v| v.to_str().ok().map(|s| s.to_owned()));

        let mut file: fs::File = if status == reqwest::StatusCode::PARTIAL_CONTENT {
            fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(&temporary)
                .map_err(|error| error.to_string())?
        } else {
            received = 0;
            fs::File::create(&temporary).map_err(|error| error.to_string())?
        };

        let start_received = received;

        let mut hasher = Sha256::new();
        let mut chunk_received: u64 = 0;
        let mut last_emit = std::time::Instant::now();
        emit_download_progress(&app, &download_id, "downloading", start_received, total);

        let mut download_cancelled = false;
        while let Some(chunk) = response.chunk().await.map_err(|error| error.to_string())? {
            if control.cancelled.load(Ordering::SeqCst) {
                download_cancelled = true;
                break;
            }
            while control.paused.load(Ordering::SeqCst) {
                if control.cancelled.load(Ordering::SeqCst) {
                    download_cancelled = true;
                    break;
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            if control.cancelled.load(Ordering::SeqCst) {
                download_cancelled = true;
                break;
            }
            hasher.update(&chunk);
            file.write_all(&chunk).map_err(|error| error.to_string())?;
            chunk_received += chunk.len() as u64;
            if last_emit.elapsed() >= Duration::from_millis(100) {
                emit_download_progress(
                    &app,
                    &download_id,
                    "downloading",
                    start_received + chunk_received,
                    total,
                );
                last_emit = std::time::Instant::now();
            }
        }

        file.sync_all().map_err(|error| error.to_string())?;

        if download_cancelled {
            cleanup_partial(&directory, &safe_name);
            return Err("Download cancelled".into());
        }

        let final_received = start_received + chunk_received;

        let mut file_hasher = Sha256::new();
        let mut hash_file = fs::File::open(&temporary).map_err(|error| error.to_string())?;
        let mut buffer = [0u8; 8192];
        loop {
            let read = hash_file
                .read(&mut buffer)
                .map_err(|error| error.to_string())?;
            if read == 0 {
                break;
            }
            file_hasher.update(&buffer[..read]);
        }
        let sha256 = format!("{:x}", file_hasher.finalize());

        let meta = DownloadMeta {
            etag: response_etag.clone(),
            last_modified: response_last_modified.clone(),
            received: final_received,
            source_id: source_id.clone(),
        };
        save_download_meta(&directory, &safe_name, &meta)?;

        emit_download_progress(&app, &download_id, "verifying", final_received, total);

        if let Some(expected_sha256) = expected_sha256.as_deref() {
            if sha256 != expected_sha256 {
                cleanup_partial(&directory, &safe_name);
                return Err(format!(
                    "The downloaded file failed SHA-256 verification. Expected {expected_sha256}, got {sha256}."
                ));
            }
        }

        if destination.exists() {
            fs::remove_file(&destination).map_err(|error| error.to_string())?;
        }
        fs::rename(&temporary, &destination).map_err(|error| error.to_string())?;

        #[cfg(unix)]
        if has_appimage_extension(&destination) {
            ensure_executable(&destination)?;
        }

        if let Some(previous_path) = previous_path.as_deref() {
            cleanup_previous_installer_path(&directory, previous_path, &safe_name);
        }
        if let Some(source_id) = source_id.as_deref() {
            cleanup_previous_installers_for_source(&directory, &safe_name, source_id);
        }

        let path = destination
            .to_str()
            .map(str::to_owned)
            .ok_or_else(|| "The local installer path is not valid.".to_owned())?;
        return Ok(DownloadedAsset {
            path,
            sha256,
            verified: expected_sha256.is_some(),
            size_bytes: fs::metadata(&destination).map_err(|e| e.to_string())?.len(),
        });
    }
}

fn cleanup_partial(directory: &std::path::Path, safe_name: &str) {
    let _ = fs::remove_file(directory.join(safe_name).with_extension("download"));
    let _ = fs::remove_file(meta_path_for(directory, safe_name));
}

fn is_installer_sidecar(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("meta") | Some("download") | Some("tmp")
    )
}

fn is_cached_installer(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    if name.starts_with('.') {
        return false;
    }
    !is_installer_sidecar(path)
}

fn file_size(path: &Path) -> u64 {
    fs::metadata(path)
        .map(|metadata| metadata.len())
        .unwrap_or(0)
}

struct RemovedInstaller {
    installer: bool,
    bytes: u64,
}

fn remove_cached_installer(directory: &Path, file_name: &str) -> RemovedInstaller {
    let installer_path = directory.join(file_name);
    let installer_size = file_size(&installer_path);
    let installer = fs::remove_file(&installer_path).is_ok();
    let mut bytes = if installer { installer_size } else { 0 };

    for sidecar in [
        directory.join(file_name).with_extension("download"),
        meta_path_for(directory, file_name),
    ] {
        let size = file_size(&sidecar);
        if fs::remove_file(&sidecar).is_ok() {
            bytes += size;
        }
    }

    RemovedInstaller { installer, bytes }
}

fn cleanup_previous_installer_path(
    directory: &Path,
    previous_path: &str,
    current_name: &str,
) -> u64 {
    let previous = Path::new(previous_path);
    let Some(file_name) = previous.file_name().and_then(|name| name.to_str()) else {
        return 0;
    };
    if file_name == current_name {
        return 0;
    }
    let Some(parent) = previous.parent() else {
        return 0;
    };
    let parent_is_cache = match (fs::canonicalize(parent), fs::canonicalize(directory)) {
        (Ok(parent), Ok(directory)) => parent == directory,
        _ => false,
    };
    if !parent_is_cache {
        return 0;
    }
    remove_cached_installer(directory, file_name).bytes
}

fn cleanup_previous_installers_for_source(
    directory: &Path,
    current_name: &str,
    source_id: &str,
) -> u64 {
    if source_id.is_empty() {
        return 0;
    }
    let Ok(entries) = fs::read_dir(directory) else {
        return 0;
    };
    let mut freed_bytes = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(file_name) = name.strip_suffix(".meta") else {
            continue;
        };
        if file_name == current_name {
            continue;
        }
        let Some(meta) = fs::read_to_string(entry.path())
            .ok()
            .and_then(|content| serde_json::from_str::<DownloadMeta>(&content).ok())
        else {
            continue;
        };
        if meta.source_id.as_deref() != Some(source_id) {
            continue;
        }
        freed_bytes += remove_cached_installer(directory, file_name).bytes;
    }
    freed_bytes
}

#[tauri::command]
async fn open_installer_cache_folder(app: tauri::AppHandle) -> Result<(), String> {
    let directory = app
        .path()
        .app_cache_dir()
        .map_err(|error| error.to_string())?;
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    #[cfg(target_os = "linux")]
    if host::is_flatpak() {
        return host::open_directory(&directory).await;
    }
    #[cfg(target_os = "linux")]
    if running_as_appimage() {
        return open_with_host_environment(&directory.to_string_lossy());
    }
    tauri_plugin_opener::open_path(&directory, None::<&str>).map_err(|error| error.to_string())
}

#[tauri::command]
fn get_installer_cache_info(app: tauri::AppHandle) -> Result<InstallerCacheInfo, String> {
    let directory = app
        .path()
        .app_cache_dir()
        .map_err(|error| error.to_string())?;

    let mut installers = Vec::new();
    let mut total_size = 0;
    if directory.is_dir() {
        for entry in fs::read_dir(&directory).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();
            if !is_cached_installer(&path) {
                continue;
            }
            let Some(file_name) = path
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_owned)
            else {
                continue;
            };
            let size = entry.metadata().map(|metadata| metadata.len()).unwrap_or(0);
            let source_id =
                load_download_meta(&directory, &file_name).and_then(|meta| meta.source_id);
            total_size += size;
            installers.push(CachedInstaller {
                file_name,
                path: path.to_string_lossy().to_string(),
                size,
                source_id,
            });
        }
    }

    installers.sort_by(|left, right| {
        right
            .size
            .cmp(&left.size)
            .then_with(|| left.file_name.cmp(&right.file_name))
    });

    Ok(InstallerCacheInfo {
        directory: directory.to_string_lossy().to_string(),
        installers,
        total_size,
    })
}

#[tauri::command]
fn clear_installer_cache(app: tauri::AppHandle) -> Result<InstallerCacheCleanup, String> {
    let directory = app
        .path()
        .app_cache_dir()
        .map_err(|error| error.to_string())?;
    if !directory.is_dir() {
        return Ok(InstallerCacheCleanup {
            removed_count: 0,
            freed_bytes: 0,
        });
    }

    let mut installer_names = Vec::new();
    for entry in fs::read_dir(&directory).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if is_cached_installer(&path) {
            if let Some(file_name) = path.file_name().and_then(|name| name.to_str()) {
                installer_names.push(file_name.to_owned());
            }
        }
    }

    let mut removed_count = 0;
    let mut freed_bytes = 0;
    for file_name in installer_names {
        let removed = remove_cached_installer(&directory, &file_name);
        if removed.installer {
            removed_count += 1;
        }
        freed_bytes += removed.bytes;
    }

    for entry in fs::read_dir(&directory).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if path.is_file() && is_installer_sidecar(&path) {
            let size = file_size(&path);
            if fs::remove_file(&path).is_ok() {
                freed_bytes += size;
            }
        }
    }

    Ok(InstallerCacheCleanup {
        removed_count,
        freed_bytes,
    })
}

#[tauri::command]
fn hash_file(path: String) -> Result<String, String> {
    let mut file = fs::File::open(&path).map_err(|error| error.to_string())?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 8192];
    loop {
        let read = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculates_sha256() {
        let mut hasher = Sha256::new();
        hasher.update(b"abc");
        assert_eq!(
            format!("{:x}", hasher.finalize()),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn parses_executable_versions() {
        assert_eq!(
            parse_executable_version("app 1.8.1\n"),
            Some("1.8.1".to_owned())
        );
        assert_eq!(
            parse_executable_version("app v2.0.0-beta\n"),
            Some("v2.0.0-beta".to_owned())
        );
        assert_eq!(parse_executable_version("no version"), None);
    }

    #[test]
    fn parses_executable_help_versions() {
        assert_eq!(
            parse_executable_help_version("Usage: app\nVersion 2.1.0\nBuild 999\n"),
            Some("2.1.0".to_owned())
        );
        assert_eq!(parse_executable_help_version("Build 999\n"), None);
        assert_eq!(
            parse_executable_version("Build 999\nVersion 2.1.0\n"),
            Some("2.1.0".to_owned())
        );
    }

    #[test]
    fn parses_windows_entries_and_matches_names() {
        let output = r#"HKEY_LOCAL_MACHINE\Software\Microsoft\Windows\CurrentVersion\Uninstall\App
    DisplayName    REG_SZ    My App
    DISPLAYVERSION    REG_SZ    1.8.1

HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Uninstall\Other
    DisplayName    REG_SZ    Other App
    DisplayVersion    REG_SZ    2.0.0
"#;
        let entries = parse_windows_uninstall_entries(output);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].display_version.as_deref(), Some("1.8.1"));
        assert!(windows_entry_matches(&entries[0], "my app"));
        assert!(windows_entry_matches(&entries[0], "app"));
        assert!(!windows_entry_matches(&entries[0], "other"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_directories_include_opt() {
        assert!(macos_app_directories().contains(&PathBuf::from("/opt")));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn resolves_macos_app_symlinks() {
        use std::os::unix::fs::symlink;

        let root =
            std::env::temp_dir().join(format!("updainium-macos-link-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let bundle = root.join("Real.app");
        fs::create_dir_all(&bundle).unwrap();
        let link = root.join("Link");
        symlink(&bundle, &link).unwrap();
        let resolved = resolve_macos_app_path(&link).unwrap();
        assert_eq!(resolved, fs::canonicalize(&bundle).unwrap());
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn detects_executable_version_with_version_flag() {
        use std::os::unix::fs::PermissionsExt;

        let path = std::env::temp_dir().join(format!(
            "updainium-executable-version-{}",
            std::process::id()
        ));
        fs::write(&path, "#!/bin/sh\necho 'app 1.8.1'\n").unwrap();
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&path, permissions).unwrap();
        let result = installed_executable_version(path.to_str().unwrap());
        let _ = fs::remove_file(&path);
        let detection = result.unwrap().unwrap();
        assert_eq!(detection.version, "1.8.1");
        assert_eq!(detection.source, "executable");
        assert_eq!(detection.confidence, "medium");
    }

    #[cfg(unix)]
    #[test]
    fn detects_executable_version_from_help_stderr() {
        use std::os::unix::fs::PermissionsExt;

        let path =
            std::env::temp_dir().join(format!("updainium-executable-help-{}", std::process::id()));
        fs::write(
            &path,
            "#!/bin/sh\nif [ \"$1\" = \"--help\" ]; then\n  echo 'Version 2.1.0' >&2\n  exit 0\nfi\nexit 1\n",
        )
        .unwrap();
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&path, permissions).unwrap();
        let result = installed_executable_version(path.to_str().unwrap());
        let _ = fs::remove_file(&path);
        let detection = result.unwrap().unwrap();
        assert_eq!(detection.version, "2.1.0");
        assert_eq!(detection.source, "executable");
    }

    #[test]
    fn validate_identifier_accepts_package_names() {
        assert!(validate_identifier("termix").is_ok());
        assert!(validate_identifier("com.livrasand.updainium").is_ok());
        assert!(validate_identifier("").is_err());
        assert!(validate_identifier("a'b\"c").is_err());
        assert!(validate_identifier("foo;bar").is_err());
    }

    #[test]
    fn validate_identifier_accepts_executable_paths() {
        assert!(validate_identifier("/usr/bin/termix").is_ok());
        assert!(validate_identifier("/opt/Termix/termix").is_ok());
        assert!(validate_identifier("  /usr/bin/termix  ").is_ok());
        assert!(is_executable_path_identifier("/usr/bin/termix"));
        assert!(!is_executable_path_identifier("termix"));
    }

    #[test]
    fn validate_identifier_accepts_windows_absolute_paths() {
        assert!(is_executable_path_identifier(r"C:\Users\Alice\Portable Apps"));
        assert!(validate_identifier(r"C:\Users\Alice\..\Windows").is_err());
        #[cfg(target_os = "windows")]
        assert!(validate_identifier(r"C:\Users\Alice\Portable Apps").is_ok());
    }

    #[test]
    fn validate_identifier_rejects_unsafe_executable_paths() {
        assert!(validate_identifier("/usr/bin/termix; rm -rf /").is_err());
        assert!(validate_identifier("/usr/bin/$(whoami)").is_err());
        assert!(validate_identifier("/usr/bin/a`id`b").is_err());
        assert!(validate_identifier("/usr/bin/app|cat").is_err());
        assert!(validate_identifier("/usr/bin/../etc/passwd").is_err());
        assert!(validate_identifier("/usr/bin/app\nrm").is_err());
    }

    #[test]
    fn rejects_non_https_urls() {
        assert!(parse_https_url("http://codeberg.org/api", "rejected").is_err());
        assert!(parse_https_url("not a url", "rejected").is_err());
        assert!(parse_https_url("https://codeberg.org/api", "rejected").is_ok());
    }

    #[test]
    fn normalizes_app_names_for_matching() {
        assert_eq!(normalized_app_name("Signal-Desktop"), "signaldesktop");
        assert_eq!(normalized_app_name("  VS Code  "), "vscode");
    }

    #[test]
    fn returns_only_a_unique_identifier() {
        assert_eq!(
            unique_identifier(vec!["app.id".into(), "app.id".into()]),
            Some("app.id".into())
        );
        assert_eq!(
            unique_identifier(vec!["first".into(), "second".into()]),
            None
        );
    }

    #[test]
    fn sanitizes_download_file_names() {
        assert_eq!(
            sanitize_download_file_name("app 1.2.3.msi").unwrap(),
            "app_1.2.3.msi"
        );
        assert_eq!(
            sanitize_download_file_name("a/b/c.AppImage").unwrap(),
            "a_b_c.AppImage"
        );
        assert!(sanitize_download_file_name("").is_err());
        assert!(sanitize_download_file_name(".hidden").is_err());
    }

    #[test]
    fn normalizes_expected_sha256() {
        assert_eq!(
            normalize_expected_sha256(Some("ABC".repeat(21) + "A"))
                .unwrap()
                .unwrap()
                .len(),
            64
        );
        assert!(
            normalize_expected_sha256(Some(format!("sha256:{}", "ABC".repeat(21) + "A"))).is_ok()
        );
        assert!(normalize_expected_sha256(Some("too-short".to_owned())).is_err());
        assert_eq!(normalize_expected_sha256(None).unwrap(), None);
    }

    #[test]
    fn github_api_token_is_only_sent_to_api_github_com() {
        let github_url =
            reqwest::Url::parse("https://api.github.com/repos/octocat/hello-world/releases/latest")
                .unwrap();
        assert_eq!(token_for_host(&github_url, Some("token")), Some("token"));
        let gitlab_url =
            reqwest::Url::parse("https://gitlab.com/api/v4/projects/a%2Fb/releases").unwrap();
        assert_eq!(token_for_host(&gitlab_url, Some("token")), None);
        let gitea_url =
            reqwest::Url::parse("https://codeberg.org/api/v1/repos/a/b/releases/latest").unwrap();
        assert_eq!(token_for_host(&gitea_url, Some("token")), None);
        assert_eq!(token_for_host(&github_url, None), None);
    }

    fn temporary_cache_directory(label: &str) -> std::path::PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("updainium-{label}-{}-{unique}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        directory
    }

    fn write_download_meta(directory: &Path, file_name: &str, source_id: &str) {
        let meta = DownloadMeta {
            etag: None,
            last_modified: None,
            received: 0,
            source_id: Some(source_id.to_owned()),
        };
        fs::write(
            meta_path_for(directory, file_name),
            serde_json::to_string(&meta).unwrap(),
        )
        .unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn detects_executable_installers_only() {
        use std::os::unix::fs::PermissionsExt;

        let directory = temporary_cache_directory("executable");
        let executable = directory.join("app.AppImage");
        let document = directory.join("app.deb");
        fs::write(&executable, b"appimage").unwrap();
        fs::write(&document, b"deb").unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(&document, fs::Permissions::from_mode(0o644)).unwrap();

        assert!(is_executable(&executable));
        assert!(!is_executable(&document));
        assert!(!is_executable(&directory));
        assert!(!is_executable(&directory.join("missing.AppImage")));

        let legacy = directory.join("legacy.AppImage");
        fs::write(&legacy, b"old").unwrap();
        fs::set_permissions(&legacy, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!is_executable(&legacy));
        ensure_executable(&legacy).unwrap();
        assert!(is_executable(&legacy));

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn recognizes_the_appimage_extension_case_insensitively() {
        assert!(has_appimage_extension(Path::new("app.AppImage")));
        assert!(has_appimage_extension(Path::new("app.appimage")));
        assert!(!has_appimage_extension(Path::new("app.deb")));
        assert!(!has_appimage_extension(Path::new("appimage")));
    }

    #[test]
    fn identifies_installer_files_and_sidecars() {
        let directory = temporary_cache_directory("cache-filter");
        fs::write(directory.join("app.msi"), b"installer").unwrap();
        fs::write(directory.join("app.msi.meta"), b"{}").unwrap();
        fs::write(directory.join("app.download"), b"partial").unwrap();

        assert!(is_cached_installer(&directory.join("app.msi")));
        assert!(!is_cached_installer(&directory.join("app.msi.meta")));
        assert!(!is_cached_installer(&directory.join("app.download")));

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn reads_download_metadata_written_before_source_tracking() {
        let meta: DownloadMeta =
            serde_json::from_str(r#"{"etag":"abc","lastModified":null,"received":42}"#).unwrap();
        assert_eq!(meta.received, 42);
        assert_eq!(meta.source_id, None);
    }

    #[test]
    fn removes_the_previous_installer_of_the_same_source() {
        let directory = temporary_cache_directory("cache-source");
        fs::write(directory.join("app-1.msi"), b"old").unwrap();
        write_download_meta(&directory, "app-1.msi", "source-1");
        fs::write(directory.join("app-2.msi"), b"new").unwrap();
        write_download_meta(&directory, "app-2.msi", "source-1");
        fs::write(directory.join("other.msi"), b"other").unwrap();
        write_download_meta(&directory, "other.msi", "source-2");

        let freed = cleanup_previous_installers_for_source(&directory, "app-2.msi", "source-1");

        assert!(freed >= 3);
        assert!(!directory.join("app-1.msi").exists());
        assert!(!directory.join("app-1.msi.meta").exists());
        assert!(directory.join("app-2.msi").exists());
        assert!(directory.join("other.msi").exists());

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn only_removes_previous_installers_inside_the_cache() {
        let directory = temporary_cache_directory("cache-outside");
        let outside = directory.parent().unwrap().join(format!(
            "{}.msi",
            directory.file_name().unwrap().to_string_lossy()
        ));
        fs::write(&outside, b"keep").unwrap();

        let freed =
            cleanup_previous_installer_path(&directory, outside.to_str().unwrap(), "app.msi");

        assert_eq!(freed, 0);
        assert!(outside.exists());

        let _ = fs::remove_file(&outside);
        let _ = fs::remove_dir_all(&directory);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn protects_system_packages_from_uninstall() {
        assert!(is_protected_linux_package("flatpak"));
        assert!(is_protected_linux_package("libc6:amd64"));
        assert!(is_protected_linux_package("APT"));
        assert!(!is_protected_linux_package("org.mozilla.firefox"));
        assert!(uninstall_linux_app("flatpak").is_err());
    }
}
