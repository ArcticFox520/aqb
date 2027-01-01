use aqb_domain::content::{QuestionOption, QuestionVersionSnapshot, ScoringPoint};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::content::Page;

fn default_count() -> i64 {
    20
}

pub type PracticePage<T> = Page<T>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PracticeSelectionRequest {
    pub mode: String,
    pub bank_id: Option<String>,
    #[serde(default)]
    pub category_ids: Vec<String>,
    #[serde(default)]
    pub knowledge_point_ids: Vec<String>,
    #[serde(default)]
    pub types: Vec<String>,
    #[serde(default)]
    pub difficulties: Vec<String>,
    #[serde(default = "default_count")]
    pub count: i64,
    #[serde(default)]
    pub question_ids: Vec<String>,
    #[serde(default)]
    pub random_seed: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CreatePracticeRequest {
    #[serde(flatten)]
    pub selection: PracticeSelectionRequest,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PracticePreviewQuestion {
    pub question_id: String,
    pub question_type: String,
    pub difficulty: String,
    pub bank_id: String,
    pub score: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PracticePreview {
    pub valid: bool,
    pub mode: String,
    pub available: i64,
    pub requested: i64,
    pub selected_count: usize,
    pub missing_question_ids: Vec<String>,
    pub shortage: bool,
    pub random_seed: Option<u64>,
    pub questions: Vec<PracticePreviewQuestion>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, utoipa::ToSchema)]
pub struct PracticeSummary {
    pub question_count: i64,
    pub submitted_count: i64,
    pub confirmed_count: i64,
    pub pending_count: i64,
    pub failed_count: i64,
    pub attempt_count: i64,
    pub confirmed_score: f64,
    pub confirmed_max_score: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CropRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CompressOptions {
    pub max_side: Option<u32>,
    pub quality: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AttachmentView {
    pub id: String,
    pub answer_id: String,
    pub sort_order: i64,
    pub original_filename: String,
    pub mime_type: String,
    pub size_bytes: i64,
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
    pub has_processed: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AnswerView {
    pub id: String,
    pub question_id: String,
    pub question_version_id: String,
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
    pub attachments: Vec<AttachmentView>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct QuestionReveal {
    pub answer_json: Option<Value>,
    pub reference_answer: Option<String>,
    pub explanation: Option<String>,
    pub scoring_rubric: Vec<ScoringPoint>,
    pub final_score: Option<f64>,
    pub max_score: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PracticeSessionQuestion {
    pub index: i64,
    pub question_id: String,
    pub question_version_id: String,
    pub version_no: i64,
    pub score: f64,
    pub question_type: String,
    pub stem: String,
    pub options: Vec<QuestionOption>,
    pub difficulty: String,
    pub user: Option<AnswerView>,
    pub reveal: Option<QuestionReveal>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PracticeSessionDetail {
    pub id: String,
    pub session_type: String,
    pub mode: String,
    pub title: Option<String>,
    pub bank_id: Option<String>,
    pub exam_id: Option<String>,
    pub status: String,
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
    pub summary: PracticeSummary,
    pub questions: Vec<PracticeSessionQuestion>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PracticeSessionSummary {
    pub id: String,
    pub session_type: String,
    pub mode: String,
    pub title: Option<String>,
    pub bank_id: Option<String>,
    pub exam_id: Option<String>,
    pub status: String,
    pub question_count: i64,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub summary: PracticeSummary,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CreatePracticeResult {
    pub session: PracticeSessionDetail,
    pub created: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SaveAnswerRequest {
    pub question_id: String,
    pub answer_mode: String,
    pub answer_text: Option<String>,
    pub answer_json: Option<Value>,
    pub time_spent_ms: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SubmitPracticeRequest {
    #[serde(default)]
    pub question_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SubmittedAnswerView {
    pub answer_id: String,
    pub question_id: String,
    pub grading_status: String,
    pub final_score: Option<f64>,
    pub failure_code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SubmitPracticeResult {
    pub submitted: Vec<SubmittedAnswerView>,
    pub summary: PracticeSummary,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct FinishPracticeRequest {
    #[serde(default)]
    pub auto_submit: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct PracticeSessionFilter {
    pub session_type: Option<String>,
    pub status: Option<String>,
    pub bank_id: Option<String>,
    pub exam_id: Option<String>,
    pub page: i64,
    pub page_size: i64,
}

impl Default for PracticeSessionFilter {
    fn default() -> Self {
        Self {
            session_type: None,
            status: None,
            bank_id: None,
            exam_id: None,
            page: 1,
            page_size: 20,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct GradingFilter {
    pub status: Option<String>,
    pub method: Option<String>,
    pub session_id: Option<String>,
    pub session_type: Option<String>,
    pub exam_id: Option<String>,
    pub question_id: Option<String>,
    pub page: i64,
    pub page_size: i64,
}

impl Default for GradingFilter {
    fn default() -> Self {
        Self {
            status: None,
            method: None,
            session_id: None,
            session_type: None,
            exam_id: None,
            question_id: None,
            page: 1,
            page_size: 20,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct GradingListItem {
    pub grading_id: Option<String>,
    pub answer_id: String,
    pub question_id: String,
    pub session_id: String,
    pub session_type: String,
    pub exam_id: Option<String>,
    pub method: Option<String>,
    pub status: String,
    pub raw_score: Option<f64>,
    pub final_score: Option<f64>,
    pub max_score: Option<f64>,
    pub failure_code: Option<String>,
    pub failure_message: Option<String>,
    pub grading_job_id: Option<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct GradingAttachmentView {
    pub id: String,
    pub original_filename: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub rotation_degrees: i64,
    pub recognition_status: String,
    pub sort_order: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct GradingAdjustmentView {
    pub id: String,
    pub sequence: i64,
    pub before_score: f64,
    pub after_score: f64,
    pub reason: String,
    pub adjusted_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct GradingDetail {
    pub id: String,
    pub answer_id: String,
    pub question_id: String,
    pub question_version_id: String,
    pub session_id: String,
    pub session_type: String,
    pub exam_id: Option<String>,
    pub attempt_no: i64,
    pub is_current: bool,
    pub method: String,
    pub status: String,
    pub raw_score: Option<f64>,
    pub final_score: Option<f64>,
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
    pub job_id: Option<String>,
    pub decision_version: i64,
    pub confirmed_at: Option<i64>,
    pub rejected_at: Option<i64>,
    pub reject_reason: Option<String>,
    pub failure_code: Option<String>,
    pub failure_message: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub answer: AnswerView,
    pub question: QuestionVersionSnapshot,
    pub attachments: Vec<GradingAttachmentView>,
    pub adjustments: Vec<GradingAdjustmentView>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AdjustGradingRequest {
    pub score: f64,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RejectGradingRequest {
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct BatchConfirmRequest {
    #[serde(default)]
    pub grading_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct BatchConfirmFailure {
    pub grading_id: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct BatchConfirmResult {
    pub succeeded: Vec<String>,
    pub failed: Vec<BatchConfirmFailure>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct GradingActionResult {
    pub grading_id: String,
    pub answer_id: String,
    pub status: String,
    pub final_score: Option<f64>,
    pub max_score: f64,
    pub decision_version: i64,
    pub review_eligible: bool,
    pub confirmed_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RegradeGradingResult {
    pub grading_id: String,
    pub answer_id: String,
    pub job_id: String,
    pub grading_status: String,
    pub superseded_grading_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AttachmentUpload {
    pub filename: String,
    pub content_base64: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct UploadAttachmentsRequest {
    #[serde(default)]
    pub attachments: Vec<AttachmentUpload>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ProcessAttachmentRequest {
    #[serde(default)]
    pub rotation_degrees: i64,
    #[serde(default)]
    pub crop: Option<CropRect>,
    #[serde(default)]
    pub compress: Option<CompressOptions>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ReorderAttachmentsRequest {
    pub attachment_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct TriggerRecognitionRequest {
    #[serde(default)]
    pub attachment_ids: Option<Vec<String>>,
    #[serde(default)]
    pub method: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct TriggerRecognitionResult {
    pub job_id: String,
    pub recognition_status: String,
    pub attachment_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ConfirmRecognitionRequest {
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RecognitionConfirmResult {
    pub answer_id: String,
    pub recognition_status: String,
    pub answer_text: String,
    pub recognition_confirmed_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AttachmentContent {
    pub mime_type: String,
    pub content_base64: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RecognitionCapabilities {
    pub ocr_available: bool,
    pub ocr_message: Option<String>,
    pub vision_available: bool,
    pub vision_message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AnswerAttachmentsResult {
    pub answer_id: String,
    pub attachments: Vec<AttachmentView>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct MistakeFilter {
    pub mastered: Option<bool>,
    pub bank_id: Option<String>,
    pub question_type: Option<String>,
    pub page: i64,
    pub page_size: i64,
}

impl Default for MistakeFilter {
    fn default() -> Self {
        Self {
            mastered: None,
            bank_id: None,
            question_type: None,
            page: 1,
            page_size: 20,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MistakeItem {
    pub id: String,
    pub question_id: String,
    pub question_version_id: Option<String>,
    pub stem: String,
    pub question_type: String,
    pub difficulty: String,
    pub bank_id: String,
    pub wrong_count: i64,
    pub first_wrong_at: i64,
    pub last_wrong_at: i64,
    pub last_answer_id: Option<String>,
    pub last_grading_id: Option<String>,
    pub last_session_id: Option<String>,
    pub user_note: Option<String>,
    pub mastered: bool,
    pub mastered_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct UpdateMistakeRequest {
    pub mastered: Option<bool>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct FavoriteFilter {
    pub bank_id: Option<String>,
    pub question_type: Option<String>,
    pub question_id: Option<String>,
    pub page: i64,
    pub page_size: i64,
}

impl Default for FavoriteFilter {
    fn default() -> Self {
        Self {
            bank_id: None,
            question_type: None,
            question_id: None,
            page: 1,
            page_size: 20,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct FavoriteItem {
    pub id: String,
    pub question_id: String,
    pub question_version_id: String,
    pub stem: String,
    pub question_type: String,
    pub difficulty: String,
    pub bank_id: String,
    pub note: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CreateFavoriteRequest {
    pub question_id: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct UpdateFavoriteRequest {
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct ReviewFilter {
    pub status: Option<String>,
    pub due_before: Option<i64>,
    pub due_after: Option<i64>,
    pub due_only: Option<bool>,
    pub exclude_paused: Option<bool>,
    pub mastery_level: Option<i64>,
    pub knowledge_point_id: Option<String>,
    pub question_id: Option<String>,
    pub bank_id: Option<String>,
    pub page: i64,
    pub page_size: i64,
}

impl Default for ReviewFilter {
    fn default() -> Self {
        Self {
            status: None,
            due_before: None,
            due_after: None,
            due_only: None,
            exclude_paused: None,
            mastery_level: None,
            knowledge_point_id: None,
            question_id: None,
            bank_id: None,
            page: 1,
            page_size: 20,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ReviewItem {
    pub id: String,
    pub question_id: String,
    pub question_version_id: Option<String>,
    pub stem: String,
    pub question_type: String,
    pub difficulty: String,
    pub bank_id: String,
    pub due_at: i64,
    pub interval_days: f64,
    pub ease_factor: f64,
    pub repetitions: i64,
    pub lapses: i64,
    pub mastery_level: i64,
    pub last_reviewed_at: Option<i64>,
    pub last_quality: Option<i64>,
    pub last_answer_id: Option<String>,
    pub last_grading_id: Option<String>,
    pub status: String,
    pub manual_mastered: bool,
    pub manual_mastered_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Sm2Policy {
    pub initial_interval_days: f64,
    pub ease_default: f64,
    pub min_ease: f64,
    pub mastered_interval_days: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ReviewSummary {
    pub due_now: i64,
    pub due_today: i64,
    pub overdue: i64,
    pub next_due_at: Option<i64>,
    pub active_count: i64,
    pub paused_count: i64,
    pub mastered_count: i64,
    pub policy: Sm2Policy,
    pub include_exams: bool,
    pub timezone: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ReviewEventView {
    pub id: String,
    pub schedule_id: String,
    pub question_id: String,
    pub question_version_id: Option<String>,
    pub answer_id: Option<String>,
    pub grading_id: Option<String>,
    pub event_kind: String,
    pub event_key: String,
    pub quality: Option<i64>,
    pub interval_before: Option<f64>,
    pub ease_before: Option<f64>,
    pub repetitions_before: Option<i64>,
    pub lapses_before: Option<i64>,
    pub mastery_before: Option<i64>,
    pub status_before: Option<String>,
    pub interval_after: f64,
    pub ease_after: f64,
    pub repetitions_after: i64,
    pub lapses_after: i64,
    pub mastery_after: i64,
    pub status_after: String,
    pub due_after: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct ReviewEventFilter {
    pub schedules: Vec<String>,
    pub question_id: Option<String>,
    pub from_date: Option<String>,
    pub to_date: Option<String>,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ReviewDetail {
    pub review: ReviewItem,
    pub events: Vec<ReviewEventView>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CreateReviewSessionRequest {
    pub mode: String,
    #[serde(default)]
    pub question_ids: Vec<String>,
    #[serde(default)]
    pub knowledge_point_ids: Vec<String>,
    #[serde(default = "default_review_limit")]
    pub limit: i64,
    #[serde(default = "default_include_overdue")]
    pub include_overdue: bool,
}

fn default_review_limit() -> i64 {
    20
}

fn default_include_overdue() -> bool {
    true
}

impl Default for CreateReviewSessionRequest {
    fn default() -> Self {
        Self {
            mode: "due".to_owned(),
            question_ids: Vec::new(),
            knowledge_point_ids: Vec::new(),
            limit: default_review_limit(),
            include_overdue: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ReviewSessionResult {
    pub session: PracticeSessionDetail,
    pub created: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ExamQuestionInput {
    pub question_id: String,
    pub score: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ExamGroupInput {
    pub count: i64,
    pub score_each: f64,
    #[serde(default)]
    pub bank_ids: Vec<String>,
    #[serde(default)]
    pub category_ids: Vec<String>,
    #[serde(default)]
    pub knowledge_point_ids: Vec<String>,
    #[serde(default)]
    pub types: Vec<String>,
    #[serde(default)]
    pub difficulties: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CreateExamRequest {
    pub title: String,
    pub description: Option<String>,
    #[serde(default)]
    pub duration_minutes: i64,
    pub total_score: Option<f64>,
    pub publish: Option<bool>,
    #[serde(default)]
    pub questions: Vec<ExamQuestionInput>,
    #[serde(default)]
    pub groups: Vec<ExamGroupInput>,
    #[serde(default)]
    pub bank_ids: Vec<String>,
    pub random_seed: Option<u64>,
}

pub type UpdateExamRequest = CreateExamRequest;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ExamQuestionView {
    pub order_no: i64,
    pub question_id: String,
    pub question_version_id: String,
    pub score: f64,
    pub stem: String,
    pub question_type: String,
    pub difficulty: String,
    pub options: Vec<QuestionOption>,
    pub knowledge_points: Vec<aqb_domain::content::QuestionKnowledgePoint>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ExamSummary {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub status: String,
    pub assembly_mode: String,
    pub duration_minutes: i64,
    pub total_score: f64,
    pub question_count: i64,
    pub bank_ids: Vec<String>,
    pub has_attempts: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ExamAttemptSummary {
    pub id: String,
    pub exam_id: String,
    pub session_id: String,
    pub status: String,
    pub submit_reason: Option<String>,
    pub started_at: i64,
    pub deadline_at: i64,
    pub submitted_at: Option<i64>,
    pub duration_ms: Option<i64>,
    pub max_score: f64,
    pub raw_score: Option<f64>,
    pub confirmed_score: Option<f64>,
    pub confirmed_at: Option<i64>,
    pub pending_count: i64,
    pub failed_count: i64,
    pub rejected_count: i64,
    pub confirmed_count: i64,
    pub question_count: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ExamDetail {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub status: String,
    pub assembly_mode: String,
    pub duration_minutes: i64,
    pub total_score: f64,
    pub question_count: i64,
    pub bank_ids: Vec<String>,
    pub assembly_config: Option<Value>,
    pub questions: Vec<ExamQuestionView>,
    pub attempts: Vec<ExamAttemptSummary>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CreateExamResult {
    pub exam: ExamDetail,
    pub created: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct ExamFilter {
    pub status: Option<String>,
    pub page: i64,
    pub page_size: i64,
}

impl Default for ExamFilter {
    fn default() -> Self {
        Self {
            status: None,
            page: 1,
            page_size: 20,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct StartExamRequest {
    #[serde(default)]
    pub shuffle_questions: bool,
    pub random_seed: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct StartExamResult {
    pub attempt: ExamAttemptSummary,
    pub session: PracticeSessionDetail,
    pub created: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ExamAttemptDetail {
    pub attempt: ExamAttemptSummary,
    pub session: PracticeSessionDetail,
    pub revealed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct ExamAttemptFilter {
    pub exam_id: Option<String>,
    pub status: Option<String>,
    pub page: i64,
    pub page_size: i64,
}

impl Default for ExamAttemptFilter {
    fn default() -> Self {
        Self {
            exam_id: None,
            status: None,
            page: 1,
            page_size: 20,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SubmitExamResult {
    pub attempt: ExamAttemptSummary,
    pub session: PracticeSessionDetail,
    pub submitted: Vec<SubmittedAnswerView>,
    pub summary: PracticeSummary,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SweepExpiredExamsResult {
    pub processed: i64,
    pub attempt_ids: Vec<String>,
    pub elapsed_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LearningSettings {
    pub review_include_exams: bool,
    pub exam_auto_submit_on_timeout: bool,
    pub stats_timezone: String,
    pub stats_subjective_correct_ratio: f64,
}

pub type UpdateLearningSettingsRequest = LearningSettings;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct StatsQuery {
    pub from_date: Option<String>,
    pub to_date: Option<String>,
    pub bank_id: Option<String>,
    pub question_type: Option<String>,
    pub knowledge_point_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct StatsTrendsQuery {
    pub from_date: Option<String>,
    pub to_date: Option<String>,
    pub bank_id: Option<String>,
    pub question_type: Option<String>,
    pub knowledge_point_id: Option<String>,
    pub granularity: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct StatsBreakdownItem {
    pub key: String,
    pub label: Option<String>,
    pub answer_count: i64,
    pub correct_count: i64,
    pub wrong_count: i64,
    pub accuracy: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct StatsOverview {
    pub from_date: Option<String>,
    pub to_date: Option<String>,
    pub answer_count: i64,
    pub correct_count: i64,
    pub wrong_count: i64,
    pub accuracy: f64,
    pub attempt_count: i64,
    pub confirmed_score_sum: f64,
    pub max_score_sum: f64,
    pub score_rate: f64,
    pub practice_session_count: i64,
    pub review_session_count: i64,
    pub exam_count: i64,
    pub review_count: i64,
    pub study_duration_ms: i64,
    pub by_type: Vec<StatsBreakdownItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct StatsTrendPoint {
    pub date: String,
    pub answer_count: i64,
    pub correct_count: i64,
    pub wrong_count: i64,
    pub accuracy: f64,
    pub attempt_count: i64,
    pub confirmed_score_sum: f64,
    pub max_score_sum: f64,
    pub practice_session_count: i64,
    pub review_session_count: i64,
    pub exam_count: i64,
    pub review_count: i64,
    pub study_duration_ms: i64,
    pub by_type: Vec<StatsBreakdownItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct StatsTrends {
    pub granularity: String,
    pub from_date: String,
    pub to_date: String,
    pub points: Vec<StatsTrendPoint>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct StatsKnowledgePoints {
    pub items: Vec<StatsBreakdownItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct StatsMistakeDistribution {
    pub total: i64,
    pub unmastered: i64,
    pub mastered: i64,
    pub by_type: Vec<StatsBreakdownItem>,
    pub by_bank: Vec<StatsBreakdownItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct StatsStateView {
    pub timezone: String,
    pub subjective_correct_ratio: f64,
    pub caliber_version: i64,
    pub rebuilt_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct StatsRebuildResult {
    pub rows: i64,
    pub state: StatsStateView,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LearningSettingsView {
    pub settings: LearningSettings,
    pub sm2_policy: Sm2Policy,
    pub stats_state: StatsStateView,
}
