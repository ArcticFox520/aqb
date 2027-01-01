use std::collections::BTreeMap;

use aqb_domain::{AiCapabilities, AiProbeStatus, AiTestStatus, AiUsageStatus};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone)]
pub struct AiConnection {
    pub provider_id: Option<String>,
    pub provider_name: String,
    pub model_id: Option<String>,
    pub model_name: String,
    pub base_url: String,
    pub api_key: Option<String>,
    pub timeout_seconds: f64,
    pub max_retries: i32,
    pub custom_headers: BTreeMap<String, String>,
    pub json_mode: bool,
    pub temperature: Option<f64>,
    pub capabilities: AiCapabilities,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AiImagePart {
    pub media_type: String,
    pub data_base64: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AiMessage {
    pub role: String,
    pub content: String,
    #[serde(default)]
    pub images: Vec<AiImagePart>,
}

impl AiMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".to_owned(),
            content: content.into(),
            images: Vec::new(),
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".to_owned(),
            content: content.into(),
            images: Vec::new(),
        }
    }

    pub fn user_with_images(content: impl Into<String>, images: Vec<AiImagePart>) -> Self {
        Self {
            role: "user".to_owned(),
            content: content.into(),
            images,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AiChatRequest {
    pub messages: Vec<AiMessage>,
    pub json_mode: bool,
    pub temperature: Option<f64>,
    pub max_tokens: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct AiChatResult {
    pub content: String,
    pub usage: Vec<AiAttemptUsage>,
}

#[derive(Debug, Clone)]
pub struct AiListModelsResult {
    pub models: Vec<String>,
    pub usage: Vec<AiAttemptUsage>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiClientErrorKind {
    Configuration,
    Network,
    Timeout,
    Cancelled,
    Http,
    InvalidResponse,
}

#[derive(Debug, Clone)]
pub struct AiClientError {
    pub kind: AiClientErrorKind,
    pub message: String,
    pub retryable: bool,
    pub http_status: Option<i64>,
    pub usage: Vec<AiAttemptUsage>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AiAttemptUsage {
    pub request_type: String,
    pub status: AiUsageStatus,
    pub request_at: i64,
    pub response_at: Option<i64>,
    pub latency_ms: Option<i64>,
    pub http_status: Option<i64>,
    pub prompt_tokens: Option<i64>,
    pub completion_tokens: Option<i64>,
    pub total_tokens: Option<i64>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub upstream_request_id: Option<String>,
    pub metadata: Option<Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AiProbeCheck {
    Connectivity,
    StructuredOutput,
    Vision,
}

impl AiProbeCheck {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Connectivity => "connectivity",
            Self::StructuredOutput => "structured_output",
            Self::Vision => "vision",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "connectivity" => Some(Self::Connectivity),
            "structured_output" => Some(Self::StructuredOutput),
            "vision" => Some(Self::Vision),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AiProbeCheckReport {
    pub check: AiProbeCheck,
    pub ok: bool,
    pub supported: Option<bool>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct AiProbeReport {
    pub checks: Vec<AiProbeCheckReport>,
    pub usage: Vec<AiAttemptUsage>,
    pub provider_status: Option<AiTestStatus>,
    pub provider_message: Option<String>,
    pub model_status: Option<AiProbeStatus>,
    /// Capability entries produced by this probe. Only these entries are
    /// merged into the stored model; untouched capabilities keep their source.
    pub capabilities: AiCapabilities,
}

#[async_trait]
pub trait AiClient: Send + Sync {
    async fn list_models(
        &self,
        connection: &AiConnection,
    ) -> Result<AiListModelsResult, AiClientError>;
    async fn chat(
        &self,
        connection: &AiConnection,
        request: AiChatRequest,
    ) -> Result<AiChatResult, AiClientError>;
    async fn probe(&self, connection: &AiConnection, checks: &[AiProbeCheck]) -> AiProbeReport;
}
