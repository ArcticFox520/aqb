use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::content::ReviewStatus;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum GenerationTaskType {
    KnowledgeExtraction,
    QuestionGeneration,
}

impl GenerationTaskType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::KnowledgeExtraction => "knowledge_extraction",
            Self::QuestionGeneration => "question_generation",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "knowledge_extraction" => Some(Self::KnowledgeExtraction),
            "question_generation" => Some(Self::QuestionGeneration),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum GenerationStatus {
    Pending,
    Running,
    Succeeded,
    Partial,
    Failed,
    Cancelled,
}

impl GenerationStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Partial => "partial",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "running" => Some(Self::Running),
            "succeeded" => Some(Self::Succeeded),
            "partial" => Some(Self::Partial),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    pub const fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Succeeded | Self::Partial | Self::Failed | Self::Cancelled
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Generation {
    pub id: String,
    pub job_id: Option<String>,
    pub task_type: GenerationTaskType,
    pub status: GenerationStatus,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub provider_name: Option<String>,
    pub model_name: Option<String>,
    pub bank_id: Option<String>,
    pub document_id: Option<String>,
    pub params: Value,
    pub result: Option<Value>,
    pub result_count: i64,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GenerationItem {
    pub id: String,
    pub generation_id: String,
    pub item_index: i64,
    pub question_id: Option<String>,
    pub question_snapshot: Value,
    pub review_status: ReviewStatus,
    pub validation_warnings: Option<Value>,
    pub created_at: i64,
    pub reviewed_at: Option<i64>,
    pub rejected_reason: Option<String>,
}
