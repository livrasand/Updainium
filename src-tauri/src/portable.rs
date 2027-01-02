use flate2::read::DeflateDecoder;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
};

const METADATA_FILE: &str = ".updainium-portable.json";
const EOCD_SIGNATURE: &[u8; 4] = b"PK\x05\x06";
const CENTRAL_SIGNATURE: &[u8; 4] = b"PK\x01\x02";
const LOCAL_SIGNATURE: &[u8; 4] = b"PK\x03\x04";
const MAX_ENTRIES: usize = 20_000;
const MAX_TOTAL_UNCOMPRESSED: u64 = 4 * 1024 * 1024 * 1024;
const MAX_ENTRY_UNCOMPRESSED: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableInstallResult {
    pub directory: String,
    pub installed_path: Option<String>,
    pub version: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PortableMetadata {
    version: String,
    source_id: String,
    installed_path: Option<String>,
    files: Vec<PortableFile>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PortableFile {
    path: String,
    size: u64,
}

struct ZipEntry {
    relative: PathBuf,
    method: u16,
    compressed_size: u64,
    uncompressed_size: u64,
    data_offset: u64,
}

fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn read_at(file: &mut File, offset: u64, length: usize) -> Result<Vec<u8>, String> {
    let mut buffer = vec![0u8; length];
    file.seek(SeekFrom::Start(offset))
        .map_err(|error| error.to_string())?;
    file.read_exact(&mut buffer)
        .map_err(|error| error.to_string())?;
    Ok(buffer)
}

fn safe_relative_path(raw: &str) -> Result<PathBuf, String> {
    if raw.is_empty() || raw.contains('\0') || raw.contains(':') {
        return Err("The archive contains an unsafe file path.".into());
    }
    let normalized = raw.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err("The archive contains an absolute file path.".into());
    }
    let path = PathBuf::from(&normalized);
    if path
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
        || normalized.split('/').any(|segment| {
            segment.is_empty() || segment.chars().any(char::is_control)
        })
    {
        return Err("The archive contains an unsafe file path.".into());
    }
    Ok(path)
}

pub(crate) fn clean_path(path: PathBuf) -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path
}

fn validate_install_directory(
    directory: &str,
    forbidden: &[PathBuf],
) -> Result<PathBuf, String> {
    let raw = directory.trim();
    if raw.is_empty() {
        return Err("Choose a folder for portable applications.".into());
    }
    let path = Path::new(raw);
    if !path.is_absolute() {
        return Err("The portable applications folder must be an absolute path.".into());
    }
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir | Component::CurDir))
    {
        return Err("Choose a valid portable applications folder.".into());
    }
    let mut missing = Vec::new();
    let mut cursor = path;
    while !cursor.is_dir() {
        let name = cursor
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty() && !name.chars().any(char::is_control))
            .ok_or_else(|| "Choose a valid portable applications folder.".to_owned())?;
        missing.push(name.to_owned());
        cursor = cursor
            .parent()
            .ok_or_else(|| "The portable applications folder does not exist.".to_owned())?;
    }
    let canonical_base =
        clean_path(fs::canonicalize(cursor).map_err(|error| error.to_string())?);
    let mut canonical = canonical_base;
    for segment in missing.into_iter().rev() {
        canonical.push(segment);
    }
    if canonical.parent().is_none() {
        return Err("Choose a specific folder for portable applications.".into());
    }
    let lower = canonical.to_string_lossy().to_ascii_lowercase();
    for blocked in [
        "/usr",
        "/bin",
        "/sbin",
        "/etc",
        "/lib",
        "/system",
        "c:\\windows",
        "c:\\program files\\windowsapps",
    ] {
        if lower == blocked || lower.starts_with(&format!("{blocked}/")) || lower.starts_with(&format!("{blocked}\\")) {
            return Err("This system folder cannot be used for portable applications.".into());
        }
    }
    let forbidden_roots: Vec<PathBuf> = forbidden
        .iter()
        .map(|root| {
            clean_path(fs::canonicalize(root).unwrap_or_else(|_| root.clone()))
        })
        .collect();
    if forbidden_roots
        .iter()
        .any(|root| canonical.starts_with(root) || root.starts_with(&canonical))
    {
        return Err("Choose a folder outside Updainium's own files.".into());
    }
    Ok(canonical)
}

