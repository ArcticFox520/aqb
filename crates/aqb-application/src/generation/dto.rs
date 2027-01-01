use aqb_domain::content::{Difficulty, QuestionType, ReviewAction, ReviewStatus};
use aqb_domain::{Generation, GenerationItem, GenerationStatus, GenerationTaskType};
use serde::{Deserialize, Serialize};

use crate::jobs::JobView;

#[derive(Debug, Clone)]
pub struct GenerationConfig {
    pub default_count: i64,
    pub default_types: Vec<QuestionType>,
    pub default_difficulty: Difficulty,
    pub chunk_max_chars: usize,
}

impl Default for GenerationConfig {
    fn default() -> Self {
        Self {
            default_count: 10,
            default_types: vec![
                QuestionType::SingleChoice,
                QuestionType::MultipleChoice,
                QuestionType::TrueFalse,
                QuestionType::ShortAnswer,
            ],
            default_difficulty: Difficulty::Medium,
            chunk_max_chars: 12_000,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct CreateKnowledgeExtraction {
    pub bank_id: String,
    pub document_id: String,
    pub page_from: Option<i64>,
    pub page_to: Option<i64>,
    pub model_id: Option<String>,
    pub instructions: Option<String>,
    pub idempotency_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct CreateGeneration {
    pub bank_id: String,
    pub document_id: Option<String>,
    pub knowledge_point_ids: Vec<String>,
    pub category_id: Option<String>,
    pub count: Option<i64>,
    pub question_types: Option<Vec<QuestionType>>,
    pub difficulty: Option<Difficulty>,
    pub model_id: Option<String>,
    pub instructions: Option<String>,
    pub auto_extract_knowledge: bool,
    pub idempotency_key: Option<String>,
}

impl Default for CreateGeneration {
    fn default() -> Self {
        Self {
            bank_id: String::new(),
            document_id: None,
            knowledge_point_ids: Vec::new(),
            category_id: None,
            count: None,
            question_types: None,
            difficulty: None,
            model_id: None,
            instructions: None,
            auto_extract_knowledge: true,
            idempotency_key: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CreateGenerationResult {
    pub generation_id: String,
    pub job_id: String,
    pub created: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct GenerationFilter {
    pub task_type: Option<GenerationTaskType>,
    pub status: Option<GenerationStatus>,
    pub bank_id: Option<String>,
    pub document_id: Option<String>,
    pub page: i64,
    pub page_size: i64,
}

impl Default for GenerationFilter {
    fn default() -> Self {
        Self {
            task_type: None,
            status: None,
            bank_id: None,
            document_id: None,
            page: 1,
            page_size: 20,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct GenerationCounts {
    pub total: i64,
    pub pending_review: i64,
    pub approved: i64,
    pub rejected: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedKnowledgePoint {
    pub name: String,
    pub description: Option<String>,
    pub page_numbers: Vec<i64>,
    pub source_excerpt: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct KnowledgePointSummary {
    pub id: String,
    pub name: String,
    pub created: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnowledgePointUpsertSummary {
    pub created: usize,
    pub existing: usize,
    pub points: Vec<KnowledgePointSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct GenerationView {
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
    pub params: serde_json::Value,
    pub result: Option<serde_json::Value>,
    pub result_count: i64,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

impl From<Generation> for GenerationView {
    fn from(generation: Generation) -> Self {
        Self {
            id: generation.id,
            job_id: generation.job_id,
            task_type: generation.task_type,
            status: generation.status,
            provider_id: generation.provider_id,
            model_id: generation.model_id,
            provider_name: generation.provider_name,
            model_name: generation.model_name,
            bank_id: generation.bank_id,
            document_id: generation.document_id,
            params: generation.params,
            result: generation.result,
            result_count: generation.result_count,
            error_code: generation.error_code,
            error_message: generation.error_message,
            created_at: generation.created_at,
            updated_at: generation.updated_at,
            started_at: generation.started_at,
            finished_at: generation.finished_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct GenerationItemView {
    pub id: String,
    pub generation_id: String,
    pub item_index: i64,
    pub question_id: Option<String>,
    pub question_snapshot: serde_json::Value,
    pub review_status: ReviewStatus,
    pub validation_warnings: Option<serde_json::Value>,
    pub created_at: i64,
    pub reviewed_at: Option<i64>,
    pub rejected_reason: Option<String>,
}

impl From<GenerationItem> for GenerationItemView {
    fn from(item: GenerationItem) -> Self {
        Self {
            id: item.id,
            generation_id: item.generation_id,
            item_index: item.item_index,
            question_id: item.question_id,
            question_snapshot: item.question_snapshot,
            review_status: item.review_status,
            validation_warnings: item.validation_warnings,
            created_at: item.created_at,
            reviewed_at: item.reviewed_at,
            rejected_reason: item.rejected_reason,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct GenerationDetail {
    #[serde(flatten)]
    pub generation: GenerationView,
    pub items: Vec<GenerationItemView>,
    pub counts: GenerationCounts,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct GenerationDetailResponse {
    #[serde(flatten)]
    pub detail: GenerationDetail,
    pub job: Option<JobView>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ReviewGenerationRequest {
    pub action: ReviewAction,
    #[serde(default)]
    pub question_ids: Option<Vec<String>>,
    #[serde(default)]
    pub all: bool,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct GenerationReviewSkipped {
    pub question_id: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct GenerationReviewResult {
    pub approved: i64,
    pub rejected: i64,
    pub skipped: Vec<GenerationReviewSkipped>,
    pub counts: GenerationCounts,
}
