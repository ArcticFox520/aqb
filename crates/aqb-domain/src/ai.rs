use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AiPurpose {
    KnowledgeExtraction,
    QuestionGeneration,
    TextGrading,
    ImageRecognition,
    ImageGrading,
}

impl AiPurpose {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::KnowledgeExtraction => "knowledge_extraction",
            Self::QuestionGeneration => "question_generation",
            Self::TextGrading => "text_grading",
            Self::ImageRecognition => "image_recognition",
            Self::ImageGrading => "image_grading",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "knowledge_extraction" => Some(Self::KnowledgeExtraction),
            "question_generation" => Some(Self::QuestionGeneration),
            "text_grading" => Some(Self::TextGrading),
            "image_recognition" => Some(Self::ImageRecognition),
            "image_grading" => Some(Self::ImageGrading),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AiTestStatus {
    Ok,
    Failed,
}

impl AiTestStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Failed => "failed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ok" => Some(Self::Ok),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AiProbeStatus {
    Ok,
    Partial,
    Failed,
}

impl AiProbeStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Partial => "partial",
            Self::Failed => "failed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ok" => Some(Self::Ok),
            "partial" => Some(Self::Partial),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AiProvider {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub api_key_ciphertext: Option<String>,
    pub api_key_hint: Option<String>,
    pub key_version: i64,
    pub timeout_seconds: f64,
    pub max_retries: i32,
    pub custom_headers: BTreeMap<String, String>,
    pub enabled: bool,
    pub last_test_at: Option<i64>,
    pub last_test_status: Option<AiTestStatus>,
    pub last_test_message: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum AiCapabilityKind {
    StructuredOutput,
    JsonMode,
    Vision,
}

impl AiCapabilityKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StructuredOutput => "structured_output",
            Self::JsonMode => "json_mode",
            Self::Vision => "vision",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "structured_output" => Some(Self::StructuredOutput),
            "json_mode" => Some(Self::JsonMode),
            "vision" => Some(Self::Vision),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AiCapabilitySource {
    Probe,
    Manual,
    #[default]
    Default,
}

impl AiCapabilitySource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Probe => "probe",
            Self::Manual => "manual",
            Self::Default => "default",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, utoipa::ToSchema)]
pub struct AiCapability {
    #[serde(default)]
    pub supported: Option<bool>,
    #[serde(default)]
    pub source: AiCapabilitySource,
    #[serde(default)]
    pub checked_at: Option<i64>,
    #[serde(default)]
    pub note: Option<String>,
}

pub type AiCapabilities = BTreeMap<AiCapabilityKind, AiCapability>;

#[derive(Debug, Clone, PartialEq)]
pub struct AiModel {
    pub id: String,
    pub provider_id: String,
    pub model_name: String,
    pub display_name: Option<String>,
    pub context_window: Option<i64>,
    pub max_output_tokens: Option<i64>,
    pub default_temperature: Option<f64>,
    pub capabilities: AiCapabilities,
    pub enabled: bool,
    pub last_probe_at: Option<i64>,
    pub last_probe_status: Option<AiProbeStatus>,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AiUsageStatus {
    Success,
    Error,
    Timeout,
    Cancelled,
}

impl AiUsageStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Error => "error",
            Self::Timeout => "timeout",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "success" => Some(Self::Success),
            "error" => Some(Self::Error),
            "timeout" => Some(Self::Timeout),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AiUsageRecord {
    #[serde(default)]
    pub generation_job_id: Option<String>,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    pub provider_name: String,
    pub model_name: String,
    pub request_type: String,
    pub status: AiUsageStatus,
    pub request_at: i64,
    #[serde(default)]
    pub response_at: Option<i64>,
    #[serde(default)]
    pub latency_ms: Option<i64>,
    #[serde(default)]
    pub http_status: Option<i64>,
    #[serde(default)]
    pub prompt_tokens: Option<i64>,
    #[serde(default)]
    pub completion_tokens: Option<i64>,
    #[serde(default)]
    pub total_tokens: Option<i64>,
    #[serde(default)]
    pub error_code: Option<String>,
    #[serde(default)]
    pub error_message: Option<String>,
    #[serde(default)]
    pub upstream_request_id: Option<String>,
    #[serde(default)]
    pub related_entity_type: Option<String>,
    #[serde(default)]
    pub related_entity_id: Option<String>,
    #[serde(default)]
    pub metadata: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AiUsageLog {
    pub id: String,
    pub record: AiUsageRecord,
    pub created_at: i64,
}
