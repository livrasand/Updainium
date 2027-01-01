use super::types::{LogEntry, LogOperation, LogResult, LogSource};
use chrono::{FixedOffset, Local};
use serde_json::json;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

pub struct LogWriter {
    app_dir: PathBuf,
    max_size: u64,
    max_files: usize,
    queue: Arc<Mutex<Vec<LogEntry>>>,
    pub utc_offset: Option<FixedOffset>,
}

impl LogWriter {
    pub fn new(app_dir: PathBuf, max_size: u64, max_files: usize) -> Result<Self, Box<dyn std::error::Error>> {
        let logs_dir = app_dir.join("logs");
        let apps_dir = logs_dir.join("apps");
        fs::create_dir_all(&apps_dir)?;

        Ok(LogWriter {
            app_dir: logs_dir,
            max_size,
            max_files,
            queue: Arc::new(Mutex::new(Vec::new())),
            utc_offset: None,
        })
    }

    fn get_app_log_path(&self, app_id: &str) -> PathBuf {
        self.app_dir.join("apps").join(format!("{}.log", app_id))
    }

    fn get_global_log_path(&self) -> PathBuf {
        self.app_dir.join("global.log")
    }

    async fn rotate_if_needed(&self, log_path: &Path) -> Result<(), Box<dyn std::error::Error>> {
        if !log_path.exists() {
            return Ok(());
        }

        let metadata = fs::metadata(log_path)?;
        if metadata.len() < self.max_size {
            return Ok(());
        }

        let parent = log_path.parent().unwrap();
        let file_stem = log_path.file_stem().unwrap().to_str().unwrap();

        for i in (1..self.max_files).rev() {
            let old_path = parent.join(format!("{}.{}.log", file_stem, i));
            let new_path = parent.join(format!("{}.{}.log", file_stem, i + 1));
            if old_path.exists() {
                fs::remove_file(&new_path).ok();
                fs::rename(&old_path, &new_path)?;
            }
        }

        let first_rotated = parent.join(format!("{}.1.log", file_stem));
        fs::remove_file(&first_rotated).ok();
        fs::rename(log_path, &first_rotated)?;

        Ok(())
    }

    fn format_entry_json(entry: &LogEntry) -> String {
        let json = json!({
            "timestamp": entry.timestamp,
            "operation": entry.operation,
            "source": entry.source,
            "appId": entry.app_id,
            "appName": entry.app_name,
            "installedVersion": entry.installed_version,
            "availableVersion": entry.available_version,
            "updateMethod": entry.update_method,
            "downloadSize": entry.download_size,
            "downloadDuration": entry.download_duration,
            "checksumValid": entry.checksum_valid,
            "result": entry.result,
            "errorMessage": entry.error_message,
            "notes": entry.notes,
            "metadata": entry.metadata,
        });
        format!("{}\n", json.to_string())
    }

    pub async fn log_entry(&self, entry: LogEntry) -> Result<(), Box<dyn std::error::Error>> {
        let mut queue = self.queue.lock().await;
        queue.push(entry);
        self.flush_internal(&queue).await?;
        queue.clear();

        Ok(())
    }

    async fn flush_internal(
        &self,
        entries: &[LogEntry],
    ) -> Result<(), Box<dyn std::error::Error>> {
        for entry in entries {
            let app_log_path = self.get_app_log_path(&entry.app_id);
            self.rotate_if_needed(&app_log_path).await?;

            let mut file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&app_log_path)?;

            file.write_all(Self::format_entry_json(entry).as_bytes())?;

            let global_log_path = self.get_global_log_path();
            let mut global_file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&global_log_path)?;

            global_file.write_all(Self::format_entry_json(entry).as_bytes())?;
        }

        Ok(())
    }

    pub async fn flush(&self) -> Result<(), Box<dyn std::error::Error>> {
        let mut queue = self.queue.lock().await;
        if !queue.is_empty() {
            self.flush_internal(&queue).await?;
            queue.clear();
        }
        Ok(())
    }

    pub async fn create_entry(
        utc_offset: Option<FixedOffset>,
        operation: LogOperation,
        source: LogSource,
        app_id: &str,
        app_name: &str,
        result: LogResult,
    ) -> LogEntry {
        let now = match utc_offset {
            Some(offset) => Local::now().with_timezone(&offset),
            None => Local::now().fixed_offset(),
        };

        LogEntry {
            timestamp: now.format("%Y-%m-%dT%H:%M:%S%.3f%:z").to_string(),
            operation,
            source,
            app_id: app_id.to_string(),
            app_name: app_name.to_string(),
            installed_version: None,
            available_version: None,
            update_method: None,
            download_size: None,
            download_duration: None,
            checksum_valid: None,
            result,
            error_message: None,
            notes: None,
            metadata: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn test_log_writer_creation() {
        let temp_dir = TempDir::new().unwrap();
        let writer = LogWriter::new(temp_dir.path().to_path_buf(), 5_000_000, 5);
        assert!(writer.is_ok());
    }

    #[tokio::test]
    async fn test_creates_log_entry() {
        let entry = LogWriter::create_entry(
            None,
            LogOperation::Check,
            LogSource::User,
            "test-app",
            "Test App",
            LogResult::Success,
        )
        .await;

        assert_eq!(entry.app_id, "test-app");
        assert_eq!(entry.app_name, "Test App");
        assert!(!entry.timestamp.is_empty());
    }

    #[tokio::test]
    async fn test_rotates_app_log_and_keeps_only_max_files() {
        let temp_dir = TempDir::new().unwrap();
        let writer = LogWriter::new(temp_dir.path().to_path_buf(), 300, 2).unwrap();
        for _ in 0..20 {
            let entry = LogWriter::create_entry(
                None,
                LogOperation::Update,
                LogSource::User,
                "rot-app",
                "Rot",
                LogResult::Success,
            )
            .await;
            writer.log_entry(entry).await.unwrap();
        }

        let apps_dir = temp_dir.path().join("logs").join("apps");
        assert!(apps_dir.join("rot-app.log").exists());
        assert!(apps_dir.join("rot-app.1.log").exists());
        assert!(apps_dir.join("rot-app.2.log").exists());
        assert!(!apps_dir.join("rot-app.3.log").exists());
        assert!(fs::metadata(apps_dir.join("rot-app.1.log")).unwrap().len() >= 300);
    }

    #[tokio::test]
    async fn test_entry_is_written_to_app_and_global_logs() {
        let temp_dir = TempDir::new().unwrap();
        let writer = LogWriter::new(temp_dir.path().to_path_buf(), 5_000_000, 5).unwrap();
        let entry = LogWriter::create_entry(
            None,
            LogOperation::Download,
            LogSource::User,
            "both-app",
            "Both",
            LogResult::Failure,
        )
        .await;
        writer.log_entry(entry).await.unwrap();

        let logs_dir = temp_dir.path().join("logs");
        let app_log = fs::read_to_string(logs_dir.join("apps").join("both-app.log")).unwrap();
        let global_log = fs::read_to_string(logs_dir.join("global.log")).unwrap();
        assert!(app_log.contains("\"appId\":\"both-app\""));
        assert!(app_log.contains("\"result\":\"failure\""));
        assert!(global_log.contains("\"appId\":\"both-app\""));
    }
}
