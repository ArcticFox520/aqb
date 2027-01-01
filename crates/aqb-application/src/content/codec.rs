use aqb_domain::content::{Difficulty, QuestionOption, QuestionType, ReviewStatus, ScoringPoint};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::dto::{default_difficulty, default_score, QuestionFilter};
use super::error::ContentError;

pub const MAX_IMPORT_BYTES: usize = 10 * 1024 * 1024;
pub const MAX_IMPORT_ROWS: usize = 5_000;
pub const MAX_EXPORT_ROWS: usize = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    Json,
    Xlsx,
}

impl ExportFormat {
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Xlsx => "xlsx",
        }
    }

    pub const fn mime_type(self) -> &'static str {
        match self {
            Self::Json => "application/json",
            Self::Xlsx => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ImportQuestions {
    pub bank_id: String,
    pub filename: String,
    pub content_base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ImportReport {
    pub imported: i64,
    pub failed: i64,
    pub errors: Vec<ImportRowError>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ImportRowError {
    pub row: i64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ExportQuestions {
    pub format: ExportFormat,
    #[serde(default)]
    pub filter: QuestionFilter,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ExportFile {
    pub filename: String,
    pub mime_type: String,
    pub content_base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ImportQuestion {
    #[serde(default, alias = "分类")]
    pub category_path: Option<String>,
    #[serde(rename = "type")]
    pub question_type: QuestionType,
    pub stem: String,
    #[serde(default)]
    pub options: Vec<QuestionOption>,
    #[serde(default)]
    pub answer_json: Option<Value>,
    #[serde(default)]
    pub reference_answer: Option<String>,
    #[serde(default)]
    pub explanation: Option<String>,
    #[serde(default = "default_difficulty")]
    pub difficulty: Difficulty,
    #[serde(default = "default_score")]
    pub default_score: f64,
    #[serde(default)]
    pub scoring_rubric: Vec<ScoringPoint>,
    #[serde(default, alias = "knowledge_points")]
    pub knowledge_point_paths: Vec<String>,
    #[serde(default, alias = "tags")]
    pub tag_names: Vec<String>,
    #[serde(default)]
    pub source_document_id: Option<String>,
    #[serde(default)]
    pub source_page_numbers: Vec<i64>,
    #[serde(default)]
    pub source_excerpt: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ImportRow {
    pub row: i64,
    pub payload: Result<ImportQuestion, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ExportQuestion {
    pub id: String,
    pub bank_id: String,
    pub bank_name: String,
    pub category_path: Option<String>,
    #[serde(rename = "type")]
    pub question_type: QuestionType,
    pub stem: String,
    pub options: Vec<QuestionOption>,
    pub answer_json: Option<Value>,
    pub reference_answer: Option<String>,
    pub explanation: Option<String>,
    pub difficulty: Difficulty,
    pub default_score: f64,
    pub scoring_rubric: Vec<ScoringPoint>,
    pub knowledge_point_paths: Vec<String>,
    pub tag_names: Vec<String>,
    pub source_document_id: Option<String>,
    pub source_page_numbers: Vec<i64>,
    pub source_excerpt: Option<String>,
    pub review_status: ReviewStatus,
    pub current_version_no: i64,
    pub created_at: i64,
}

pub trait QuestionCodec: Send + Sync {
    fn decode(&self, filename: &str, bytes: &[u8]) -> Result<Vec<ImportRow>, ContentError>;
    fn encode(
        &self,
        format: ExportFormat,
        rows: &[ExportQuestion],
    ) -> Result<Vec<u8>, ContentError>;
}
