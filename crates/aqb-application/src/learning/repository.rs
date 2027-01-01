use std::collections::HashMap;

use aqb_domain::content::QuestionVersionSnapshot;
use aqb_domain::{QuestionCandidate, QuestionRef};
use async_trait::async_trait;
use serde_json::Value;

use crate::content::Page;
use crate::jobs::JobFence;
use crate::repositories::RepositoryError;

use super::dto::{
    CompressOptions, CropRect, GradingActionResult, GradingDetail, GradingFilter, GradingListItem,
    PracticeSessionDetail, PracticeSessionFilter, PracticeSessionSummary, RecognitionConfirmResult,
    RegradeGradingResult, SubmitPracticeResult, TriggerRecognitionResult,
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
    pub attachments: Vec<AttachmentRecord>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AttachmentRecord {
    pub id: String,
    pub answer_id: String,
    pub sort_order: i64,
    pub original_filename: String,
    pub original_relative_path: String,
    pub processed_relative_path: Option<String>,
    pub mime_type: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub rotation_degrees: i64,
    pub crop: Option<CropRect>,
    pub compress: Option<CompressOptions>,
    pub recognition_status: String,
    pub ocr_text: Option<String>,
    pub ocr_confidence: Option<f64>,
    pub recognition_source: Option<String>,
    pub recognition_job_id: Option<String>,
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
    AiQueued {
        job_kind: String,
        job_payload: Value,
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

#[derive(Debug, Clone, PartialEq)]
pub struct AnswerGradingContext {
    pub answer: PracticeAnswerRecord,
    pub snapshot: QuestionVersionSnapshot,
    pub session_id: String,
    pub session_type: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum GradingAction {
    Confirm,
    Adjust { score: f64, reason: String },
    Reject { reason: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct AttachmentActionContext {
    pub answer: PracticeAnswerRecord,
    pub session_type: String,
    pub session_status: String,
    pub exam_status: Option<String>,
    pub exam_deadline_at: Option<i64>,
    pub active_recognition_job_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewAttachment {
    pub original_filename: String,
    pub original_relative_path: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AddAttachmentsPlan {
    pub answer_id: String,
    pub attachments: Vec<NewAttachment>,
    pub now: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UpdateAttachmentProcessingPlan {
    pub answer_id: String,
    pub attachment_id: String,
    pub processed_relative_path: String,
    pub width: i64,
    pub height: i64,
    pub rotation_degrees: i64,
    pub crop: Option<CropRect>,
    pub compress: Option<CompressOptions>,
    pub now: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecognitionTriggerPlan {
    pub answer_id: String,
    pub attachment_ids: Vec<String>,
    pub job_payload: Value,
    pub now: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConfirmRecognitionPlan {
    pub answer_id: String,
    pub text: String,
    pub now: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AttachmentRecognitionOutcome {
    pub attachment_id: String,
    pub text: Option<String>,
    pub confidence: Option<f64>,
    pub source: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecognitionProposal {
    pub fence: JobFence,
    pub answer_id: String,
    pub results: Vec<AttachmentRecognitionOutcome>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GradingActionPlan {
    pub grading_id: String,
    pub action: GradingAction,
    pub now: i64,
    pub idempotency: Option<IdempotencyRequest>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RegradeGradingPlan {
    pub grading_id: String,
    pub job_kind: String,
    pub job_payload: Value,
    pub now: i64,
    pub idempotency: Option<IdempotencyRequest>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AiGradingProposal {
    pub fence: JobFence,
    pub answer_id: String,
    pub question_id: String,
    pub raw_score: f64,
    pub max_score: f64,
    pub scoring_points: Option<Value>,
    pub reason: Option<String>,
    pub loss_reason: Option<String>,
    pub reference_answer: Option<String>,
    pub suggestions: Option<String>,
    pub confidence: Option<f64>,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub provider_name: Option<String>,
    pub model_name: Option<String>,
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
    async fn load_answer_grading_context(
        &self,
        answer_id: &str,
    ) -> Result<Option<AnswerGradingContext>, RepositoryError>;
    async fn finalize_ai_grading(&self, proposal: AiGradingProposal)
        -> Result<(), RepositoryError>;
    async fn list_gradings(
        &self,
        filter: &GradingFilter,
    ) -> Result<Page<GradingListItem>, RepositoryError>;
    async fn get_grading_detail(
        &self,
        grading_id: &str,
    ) -> Result<Option<GradingDetail>, RepositoryError>;
    async fn apply_grading_action(
        &self,
        plan: GradingActionPlan,
    ) -> Result<GradingActionResult, RepositoryError>;
    async fn regrade_grading(
        &self,
        plan: RegradeGradingPlan,
    ) -> Result<RegradeGradingResult, RepositoryError>;
    async fn load_attachment_action_context(
        &self,
        answer_id: &str,
    ) -> Result<Option<AttachmentActionContext>, RepositoryError>;
    async fn add_attachments(
        &self,
        plan: AddAttachmentsPlan,
    ) -> Result<PracticeAnswerRecord, RepositoryError>;
    async fn reorder_attachments(
        &self,
        answer_id: &str,
        attachment_ids: &[String],
        now: i64,
    ) -> Result<PracticeAnswerRecord, RepositoryError>;
    async fn delete_attachment(
        &self,
        answer_id: &str,
        attachment_id: &str,
        now: i64,
    ) -> Result<PracticeAnswerRecord, RepositoryError>;
    async fn update_attachment_processing(
        &self,
        plan: UpdateAttachmentProcessingPlan,
    ) -> Result<PracticeAnswerRecord, RepositoryError>;
    async fn load_attachment(
        &self,
        attachment_id: &str,
    ) -> Result<Option<AttachmentRecord>, RepositoryError>;
    async fn trigger_recognition(
        &self,
        plan: RecognitionTriggerPlan,
    ) -> Result<TriggerRecognitionResult, RepositoryError>;
    async fn confirm_recognition(
        &self,
        plan: ConfirmRecognitionPlan,
    ) -> Result<RecognitionConfirmResult, RepositoryError>;
    async fn finalize_recognition(
        &self,
        proposal: RecognitionProposal,
    ) -> Result<(), RepositoryError>;
}
