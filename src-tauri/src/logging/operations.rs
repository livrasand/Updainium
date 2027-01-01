use super::types::{LogOperation, LogResult, LogSource};
use super::writer::LogWriter;
use chrono::FixedOffset;
use std::sync::Arc;
use tokio::sync::Mutex;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppLogEvent {
    pub operation: LogOperation,
    pub source: LogSource,
    pub app_id: String,
    pub app_name: String,
    pub result: LogResult,
    pub installed_version: Option<String>,
    pub available_version: Option<String>,
    pub update_method: Option<String>,
    pub error_message: Option<String>,
    pub download_size: Option<u64>,
    pub download_duration: Option<f64>,
    pub checksum_valid: Option<bool>,
}

pub struct LoggingState {
    writer: Arc<Mutex<Option<LogWriter>>>,
}

impl LoggingState {
    pub fn new() -> Self {
        LoggingState {
            writer: Arc::new(Mutex::new(None)),
        }
    }

    pub async fn initialize(
        &self,
        app_dir: std::path::PathBuf,
        max_size: u64,
        max_files: usize,
        utc_offset: Option<FixedOffset>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut writer = LogWriter::new(app_dir, max_size, max_files)?;
        writer.utc_offset = utc_offset;
        let mut w = self.writer.lock().await;
        *w = Some(writer);
        Ok(())
    }

    pub async fn record_app_event(&self, event: AppLogEvent) -> Result<(), Box<dyn std::error::Error>> {
        let w = self.writer.lock().await;
        if let Some(writer) = w.as_ref() {
            let mut entry = LogWriter::create_entry(
                writer.utc_offset,
                event.operation,
                event.source,
                &event.app_id,
                &event.app_name,
                event.result,
            )
            .await;
            entry.installed_version = event.installed_version;
            entry.available_version = event.available_version;
            entry.update_method = event.update_method;
            entry.error_message = event.error_message;
            entry.download_size = event.download_size;
            entry.download_duration = event.download_duration;
            entry.checksum_valid = event.checksum_valid;
            writer.log_entry(entry).await?;
        }
        Ok(())
    }

    pub async fn log_operation(
        &self,
        operation: LogOperation,
        source: LogSource,
        app_id: &str,
        app_name: &str,
        result: LogResult,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let w = self.writer.lock().await;
        if let Some(writer) = w.as_ref() {
            let entry = LogWriter::create_entry(writer.utc_offset, operation, source, app_id, app_name, result).await;
            writer.log_entry(entry).await?;
        }
        Ok(())
    }

    pub async fn log_operation_with_details(
        &self,
        operation: LogOperation,
        source: LogSource,
        app_id: &str,
        app_name: &str,
        result: LogResult,
        installed_version: Option<String>,
        available_version: Option<String>,
        update_method: Option<String>,
        error_message: Option<String>,
        notes: Option<String>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let w = self.writer.lock().await;
        if let Some(writer) = w.as_ref() {
            let mut entry = LogWriter::create_entry(writer.utc_offset, operation, source, app_id, app_name, result).await;
            entry.installed_version = installed_version;
            entry.available_version = available_version;
            entry.update_method = update_method;
            entry.error_message = error_message;
            entry.notes = notes;
            writer.log_entry(entry).await?;
        }
        Ok(())
    }

    pub async fn log_check(
        &self,
        source: LogSource,
        app_id: &str,
        app_name: &str,
        available_version: Option<String>,
        result: LogResult,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.log_operation_with_details(
            LogOperation::Check,
            source,
            app_id,
            app_name,
            result,
            None,
            available_version,
            None,
            None,
            None,
        )
        .await
    }

    pub async fn log_download(
        &self,
        app_id: &str,
        app_name: &str,
        result: LogResult,
        error_message: Option<String>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.log_operation_with_details(
            LogOperation::Download,
            LogSource::User,
            app_id,
            app_name,
            result,
            None,
            None,
            None,
            error_message,
            None,
        )
        .await
    }

