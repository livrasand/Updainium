//! Installs or removes the `upd` command-line tool for the current user. The
//! tool is placed in a directory that is already on the user's PATH (or that
//! the user can add without administrator rights): `~/.local/bin` on Unix and
//! `%LOCALAPPDATA%\Microsoft\WindowsApps` on Windows.

use std::path::PathBuf;

fn bundled_binary_name() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "upd.exe"
    }
    #[cfg(not(target_os = "windows"))]
    {
        "upd"
    }
}

/// The `upd` binary shipped next to the application executable by the
/// Tauri `externalBin` bundle entry.
fn bundled_binary_path() -> Result<PathBuf, String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let directory = executable
        .parent()
        .ok_or_else(|| "The application directory could not be found.".to_owned())?;
    let path = directory.join(bundled_binary_name());
    if path.exists() {
        Ok(path)
    } else {
        Err("The upd command-line tool is not bundled with this build.".to_owned())
    }
}

fn install_directory() -> Result<PathBuf, String> {
    #[cfg(target_os = "windows")]
    {
        let local = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| "The local application data directory could not be found.".to_owned())?;
        Ok(local.join("Microsoft").join("WindowsApps"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| "The home directory could not be found.".to_owned())?;
        Ok(home.join(".local").join("bin"))
    }
}

fn target_path() -> Result<PathBuf, String> {
    Ok(install_directory()?.join(bundled_binary_name()))
}

/// Whether the tool is installed and where it lives.
#[tauri::command]
pub fn get_cli_tool_info() -> Result<CliToolInfo, String> {
    if crate::host::is_flatpak() {
        return Ok(CliToolInfo {
            installed: false,
            path: String::new(),
            unavailable: true,
        });
    }
    let path = target_path()?;
    Ok(CliToolInfo {
        installed: path.exists(),
        path: path.to_string_lossy().to_string(),
        unavailable: bundled_binary_path().is_err(),
    })
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliToolInfo {
    pub installed: bool,
    pub path: String,
    /// True when this build does not bundle the CLI (Flatpak, or a build
    /// without the external binary), so the option stays off.
    pub unavailable: bool,
}

#[tauri::command]
pub fn set_cli_tool_installed(enabled: bool) -> Result<(), String> {
    if crate::host::is_flatpak() {
        return Err("The upd command-line tool is managed by the Flatpak installation.".into());
    }
    let target = target_path()?;
    if !enabled {
        if target.is_symlink() || target.is_file() {
            std::fs::remove_file(&target).map_err(|error| error.to_string())?;
        }
        return Ok(());
    }
    let source = bundled_binary_path()?;
    std::fs::create_dir_all(
        target
            .parent()
            .ok_or_else(|| "The installation directory could not be found.".to_owned())?,
    )
    .map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        // Refresh an existing entry so upgrades point at the new build.
        if target.is_symlink() || target.is_file() {
            std::fs::remove_file(&target).map_err(|error| error.to_string())?;
        }
        std::os::unix::fs::symlink(&source, &target).map_err(|error| error.to_string())?;
    }
    #[cfg(windows)]
    {
        std::fs::copy(&source, &target).map_err(|error| error.to_string())?;
    }
    Ok(())
}
