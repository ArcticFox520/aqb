//! Cross-cutting types shared by the AQB application, API and desktop adapters.

use thiserror::Error;

use std::time::{SystemTime, UNIX_EPOCH};

pub mod redaction;
pub use redaction::redact_absolute_paths;

/// Stable product name exposed by the server and the desktop shell.
pub const APP_NAME: &str = "AQB Next";

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

/// Stable API/application error codes.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema,
)]
pub enum ErrorCode {
    Success = 0,
    BadRequest = 40001,
    Unauthorized = 40101,
    Forbidden = 40301,
    NotFound = 40401,
    MethodNotAllowed = 40501,
    Conflict = 40901,
    ModelCapability = 40905,
    FileTooLarge = 41301,
    UnsupportedMedia = 41501,
    Validation = 42200,
    TooManyRequests = 42901,
    Internal = 50001,
    Unavailable = 50301,
    Maintenance = 50302,
}

impl ErrorCode {
    pub const fn as_i32(self) -> i32 {
        self as i32
    }
}

/// Basic identity of the running application.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
}

impl AppInfo {
    pub fn current() -> Self {
        Self {
            name: APP_NAME.to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
        }
    }
}

/// Health state shared by HTTP and desktop adapters.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HealthStatus {
    Ok,
    Degraded,
}

/// Minimal health report for the Phase 1 skeleton.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct HealthReport {
    pub status: HealthStatus,
    pub version: String,
}

/// Application-layer error type with a stable numeric code.
#[derive(Debug, Error)]
#[error("{message}")]
pub struct AppError {
    pub code: ErrorCode,
    pub message: String,
    pub data: Option<serde_json::Value>,
}

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    pub fn with_data(mut self, data: serde_json::Value) -> Self {
        self.data = Some(data);
        self
    }
}

/// Serializable error payload returned by Tauri commands.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct CommandError {
    pub code: i32,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

impl CommandError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code: code.as_i32(),
            message: message.into(),
            data: None,
        }
    }
}

impl From<AppError> for CommandError {
    fn from(error: AppError) -> Self {
        Self {
            code: error.code.as_i32(),
            message: error.message,
            data: error.data,
        }
    }
}
