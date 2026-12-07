#[cfg(unix)]
use std::path::Path;

#[cfg(unix)]
pub(crate) fn tighten_private_directory(directory: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(directory)
        .map_err(|error| error.to_string())?
        .permissions()
        .mode();
    if mode & 0o022 != 0 {
        std::fs::set_permissions(directory, std::fs::Permissions::from_mode(mode & 0o755))
            .map_err(|error| error.to_string())?;
    }
    let perms = std::fs::metadata(directory)
        .map_err(|error| error.to_string())?
        .permissions();
    if perms.mode() & 0o022 != 0 {
        return Err("Cache directory is group- or world-writable".into());
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn temporary_directory(label: &str) -> std::path::PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("updainium-{label}-{}-{unique}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    fn assert_mode_after_tightening(initial: u32, expected: u32) {
        let directory = temporary_directory("cache-permissions");
        std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(initial)).unwrap();
        tighten_private_directory(&directory).unwrap();
        let mode = std::fs::metadata(&directory).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, expected, "initial mode {initial:o}");
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn tightens_debian_13_group_writable_directories() {
        assert_mode_after_tightening(0o775, 0o755);
    }

    #[test]
    fn tightens_world_writable_directories() {
        assert_mode_after_tightening(0o777, 0o755);
    }

    #[test]
    fn accepts_private_directories_unchanged() {
        assert_mode_after_tightening(0o700, 0o700);
    }
}
