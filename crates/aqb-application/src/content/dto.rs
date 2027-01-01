use aqb_domain::content::{
    ChangeType, Difficulty, KnowledgeStatus, QuestionContent, QuestionOrigin, QuestionType,
    QuestionVersionSnapshot, ReviewStatus,
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CategoryFilter {
    pub bank_id: Option<String>,
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KnowledgePointFilter {
    pub bank_id: Option<String>,
    pub parent_id: Option<String>,
    pub status: Option<KnowledgeStatus>,
    pub document_id: Option<String>,
    pub q: Option<String>,
    pub include_deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct List<T> {
    pub items: Vec<T>,
    pub total: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewFilter {
    PendingReview,
    Approved,
    Rejected,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestionStatusFilter {
    Active,
    Archived,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestionSort {
    CreatedAt,
    UpdatedAt,
    Difficulty,
    DefaultScore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    Asc,
    Desc,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionFilter {
    pub bank_id: Option<String>,
    pub category_id: Option<String>,
    pub include_subcategories: bool,
    pub knowledge_point_id: Option<String>,
    pub tag_id: Option<String>,
    pub question_type: Option<QuestionType>,
    pub difficulty: Option<Difficulty>,
    pub review_status: Option<ReviewFilter>,
    pub status: Option<QuestionStatusFilter>,
    pub include_deleted: bool,
    pub created_via: Option<QuestionOrigin>,
    pub ai_generated: Option<bool>,
    pub source_document_id: Option<String>,
    pub q: Option<String>,
    pub from_ms: Option<i64>,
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