fn set_executable(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(path)
            .map_err(|error| error.to_string())?
            .permissions();
        permissions.set_mode(permissions.mode() | 0o111);
        fs::set_permissions(path, permissions).map_err(|error| error.to_string())?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn is_executable_asset(path: &Path) -> bool {
    if path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
    {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata = match fs::metadata(path) {
            Ok(metadata) => metadata,
            Err(_) => return false,
        };
        return metadata.is_file() && metadata.permissions().mode() & 0o111 != 0;
    }
    #[cfg(not(unix))]
    false
}

fn find_eocd(file: &mut File, length: u64) -> Result<Vec<u8>, String> {
    if length < 22 {
        return Err("The ZIP archive is invalid or unsupported.".into());
    }
    let tail_length = length.min(65_557);
    let tail = read_at(file, length - tail_length, tail_length as usize)?;
    for index in (0..=tail.len() - 22).rev() {
        if &tail[index..index + 4] == EOCD_SIGNATURE {
            return Ok(tail[index..].to_vec());
        }
    }
    Err("The ZIP archive is invalid or unsupported.".into())
}

fn read_zip_entries(file: &mut File, length: u64) -> Result<Vec<ZipEntry>, String> {
    let eocd = find_eocd(file, length)?;
    let disk = u16_at(&eocd, 4);
    let central_disk = u16_at(&eocd, 6);
    let entries = u16_at(&eocd, 10);
    let central_size = u32_at(&eocd, 12) as u64;
    let central_offset = u32_at(&eocd, 16) as u64;
    if disk != 0
        || central_disk != 0
        || entries == u16::MAX
        || central_size == u32::MAX as u64
        || central_offset == u32::MAX as u64
        || central_offset
            .checked_add(central_size)
            .is_none_or(|end| end > length)
        || entries as usize > MAX_ENTRIES
    {
        return Err("The ZIP archive is invalid, encrypted, or too large.".into());
    }

    let central = read_at(file, central_offset, central_size as usize)?;
    let mut cursor = 0usize;
    let mut result = Vec::new();
    let mut total_uncompressed = 0u64;

    for _ in 0..entries {
        if cursor + 46 > central.len() || &central[cursor..cursor + 4] != CENTRAL_SIGNATURE {
            return Err("The ZIP archive is invalid or unsupported.".into());
        }
        let header = &central[cursor..cursor + 46];
        let flags = u16_at(header, 8);
        let method = u16_at(header, 10);
        let compressed_size = u32_at(header, 20) as u64;
        let uncompressed_size = u32_at(header, 24) as u64;
        let name_length = u16_at(header, 28) as usize;
        let extra_length = u16_at(header, 30) as usize;
        let comment_length = u16_at(header, 32) as usize;
        let external_attributes = u32_at(header, 38);
        let local_offset = u32_at(header, 42) as u64;
        let name_start = cursor + 46;
        let name_end = name_start
            .checked_add(name_length)
            .ok_or_else(|| "The ZIP archive is invalid.".to_owned())?;
        if name_end + extra_length + comment_length > central.len() {
            return Err("The ZIP archive is invalid or unsupported.".into());
        }
        cursor = name_end + extra_length + comment_length;

        if flags & 0x0001 != 0 {
            return Err("Encrypted ZIP archives are not supported.".into());
        }
        if compressed_size == u32::MAX as u64
            || uncompressed_size == u32::MAX as u64
            || local_offset == u32::MAX as u64
        {
            return Err("ZIP64 archives are not supported.".into());
        }
        let unix_mode = external_attributes >> 16;
        if (unix_mode & 0o170000) == 0o120000 {
            return Err("ZIP archives containing symbolic links are not supported.".into());
        }

        let name = String::from_utf8_lossy(&central[name_start..name_end]);
        if name.ends_with('/') || name.ends_with('\\') {
            continue;
        }
        let relative = safe_relative_path(&name)?;
        if method != 0 && method != 8 {
            return Err("This ZIP archive uses an unsupported compression method.".into());
        }
        total_uncompressed = total_uncompressed
            .checked_add(uncompressed_size)
            .ok_or_else(|| "The ZIP archive is too large.".to_owned())?;
        if total_uncompressed > MAX_TOTAL_UNCOMPRESSED
            || uncompressed_size > MAX_ENTRY_UNCOMPRESSED
        {
            return Err("The ZIP archive is too large.".into());
        }
        if local_offset + 30 > length {
            return Err("The ZIP archive is invalid or unsupported.".into());
        }
        let local = read_at(file, local_offset, 30)?;
        if &local[0..4] != LOCAL_SIGNATURE {
            return Err("The ZIP archive is invalid or unsupported.".into());
        }
        let local_name_length = u16_at(&local, 26) as u64;
        let local_extra_length = u16_at(&local, 28) as u64;
        let data_offset = local_offset + 30 + local_name_length + local_extra_length;
        if data_offset.checked_add(compressed_size).is_none_or(|end| end > length) {
            return Err("The ZIP archive is invalid or unsupported.".into());
        }
        result.push(ZipEntry {
            relative,
            method,
            compressed_size,
            uncompressed_size,
            data_offset,
        });
    }
    Ok(result)
}

fn extract_entry(file: &mut File, entry: &ZipEntry, destination: &Path) -> Result<(), String> {
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let compressed = read_at(file, entry.data_offset, entry.compressed_size as usize)?;
    let mut output = File::create(destination).map_err(|error| error.to_string())?;
    let mut writer = io::BufWriter::new(&mut output);
    let written = if entry.method == 0 {
        if compressed.len() as u64 != entry.uncompressed_size {
            return Err("The ZIP archive is invalid or unsupported.".into());
        }
        io::copy(&mut &compressed[..], &mut writer).map_err(|error| error.to_string())?
    } else {
        let decoder = DeflateDecoder::new(&compressed[..]);
        io::copy(&mut decoder.take(entry.uncompressed_size), &mut writer)
            .map_err(|error| error.to_string())?
    };
    if written != entry.uncompressed_size {
        return Err("The ZIP archive is invalid or unsupported.".into());
    }
    writer.flush().map_err(|error| error.to_string())?;
    drop(writer);
    drop(output);
    set_executable(destination)?;
    Ok(())
}

fn candidate_executable(root: &Path, hint: &str) -> Option<String> {
    fn walk(
        dir: &Path,
        root: &Path,
        hint: &str,
        depth: usize,
        best: &mut Option<(i32, usize, String)>,
    ) {
        if depth > 6 {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                walk(&path, root, hint, depth + 1, best);
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            let stem = path.file_stem().and_then(|value| value.to_str()).unwrap_or("");
            let hint_lower = hint.to_ascii_lowercase();
            let stem_lower = stem.to_ascii_lowercase();
            if stem_lower.starts_with("unins") || stem_lower.starts_with("uninstall") {
                continue;
            }
            let mut score = 0;
            if path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
            {
                score += 6;
            }
            if !hint_lower.is_empty()
                && (stem_lower.starts_with(&hint_lower)
                    || (stem_lower.len() >= 3 && hint_lower.contains(&stem_lower)))
            {
                score += 5;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Ok(metadata) = entry.metadata() {
                    if metadata.permissions().mode() & 0o111 != 0 && path.extension().is_none() {
                        score += 4;
                    }
                }
            }
            if score == 0 {
                continue;
            }
            let Some(relative) = path
                .strip_prefix(root)
                .ok()
                .map(|path| path.to_string_lossy().replace('\\', "/"))
            else {
                continue;
            };
            let candidate = (score, depth, relative);
            let replace = match best.as_ref() {
                Some(current) => candidate.0 > current.0
                    || (candidate.0 == current.0 && candidate.1 < current.1)
                    || (candidate.0 == current.0
                        && candidate.1 == current.1
                        && candidate.2 < current.2),
                None => true,
            };
            if replace {
                *best = Some(candidate);
            }
        }
    }
    let mut best = None;
    walk(root, root, hint, 0, &mut best);
    best.map(|(_, _, relative)| relative)
}

fn read_metadata(directory: &Path) -> Result<PortableMetadata, String> {
    let text = fs::read_to_string(directory.join(METADATA_FILE))
        .map_err(|_| "This folder is not managed by Updainium.".to_owned())?;
    serde_json::from_str(&text)
        .map_err(|_| "The portable app information is damaged.".to_owned())
}

fn prune_empty_dirs(root: &Path, dir: &Path) {
    if dir == root {
        return;
    }
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                prune_empty_dirs(root, &entry.path());
            }
        }
    }
    let _ = fs::remove_dir(dir);
}

