use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum LogOperation {
  #[serde(rename = "check")]
  Check,
  #[serde(rename = "download")]
  Download,
  #[serde(rename = "install")]
  Install,
  #[serde(rename = "update")]
  Update,
  #[serde(rename = "uninstall")]
  Uninstall,
  #[serde(rename = "error")]
  Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum LogSource {
  #[serde(rename = "user")]
  User,
  #[serde(rename = "automatic")]
  Automatic,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum LogResult {
  #[serde(rename = "success")]
  Success,
  #[serde(rename = "failure")]
  Failure,
  #[serde(rename = "skipped")]
  Skipped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
  pub timestamp: String,
  pub operation: LogOperation,
  pub source: LogSource,
  pub app_id: String,
  pub app_name: String,
  pub installed_version: Option<String>,
  pub available_version: Option<String>,
  pub update_method: Option<String>,
  pub download_size: Option<u64>,
  pub download_duration: Option<f64>,
  pub checksum_valid: Option<bool>,
  pub result: LogResult,
  pub error_message: Option<String>,
  pub notes: Option<String>,
  pub metadata: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogStats {
  pub total_entries: usize,
  pub success_count: usize,
  pub failure_count: usize,
  pub skipped_count: usize,
  pub success_rate: f64,
  pub last_entry: Option<LogEntry>,
  pub oldest_entry: Option<LogEntry>,
}
