//! Installs or removes the `upd` command-line tool for the current user. The
//! tool is placed in `~/.local/bin` on Unix and
//! `%LOCALAPPDATA%\Microsoft\WindowsApps` on Windows. On Unix, the shell
//! startup file is updated so `~/.local/bin` is on PATH in new terminals.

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

#[cfg(unix)]
fn shell_profile() -> Result<(PathBuf, &'static str), String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| "The home directory could not be found.".to_owned())?;
    let shell = unsafe {
        let passwd = libc::getpwuid(libc::getuid());
        if passwd.is_null() {
            if cfg!(target_os = "macos") {
                "/bin/zsh"
            } else {
                "/bin/bash"
            }
            .to_owned()
        } else {
            std::ffi::CStr::from_ptr((*passwd).pw_shell)
                .to_string_lossy()
                .into_owned()
        }
    };
    if shell.ends_with("/fish") {
        return Ok((
            home.join(".config").join("fish").join("config.fish"),
            "fish_add_path \"$HOME/.local/bin\"",
        ));
    }
    let profile = if cfg!(target_os = "macos") {
        if shell.ends_with("/bash") {
            let bash_profile = home.join(".bash_profile");
            if bash_profile.exists() {
                bash_profile
            } else {
                home.join(".profile")
            }
        } else if shell.ends_with("/zsh") {
            home.join(".zprofile")
        } else {
            home.join(".profile")
        }
    } else if shell.ends_with("/zsh") {
        home.join(".zshrc")
    } else if shell.ends_with("/bash") || shell.ends_with("/sh") {
        home.join(".bashrc")
    } else {
        home.join(".profile")
    };
    Ok((profile, "export PATH=\"$HOME/.local/bin:$PATH\""))
}

#[cfg(unix)]
fn ensure_shell_path() -> Result<(), String> {
    let (profile, line) = shell_profile()?;
    let contents = match std::fs::read_to_string(&profile) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error.to_string()),
    };
    if contents.lines().any(|existing| existing.trim() == line) {
        return Ok(());
    }
    if let Some(parent) = profile.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let prefix = if contents.is_empty() || contents.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    let mut updated = contents;
    updated.push_str(prefix);
    updated.push_str(line);
    updated.push('\n');
    std::fs::write(&profile, updated).map_err(|error| error.to_string())
}

#[cfg(unix)]
fn remove_shell_path() -> Result<(), String> {
    let (profile, line) = shell_profile()?;
    let contents = match std::fs::read_to_string(&profile) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.to_string()),
    };
    let lines: Vec<&str> = contents.lines().collect();
    let filtered: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|existing| existing.trim() != line)
        .collect();
    if filtered.len() == lines.len() {
        return Ok(());
    }
    let trailing_newline = contents.ends_with('\n');
    let mut updated = filtered.join("\n");
    if trailing_newline && !updated.is_empty() {
        updated.push('\n');
    }
    std::fs::write(&profile, updated).map_err(|error| error.to_string())
}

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
        #[cfg(unix)]
        remove_shell_path()?;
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
        if target.is_symlink() || target.is_file() {
            std::fs::remove_file(&target).map_err(|error| error.to_string())?;
        }
        std::os::unix::fs::symlink(&source, &target).map_err(|error| error.to_string())?;
    }
    #[cfg(windows)]
    {
        std::fs::copy(&source, &target).map_err(|error| error.to_string())?;
    }
    #[cfg(unix)]
    ensure_shell_path()?;
    Ok(())
}