pub(crate) fn installed_version(identifier: &str) -> Option<Option<String>> {
    let path = Path::new(identifier.trim());
    if !path.is_absolute() {
        return None;
    }
    let mut current = Some(path);
    for _ in 0..6 {
        let Some(directory) = current else {
            break;
        };
        let metadata = directory.join(METADATA_FILE);
        if metadata.is_file() {
            return Some(
                fs::read_to_string(&metadata)
                    .ok()
                    .and_then(|text| serde_json::from_str::<PortableMetadata>(&text).ok())
                    .map(|metadata| metadata.version),
            );
        }
        current = directory.parent();
    }
    None
}

pub(crate) fn cache_fingerprint(identifier: &str) -> Option<String> {
    let path = Path::new(identifier.trim());
    if !path.is_absolute() {
        return None;
    }
    let mut current = Some(path);
    for _ in 0..6 {
        let Some(directory) = current else {
            break;
        };
        let metadata_path = directory.join(METADATA_FILE);
        if metadata_path.is_file() {
            let metadata = fs::metadata(&metadata_path).ok()?;
            let modified = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| duration.as_nanos())
                .unwrap_or_default();
            return Some(format!(
                "{}:{}:{}",
                metadata_path.display(),
                metadata.len(),
                modified
            ));
        }
        current = directory.parent();
    }
    None
}

