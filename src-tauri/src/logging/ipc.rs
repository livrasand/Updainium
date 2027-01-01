use std::fs;
use std::path::Path;
use tauri::Manager;
use super::operations::{AppLogEvent, LoggingState};
use chrono::FixedOffset;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogConfig {
    max_file_size_mb: u64,
    max_rotated_files: usize,
    auto_clear_days: Option<i64>,
    utc_offset_minutes: Option<i32>,
}

#[tauri::command]
pub async fn log_configure(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, LoggingState>,
    config: LogConfig,
) -> Result<(), String> {
    let data_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?;
    let utc_offset = config.utc_offset_minutes.and_then(|minutes| FixedOffset::east_opt(minutes * 60));
    state
        .initialize(
            data_dir.clone(),
            config.max_file_size_mb * 1_000_000,
            config.max_rotated_files,
            utc_offset,
        )
        .await
        .map_err(|e| e.to_string())?;
    if let Some(days) = config.auto_clear_days {
        prune_logs(&data_dir.join("logs"), days)?;
    }
    Ok(())
}

fn prune_logs(logs_dir: &Path, days: i64) -> Result<(), String> {
    let cutoff = chrono::Local::now().timestamp() - days * 86_400;
    let mut files = Vec::new();
    for dir in [logs_dir.to_path_buf(), logs_dir.join("apps")] {
        if !dir.exists() {
            continue;
        }
        for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("log") {
                files.push(path);
            }
        }
    }
    for path in files {
        let content = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let kept: String = content
            .lines()
            .filter(|line| {
                serde_json::from_str::<serde_json::Value>(line)
                    .ok()
                    .and_then(|value| value["timestamp"].as_str().map(str::to_owned))
                    .and_then(|timestamp| chrono::DateTime::parse_from_rfc3339(&timestamp).ok())
                    .map_or(true, |timestamp| timestamp.timestamp() >= cutoff)
            })
            .map(|line| format!("{line}\n"))
            .collect();
        if kept != content {
            fs::write(&path, kept).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn log_app_event(state: tauri::State<'_, LoggingState>, event: AppLogEvent) -> Result<(), String> {
    state.record_app_event(event).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn log(
    app_handle: tauri::AppHandle,
    app_id: String,
    limit: Option<u32>,
    operation: Option<String>,
) -> Result<String, String> {
    let data_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?;
    let log_path = data_dir.join("logs").join("apps").join(format!("{}.log", app_id));

    let limit = (limit.unwrap_or(50) as usize).min(10000);
    read_log_file(&log_path, limit, operation.as_deref())
}

#[tauri::command]
pub async fn log_global(
    app_handle: tauri::AppHandle,
    limit: Option<u32>,
) -> Result<String, String> {
    let data_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?;
    let log_path = data_dir.join("logs").join("global.log");

    let limit = (limit.unwrap_or(50) as usize).min(10000);
    read_log_file(&log_path, limit, None)
}

#[tauri::command]
pub async fn log_export(
    app_handle: tauri::AppHandle,
    app_id: String,
    format: String,
) -> Result<String, String> {
    let data_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?;
    let log_path = data_dir.join("logs").join("apps").join(format!("{}.log", app_id));

    let content = fs::read_to_string(&log_path)
        .map_err(|_| format!("Could not read logs for app: {}", app_id))?;

    match format.as_str() {
        "json" => export_as_json(&content),
        "csv" => export_as_csv(&content),
        _ => Err("Invalid export format. Use 'csv' or 'json'.".to_string()),
    }
}

#[tauri::command]
pub async fn log_clear(app_handle: tauri::AppHandle, app_id: String) -> Result<(), String> {
    let data_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?;
    let log_path = data_dir.join("logs").join("apps").join(format!("{}.log", app_id));

    if log_path.exists() {
        fs::remove_file(&log_path).map_err(|e| format!("Failed to clear logs: {}", e))?;
    }

    Ok(())
}

fn read_log_file(path: &Path, limit: usize, operation: Option<&str>) -> Result<String, String> {
    if !path.exists() {
        return Ok("[]".to_string());
    }

    let content = fs::read_to_string(path).map_err(|e| format!("Failed to read logs: {}", e))?;

    let lines: Vec<&str> = content
        .lines()
        .filter(|line| !line.is_empty())
        .filter(|line| match operation {
            None => true,
            Some(wanted) => serde_json::from_str::<serde_json::Value>(line)
                .ok()
                .and_then(|value| value["operation"].as_str().map(|op| op == wanted))
                .unwrap_or(false),
        })
        .collect();
    let start = lines.len().saturating_sub(limit);
    let recent_lines: Vec<&str> = lines[start..].iter().rev().copied().collect();

    let json_array = format!(
        "[{}]",
        recent_lines
            .iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join(",")
    );

    Ok(json_array)
}

fn export_as_json(content: &str) -> Result<String, String> {
    let lines: Vec<&str> = content.lines().filter(|line| !line.is_empty()).collect();

    let json_array = format!(
        "[{}]",
        lines
            .iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join(",")
    );

    Ok(json_array)
}

fn export_as_csv(content: &str) -> Result<String, String> {
    let mut csv = String::from(
        "Timestamp,Operation,Source,App Name,Installed Version,Available Version,Update Method,\
         Download Size (bytes),Download Duration (s),Checksum Valid,Result,Error Message,Notes\n",
    );

    for line in content.lines().filter(|line| !line.is_empty()) {
        if let Ok(entry) = serde_json::from_str::<serde_json::Value>(line) {
            let timestamp = entry["timestamp"].as_str().unwrap_or("");
            let operation = entry["operation"].as_str().unwrap_or("");
            let source = entry["source"].as_str().unwrap_or("");
            let app_name = entry["appName"].as_str().unwrap_or("");
            let installed = entry["installedVersion"].as_str().unwrap_or("");
            let available = entry["availableVersion"].as_str().unwrap_or("");
            let method = entry["updateMethod"].as_str().unwrap_or("");
            let size = entry["downloadSize"]
                .as_u64()
                .map(|s| s.to_string())
                .unwrap_or_default();
            let duration = entry["downloadDuration"]
                .as_f64()
                .map(|d| format!("{:.1}", d))
                .unwrap_or_default();
            let checksum = entry["checksumValid"]
                .as_bool()
                .map(|b| if b { "Yes" } else { "No" })
                .unwrap_or("");
            let result = entry["result"].as_str().unwrap_or("");
            let error = entry["errorMessage"].as_str().unwrap_or("");
            let notes = entry["notes"].as_str().unwrap_or("");

            csv.push_str(&format!(
                "\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\"\n",
                escape_csv(timestamp),
                escape_csv(operation),
                escape_csv(source),
                escape_csv(app_name),
                escape_csv(installed),
                escape_csv(available),
                escape_csv(method),
                size,
                duration,
                checksum,
                escape_csv(result),
                escape_csv(error),
                escape_csv(notes)
            ));
        }
    }

    Ok(csv)
}

fn escape_csv(s: &str) -> String {
    s.replace('"', "\"\"")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::TempDir;

    fn line(operation: &str, notes: &str, timestamp: &str) -> String {
        json!({ "timestamp": timestamp, "operation": operation, "notes": notes, "result": "success" }).to_string()
    }

    fn notes_of(json_array: &str) -> Vec<String> {
        let entries: Vec<serde_json::Value> = serde_json::from_str(json_array).unwrap();
        entries
            .iter()
            .map(|entry| entry["notes"].as_str().unwrap().to_string())
            .collect()
    }

    fn sample_file(dir: &Path) -> std::path::PathBuf {
        let path = dir.join("sample.log");
        let content = [
            line("download", "first", "2027-01-01T10:00:00+00:00"),
            line("update", "second", "2027-01-02T10:00:00+00:00"),
            line("update", "third", "2027-01-03T10:00:00+00:00"),
        ]
        .join("\n");
        fs::write(&path, content + "\n").unwrap();
        path
    }

    #[test]
    fn read_log_file_filters_by_operation_newest_first() {
        let dir = TempDir::new().unwrap();
        let path = sample_file(dir.path());
        let json_array = read_log_file(&path, 10, Some("update")).unwrap();
        assert_eq!(notes_of(&json_array), vec!["third", "second"]);
    }

    #[test]
    fn read_log_file_applies_limit_after_filter() {
        let dir = TempDir::new().unwrap();
        let path = sample_file(dir.path());
        let json_array = read_log_file(&path, 1, Some("update")).unwrap();
        assert_eq!(notes_of(&json_array), vec!["third"]);
    }

    #[test]
    fn read_log_file_without_filter_returns_all_newest_first() {
        let dir = TempDir::new().unwrap();
        let path = sample_file(dir.path());
        let json_array = read_log_file(&path, 10, None).unwrap();
        assert_eq!(notes_of(&json_array), vec!["third", "second", "first"]);
    }

    #[test]
    fn read_log_file_returns_empty_array_when_file_is_missing() {
        let dir = TempDir::new().unwrap();
        let json_array = read_log_file(&dir.path().join("missing.log"), 10, None).unwrap();
        assert_eq!(json_array, "[]");
    }

    #[test]
    fn prune_logs_removes_only_entries_older_than_cutoff() {
        let dir = TempDir::new().unwrap();
        let apps = dir.path().join("apps");
        fs::create_dir_all(&apps).unwrap();
        let old = (chrono::Local::now() - chrono::Duration::days(40)).to_rfc3339();
        let recent = chrono::Local::now().to_rfc3339();
        let content = [line("update", "old", &old), line("update", "recent", &recent)].join("\n");
        fs::write(apps.join("prune.log"), content + "\n").unwrap();

        prune_logs(dir.path(), 30).unwrap();

        let kept = fs::read_to_string(apps.join("prune.log")).unwrap();
        let lines: Vec<&str> = kept.lines().collect();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("\"notes\":\"recent\""));
    }
}