    pub async fn log_update(
        &self,
        app_id: &str,
        app_name: &str,
        installed_version: Option<String>,
        available_version: Option<String>,
        update_method: Option<String>,
        result: LogResult,
        error_message: Option<String>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.log_operation_with_details(
            LogOperation::Update,
            LogSource::User,
            app_id,
            app_name,
            result,
            installed_version,
            available_version,
            update_method,
            error_message,
            None,
        )
        .await
    }

    pub async fn flush(&self) -> Result<(), Box<dyn std::error::Error>> {
        let w = self.writer.lock().await;
        if let Some(writer) = w.as_ref() {
            writer.flush().await?;
        }
        Ok(())
    }
}

impl Default for LoggingState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_logging_state_creation() {
        let state = LoggingState::new();
        assert!(state.writer.lock().await.is_none());
    }

    #[tokio::test]
    async fn test_logging_state_default() {
        let state = LoggingState::default();
        assert!(state.writer.lock().await.is_none());
    }

    #[tokio::test]
    async fn test_log_operation_with_details_writes_app_log() {
        let temp_dir = tempfile::TempDir::new().unwrap();
        let state = LoggingState::new();
        state
            .initialize(temp_dir.path().to_path_buf(), 5_000_000, 5, None)
            .await
            .unwrap();

        state
            .log_operation_with_details(
                LogOperation::Update,
                LogSource::User,
                "state-app",
                "State",
                LogResult::Failure,
                Some("1.0.0".to_string()),
                Some("1.1.0".to_string()),
                Some("homebrew".to_string()),
                Some("boom".to_string()),
                None,
            )
            .await
            .unwrap();

        let content = std::fs::read_to_string(
            temp_dir.path().join("logs").join("apps").join("state-app.log"),
        )
        .unwrap();
        let entry: serde_json::Value = serde_json::from_str(content.lines().next().unwrap()).unwrap();
        assert_eq!(entry["operation"], "update");
        assert_eq!(entry["result"], "failure");
        assert_eq!(entry["installedVersion"], "1.0.0");
        assert_eq!(entry["availableVersion"], "1.1.0");
        assert_eq!(entry["updateMethod"], "homebrew");
        assert_eq!(entry["errorMessage"], "boom");
    }

    #[tokio::test]
    async fn test_record_app_event_uses_configured_offset_and_download_fields() {
        let temp_dir = tempfile::TempDir::new().unwrap();
        let state = LoggingState::new();
        state
            .initialize(
                temp_dir.path().to_path_buf(),
                5_000_000,
                5,
                FixedOffset::east_opt(5 * 3600),
            )
            .await
            .unwrap();

        let event: AppLogEvent = serde_json::from_value(serde_json::json!({
            "operation": "download",
            "source": "automatic",
            "appId": "event-app",
            "appName": "Event",
            "result": "success",
            "downloadSize": 2048,
            "downloadDuration": 1.5,
            "checksumValid": true
        }))
        .unwrap();
        state.record_app_event(event).await.unwrap();

        let content = std::fs::read_to_string(
            temp_dir.path().join("logs").join("apps").join("event-app.log"),
        )
        .unwrap();
        let entry: serde_json::Value = serde_json::from_str(content.lines().next().unwrap()).unwrap();
        assert!(entry["timestamp"].as_str().unwrap().ends_with("+05:00"));
        assert_eq!(entry["source"], "automatic");
        assert_eq!(entry["downloadSize"], 2048);
        assert_eq!(entry["downloadDuration"], 1.5);
        assert_eq!(entry["checksumValid"], true);
    }

    #[tokio::test]
    async fn test_log_operation_is_noop_before_initialize() {
        let state = LoggingState::new();
        let result = state
            .log_operation(LogOperation::Check, LogSource::User, "idle-app", "Idle", LogResult::Success)
            .await;
        assert!(result.is_ok());
        assert!(state.writer.lock().await.is_none());
    }
}
