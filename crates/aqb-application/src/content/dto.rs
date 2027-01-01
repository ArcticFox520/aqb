use aqb_domain::content::{
    BankStatus, ChangeType, Difficulty, KnowledgeStatus, QuestionContent, QuestionOption,
    QuestionOrigin, QuestionSourceSnapshot, QuestionType, QuestionVersionSnapshot, ReviewAction,
    ReviewStatus, ScoringPoint,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct CategoryFilter {
    pub bank_id: Option<String>,
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct KnowledgePointFilter {
    pub bank_id: Option<String>,
    pub parent_id: Option<String>,
    pub status: Option<KnowledgeStatus>,
    pub document_id: Option<String>,
    pub q: Option<String>,
    pub include_deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct List<T> {
    pub items: Vec<T>,
    pub total: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReviewFilter {
    PendingReview,
    Approved,
    Rejected,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum QuestionStatusFilter {
    Active,
    Archived,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum QuestionSort {
    CreatedAt,
    UpdatedAt,
    Difficulty,
    DefaultScore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SortOrder {
    Asc,
    Desc,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct QuestionFilter {
    pub bank_id: Option<String>,
    pub category_id: Option<String>,
    pub include_subcategories: bool,
    pub knowledge_point_id: Option<String>,
    pub tag_id: Option<String>,
    #[serde(rename = "type")]
    pub question_type: Option<QuestionType>,
    pub difficulty: Option<Difficulty>,
    pub review_status: Option<ReviewFilter>,
    pub status: Option<QuestionStatusFilter>,
    pub include_deleted: bool,
    pub created_via: Option<QuestionOrigin>,
    pub ai_generated: Option<bool>,
    pub source_document_id: Option<String>,
    pub q: Option<String>,
    #[serde(rename = "from")]
    pub from_ms: Option<i64>,
    #[serde(rename = "to")]
    pub to_ms: Option<i64>,
    pub sort: QuestionSort,
    pub order: SortOrder,
    pub page: i64,
    pub page_size: i64,
}

impl Default for QuestionFilter {
    fn default() -> Self {
        Self {
            bank_id: None,
            category_id: None,
            include_subcategories: true,
            knowledge_point_id: None,
            tag_id: None,
            question_type: None,
            difficulty: None,
            review_status: None,
            status: None,
            include_deleted: false,
            created_via: None,
            ai_generated: None,
            source_document_id: None,
            q: None,
            from_ms: None,
            to_ms: None,
            sort: QuestionSort::CreatedAt,
            order: SortOrder::Desc,
            page: 1,
            page_size: 20,
        }
    }
}

#[derive(Debug, Clone)]
pub struct NewQuestionRecord {
    pub bank_id: String,
    pub content: QuestionContent,
    pub snapshot: QuestionVersionSnapshot,
    pub origin: QuestionOrigin,
    pub review_status: ReviewStatus,
    pub ai_generation_job_id: Option<String>,
    pub change_note: Option<String>,
    pub now_ms: i64,
}

#[derive(Debug, Clone)]
pub struct UpdateQuestionRecord {
    pub expected_revision: i64,
    pub content: QuestionContent,
    pub snapshot: QuestionVersionSnapshot,
    pub change_type: ChangeType,
    pub change_note: Option<String>,
    pub now_ms: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DocumentSourceInfo {
    pub snapshot: QuestionSourceSnapshot,
    pub page_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CreateBank {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub sort_order: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct UpdateBank {
    pub expected_revision: i64,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub sort_order: i32,
    pub status: BankStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CreateCategory {
    pub bank_id: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub sort_order: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct UpdateCategory {
    pub expected_revision: i64,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub sort_order: i32,
    #[serde(default)]
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CreateKnowledgePoint {
    pub bank_id: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub sort_order: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct UpdateKnowledgePoint {
    pub expected_revision: i64,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub sort_order: i32,
    #[serde(default)]
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MergeKnowledgePoints {
    pub target_id: String,
    pub source_expected_revision: i64,
    pub target_expected_revision: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CreateTag {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct UpdateTag {
    pub expected_revision: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CreateQuestion {
    pub bank_id: String,
    #[serde(default)]
    pub category_id: Option<String>,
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
    #[serde(default)]
    pub knowledge_point_ids: Vec<String>,
    #[serde(default)]
    pub primary_knowledge_point_id: Option<String>,
    #[serde(default)]
    pub tag_ids: Vec<String>,
    #[serde(default)]
    pub source_document_id: Option<String>,
    #[serde(default)]
    pub source_page_numbers: Vec<i64>,
    #[serde(default)]
    pub source_excerpt: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct UpdateQuestion {
    pub expected_revision: i64,
    pub category_id: Option<String>,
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
    pub knowledge_point_ids: Vec<String>,
    pub primary_knowledge_point_id: Option<String>,
    pub tag_ids: Vec<String>,
    #[serde(default)]
    pub change_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ReviewQuestion {
    pub expected_revision: i64,
    pub action: ReviewAction,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RevisionRequest {
    pub expected_revision: i64,
}

pub fn default_difficulty() -> Difficulty {
    Difficulty::Medium
}

pub fn default_score() -> f64 {
    aqb_domain::content::default_score()
}
