use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: &str = "1.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    UsageError,
    InvalidUrl,
    UnsupportedProvider,
    InvalidIdentifier,
    AppNotFound,
    InstanceNotRunning,
    IpcUnavailable,
    IpcForbidden,
    Timeout,
    PayloadTooLarge,
    SchemaUnsupported,
    OperationFailed,
    InternalError,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::UsageError => "USAGE_ERROR",
            ErrorCode::InvalidUrl => "INVALID_URL",
            ErrorCode::UnsupportedProvider => "UNSUPPORTED_PROVIDER",
            ErrorCode::InvalidIdentifier => "INVALID_IDENTIFIER",
            ErrorCode::AppNotFound => "APP_NOT_FOUND",
            ErrorCode::InstanceNotRunning => "INSTANCE_NOT_RUNNING",
            ErrorCode::IpcUnavailable => "IPC_UNAVAILABLE",
            ErrorCode::IpcForbidden => "IPC_FORBIDDEN",
            ErrorCode::Timeout => "TIMEOUT",
            ErrorCode::PayloadTooLarge => "PAYLOAD_TOO_LARGE",
            ErrorCode::SchemaUnsupported => "SCHEMA_UNSUPPORTED",
            ErrorCode::OperationFailed => "OPERATION_FAILED",
            ErrorCode::InternalError => "INTERNAL_ERROR",
        }
    }

    pub fn exit_code(self) -> i32 {
        match self {
            ErrorCode::UsageError
            | ErrorCode::InvalidUrl
            | ErrorCode::UnsupportedProvider
            | ErrorCode::InvalidIdentifier
            | ErrorCode::PayloadTooLarge => 2,
            ErrorCode::InstanceNotRunning => 3,
            ErrorCode::Timeout => 4,
            ErrorCode::AppNotFound => 5,
            ErrorCode::IpcUnavailable | ErrorCode::IpcForbidden => 6,
            ErrorCode::SchemaUnsupported => 7,
            ErrorCode::OperationFailed => 8,
            ErrorCode::InternalError => 1,
        }
    }
}

impl serde::Serialize for ErrorCode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for ErrorCode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        const ALL: [ErrorCode; 13] = [
            ErrorCode::UsageError,
            ErrorCode::InvalidUrl,
            ErrorCode::UnsupportedProvider,
            ErrorCode::InvalidIdentifier,
            ErrorCode::AppNotFound,
            ErrorCode::InstanceNotRunning,
            ErrorCode::IpcUnavailable,
            ErrorCode::IpcForbidden,
            ErrorCode::Timeout,
            ErrorCode::PayloadTooLarge,
            ErrorCode::SchemaUnsupported,
            ErrorCode::OperationFailed,
            ErrorCode::InternalError,
        ];
        ALL.into_iter()
            .find(|code| code.as_str() == value)
            .ok_or_else(|| serde::de::Error::custom(format!("unknown error code '{value}'")))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorBody {
    pub code: ErrorCode,
    pub message: String,
    pub retriable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}

impl std::fmt::Display for ErrorBody {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.code.as_str(), self.message)
    }
}