pub(crate) fn uninstall_directory(directory: &str) -> Result<(), String> {
    let path = Path::new(directory.trim());
    if !path.is_absolute() || !path.is_dir() {
        return Err("The portable applications folder does not exist.".into());
    }
    let root = fs::canonicalize(path).map_err(|error| error.to_string())?;
    let metadata = read_metadata(&root)?;
    for file in &metadata.files {
        let relative = safe_relative_path(&file.path)?;
        let target = root.join(&relative);
        if !target.starts_with(&root) {
            continue;
        }
        if let Ok(info) = fs::metadata(&target) {
            if info.is_file() && info.len() == file.size {
                let _ = fs::remove_file(&target);
            }
        }
    }
    let _ = fs::remove_file(root.join(METADATA_FILE));
    if let Ok(entries) = fs::read_dir(&root) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                prune_empty_dirs(&root, &entry.path());
            }
        }
    }
    let _ = fs::remove_dir(&root);
    Ok(())
}

pub(crate) fn install_from_cache(
    cache: &Path,
    path: &str,
    directory: &str,
    source_id: &str,
    version: &str,
    asset_name: &str,
    app_name: &str,
    forbidden: &[PathBuf],
) -> Result<PortableInstallResult, String> {
    let cache = clean_path(fs::canonicalize(cache).map_err(|error| error.to_string())?);
    let source = clean_path(fs::canonicalize(path).map_err(|error| error.to_string())?);
    if !source.starts_with(cache) {
        return Err("The downloaded file is not in the Updainium cache.".into());
    }
    let destination = validate_install_directory(directory, forbidden)?;
    let safe_id = crate::sanitize_download_file_name(source_id)?;
    let is_zip = source
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"));
    let (files, installed_relative) = if is_zip {
        let staging = destination
            .parent()
            .unwrap_or(&destination)
            .join(format!(".updainium-portable-{safe_id}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&staging);
        fs::create_dir_all(&staging).map_err(|error| error.to_string())?;
        let extracted = (|| -> Result<(Vec<PortableFile>, Option<String>), String> {
            let mut archive = File::open(&source).map_err(|error| error.to_string())?;
            let length = archive
                .metadata()
                .map_err(|error| error.to_string())?
                .len();
            let entries = read_zip_entries(&mut archive, length)?;
            let mut files = Vec::new();
            for entry in entries {
                let target = staging.join(&entry.relative);
                extract_entry(&mut archive, &entry, &target)?;
                files.push(PortableFile {
                    path: entry.relative.to_string_lossy().replace('\\', "/"),
                    size: entry.uncompressed_size,
                });
            }
            let hint = if app_name.trim().is_empty() { asset_name } else { app_name };
            let executable = candidate_executable(&staging, hint);
            Ok((files, executable))
        })();
        match extracted {
            Ok((files, executable)) => {
                fs::create_dir_all(&destination).map_err(|error| error.to_string())?;
                for file in &files {
                    let relative = safe_relative_path(&file.path)?;
                    let staged_file = staging.join(&relative);
                    let target = destination.join(&relative);
                    if let Some(parent) = target.parent() {
                        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
                    }
                    fs::copy(&staged_file, &target).map_err(|error| error.to_string())?;
                }
                let _ = fs::remove_dir_all(&staging);
                (files, executable)
            }
            Err(error) => {
                let _ = fs::remove_dir_all(&staging);
                return Err(error);
            }
        }
    } else {
        if !is_executable_asset(&source) {
            return Err(
                "Only ZIP archives and standalone executables are supported for portable apps."
                    .into(),
            );
        }
        let name = crate::sanitize_download_file_name(
            source
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("portable-app"),
        )?;
        fs::create_dir_all(&destination).map_err(|error| error.to_string())?;
        let target = destination.join(&name);
        fs::copy(&source, &target).map_err(|error| error.to_string())?;
        set_executable(&target)?;
        let size = fs::metadata(&target)
            .map_err(|error| error.to_string())?
            .len();
        (
            vec![PortableFile {
                path: name.clone(),
                size,
            }],
            Some(name),
        )
    };

    let installed_path = installed_relative
        .as_ref()
        .map(|relative| destination.join(relative).to_string_lossy().into_owned());
    let metadata = PortableMetadata {
        version: version.to_owned(),
        source_id: source_id.to_owned(),
        installed_path: installed_relative,
        files,
    };
    let encoded = serde_json::to_vec(&metadata).map_err(|error| error.to_string())?;
    fs::write(destination.join(METADATA_FILE), encoded).map_err(|error| error.to_string())?;
    Ok(PortableInstallResult {
        directory: destination.to_string_lossy().into_owned(),
        installed_path,
        version: version.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::DeflateEncoder};

    fn temp_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "updainium-{prefix}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn zip_bytes(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let mut local = Vec::new();
        let mut central = Vec::new();
        for (name, content, deflated) in entries {
            let offset = local.len() as u32;
            let data = if *deflated {
                let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
                encoder.write_all(content).unwrap();
                encoder.finish().unwrap()
            } else {
                content.to_vec()
            };
            let method = if *deflated { 8u16 } else { 0u16 };
            let mut header = vec![0u8; 30];
            header[0..4].copy_from_slice(LOCAL_SIGNATURE);
            header[4..6].copy_from_slice(&20u16.to_le_bytes());
            header[8..10].copy_from_slice(&method.to_le_bytes());
            header[18..22].copy_from_slice(&(data.len() as u32).to_le_bytes());
            header[22..26].copy_from_slice(&(content.len() as u32).to_le_bytes());
            header[26..28].copy_from_slice(&(name.len() as u16).to_le_bytes());
            header.extend_from_slice(name.as_bytes());
            header.extend_from_slice(&data);
            local.extend_from_slice(&header);

            let mut entry = vec![0u8; 46];
            entry[0..4].copy_from_slice(CENTRAL_SIGNATURE);
            entry[4..6].copy_from_slice(&20u16.to_le_bytes());
            entry[6..8].copy_from_slice(&20u16.to_le_bytes());
            entry[10..12].copy_from_slice(&method.to_le_bytes());
            entry[20..24].copy_from_slice(&(data.len() as u32).to_le_bytes());
            entry[24..28].copy_from_slice(&(content.len() as u32).to_le_bytes());
            entry[28..30].copy_from_slice(&(name.len() as u16).to_le_bytes());
            entry[42..46].copy_from_slice(&offset.to_le_bytes());
            entry.extend_from_slice(name.as_bytes());
            central.extend_from_slice(&entry);
        }
        let central_offset = local.len() as u32;
        let mut eocd = Vec::new();
        eocd.extend_from_slice(EOCD_SIGNATURE);
        eocd.extend_from_slice(&0u16.to_le_bytes());
        eocd.extend_from_slice(&0u16.to_le_bytes());
        eocd.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        eocd.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        eocd.extend_from_slice(&(central.len() as u32).to_le_bytes());
        eocd.extend_from_slice(&central_offset.to_le_bytes());
        eocd.extend_from_slice(&0u16.to_le_bytes());
        local.extend_from_slice(&central);
        local.extend_from_slice(&eocd);
        local
    }

    #[test]
    fn rejects_unsafe_zip_paths() {
        for path in ["../evil.exe", "/etc/passwd", "C:/evil.exe", "a/../../b", "a\\..\\b"] {
            assert!(safe_relative_path(path).is_err(), "{path}");
        }
        assert_eq!(safe_relative_path("bin/app.exe").unwrap(), PathBuf::from("bin/app.exe"));
    }

    #[test]
    fn cache_fingerprint_changes_with_portable_metadata() {
        let root = temp_dir("portable-cache");
        let metadata = root.join(METADATA_FILE);
        fs::write(&metadata, b"{}").unwrap();
        let first = cache_fingerprint(root.to_str().unwrap()).unwrap();
        fs::write(&metadata, b"{ \"version\": \"1.0.0\" }").unwrap();
        let second = cache_fingerprint(root.to_str().unwrap()).unwrap();
        assert_ne!(first, second);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn installs_zip_and_preserves_user_data_on_update_then_uninstalls_managed_files() {
        let root = temp_dir("portable");
        let cache = root.join("cache");
        fs::create_dir_all(&cache).unwrap();
        let destination = root.join("app");
        fs::create_dir_all(&destination).unwrap();
        let zip_path = cache.join("app.zip");
        fs::write(
            &zip_path,
            zip_bytes(&[
                ("bin/app.exe", b"version-1", true),
                ("data/default.json", b"{}", false),
            ]),
        )
        .unwrap();

        let first = install_from_cache(
            &cache,
            zip_path.to_str().unwrap(),
            destination.to_str().unwrap(),
            "source-1",
            "1.0.0",
            "app-win.zip",
            "app",
            &[],
        )
        .unwrap();
        assert_eq!(first.version, "1.0.0");
        assert_eq!(
            first.installed_path,
            Some(PathBuf::from(&first.directory).join("bin/app.exe").to_string_lossy().into_owned())
        );
        assert_eq!(installed_version(&first.directory), Some(Some("1.0.0".into())));

        fs::write(destination.join("data/user-settings.json"), b"keep-me").unwrap();

        fs::write(
            &zip_path,
            zip_bytes(&[("bin/app.exe", b"version-2", true)]),
        )
        .unwrap();
        let second = install_from_cache(
            &cache,
            zip_path.to_str().unwrap(),
            destination.to_str().unwrap(),
            "source-1",
            "2.0.0",
            "app-win.zip",
            "app",
            &[],
        )
        .unwrap();
        assert_eq!(second.version, "2.0.0");
        assert_eq!(fs::read(destination.join("bin/app.exe")).unwrap(), b"version-2");
        assert_eq!(fs::read(destination.join("data/user-settings.json")).unwrap(), b"keep-me");

        uninstall_directory(&second.directory).unwrap();
        assert!(!destination.join("bin/app.exe").exists());
        assert!(!destination.join(METADATA_FILE).exists());
        assert_eq!(fs::read(destination.join("data/user-settings.json")).unwrap(), b"keep-me");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_traversal_zip_archives() {
        let root = temp_dir("portable-slip");
        let cache = root.join("cache");
        let destination = root.join("app");
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir_all(&destination).unwrap();
        let zip_path = cache.join("evil.zip");
        fs::write(&zip_path, zip_bytes(&[("../escape.exe", b"bad", false)])).unwrap();
        assert!(install_from_cache(
            &cache,
            zip_path.to_str().unwrap(),
            destination.to_str().unwrap(),
            "source-1",
            "1.0.0",
            "evil.zip",
            "app",
            &[],
        )
        .is_err());
        assert!(!root.join("escape.exe").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn creates_missing_subfolder_and_rejects_forbidden_roots() {
        let root = temp_dir("portable-sub");
        let cache = root.join("cache");
        fs::create_dir_all(&cache).unwrap();
        let zip_path = cache.join("tool.zip");
        fs::write(&zip_path, zip_bytes(&[("bin/tool.exe", b"ok", false)])).unwrap();

        let subfolder = root.join("apps").join("tool");
        let result = install_from_cache(
            &cache,
            zip_path.to_str().unwrap(),
            subfolder.to_str().unwrap(),
            "source-2",
            "3.1.0",
            "tool.zip",
            "tool",
            &[],
        )
        .unwrap();
        assert_eq!(result.version, "3.1.0");
        assert!(subfolder.join("bin/tool.exe").exists());

        assert!(validate_install_directory(
            root.to_str().unwrap(),
            &[root.clone()],
        )
        .is_err());
        assert!(validate_install_directory("relative/folder", &[]).is_err());

        let _ = fs::remove_dir_all(&root);
    }
}
