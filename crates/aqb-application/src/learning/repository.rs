use std::collections::HashMap;

use aqb_domain::content::QuestionVersionSnapshot;
use aqb_domain::{QuestionCandidate, QuestionRef};
use async_trait::async_trait;
use serde_json::Value;

use crate::content::Page;
use crate::repositories::RepositoryError;

use super::dto::{
    PracticeSessionDetail, PracticeSessionFilter, PracticeSessionSummary, SubmitPracticeResult,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdempotencyRecord {
    pub request_hash: String,
    pub response_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdempotencyRequest {
    pub scope: String,
    pub key: String,
    pub request_hash: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SessionRecord {
    pub id: String,
    pub session_type: String,
    pub mode: String,
    pub title: Option<String>,
    pub bank_id: Option<String>,
    pub exam_id: Option<String>,
    pub status: String,
    pub question_refs: Vec<QuestionRef>,
    pub question_count: i64,
    pub current_index: i64,
    pub started_at: i64,
    pub last_activity_at: i64,
    pub paused_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub active_duration_ms: i64,
    pub active_since: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PracticeAnswerRecord {
    pub id: String,
    pub session_id: String,
    pub question_id: String,
    pub question_version_id: String,
    pub question_index: i64,
    pub attempt_no: i64,
    pub submission_status: String,
    pub grading_status: String,
    pub answer_mode: String,
    pub answer_text: Option<String>,
    pub answer_json: Option<Value>,
    pub recognition_status: String,
    pub recognized_text: Option<String>,
    pub recognition_job_id: Option<String>,
    pub grading_job_id: Option<String>,
    pub is_latest: bool,
    pub time_spent_ms: Option<i64>,
    pub submitted_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct PracticeContext {
    pub session: SessionRecord,
    pub snapshots: HashMap<String, QuestionVersionSnapshot>,
    pub latest_answers: Vec<PracticeAnswerRecord>,
    pub active_attachment_counts: HashMap<String, usize>,
    pub exam_deadline_at: Option<i64>,
    pub exam_attempt_status: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreatePracticePlan {
    pub title: Option<String>,
    pub mode: String,
    pub bank_id: Option<String>,
    pub config: Value,
    pub question_ids: Vec<String>,
    pub now: i64,
    pub idempotency: Option<IdempotencyRequest>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreatePracticeOutcome {
    pub session: PracticeSessionDetail,
    pub created: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SaveAnswerPlan {
    pub session_id: String,
    pub question_id: String,
    pub answer_mode: String,
    pub answer_text: Option<String>,
    pub answer_json: Option<Value>,
    pub time_spent_ms: Option<i64>,
    pub now: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum GradingOutcome {
    Rule {
        score: f64,
    },
    Failed {
        method: String,
        code: Option<String>,
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct AnswerSubmissionPlan {
    pub answer_id: String,
    pub question_id: String,
    pub question_version_id: String,
    pub max_score: f64,
    pub outcome: GradingOutcome,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubmitPracticePlan {
    pub session_id: String,
    pub answers: Vec<AnswerSubmissionPlan>,
    pub now: i64,
    pub idempotency: Option<IdempotencyRequest>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubmitPracticeOutcome {
    pub result: SubmitPracticeResult,
    pub replayed: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FinishPracticePlan {
    pub session_id: String,
    pub answers: Vec<AnswerSubmissionPlan>,
    pub now: i64,
}

#[async_trait]
pub trait LearningRepository: Send + Sync {
    async fn list_question_candidates(&self) -> Result<Vec<QuestionCandidate>, RepositoryError>;
    async fn expand_category_subtree(
        &self,
        category_ids: &[String],
    ) -> Result<Vec<String>, RepositoryError>;
    async fn bank_exists(&self, bank_id: &str) -> Result<bool, RepositoryError>;
    async fn get_idempotency(
        &self,
        scope: &str,
        key: &str,
    ) -> Result<Option<IdempotencyRecord>, RepositoryError>;
    async fn create_practice_session(
        &self,
        plan: CreatePracticePlan,
    ) -> Result<CreatePracticeOutcome, RepositoryError>;
    async fn list_practice_sessions(
        &self,
        filter: &PracticeSessionFilter,
    ) -> Result<Page<PracticeSessionSummary>, RepositoryError>;
    async fn get_practice_session(
        &self,
        session_id: &str,
    ) -> Result<Option<PracticeSessionDetail>, RepositoryError>;
    async fn load_practice_context(
        &self,
        session_id: &str,
    ) -> Result<Option<PracticeContext>, RepositoryError>;
    async fn save_practice_answer(
        &self,
        plan: SaveAnswerPlan,
    ) -> Result<PracticeSessionDetail, RepositoryError>;
    async fn submit_practice_answers(
        &self,
        plan: SubmitPracticePlan,
    ) -> Result<SubmitPracticeOutcome, RepositoryError>;
    async fn pause_practice_session(
        &self,
        session_id: &str,
        now: i64,
    ) -> Result<PracticeSessionDetail, RepositoryError>;
    async fn resume_practice_session(
        &self,
        session_id: &str,
        now: i64,
    ) -> Result<PracticeSessionDetail, RepositoryError>;
    async fn finish_practice_session(
        &self,
        plan: FinishPracticePlan,
    ) -> Result<PracticeSessionDetail, RepositoryError>;
}