impl ErrorBody {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            retriable: false,
            details: None,
        }
    }

    pub fn retriable(mut self) -> Self {
        self.retriable = true;
        self
    }

    pub fn with_details(mut self, details: serde_json::Value) -> Self {
        self.details = Some(details);
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Envelope {
    #[serde(rename = "schemaVersion")]
    pub schema_version: String,
    pub kind: String,
    pub ok: bool,
    pub data: serde_json::Value,
    pub error: Option<ErrorBody>,
    #[serde(rename = "generatedAt")]
    pub generated_at: String,
}

impl Envelope {
    pub fn success(kind: &str, data: serde_json::Value) -> Self {
        Self {
            schema_version: SCHEMA_VERSION.to_string(),
            kind: kind.to_string(),
            ok: true,
            data,
            error: None,
            generated_at: rfc3339_now(),
        }
    }

    pub fn failure(error: ErrorBody) -> Self {
        Self {
            schema_version: SCHEMA_VERSION.to_string(),
            kind: "error.v1".to_string(),
            ok: false,
            data: serde_json::Value::Null,
            error: Some(error),
            generated_at: rfc3339_now(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct App {
    pub id: String,
    pub repo: String,
    pub url: String,
    pub provider: String,
    #[serde(rename = "latestVersion")]
    pub latest_version: Option<String>,
    #[serde(rename = "installedVersion")]
    pub installed_version: Option<String>,
    #[serde(default)]
    pub installed_version_source: Option<String>,
    #[serde(default)]
    pub installed_version_detection_source: Option<String>,
    #[serde(default)]
    pub installed_version_detection_confidence: Option<String>,
    #[serde(default)]
    pub installed_version_detected_at: Option<String>,
    #[serde(rename = "updateAvailable")]
    pub update_available: bool,
    #[serde(rename = "updateChannel")]
    pub update_channel: String,
    #[serde(rename = "releaseDate")]
    pub release_date: Option<String>,
    #[serde(rename = "checkedAt")]
    pub checked_at: Option<String>,
    #[serde(rename = "checkFailed")]
    pub check_failed: bool,
    pub disabled: bool,
    pub favorite: bool,
    pub discontinued: bool,
    #[serde(rename = "assetName")]
    pub asset_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ListData {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    pub apps: Vec<App>,
    pub page: u32,
    #[serde(rename = "pageSize")]
    pub page_size: u32,
    pub total: usize,
    #[serde(rename = "hasMore")]
    pub has_more: bool,
}

pub fn rfc3339_now() -> String {
    rfc3339_from_unix(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_secs() as i64)
            .unwrap_or(0),
    )
}

pub fn rfc3339_from_unix(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let time = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = time / 3600;
    let minute = (time % 3600) / 60;
    let second = time % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_exit_codes_match_contract() {
        assert_eq!(ErrorCode::UsageError.exit_code(), 2);
        assert_eq!(ErrorCode::InvalidUrl.exit_code(), 2);
        assert_eq!(ErrorCode::UnsupportedProvider.exit_code(), 2);
        assert_eq!(ErrorCode::InvalidIdentifier.exit_code(), 2);
        assert_eq!(ErrorCode::PayloadTooLarge.exit_code(), 2);
        assert_eq!(ErrorCode::InstanceNotRunning.exit_code(), 3);
        assert_eq!(ErrorCode::Timeout.exit_code(), 4);
        assert_eq!(ErrorCode::AppNotFound.exit_code(), 5);
        assert_eq!(ErrorCode::IpcUnavailable.exit_code(), 6);
        assert_eq!(ErrorCode::IpcForbidden.exit_code(), 6);
        assert_eq!(ErrorCode::SchemaUnsupported.exit_code(), 7);
        assert_eq!(ErrorCode::OperationFailed.exit_code(), 8);
        assert_eq!(ErrorCode::InternalError.exit_code(), 1);
    }

    #[test]
    fn serializes_envelope_with_camel_case() {
        let envelope = Envelope::success(
            "status.v1",
            serde_json::json!({ "instance": true, "pendingUpdates": 3 }),
        );
        let text = serde_json::to_string(&envelope).expect("serializes");
        assert!(text.contains("\"schemaVersion\":\"1.0\""));
        assert!(text.contains("\"generatedAt\":"));
        assert!(text.contains("\"ok\":true"));
        assert!(text.contains("\"pendingUpdates\":3"));
    }

    #[test]
    fn serializes_error_body() {
        let envelope = Envelope::failure(ErrorBody::new(ErrorCode::AppNotFound, "No match."));
        let text = serde_json::to_string(&envelope).expect("serializes");
        assert!(text.contains("\"code\":\"APP_NOT_FOUND\""));
        assert!(text.contains("\"retriable\":false"));
        assert!(!text.contains("\"details\""));
    }

    #[test]
    fn formats_rfc3339_timestamps() {
        assert_eq!(rfc3339_from_unix(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339_from_unix(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(rfc3339_from_unix(1_000_000_000), "2001-09-09T01:46:40Z");
    }

    #[test]
    fn app_serializes_camel_case() {
        let app = App {
            id: "a".into(),
            repo: "o/r".into(),
            url: "https://github.com/o/r".into(),
            provider: "github".into(),
            latest_version: Some("2.1.0".into()),
            installed_version: Some("2.0.1".into()),
            installed_version_source: Some("detected".into()),
            installed_version_detection_source: Some("homebrew".into()),
            installed_version_detection_confidence: Some("high".into()),
            installed_version_detected_at: Some("2026-01-02T03:04:05Z".into()),
            update_available: true,
            update_channel: "stable".into(),
            release_date: None,
            checked_at: None,
            check_failed: false,
            disabled: false,
            favorite: false,
            discontinued: false,
            asset_name: None,
        };
        let text = serde_json::to_string(&app).expect("serializes");
        assert!(text.contains("\"latestVersion\":\"2.1.0\""));
        assert!(text.contains("\"installedVersionSource\":\"detected\""));
        assert!(text.contains("\"installedVersionDetectionSource\":\"homebrew\""));
        assert!(text.contains("\"installedVersionDetectionConfidence\":\"high\""));
        assert!(text.contains("\"installedVersionDetectedAt\":\"2026-01-02T03:04:05Z\""));
        assert!(text.contains("\"updateAvailable\":true"));
        assert!(text.contains("\"assetName\":null"));
    }
}
