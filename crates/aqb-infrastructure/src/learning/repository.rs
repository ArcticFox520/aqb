// sqlx transactions require explicit reborrowing as a connection for query executors.
#![allow(clippy::explicit_auto_deref)]

use std::collections::{HashMap, HashSet};

use aqb_application::content::Page;
use aqb_application::learning::{
    AddAttachmentsPlan, AiGradingProposal, AnswerGradingContext, AnswerSubmissionPlan,
    AttachmentActionContext, AttachmentRecord, AttachmentView, CompressOptions,
    ConfirmRecognitionPlan, CreateExamPlan, CreateExamResult, CreatePracticeOutcome,
    CreatePracticePlan, CropRect, ExamAttemptDetail, ExamAttemptFilter, ExamAttemptSummary,
    ExamDetail, ExamFilter, ExamMissingAnswer, ExamQuestionPlan, ExamSummary, FavoriteFilter,
    FavoriteItem, FinishPracticePlan, GradingAction, GradingActionPlan, GradingActionResult,
    GradingAdjustmentView, GradingAttachmentView, GradingDetail, GradingFilter, GradingListItem,
    GradingOutcome, IdempotencyRecord, LearningRepository, LearningSettings, MistakeFilter,
    MistakeItem, NewAttachment, PracticeAnswerRecord, PracticeContext, PracticeSessionDetail,
    PracticeSessionFilter, PracticeSessionQuestion, PracticeSessionSummary, PracticeSummary,
    QuestionReveal, RecognitionConfirmResult, RecognitionProposal, RecognitionTriggerPlan,
    RegradeGradingPlan, RegradeGradingResult, ReviewAction, ReviewActionPlan, ReviewEventQuery,
    ReviewEventView, ReviewFilter, ReviewItem, ReviewSummary, SaveAnswerPlan, Sm2Policy,
    StartExamPlan, StartExamResult, StatsBreakdownItem, StatsKnowledgePoints,
    StatsMistakeDistribution, StatsOverview, StatsQuery, StatsRebuildResult, StatsStateView,
    StatsTrendPoint, StatsTrends, StatsTrendsQuery, SubmitExamResult, SubmitPracticeOutcome,
    SubmitPracticePlan, SubmitPracticeResult, SubmittedAnswerView, TriggerRecognitionResult,
    UpdateAttachmentProcessingPlan, UpdateExamPlan,
};
use aqb_application::repositories::RepositoryError;
use aqb_domain::content::QuestionVersionSnapshot;
use aqb_domain::{
    quality_for_ratio, recompute_review, AnswerMode, Difficulty, QuestionCandidate, QuestionRef,
    QuestionType, ReviewInput, SeededRng,
};
use async_trait::async_trait;
use serde_json::Value;
use sqlx::{FromRow, SqliteConnection};
use uuid::Uuid;

use crate::repositories::database_error;
use crate::Database;

type StatsUnitRow = (String, String, i64, i64, String, String, f64, f64);
type StatsSessionRow = (String, Option<String>, i64, i64, String, Option<String>);
type MistakeExistingRow = (String, Option<String>, i64, Option<i64>, i64);
type ReviewScheduleExistingRow = (String, String, f64, f64, i64, i64, i64, i64, Option<i64>);
type AnswerRecognitionRow = (String, i64, String, Option<String>, Option<String>);

#[derive(Clone)]
pub struct SqliteLearningRepository {
    database: Database,
}

impl SqliteLearningRepository {
    pub fn new(database: Database) -> Self {
        Self { database }
    }
}

#[derive(FromRow)]
struct CandidateRow {
    id: String,
    bank_id: String,
    category_id: Option<String>,
    category_sort_order: Option<i64>,
    created_at: i64,
    #[sqlx(rename = "type")]
    question_type: String,
    difficulty: String,
    default_score: f64,
}

#[derive(FromRow)]
struct SessionRow {
    id: String,
    session_type: String,
    mode: String,
    title: Option<String>,
    bank_id: Option<String>,
    exam_id: Option<String>,
    status: String,
    question_refs_json: String,
    question_count: i64,
    current_index: i64,
    started_at: i64,
    last_activity_at: i64,
    paused_at: Option<i64>,
    finished_at: Option<i64>,
    active_duration_ms: i64,
    active_since: Option<i64>,
    created_at: i64,
    updated_at: i64,
}

#[derive(FromRow)]
struct AnswerRow {
    id: String,
    session_id: String,
    question_id: String,
    question_version_id: String,
    question_index: i64,
    attempt_no: i64,
    submission_status: String,
    grading_status: String,
    answer_mode: String,
    answer_text: Option<String>,
    answer_json: Option<String>,
    recognition_status: String,
    recognized_text: Option<String>,
    recognition_job_id: Option<String>,
    grading_job_id: Option<String>,
    is_latest: i64,
    time_spent_ms: Option<i64>,
    submitted_at: Option<i64>,
    created_at: i64,
    updated_at: i64,
}

#[derive(FromRow)]
struct AttachmentRow {
    id: String,
    answer_id: String,
    sort_order: i64,
    original_filename: String,
    original_relative_path: String,
    processed_relative_path: Option<String>,
    mime_type: String,
    size_bytes: i64,
    sha256: String,
    width: Option<i64>,
    height: Option<i64>,
    rotation_degrees: i64,
    crop_json: Option<String>,
    compress_json: Option<String>,
    recognition_status: String,
    ocr_text: Option<String>,
    ocr_confidence: Option<f64>,
    recognition_source: Option<String>,
    recognition_job_id: Option<String>,
    created_at: i64,
    updated_at: i64,
}

#[derive(FromRow)]
struct GradingRow {
    status: String,
    final_score: Option<f64>,
    max_score: f64,
}

#[derive(FromRow)]
struct ConfirmedRow {
    question_id: String,
    final_score: f64,
    max_score: f64,
}

#[derive(FromRow)]
struct LatestStatusRow {
    submission_status: String,
    grading_status: String,
}

#[derive(FromRow)]
struct GradingRecordRow {
    id: String,
    answer_id: String,
    question_id: String,
    attempt_no: i64,
    is_current: i64,
    method: String,
    status: String,
    raw_score: Option<f64>,
    final_score: Option<f64>,
    max_score: f64,
    scoring_points_json: Option<String>,
    reason: Option<String>,
    loss_reason: Option<String>,
    reference_answer: Option<String>,
    suggestions: Option<String>,
    confidence: Option<f64>,
    provider_id: Option<String>,
    model_id: Option<String>,
    provider_name: Option<String>,
    model_name: Option<String>,
    job_id: Option<String>,
    decision_version: i64,
    confirmed_at: Option<i64>,
    rejected_at: Option<i64>,
    reject_reason: Option<String>,
    failure_code: Option<String>,
    failure_message: Option<String>,
    created_at: i64,
    updated_at: i64,
}

#[derive(FromRow)]
struct GradingListRow {
    grading_id: String,
    answer_id: String,
    question_id: String,
    session_id: String,
    session_type: String,
    exam_id: Option<String>,
    method: String,
    status: String,
    raw_score: Option<f64>,
    final_score: Option<f64>,
    max_score: f64,
    failure_code: Option<String>,
    failure_message: Option<String>,
    job_id: Option<String>,
    updated_at: i64,
}

#[derive(FromRow)]
struct QueuedGradingRow {
    answer_id: String,
    session_id: String,
    question_id: String,
    session_type: String,
    exam_id: Option<String>,
    grading_status: String,
    grading_job_id: Option<String>,
    updated_at: i64,
    question_refs_json: String,
}

#[derive(FromRow)]
struct GradingAttachmentRow {
    id: String,
    original_filename: String,
    mime_type: String,
    size_bytes: i64,
    width: Option<i64>,
    height: Option<i64>,
    rotation_degrees: i64,
    recognition_status: String,
    sort_order: i64,
}

#[derive(FromRow)]
struct MistakeRow {
    id: String,
    question_id: String,
    question_version_id: Option<String>,
    stem: String,
    question_type: String,
    difficulty: String,
    bank_id: String,
    wrong_count: i64,
    first_wrong_at: i64,
    last_wrong_at: i64,
    last_answer_id: Option<String>,
    last_grading_id: Option<String>,
    last_session_id: Option<String>,
    user_note: Option<String>,
    mastered: i64,
    mastered_at: Option<i64>,
    created_at: i64,
    updated_at: i64,
}

#[derive(FromRow)]
struct FavoriteRow {
    id: String,
    question_id: String,
    question_version_id: String,
    stem: String,
    question_type: String,
    difficulty: String,
    bank_id: String,
    note: Option<String>,
    created_at: i64,
    updated_at: i64,
}

#[derive(FromRow)]
struct ReviewRow {
    id: String,
    question_id: String,
    question_version_id: Option<String>,
    stem: String,
    question_type: String,
    difficulty: String,
    bank_id: String,
    due_at: i64,
    interval_days: f64,
    ease_factor: f64,
    repetitions: i64,
    lapses: i64,
    mastery_level: i64,
    last_reviewed_at: Option<i64>,
    last_quality: Option<i64>,
    last_answer_id: Option<String>,
    last_grading_id: Option<String>,
    status: String,
    manual_mastered: i64,
    manual_mastered_at: Option<i64>,
    created_at: i64,
    updated_at: i64,
    snapshot_json: Option<String>,
}

#[derive(FromRow)]
struct ReviewEventRow {
    id: String,
    schedule_id: String,
    question_id: String,
    question_version_id: Option<String>,
    answer_id: Option<String>,
    grading_id: Option<String>,
    event_kind: String,
    event_key: String,
    quality: Option<i64>,
    interval_before: Option<f64>,
    ease_before: Option<f64>,
    repetitions_before: Option<i64>,
    lapses_before: Option<i64>,
    mastery_before: Option<i64>,
    status_before: Option<String>,
    interval_after: f64,
    ease_after: f64,
    repetitions_after: i64,
    lapses_after: i64,
    mastery_after: i64,
    status_after: String,
    due_after: i64,
    created_at: i64,
}

#[derive(FromRow)]
struct ReviewScheduleStateRow {
    id: String,
    question_id: String,
    question_version_id: Option<String>,
    due_at: i64,
    interval_days: f64,
    ease_factor: f64,
    repetitions: i64,
    lapses: i64,
    mastery_level: i64,
    status: String,
    manual_mastered: i64,
    manual_mastered_at: Option<i64>,
}

#[derive(FromRow)]
struct ExamRow {
    id: String,
    title: String,
    description: Option<String>,
    status: String,
    assembly_mode: String,
    assembly_config_json: Option<String>,
    duration_minutes: i64,
    total_score: f64,
    question_count: i64,
    bank_ids_json: Option<String>,
    created_at: i64,
    updated_at: i64,
    has_attempts: i64,
}

#[derive(FromRow)]
struct ExamQuestionRow {
    order_no: i64,
    question_id: String,
    question_version_id: String,
    score: f64,
    snapshot_json: String,
}

#[derive(FromRow)]
struct ExamRefRow {
    question_id: String,
    question_version_id: String,
    version_no: i64,
    score: f64,
}

#[derive(FromRow)]
struct ExamAttemptRow {
    id: String,
    exam_id: String,
    session_id: String,
    status: String,
    submit_reason: Option<String>,
    started_at: i64,
    deadline_at: i64,
    submitted_at: Option<i64>,
    duration_ms: Option<i64>,
    max_score: f64,
    raw_score: Option<f64>,
    confirmed_score: Option<f64>,
    confirmed_at: Option<i64>,
    pending_count: i64,
    failed_count: i64,
    rejected_count: i64,
    confirmed_count: i64,
    question_count: i64,
    created_at: i64,
    updated_at: i64,
}

#[derive(FromRow)]
struct GradingAdjustmentRow {
    id: String,
    sequence: i64,
    before_score: f64,
    after_score: f64,
    reason: String,
    adjusted_at: i64,
}

async fn load_idempotency(
    conn: &mut SqliteConnection,
    scope: &str,
    key: &str,
) -> Result<Option<IdempotencyRecord>, RepositoryError> {
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT request_hash, response_json FROM request_idempotency \
         WHERE scope = ? AND idempotency_key = ?",
    )
    .bind(scope)
    .bind(key)
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)?;
    Ok(row.map(|(request_hash, response_json)| IdempotencyRecord {
        request_hash,
        response_json,
    }))
}

async fn insert_idempotency(
    conn: &mut SqliteConnection,
    scope: &str,
    key: &str,
    request_hash: &str,
    response_json: &str,
    now: i64,
) -> Result<(), RepositoryError> {
    sqlx::query(
        "INSERT INTO request_idempotency \
         (scope, idempotency_key, request_hash, response_json, created_at) \
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(scope)
    .bind(key)
    .bind(request_hash)
    .bind(response_json)
    .bind(now)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    Ok(())
}

fn parse_refs(raw: &str) -> Result<Vec<QuestionRef>, RepositoryError> {
    serde_json::from_str(raw).map_err(|error| RepositoryError::InvalidData(error.to_string()))
}

fn parse_answer_json(raw: Option<String>) -> Result<Option<Value>, RepositoryError> {
    raw.map(|raw| serde_json::from_str(&raw))
        .transpose()
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))
}

async fn session_row(
    conn: &mut SqliteConnection,
    session_id: &str,
) -> Result<Option<SessionRow>, RepositoryError> {
    sqlx::query_as::<_, SessionRow>(
        "SELECT id, session_type, mode, title, bank_id, exam_id, status, question_refs_json, \
                question_count, current_index, started_at, last_activity_at, paused_at, \
                finished_at, active_duration_ms, active_since, created_at, updated_at \
         FROM practice_sessions WHERE id = ?",
    )
    .bind(session_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)
}

async fn snapshots_for(
    conn: &mut SqliteConnection,
    refs: &[QuestionRef],
) -> Result<HashMap<String, QuestionVersionSnapshot>, RepositoryError> {
    let mut snapshots = HashMap::new();
    for reference in refs {
        if snapshots.contains_key(&reference.question_version_id) {
            continue;
        }
        let raw: Option<(String,)> =
            sqlx::query_as("SELECT snapshot_json FROM question_versions WHERE id = ?")
                .bind(&reference.question_version_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(database_error)?;
        let Some((raw,)) = raw else {
            return Err(RepositoryError::InvalidData("题目版本快照缺失".to_owned()));
        };
        let snapshot: QuestionVersionSnapshot = serde_json::from_str(&raw)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        snapshots.insert(reference.question_version_id.clone(), snapshot);
    }
    Ok(snapshots)
}

async fn latest_answer_rows(
    conn: &mut SqliteConnection,
    session_id: &str,
) -> Result<Vec<AnswerRow>, RepositoryError> {
    sqlx::query_as::<_, AnswerRow>(
        "SELECT id, session_id, question_id, question_version_id, question_index, attempt_no, \
                submission_status, grading_status, answer_mode, answer_text, answer_json, \
                recognition_status, recognized_text, recognition_job_id, grading_job_id, \
                is_latest, time_spent_ms, submitted_at, created_at, updated_at \
         FROM practice_answers WHERE session_id = ? AND is_latest = 1 \
         ORDER BY question_index ASC, created_at ASC",
    )
    .bind(session_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(database_error)
}

fn practice_answer_record(
    row: &AnswerRow,
    attachments: Vec<AttachmentRecord>,
) -> Result<PracticeAnswerRecord, RepositoryError> {
    let view = answer_view(row, attachments)?;
    Ok(PracticeAnswerRecord {
        id: view.id,
        session_id: row.session_id.clone(),
        question_id: view.question_id,
        question_version_id: view.question_version_id,
        question_index: row.question_index,
        attempt_no: view.attempt_no,
        submission_status: view.submission_status,
        grading_status: view.grading_status,
        answer_mode: view.answer_mode,
        answer_text: view.answer_text,
        answer_json: view.answer_json,
        recognition_status: view.recognition_status,
        recognized_text: view.recognized_text,
        recognition_job_id: view.recognition_job_id,
        grading_job_id: view.grading_job_id,
        is_latest: view.is_latest,
        time_spent_ms: view.time_spent_ms,
        submitted_at: view.submitted_at,
        created_at: view.created_at,
        updated_at: view.updated_at,
        attachments: view.attachments,
    })
}

fn answer_view(
    row: &AnswerRow,
    attachments: Vec<AttachmentRecord>,
) -> Result<PracticeAnswerRecordView, RepositoryError> {
    Ok(PracticeAnswerRecordView {
        id: row.id.clone(),
        question_id: row.question_id.clone(),
        question_version_id: row.question_version_id.clone(),
        attempt_no: row.attempt_no,
        submission_status: row.submission_status.clone(),
        grading_status: row.grading_status.clone(),
        answer_mode: row.answer_mode.clone(),
        answer_text: row.answer_text.clone(),
        answer_json: parse_answer_json(row.answer_json.clone())?,
        recognition_status: row.recognition_status.clone(),
        recognized_text: row.recognized_text.clone(),
        recognition_job_id: row.recognition_job_id.clone(),
        grading_job_id: row.grading_job_id.clone(),
        is_latest: row.is_latest != 0,
        time_spent_ms: row.time_spent_ms,
        submitted_at: row.submitted_at,
        created_at: row.created_at,
        updated_at: row.updated_at,
        attachments,
    })
}

struct PracticeAnswerRecordView {
    id: String,
    question_id: String,
    question_version_id: String,
    attempt_no: i64,
    submission_status: String,
    grading_status: String,
    answer_mode: String,
    answer_text: Option<String>,
    answer_json: Option<Value>,
    recognition_status: String,
    recognized_text: Option<String>,
    recognition_job_id: Option<String>,
    grading_job_id: Option<String>,
    is_latest: bool,
    time_spent_ms: Option<i64>,
    submitted_at: Option<i64>,
    created_at: i64,
    updated_at: i64,
    attachments: Vec<AttachmentRecord>,
}

impl From<PracticeAnswerRecordView> for aqb_application::learning::AnswerView {
    fn from(value: PracticeAnswerRecordView) -> Self {
        Self {
            id: value.id,
            question_id: value.question_id,
            question_version_id: value.question_version_id,
            attempt_no: value.attempt_no,
            submission_status: value.submission_status,
            grading_status: value.grading_status,
            answer_mode: value.answer_mode,
            answer_text: value.answer_text,
            answer_json: value.answer_json,
            recognition_status: value.recognition_status,
            recognized_text: value.recognized_text,
            recognition_job_id: value.recognition_job_id,
            grading_job_id: value.grading_job_id,
            is_latest: value.is_latest,
            time_spent_ms: value.time_spent_ms,
            submitted_at: value.submitted_at,
            created_at: value.created_at,
            updated_at: value.updated_at,
            attachments: value.attachments.into_iter().map(attachment_view).collect(),
        }
    }
}

fn attachment_view(record: AttachmentRecord) -> AttachmentView {
    AttachmentView {
        id: record.id,
        answer_id: record.answer_id,
        sort_order: record.sort_order,
        original_filename: record.original_filename,
        mime_type: record.mime_type,
        size_bytes: record.size_bytes,
        width: record.width,
        height: record.height,
        rotation_degrees: record.rotation_degrees,
        crop: record.crop,
        compress: record.compress,
        recognition_status: record.recognition_status,
        ocr_text: record.ocr_text,
        ocr_confidence: record.ocr_confidence,
        recognition_source: record.recognition_source,
        recognition_job_id: record.recognition_job_id,
        has_processed: record.processed_relative_path.is_some(),
        created_at: record.created_at,
        updated_at: record.updated_at,
    }
}

async fn attachments_for_answer(
    conn: &mut SqliteConnection,
    answer_id: &str,
) -> Result<Vec<AttachmentRecord>, RepositoryError> {
    let rows = sqlx::query_as::<_, AttachmentRow>(
        "SELECT id, answer_id, sort_order, original_filename, original_relative_path, \
                processed_relative_path, mime_type, size_bytes, sha256, width, height, \
                rotation_degrees, crop_json, compress_json, recognition_status, ocr_text, \
                ocr_confidence, recognition_source, recognition_job_id, created_at, updated_at \
         FROM answer_attachments WHERE answer_id = ? AND deleted_at IS NULL \
         ORDER BY sort_order ASC, id ASC",
    )
    .bind(answer_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(database_error)?;
    rows.into_iter()
        .map(attachment_record)
        .collect::<Result<Vec<_>, _>>()
}

async fn attachments_by_session(
    conn: &mut SqliteConnection,
    session_id: &str,
) -> Result<HashMap<String, Vec<AttachmentRecord>>, RepositoryError> {
    let rows = sqlx::query_as::<_, AttachmentRow>(
        "SELECT a.id, a.answer_id, a.sort_order, a.original_filename, a.original_relative_path, \
                a.processed_relative_path, a.mime_type, a.size_bytes, a.sha256, a.width, a.height, \
                a.rotation_degrees, a.crop_json, a.compress_json, a.recognition_status, a.ocr_text, \
                a.ocr_confidence, a.recognition_source, a.recognition_job_id, a.created_at, \
                a.updated_at \
         FROM answer_attachments a JOIN practice_answers p ON p.id = a.answer_id \
         WHERE p.session_id = ? AND a.deleted_at IS NULL \
         ORDER BY a.answer_id ASC, a.sort_order ASC, a.id ASC",
    )
    .bind(session_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(database_error)?;
    let mut map: HashMap<String, Vec<AttachmentRecord>> = HashMap::new();
    for row in rows {
        let record = attachment_record(row)?;
        map.entry(record.answer_id.clone())
            .or_default()
            .push(record);
    }
    Ok(map)
}

fn attachment_record(row: AttachmentRow) -> Result<AttachmentRecord, RepositoryError> {
    let crop = row
        .crop_json
        .as_deref()
        .map(serde_json::from_str::<CropRect>)
        .transpose()
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
    let compress = row
        .compress_json
        .as_deref()
        .map(serde_json::from_str::<CompressOptions>)
        .transpose()
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
    Ok(AttachmentRecord {
        id: row.id,
        answer_id: row.answer_id,
        sort_order: row.sort_order,
        original_filename: row.original_filename,
        original_relative_path: row.original_relative_path,
        processed_relative_path: row.processed_relative_path,
        mime_type: row.mime_type,
        size_bytes: row.size_bytes,
        sha256: row.sha256,
        width: row.width,
        height: row.height,
        rotation_degrees: row.rotation_degrees,
        crop,
        compress,
        recognition_status: row.recognition_status,
        ocr_text: row.ocr_text,
        ocr_confidence: row.ocr_confidence,
        recognition_source: row.recognition_source,
        recognition_job_id: row.recognition_job_id,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

async fn current_grading(
    conn: &mut SqliteConnection,
    answer_id: &str,
) -> Result<Option<GradingRow>, RepositoryError> {
    sqlx::query_as::<_, GradingRow>(
        "SELECT status, final_score, max_score FROM grading_records \
         WHERE answer_id = ? AND is_current = 1",
    )
    .bind(answer_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)
}

async fn practice_summary(
    conn: &mut SqliteConnection,
    session_id: &str,
    question_count: i64,
) -> Result<PracticeSummary, RepositoryError> {
    let confirmed = sqlx::query_as::<_, ConfirmedRow>(
        "SELECT a.question_id, g.final_score, g.max_score \
         FROM practice_answers a \
         JOIN grading_records g ON g.answer_id = a.id AND g.is_current = 1 \
         WHERE a.session_id = ? AND g.status = 'confirmed' \
         ORDER BY a.question_id ASC, a.attempt_no DESC",
    )
    .bind(session_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(database_error)?;
    let mut seen = HashSet::new();
    let mut confirmed_count = 0_i64;
    let mut confirmed_score = 0.0;
    let mut confirmed_max_score = 0.0;
    for row in confirmed {
        if seen.insert(row.question_id) {
            confirmed_count += 1;
            confirmed_score += row.final_score;
            confirmed_max_score += row.max_score;
        }
    }
    let latest = sqlx::query_as::<_, LatestStatusRow>(
        "SELECT submission_status, grading_status FROM practice_answers \
         WHERE session_id = ? AND is_latest = 1",
    )
    .bind(session_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(database_error)?;
    let mut submitted_count = 0_i64;
    let mut pending_count = 0_i64;
    let mut failed_count = 0_i64;
    for row in latest {
        if row.submission_status != "submitted" {
            continue;
        }
        submitted_count += 1;
        match row.grading_status.as_str() {
            "queued" | "grading" | "pending_confirmation" => pending_count += 1,
            "failed" => failed_count += 1,
            _ => {}
        }
    }
    let attempt_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM practice_answers WHERE session_id = ? AND submission_status = 'submitted'",
    )
    .bind(session_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(database_error)?;
    Ok(PracticeSummary {
        question_count,
        submitted_count,
        confirmed_count,
        pending_count,
        failed_count,
        attempt_count,
        confirmed_score: round6(confirmed_score),
        confirmed_max_score: round6(confirmed_max_score),
    })
}

fn round6(value: f64) -> f64 {
    (value * 1_000_000.0).round() / 1_000_000.0
}

async fn detail_conn(
    conn: &mut SqliteConnection,
    session_id: &str,
) -> Result<Option<PracticeSessionDetail>, RepositoryError> {
    let Some(row) = session_row(conn, session_id).await? else {
        return Ok(None);
    };
    let refs = parse_refs(&row.question_refs_json)?;
    let snapshots = snapshots_for(conn, &refs).await?;
    let answers = latest_answer_rows(conn, session_id).await?;
    let mut attachments = attachments_by_session(conn, session_id).await?;
    let mut answer_by_question = HashMap::new();
    for answer in &answers {
        answer_by_question.insert(answer.question_id.clone(), answer);
    }
    let exam_attempt_status = if row.session_type == "exam" {
        exam_attempt_status_conn(conn, session_id).await?
    } else {
        None
    };
    let mut summary = practice_summary(conn, session_id, row.question_count).await?;
    trim_hidden_exam_scores(
        &row.session_type,
        exam_attempt_status.as_deref(),
        &mut summary,
    );
    let mut questions = Vec::with_capacity(refs.len());
    for (index, reference) in refs.iter().enumerate() {
        let snapshot = snapshots
            .get(&reference.question_version_id)
            .ok_or_else(|| RepositoryError::InvalidData("题目版本快照缺失".to_owned()))?;
        let answer = answer_by_question.get(&reference.question_id).copied();
        let grading = if let Some(answer) = answer {
            current_grading(conn, &answer.id).await?
        } else {
            None
        };
        let reveal_allowed =
            row.session_type != "exam" || exam_attempt_status.as_deref() == Some("confirmed");
        let reveal = if reveal_allowed
            && answer.is_some_and(|answer| answer.submission_status == "submitted")
        {
            Some(QuestionReveal {
                answer_json: snapshot.answer_json.clone(),
                reference_answer: snapshot.reference_answer.clone(),
                explanation: snapshot.explanation.clone(),
                scoring_rubric: snapshot.scoring_rubric.clone(),
                final_score: grading
                    .as_ref()
                    .filter(|grading| grading.status == "confirmed")
                    .and_then(|grading| grading.final_score),
                max_score: grading
                    .as_ref()
                    .map(|grading| grading.max_score)
                    .or(Some(reference.score)),
            })
        } else {
            None
        };
        let user = answer
            .map(|answer| {
                let answer_attachments = attachments.remove(&answer.id).unwrap_or_default();
                answer_view(answer, answer_attachments).map(Into::into)
            })
            .transpose()?;
        questions.push(PracticeSessionQuestion {
            index: index as i64,
            question_id: reference.question_id.clone(),
            question_version_id: reference.question_version_id.clone(),
            version_no: reference.version_no,
            score: reference.score,
            question_type: snapshot.question_type.as_str().to_owned(),
            stem: snapshot.stem.clone(),
            options: snapshot.options.clone(),
            difficulty: snapshot.difficulty.as_str().to_owned(),
            user,
            reveal,
        });
    }
    Ok(Some(PracticeSessionDetail {
        id: row.id,
        session_type: row.session_type,
        mode: row.mode,
        title: row.title,
        bank_id: row.bank_id,
        exam_id: row.exam_id,
        status: row.status,
        question_count: row.question_count,
        current_index: row.current_index,
        started_at: row.started_at,
        last_activity_at: row.last_activity_at,
        paused_at: row.paused_at,
        finished_at: row.finished_at,
        active_duration_ms: row.active_duration_ms,
        active_since: row.active_since,
        created_at: row.created_at,
        updated_at: row.updated_at,
        summary,
        questions,
    }))
}

async fn exam_attempt_status_conn(
    conn: &mut SqliteConnection,
    session_id: &str,
) -> Result<Option<String>, RepositoryError> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT status FROM exam_attempts WHERE session_id = ?")
            .bind(session_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(database_error)?;
    Ok(row.map(|(status,)| status))
}

fn trim_hidden_exam_scores(
    session_type: &str,
    attempt_status: Option<&str>,
    summary: &mut PracticeSummary,
) {
    if session_type == "exam" && attempt_status != Some("confirmed") {
        summary.confirmed_score = 0.0;
        summary.confirmed_max_score = 0.0;
    }
}

async fn context_conn(
    conn: &mut SqliteConnection,
    session_id: &str,
) -> Result<Option<PracticeContext>, RepositoryError> {
    let Some(row) = session_row(conn, session_id).await? else {
        return Ok(None);
    };
    let refs = parse_refs(&row.question_refs_json)?;
    let snapshots = snapshots_for(conn, &refs).await?;
    let latest = latest_answer_rows(conn, session_id).await?;
    let mut attachments = attachments_by_session(conn, session_id).await?;
    let mut latest_answers = Vec::with_capacity(latest.len());
    for answer in &latest {
        let answer_attachments = attachments.remove(&answer.id).unwrap_or_default();
        let view = answer_view(answer, answer_attachments)?;
        latest_answers.push(PracticeAnswerRecord {
            id: view.id,
            session_id: answer.session_id.clone(),
            question_id: view.question_id,
            question_version_id: view.question_version_id,
            question_index: answer.question_index,
            attempt_no: view.attempt_no,
            submission_status: view.submission_status,
            grading_status: view.grading_status,
            answer_mode: view.answer_mode,
            answer_text: view.answer_text,
            answer_json: view.answer_json,
            recognition_status: view.recognition_status,
            recognized_text: view.recognized_text,
            recognition_job_id: view.recognition_job_id,
            grading_job_id: view.grading_job_id,
            is_latest: view.is_latest,
            time_spent_ms: view.time_spent_ms,
            submitted_at: view.submitted_at,
            created_at: view.created_at,
            updated_at: view.updated_at,
            attachments: view.attachments,
        });
    }
    let counts: Vec<(String, i64)> = sqlx::query_as(
        "SELECT a.answer_id, COUNT(*) FROM answer_attachments a \
         JOIN practice_answers p ON p.id = a.answer_id \
         WHERE p.session_id = ? AND a.deleted_at IS NULL GROUP BY a.answer_id",
    )
    .bind(session_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(database_error)?;
    let active_attachment_counts = counts
        .into_iter()
        .map(|(id, count)| (id, count as usize))
        .collect();
    let (exam_deadline_at, exam_attempt_status) = if row.session_type == "exam" {
        let attempt: Option<(String, i64)> =
            sqlx::query_as("SELECT status, deadline_at FROM exam_attempts WHERE session_id = ?")
                .bind(session_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(database_error)?;
        match attempt {
            Some((status, deadline)) => (Some(deadline), Some(status)),
            None => (None, None),
        }
    } else {
        (None, None)
    };
    let session = aqb_application::learning::SessionRecord {
        id: row.id,
        session_type: row.session_type,
        mode: row.mode,
        title: row.title,
        bank_id: row.bank_id,
        exam_id: row.exam_id,
        status: row.status,
        question_refs: refs,
        question_count: row.question_count,
        current_index: row.current_index,
        started_at: row.started_at,
        last_activity_at: row.last_activity_at,
        paused_at: row.paused_at,
        finished_at: row.finished_at,
        active_duration_ms: row.active_duration_ms,
        active_since: row.active_since,
        created_at: row.created_at,
        updated_at: row.updated_at,
    };
    Ok(Some(PracticeContext {
        session,
        snapshots,
        latest_answers,
        active_attachment_counts,
        exam_deadline_at,
        exam_attempt_status,
    }))
}

async fn review_eligible(
    conn: &mut SqliteConnection,
    session_type: &str,
) -> Result<bool, RepositoryError> {
    if session_type != "exam" {
        return Ok(true);
    }
    let raw: Option<(String,)> =
        sqlx::query_as("SELECT value_json FROM app_settings WHERE key = 'review.include_exams'")
            .fetch_optional(&mut *conn)
            .await
            .map_err(database_error)?;
    let Some((raw,)) = raw else {
        return Ok(false);
    };
    let value: Value = serde_json::from_str(&raw)
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
    Ok(value.as_bool().unwrap_or(false))
}

async fn exam_attempt_id(
    conn: &mut SqliteConnection,
    session_type: &str,
    session_id: &str,
) -> Result<Option<String>, RepositoryError> {
    if session_type != "exam" {
        return Ok(None);
    }
    let row: Option<(String,)> =
        sqlx::query_as("SELECT id FROM exam_attempts WHERE session_id = ?")
            .bind(session_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(database_error)?;
    Ok(row.map(|(id,)| id))
}

async fn apply_submissions(
    conn: &mut SqliteConnection,
    session_id: &str,
    session_type: &str,
    answers: &[AnswerSubmissionPlan],
    now: i64,
) -> Result<Vec<SubmittedAnswerView>, RepositoryError> {
    let eligible = review_eligible(conn, session_type).await?;
    let attempt_id = exam_attempt_id(conn, session_type, session_id).await?;
    let mut submitted = Vec::with_capacity(answers.len());
    for plan in answers {
        let row: Option<(String, String, String, i64)> = sqlx::query_as(
            "SELECT question_id, question_version_id, submission_status, is_latest \
             FROM practice_answers WHERE id = ? AND session_id = ?",
        )
        .bind(&plan.answer_id)
        .bind(session_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(database_error)?;
        let Some((question_id, version_id, status, is_latest)) = row else {
            return Err(RepositoryError::Conflict("作答不存在".to_owned()));
        };
        if status != "draft" || is_latest == 0 {
            return Err(RepositoryError::Conflict("作答不是当前草稿".to_owned()));
        }
        if question_id != plan.question_id || version_id != plan.question_version_id {
            return Err(RepositoryError::Conflict(
                "作答题目与提交计划不一致".to_owned(),
            ));
        }
        settle_recognition_on_submit(conn, &plan.answer_id, now).await?;
        sqlx::query(
            "UPDATE practice_answers SET submission_status = 'submitted', submitted_at = ?, \
             updated_at = ? WHERE id = ?",
        )
        .bind(now)
        .bind(now)
        .bind(&plan.answer_id)
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
        let grading_id = Uuid::new_v4().to_string();
        match &plan.outcome {
            GradingOutcome::Rule { score } => {
                sqlx::query(
                    "INSERT INTO grading_records \
                     (id, answer_id, question_id, attempt_no, is_current, method, status, \
                      raw_score, max_score, final_score, confirmed_at, decision_version, \
                      created_at, updated_at) \
                     VALUES (?, ?, ?, 1, 1, 'rule', 'confirmed', ?, ?, ?, ?, 1, ?, ?)",
                )
                .bind(&grading_id)
                .bind(&plan.answer_id)
                .bind(&plan.question_id)
                .bind(score)
                .bind(plan.max_score)
                .bind(score)
                .bind(now)
                .bind(now)
                .bind(now)
                .execute(&mut *conn)
                .await
                .map_err(database_error)?;
                sqlx::query("UPDATE practice_answers SET grading_status = 'confirmed', updated_at = ? WHERE id = ?")
                    .bind(now)
                    .bind(&plan.answer_id)
                    .execute(&mut *conn)
                    .await
                    .map_err(database_error)?;
                sqlx::query(
                    "INSERT INTO learning_events \
                     (id, event_type, grading_id, answer_id, question_id, session_id, \
                      exam_attempt_id, decision_version, final_score, max_score, review_eligible, \
                      payload_json, created_at) \
                     VALUES (?, 'grading_confirmed', ?, ?, ?, ?, ?, 1, ?, ?, ?, ?, ?)",
                )
                .bind(Uuid::new_v4().to_string())
                .bind(&grading_id)
                .bind(&plan.answer_id)
                .bind(&plan.question_id)
                .bind(session_id)
                .bind(attempt_id.as_deref())
                .bind(score)
                .bind(plan.max_score)
                .bind(if eligible { 1 } else { 0 })
                .bind(
                    serde_json::to_string(&serde_json::json!({"method": "rule"}))
                        .map_err(|error| RepositoryError::InvalidData(error.to_string()))?,
                )
                .bind(now)
                .execute(&mut *conn)
                .await
                .map_err(database_error)?;
                recompute_mistakes(conn, &plan.question_id, now, false).await?;
                if eligible {
                    let ratio = if plan.max_score > 0.0 {
                        *score / plan.max_score
                    } else {
                        0.0
                    };
                    recompute_review_schedule(
                        conn,
                        &plan.question_id,
                        &plan.answer_id,
                        &plan.question_version_id,
                        &grading_id,
                        "confirm",
                        quality_for_ratio(ratio),
                        1,
                        now,
                        false,
                    )
                    .await?;
                }
                submitted.push(SubmittedAnswerView {
                    answer_id: plan.answer_id.clone(),
                    question_id: plan.question_id.clone(),
                    grading_status: "confirmed".to_owned(),
                    final_score: Some(*score),
                    failure_code: None,
                });
            }
            GradingOutcome::Failed {
                method,
                code,
                message,
            } => {
                sqlx::query(
                    "INSERT INTO grading_records \
                     (id, answer_id, question_id, attempt_no, is_current, method, status, \
                      max_score, failure_code, failure_message, decision_version, created_at, updated_at) \
                     VALUES (?, ?, ?, 1, 1, ?, 'failed', ?, ?, ?, 0, ?, ?)",
                )
                .bind(&grading_id)
                .bind(&plan.answer_id)
                .bind(&plan.question_id)
                .bind(method)
                .bind(plan.max_score)
                .bind(code)
                .bind(message)
                .bind(now)
                .bind(now)
                .execute(&mut *conn)
                .await
                .map_err(database_error)?;
                sqlx::query("UPDATE practice_answers SET grading_status = 'failed', updated_at = ? WHERE id = ?")
                    .bind(now)
                    .bind(&plan.answer_id)
                    .execute(&mut *conn)
                    .await
                    .map_err(database_error)?;
                submitted.push(SubmittedAnswerView {
                    answer_id: plan.answer_id.clone(),
                    question_id: plan.question_id.clone(),
                    grading_status: "failed".to_owned(),
                    final_score: None,
                    failure_code: code.clone(),
                });
            }
            GradingOutcome::AiQueued {
                job_kind,
                job_payload,
            } => {
                let job_id = Uuid::new_v4().to_string();
                let payload_json = serde_json::to_string(job_payload)
                    .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
                sqlx::query(
                    "INSERT INTO jobs \
                     (id, kind, status, priority, payload_json, max_attempts, \
                      related_entity_type, related_entity_id, created_at, updated_at) \
                     VALUES (?, ?, 'pending', 0, ?, 3, 'practice_answer', ?, ?, ?)",
                )
                .bind(&job_id)
                .bind(job_kind)
                .bind(payload_json)
                .bind(&plan.answer_id)
                .bind(now)
                .bind(now)
                .execute(&mut *conn)
                .await
                .map_err(database_error)?;
                sqlx::query(
                    "UPDATE practice_answers SET grading_status = 'queued', grading_job_id = ?, \
                     updated_at = ? WHERE id = ?",
                )
                .bind(&job_id)
                .bind(now)
                .bind(&plan.answer_id)
                .execute(&mut *conn)
                .await
                .map_err(database_error)?;
                submitted.push(SubmittedAnswerView {
                    answer_id: plan.answer_id.clone(),
                    question_id: plan.question_id.clone(),
                    grading_status: "queued".to_owned(),
                    final_score: None,
                    failure_code: None,
                });
            }
        }
    }
    if !answers.is_empty() {
        mark_stats_dirty(conn).await?;
    }
    Ok(submitted)
}

fn ensure_session_answerable(
    session: &aqb_application::learning::SessionRecord,
    exam_status: Option<&str>,
    deadline: Option<i64>,
    now: i64,
) -> Result<(), RepositoryError> {
    if session.session_type == "exam" {
        if exam_status != Some("in_progress") {
            return Err(RepositoryError::Conflict("考试当前不可作答".to_owned()));
        }
        if deadline.is_some_and(|deadline| now >= deadline) {
            return Err(RepositoryError::Conflict("考试已截止".to_owned()));
        }
        return Ok(());
    }
    if !matches!(session.status.as_str(), "in_progress" | "paused") {
        return Err(RepositoryError::Conflict("会话已结束".to_owned()));
    }
    Ok(())
}

#[async_trait]
impl LearningRepository for SqliteLearningRepository {
    async fn list_question_candidates(&self) -> Result<Vec<QuestionCandidate>, RepositoryError> {
        let rows = sqlx::query_as::<_, CandidateRow>(
            "SELECT q.id, q.bank_id, q.category_id, c.sort_order AS category_sort_order, \
                    q.created_at, q.type, q.difficulty, q.default_score \
             FROM questions q LEFT JOIN categories c ON c.id = q.category_id \
             WHERE q.review_status = 'approved' AND q.status = 'active' AND q.deleted_at IS NULL",
        )
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        let knowledge: Vec<(String, String)> =
            sqlx::query_as("SELECT question_id, knowledge_point_id FROM question_knowledge_points")
                .fetch_all(self.database.pool())
                .await
                .map_err(database_error)?;
        let mut knowledge_by_question: HashMap<String, Vec<String>> = HashMap::new();
        for (question_id, point_id) in knowledge {
            knowledge_by_question
                .entry(question_id)
                .or_default()
                .push(point_id);
        }
        let favorites: Vec<(String,)> = sqlx::query_as("SELECT question_id FROM favorites")
            .fetch_all(self.database.pool())
            .await
            .map_err(database_error)?;
        let favorites: HashSet<String> = favorites.into_iter().map(|(id,)| id).collect();
        let wrong: Vec<(String,)> =
            sqlx::query_as("SELECT question_id FROM mistakes WHERE mastered = 0")
                .fetch_all(self.database.pool())
                .await
                .map_err(database_error)?;
        let wrong: HashSet<String> = wrong.into_iter().map(|(id,)| id).collect();
        rows.into_iter()
            .map(|row| {
                let question_type = QuestionType::parse(&row.question_type)
                    .ok_or_else(|| RepositoryError::InvalidData("未知题型".to_owned()))?;
                let difficulty = Difficulty::parse(&row.difficulty)
                    .ok_or_else(|| RepositoryError::InvalidData("未知难度".to_owned()))?;
                Ok(QuestionCandidate {
                    id: row.id.clone(),
                    bank_id: row.bank_id,
                    category_id: row.category_id,
                    category_sort_order: row.category_sort_order,
                    created_at: row.created_at,
                    question_type,
                    difficulty,
                    default_score: row.default_score,
                    knowledge_point_ids: knowledge_by_question.remove(&row.id).unwrap_or_default(),
                    is_favorite: favorites.contains(&row.id),
                    is_wrong_unmastered: wrong.contains(&row.id),
                })
            })
            .collect()
    }

    async fn expand_category_subtree(
        &self,
        category_ids: &[String],
    ) -> Result<Vec<String>, RepositoryError> {
        if category_ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows: Vec<(String, Option<String>)> =
            sqlx::query_as("SELECT id, parent_id FROM categories WHERE deleted_at IS NULL")
                .fetch_all(self.database.pool())
                .await
                .map_err(database_error)?;
        let mut children: HashMap<String, Vec<String>> = HashMap::new();
        for (id, parent) in rows {
            if let Some(parent) = parent {
                children.entry(parent).or_default().push(id);
            }
        }
        let mut seen = HashSet::new();
        let mut queue = category_ids.to_vec();
        let mut result = Vec::new();
        while let Some(id) = queue.pop() {
            if !seen.insert(id.clone()) {
                continue;
            }
            result.push(id.clone());
            if let Some(next) = children.get(&id) {
                queue.extend(next.iter().cloned());
            }
        }
        for requested in category_ids {
            if seen.insert(requested.clone()) {
                result.push(requested.clone());
            }
        }
        Ok(result)
    }

    async fn bank_exists(&self, bank_id: &str) -> Result<bool, RepositoryError> {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM question_banks WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(bank_id)
        .fetch_one(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(count > 0)
    }

    async fn get_idempotency(
        &self,
        scope: &str,
        key: &str,
    ) -> Result<Option<IdempotencyRecord>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        load_idempotency(&mut conn, scope, key).await
    }

    async fn create_practice_session(
        &self,
        plan: CreatePracticePlan,
    ) -> Result<CreatePracticeOutcome, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        if let Some(idem) = &plan.idempotency {
            if let Some(record) = load_idempotency(&mut *tx, &idem.scope, &idem.key).await? {
                if record.request_hash != idem.request_hash {
                    return Err(RepositoryError::Conflict(
                        "幂等键已用于不同的请求参数".to_owned(),
                    ));
                }
                let session: PracticeSessionDetail = serde_json::from_str(&record.response_json)
                    .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
                tx.commit().await.map_err(database_error)?;
                return Ok(CreatePracticeOutcome {
                    session,
                    created: false,
                });
            }
        }
        let mut refs = Vec::with_capacity(plan.question_ids.len());
        for question_id in &plan.question_ids {
            let row: Option<(i64,)> = sqlx::query_as(
                "SELECT current_version_no FROM questions \
                 WHERE id = ? AND review_status = 'approved' AND status = 'active' \
                   AND deleted_at IS NULL",
            )
            .bind(question_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(database_error)?;
            let Some((version_no,)) = row else {
                return Err(RepositoryError::Conflict("题目不可用".to_owned()));
            };
            let version: Option<(String, i64, String)> = sqlx::query_as(
                "SELECT id, version_no, snapshot_json FROM question_versions \
                 WHERE question_id = ? AND version_no = ?",
            )
            .bind(question_id)
            .bind(version_no)
            .fetch_optional(&mut *tx)
            .await
            .map_err(database_error)?;
            let Some((version_id, version_no, snapshot_json)) = version else {
                return Err(RepositoryError::Conflict("题目版本不可用".to_owned()));
            };
            let snapshot: QuestionVersionSnapshot = serde_json::from_str(&snapshot_json)
                .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
            refs.push(QuestionRef {
                question_id: question_id.clone(),
                question_version_id: version_id,
                version_no,
                score: snapshot.default_score,
            });
        }
        let session_id = Uuid::new_v4().to_string();
        let refs_json = serde_json::to_string(&refs)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let config_json = serde_json::to_string(&plan.config)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        sqlx::query(
            "INSERT INTO practice_sessions \
             (id, session_type, mode, title, bank_id, exam_id, status, config_json, \
              question_refs_json, question_count, current_index, started_at, last_activity_at, \
              paused_at, finished_at, active_duration_ms, active_since, summary_json, \
              created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, NULL, 'in_progress', ?, ?, ?, 0, ?, ?, NULL, NULL, \
                     0, ?, NULL, ?, ?)",
        )
        .bind(&session_id)
        .bind(&plan.session_type)
        .bind(&plan.mode)
        .bind(&plan.title)
        .bind(&plan.bank_id)
        .bind(config_json)
        .bind(refs_json)
        .bind(refs.len() as i64)
        .bind(plan.now)
        .bind(plan.now)
        .bind(plan.now)
        .bind(plan.now)
        .bind(plan.now)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        let session = detail_conn(&mut *tx, &session_id)
            .await?
            .ok_or_else(|| RepositoryError::InvalidData("新建会话无法读取".to_owned()))?;
        if let Some(idem) = &plan.idempotency {
            let response_json = serde_json::to_string(&session)
                .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
            insert_idempotency(
                &mut *tx,
                &idem.scope,
                &idem.key,
                &idem.request_hash,
                &response_json,
                plan.now,
            )
            .await?;
        }
        tx.commit().await.map_err(database_error)?;
        Ok(CreatePracticeOutcome {
            session,
            created: true,
        })
    }

    async fn list_practice_sessions(
        &self,
        filter: &PracticeSessionFilter,
    ) -> Result<Page<PracticeSessionSummary>, RepositoryError> {
        let page = filter.page.max(1);
        let page_size = filter.page_size.clamp(1, 200);
        let offset = (page - 1) * page_size;
        let session_type = filter.session_type.as_deref();
        let status = filter.status.as_deref();
        let bank_id = filter.bank_id.as_deref();
        let exam_id = filter.exam_id.as_deref();
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM practice_sessions \
             WHERE (? IS NULL OR session_type = ?) AND (? IS NULL OR status = ?) \
               AND (? IS NULL OR bank_id = ?) AND (? IS NULL OR exam_id = ?)",
        )
        .bind(session_type)
        .bind(session_type)
        .bind(status)
        .bind(status)
        .bind(bank_id)
        .bind(bank_id)
        .bind(exam_id)
        .bind(exam_id)
        .fetch_one(self.database.pool())
        .await
        .map_err(database_error)?;
        let rows = sqlx::query_as::<_, SessionRow>(
            "SELECT id, session_type, mode, title, bank_id, exam_id, status, question_refs_json, \
                    question_count, current_index, started_at, last_activity_at, paused_at, \
                    finished_at, active_duration_ms, active_since, created_at, updated_at \
             FROM practice_sessions \
             WHERE (? IS NULL OR session_type = ?) AND (? IS NULL OR status = ?) \
               AND (? IS NULL OR bank_id = ?) AND (? IS NULL OR exam_id = ?) \
             ORDER BY created_at DESC, id DESC LIMIT ? OFFSET ?",
        )
        .bind(session_type)
        .bind(session_type)
        .bind(status)
        .bind(status)
        .bind(bank_id)
        .bind(bank_id)
        .bind(exam_id)
        .bind(exam_id)
        .bind(page_size)
        .bind(offset)
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let mut items = Vec::with_capacity(rows.len());
        for row in rows {
            let mut summary = practice_summary(&mut conn, &row.id, row.question_count).await?;
            if row.session_type == "exam" {
                let status = exam_attempt_status_conn(&mut conn, &row.id).await?;
                trim_hidden_exam_scores("exam", status.as_deref(), &mut summary);
            }
            items.push(PracticeSessionSummary {
                id: row.id,
                session_type: row.session_type,
                mode: row.mode,
                title: row.title,
                bank_id: row.bank_id,
                exam_id: row.exam_id,
                status: row.status,
                question_count: row.question_count,
                started_at: row.started_at,
                finished_at: row.finished_at,
                summary,
            });
        }
        Ok(Page {
            items,
            total,
            page,
            page_size,
        })
    }

    async fn get_practice_session(
        &self,
        session_id: &str,
    ) -> Result<Option<PracticeSessionDetail>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        detail_conn(&mut conn, session_id).await
    }

    async fn load_practice_context(
        &self,
        session_id: &str,
    ) -> Result<Option<PracticeContext>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        context_conn(&mut conn, session_id).await
    }

    async fn save_practice_answer(
        &self,
        plan: SaveAnswerPlan,
    ) -> Result<PracticeSessionDetail, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let context = context_conn(&mut *tx, &plan.session_id)
            .await?
            .ok_or_else(|| RepositoryError::NotFound("练习会话不存在".to_owned()))?;
        ensure_session_answerable(
            &context.session,
            context.exam_attempt_status.as_deref(),
            context.exam_deadline_at,
            plan.now,
        )?;
        let (question_index, reference) = context
            .session
            .question_refs
            .iter()
            .enumerate()
            .find(|(_, reference)| reference.question_id == plan.question_id)
            .map(|(index, reference)| (index as i64, reference.clone()))
            .ok_or_else(|| RepositoryError::NotFound("题目不在本会话中".to_owned()))?;
        let snapshot = context
            .snapshots
            .get(&reference.question_version_id)
            .ok_or_else(|| RepositoryError::InvalidData("题目版本快照缺失".to_owned()))?;
        let mode = AnswerMode::parse(&plan.answer_mode)
            .ok_or_else(|| RepositoryError::InvalidData("answer_mode 不合法".to_owned()))?;
        aqb_domain::validate_draft(
            snapshot,
            mode,
            plan.answer_text.as_deref(),
            plan.answer_json.as_ref(),
        )
        .map_err(|error| RepositoryError::InvalidData(error.message))?;
        let latest: Option<(String, i64, String)> = sqlx::query_as(
            "SELECT id, attempt_no, submission_status FROM practice_answers \
             WHERE session_id = ? AND question_id = ? AND is_latest = 1",
        )
        .bind(&plan.session_id)
        .bind(&plan.question_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        let answer_json = plan.answer_json.as_ref().map(Value::to_string);
        let old_attempt = latest.as_ref().map(|(_, attempt, _)| *attempt).unwrap_or(0);
        if let Some((answer_id, _, _)) = latest.as_ref().filter(|(_, _, status)| status == "draft")
        {
            sqlx::query(
                "UPDATE practice_answers SET answer_mode = ?, answer_text = ?, answer_json = ?, \
                 time_spent_ms = ?, updated_at = ? WHERE id = ?",
            )
            .bind(&plan.answer_mode)
            .bind(&plan.answer_text)
            .bind(&answer_json)
            .bind(plan.time_spent_ms)
            .bind(plan.now)
            .bind(answer_id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        } else {
            if let Some((answer_id, _, _)) = latest.as_ref() {
                sqlx::query("UPDATE practice_answers SET is_latest = 0 WHERE id = ?")
                    .bind(answer_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(database_error)?;
            }
            let attempt_no = old_attempt + 1;
            sqlx::query(
                "INSERT INTO practice_answers \
                 (id, session_id, question_id, question_version_id, question_index, attempt_no, \
                  submission_status, grading_status, answer_mode, answer_text, answer_json, \
                  recognition_status, is_latest, time_spent_ms, submitted_at, created_at, updated_at) \
                 VALUES (?, ?, ?, ?, ?, ?, 'draft', 'ungraded', ?, ?, ?, 'none', 1, ?, NULL, ?, ?)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(&plan.session_id)
            .bind(&plan.question_id)
            .bind(&reference.question_version_id)
            .bind(question_index)
            .bind(attempt_no)
            .bind(&plan.answer_mode)
            .bind(&plan.answer_text)
            .bind(&answer_json)
            .bind(plan.time_spent_ms)
            .bind(plan.now)
            .bind(plan.now)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        }
        sqlx::query(
            "UPDATE practice_sessions SET current_index = ?, last_activity_at = ?, updated_at = ? \
             WHERE id = ?",
        )
        .bind(question_index)
        .bind(plan.now)
        .bind(plan.now)
        .bind(&plan.session_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        let detail = detail_conn(&mut *tx, &plan.session_id)
            .await?
            .ok_or_else(|| RepositoryError::InvalidData("会话无法读取".to_owned()))?;
        tx.commit().await.map_err(database_error)?;
        Ok(detail)
    }

    async fn submit_practice_answers(
        &self,
        plan: SubmitPracticePlan,
    ) -> Result<SubmitPracticeOutcome, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        if let Some(idem) = &plan.idempotency {
            if let Some(record) = load_idempotency(&mut *tx, &idem.scope, &idem.key).await? {
                if record.request_hash != idem.request_hash {
                    return Err(RepositoryError::Conflict(
                        "幂等键已用于不同的请求参数".to_owned(),
                    ));
                }
                let result: SubmitPracticeResult = serde_json::from_str(&record.response_json)
                    .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
                tx.commit().await.map_err(database_error)?;
                return Ok(SubmitPracticeOutcome {
                    result,
                    replayed: true,
                });
            }
        }
        let context = context_conn(&mut *tx, &plan.session_id)
            .await?
            .ok_or_else(|| RepositoryError::NotFound("练习会话不存在".to_owned()))?;
        if context.session.session_type == "exam" {
            return Err(RepositoryError::Conflict("考试由考试接口提交".to_owned()));
        }
        if !matches!(context.session.status.as_str(), "in_progress" | "paused") {
            return Err(RepositoryError::Conflict("当前会话不可提交".to_owned()));
        }
        let submitted = apply_submissions(
            &mut *tx,
            &plan.session_id,
            &context.session.session_type,
            &plan.answers,
            plan.now,
        )
        .await?;
        let summary =
            practice_summary(&mut *tx, &plan.session_id, context.session.question_count).await?;
        sqlx::query(
            "UPDATE practice_sessions SET last_activity_at = ?, updated_at = ? WHERE id = ?",
        )
        .bind(plan.now)
        .bind(plan.now)
        .bind(&plan.session_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        let result = SubmitPracticeResult { submitted, summary };
        if let Some(idem) = &plan.idempotency {
            let response_json = serde_json::to_string(&result)
                .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
            insert_idempotency(
                &mut *tx,
                &idem.scope,
                &idem.key,
                &idem.request_hash,
                &response_json,
                plan.now,
            )
            .await?;
        }
        tx.commit().await.map_err(database_error)?;
        Ok(SubmitPracticeOutcome {
            result,
            replayed: false,
        })
    }

    async fn pause_practice_session(
        &self,
        session_id: &str,
        now: i64,
    ) -> Result<PracticeSessionDetail, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let session = session_row(&mut *tx, session_id)
            .await?
            .ok_or_else(|| RepositoryError::NotFound("练习会话不存在".to_owned()))?;
        if session.session_type == "exam" {
            return Err(RepositoryError::Conflict(
                "考试会话不能通过练习接口暂停".to_owned(),
            ));
        }
        if session.status != "in_progress" {
            return Err(RepositoryError::Conflict("当前会话不可暂停".to_owned()));
        }
        let active = session
            .active_since
            .map(|since| (now - since).max(0))
            .unwrap_or(0);
        sqlx::query(
            "UPDATE practice_sessions SET status = 'paused', paused_at = ?, active_since = NULL, \
             active_duration_ms = active_duration_ms + ?, last_activity_at = ?, updated_at = ? \
             WHERE id = ?",
        )
        .bind(now)
        .bind(active)
        .bind(now)
        .bind(now)
        .bind(session_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        let detail = detail_conn(&mut *tx, session_id)
            .await?
            .ok_or_else(|| RepositoryError::InvalidData("会话无法读取".to_owned()))?;
        tx.commit().await.map_err(database_error)?;
        Ok(detail)
    }

    async fn resume_practice_session(
        &self,
        session_id: &str,
        now: i64,
    ) -> Result<PracticeSessionDetail, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let session = session_row(&mut *tx, session_id)
            .await?
            .ok_or_else(|| RepositoryError::NotFound("练习会话不存在".to_owned()))?;
        if session.session_type == "exam" {
            return Err(RepositoryError::Conflict(
                "考试会话不能通过练习接口恢复".to_owned(),
            ));
        }
        if session.status != "paused" {
            return Err(RepositoryError::Conflict("当前会话不可恢复".to_owned()));
        }
        sqlx::query(
            "UPDATE practice_sessions SET status = 'in_progress', paused_at = NULL, \
             active_since = ?, last_activity_at = ?, updated_at = ? WHERE id = ?",
        )
        .bind(now)
        .bind(now)
        .bind(now)
        .bind(session_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        let detail = detail_conn(&mut *tx, session_id)
            .await?
            .ok_or_else(|| RepositoryError::InvalidData("会话无法读取".to_owned()))?;
        tx.commit().await.map_err(database_error)?;
        Ok(detail)
    }

    async fn finish_practice_session(
        &self,
        plan: FinishPracticePlan,
    ) -> Result<PracticeSessionDetail, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let context = context_conn(&mut *tx, &plan.session_id)
            .await?
            .ok_or_else(|| RepositoryError::NotFound("练习会话不存在".to_owned()))?;
        if context.session.session_type == "exam" {
            return Err(RepositoryError::Conflict(
                "考试会话由考试接口结束".to_owned(),
            ));
        }
        if !matches!(context.session.status.as_str(), "in_progress" | "paused") {
            return Err(RepositoryError::Conflict("当前会话已结束".to_owned()));
        }
        if !plan.answers.is_empty() {
            apply_submissions(
                &mut *tx,
                &plan.session_id,
                &context.session.session_type,
                &plan.answers,
                plan.now,
            )
            .await?;
        }
        let active = context
            .session
            .active_since
            .map(|since| (plan.now - since).max(0))
            .unwrap_or(0);
        let summary =
            practice_summary(&mut *tx, &plan.session_id, context.session.question_count).await?;
        let summary_json = serde_json::to_string(&summary)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        sqlx::query(
            "UPDATE practice_sessions SET status = 'finished', finished_at = ?, paused_at = NULL, \
             active_since = NULL, active_duration_ms = active_duration_ms + ?, \
             last_activity_at = ?, summary_json = ?, updated_at = ? WHERE id = ?",
        )
        .bind(plan.now)
        .bind(active)
        .bind(plan.now)
        .bind(summary_json)
        .bind(plan.now)
        .bind(&plan.session_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        mark_stats_dirty(&mut *tx).await?;
        let detail = detail_conn(&mut *tx, &plan.session_id)
            .await?
            .ok_or_else(|| RepositoryError::InvalidData("会话无法读取".to_owned()))?;
        tx.commit().await.map_err(database_error)?;
        Ok(detail)
    }

    async fn load_answer_grading_context(
        &self,
        answer_id: &str,
    ) -> Result<Option<AnswerGradingContext>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let row = sqlx::query_as::<_, AnswerRow>(
            "SELECT id, session_id, question_id, question_version_id, question_index, \
                    attempt_no, submission_status, grading_status, answer_mode, answer_text, \
                    answer_json, recognition_status, recognized_text, recognition_job_id, \
                    grading_job_id, is_latest, time_spent_ms, submitted_at, created_at, \
                    updated_at \
             FROM practice_answers WHERE id = ?",
        )
        .bind(answer_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(database_error)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let session_type: Option<(String,)> =
            sqlx::query_as("SELECT session_type FROM practice_sessions WHERE id = ?")
                .bind(&row.session_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(database_error)?;
        let Some((session_type,)) = session_type else {
            return Err(RepositoryError::InvalidData("作答所属会话缺失".to_owned()));
        };
        let raw: Option<(String,)> =
            sqlx::query_as("SELECT snapshot_json FROM question_versions WHERE id = ?")
                .bind(&row.question_version_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(database_error)?;
        let Some((raw,)) = raw else {
            return Err(RepositoryError::InvalidData("题目版本快照缺失".to_owned()));
        };
        let snapshot: QuestionVersionSnapshot = serde_json::from_str(&raw)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let attachments = attachments_for_answer(&mut *conn, &row.id).await?;
        let answer = practice_answer_record(&row, attachments)?;
        Ok(Some(AnswerGradingContext {
            answer,
            snapshot,
            session_id: row.session_id.clone(),
            session_type,
        }))
    }

    async fn finalize_ai_grading(
        &self,
        proposal: AiGradingProposal,
    ) -> Result<(), RepositoryError> {
        let now = aqb_common::now_ms();
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let fence: Option<(String,)> = sqlx::query_as(
            "SELECT id FROM jobs WHERE id = ? AND status = 'running' AND worker_id = ? \
             AND attempt = ? AND cancel_requested = 0",
        )
        .bind(&proposal.fence.job_id)
        .bind(&proposal.fence.worker_id)
        .bind(proposal.fence.attempt)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        if fence.is_none() {
            return Err(RepositoryError::Conflict("评分任务租约已失效".to_owned()));
        }
        let row: Option<(String, Option<String>)> = sqlx::query_as(
            "SELECT submission_status, grading_job_id FROM practice_answers WHERE id = ?",
        )
        .bind(&proposal.answer_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        let Some((submission_status, grading_job_id)) = row else {
            return Err(RepositoryError::NotFound("作答不存在".to_owned()));
        };
        if submission_status != "submitted" {
            return Err(RepositoryError::Conflict("作答尚未提交".to_owned()));
        }
        if grading_job_id.as_deref() != Some(proposal.fence.job_id.as_str()) {
            return Err(RepositoryError::Conflict(
                "评分任务与当前作答不匹配".to_owned(),
            ));
        }
        let current: Option<(String, Option<String>)> = sqlx::query_as(
            "SELECT id, job_id FROM grading_records WHERE answer_id = ? AND is_current = 1",
        )
        .bind(&proposal.answer_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        if let Some((_, existing_job)) = current {
            if existing_job.as_deref() == Some(proposal.fence.job_id.as_str()) {
                tx.commit().await.map_err(database_error)?;
                return Ok(());
            }
            return Err(RepositoryError::Conflict("作答已有当前评分".to_owned()));
        }
        let attempt_no: Option<(i64,)> = sqlx::query_as(
            "SELECT COALESCE(MAX(attempt_no), 0) + 1 FROM grading_records WHERE answer_id = ?",
        )
        .bind(&proposal.answer_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        let attempt_no = attempt_no.map(|(value,)| value).unwrap_or(1);
        let scoring_points_json = proposal
            .scoring_points
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        sqlx::query(
            "INSERT INTO grading_records \
             (id, answer_id, question_id, attempt_no, is_current, method, status, raw_score, \
              max_score, final_score, scoring_points_json, reason, loss_reason, reference_answer, \
              suggestions, confidence, provider_id, model_id, provider_name, model_name, job_id, \
              decision_version, created_at, updated_at) \
             VALUES (?, ?, ?, ?, 1, 'ai', 'pending_confirmation', ?, ?, NULL, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(&proposal.answer_id)
        .bind(&proposal.question_id)
        .bind(attempt_no)
        .bind(proposal.raw_score)
        .bind(proposal.max_score)
        .bind(scoring_points_json)
        .bind(proposal.reason)
        .bind(proposal.loss_reason)
        .bind(proposal.reference_answer)
        .bind(proposal.suggestions)
        .bind(proposal.confidence)
        .bind(proposal.provider_id)
        .bind(proposal.model_id)
        .bind(proposal.provider_name)
        .bind(proposal.model_name)
        .bind(proposal.fence.job_id)
        .bind(now)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        sqlx::query(
            "UPDATE practice_answers SET grading_status = 'pending_confirmation', updated_at = ? \
             WHERE id = ?",
        )
        .bind(now)
        .bind(&proposal.answer_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        Ok(())
    }

    async fn list_gradings(
        &self,
        filter: &GradingFilter,
    ) -> Result<Page<GradingListItem>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let records = sqlx::query_as::<_, GradingListRow>(
            "SELECT g.id AS grading_id, g.answer_id, g.question_id, a.session_id, \
                    s.session_type, s.exam_id, g.method, g.status, g.raw_score, g.final_score, \
                    g.max_score, g.failure_code, g.failure_message, g.job_id, g.updated_at \
             FROM grading_records g \
             JOIN practice_answers a ON a.id = g.answer_id \
             JOIN practice_sessions s ON s.id = a.session_id \
             LEFT JOIN exams e ON e.id = s.exam_id \
             WHERE g.is_current = 1 AND a.submission_status = 'submitted' \
               AND (s.session_type <> 'exam' OR e.deleted_at IS NULL) \
               AND (?1 IS NULL OR g.status = ?1) \
               AND (?2 IS NULL OR g.method = ?2) \
               AND (?3 IS NULL OR a.session_id = ?3) \
               AND (?4 IS NULL OR s.session_type = ?4) \
               AND (?5 IS NULL OR s.exam_id = ?5) \
               AND (?6 IS NULL OR a.question_id = ?6)",
        )
        .bind(filter.status.as_deref())
        .bind(filter.method.as_deref())
        .bind(filter.session_id.as_deref())
        .bind(filter.session_type.as_deref())
        .bind(filter.exam_id.as_deref())
        .bind(filter.question_id.as_deref())
        .fetch_all(&mut *conn)
        .await
        .map_err(database_error)?;
        let mut items = records
            .into_iter()
            .map(|row| GradingListItem {
                grading_id: Some(row.grading_id),
                answer_id: row.answer_id,
                question_id: row.question_id,
                session_id: row.session_id,
                session_type: row.session_type,
                exam_id: row.exam_id,
                method: Some(row.method),
                status: row.status,
                raw_score: row.raw_score,
                final_score: row.final_score,
                max_score: Some(row.max_score),
                failure_code: row.failure_code,
                failure_message: row.failure_message,
                grading_job_id: row.job_id,
                updated_at: row.updated_at,
            })
            .collect::<Vec<_>>();
        let include_queued = filter.method.as_deref().is_none_or(|method| method == "ai");
        if include_queued {
            let queued = sqlx::query_as::<_, QueuedGradingRow>(
                "SELECT a.id AS answer_id, a.session_id, a.question_id, s.session_type, \
                        s.exam_id, a.grading_status, a.grading_job_id, a.updated_at, \
                        s.question_refs_json \
                 FROM practice_answers a \
                 JOIN practice_sessions s ON s.id = a.session_id \
                 LEFT JOIN exams e ON e.id = s.exam_id \
                 WHERE a.submission_status = 'submitted' \
                   AND a.grading_status IN ('queued', 'grading') \
                   AND NOT EXISTS ( \
                       SELECT 1 FROM grading_records g \
                       WHERE g.answer_id = a.id AND g.is_current = 1 \
                   ) \
                   AND (s.session_type <> 'exam' OR e.deleted_at IS NULL) \
                   AND (?1 IS NULL OR a.grading_status = ?1) \
                   AND (?2 IS NULL OR a.session_id = ?2) \
                   AND (?3 IS NULL OR s.session_type = ?3) \
                   AND (?4 IS NULL OR s.exam_id = ?4) \
                   AND (?5 IS NULL OR a.question_id = ?5)",
            )
            .bind(filter.status.as_deref())
            .bind(filter.session_id.as_deref())
            .bind(filter.session_type.as_deref())
            .bind(filter.exam_id.as_deref())
            .bind(filter.question_id.as_deref())
            .fetch_all(&mut *conn)
            .await
            .map_err(database_error)?;
            for row in queued {
                let refs = parse_refs(&row.question_refs_json)?;
                let max_score = refs
                    .iter()
                    .find(|reference| reference.question_id == row.question_id)
                    .map(|reference| reference.score);
                items.push(GradingListItem {
                    grading_id: None,
                    answer_id: row.answer_id,
                    question_id: row.question_id,
                    session_id: row.session_id,
                    session_type: row.session_type,
                    exam_id: row.exam_id,
                    method: None,
                    status: row.grading_status,
                    raw_score: None,
                    final_score: None,
                    max_score,
                    failure_code: None,
                    failure_message: None,
                    grading_job_id: row.grading_job_id,
                    updated_at: row.updated_at,
                });
            }
        }
        items.sort_by(|left, right| {
            right
                .updated_at
                .cmp(&left.updated_at)
                .then_with(|| right.answer_id.cmp(&left.answer_id))
        });
        let total = items.len() as i64;
        let page = filter.page.max(1);
        let page_size = filter.page_size.clamp(1, 100);
        let start = ((page - 1) * page_size) as usize;
        let items = items
            .into_iter()
            .skip(start)
            .take(page_size as usize)
            .collect();
        Ok(Page {
            items,
            total,
            page,
            page_size,
        })
    }

    async fn get_grading_detail(
        &self,
        grading_id: &str,
    ) -> Result<Option<GradingDetail>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let Some(row) = sqlx::query_as::<_, GradingRecordRow>(
            "SELECT id, answer_id, question_id, attempt_no, is_current, method, status, \
                    raw_score, final_score, max_score, scoring_points_json, reason, loss_reason, \
                    reference_answer, suggestions, confidence, provider_id, model_id, \
                    provider_name, model_name, job_id, decision_version, confirmed_at, \
                    rejected_at, reject_reason, failure_code, failure_message, created_at, \
                    updated_at \
             FROM grading_records WHERE id = ?",
        )
        .bind(grading_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(database_error)?
        else {
            return Ok(None);
        };
        let answer_row = sqlx::query_as::<_, AnswerRow>(
            "SELECT id, session_id, question_id, question_version_id, question_index, \
                    attempt_no, submission_status, grading_status, answer_mode, answer_text, \
                    answer_json, recognition_status, recognized_text, recognition_job_id, \
                    grading_job_id, is_latest, time_spent_ms, submitted_at, created_at, \
                    updated_at \
             FROM practice_answers WHERE id = ?",
        )
        .bind(&row.answer_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(database_error)?
        .ok_or_else(|| RepositoryError::InvalidData("评分所属作答缺失".to_owned()))?;
        let session = session_row(&mut conn, &answer_row.session_id)
            .await?
            .ok_or_else(|| RepositoryError::InvalidData("评分所属会话缺失".to_owned()))?;
        let raw_snapshot: Option<(String,)> =
            sqlx::query_as("SELECT snapshot_json FROM question_versions WHERE id = ?")
                .bind(&answer_row.question_version_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(database_error)?;
        let Some((raw_snapshot,)) = raw_snapshot else {
            return Err(RepositoryError::InvalidData("题目版本快照缺失".to_owned()));
        };
        let question: QuestionVersionSnapshot = serde_json::from_str(&raw_snapshot)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let attachments = sqlx::query_as::<_, GradingAttachmentRow>(
            "SELECT id, original_filename, mime_type, size_bytes, width, height, \
                    rotation_degrees, recognition_status, sort_order \
             FROM answer_attachments WHERE answer_id = ? AND deleted_at IS NULL \
             ORDER BY sort_order ASC, id ASC",
        )
        .bind(&row.answer_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(database_error)?
        .into_iter()
        .map(|attachment| GradingAttachmentView {
            id: attachment.id,
            original_filename: attachment.original_filename,
            mime_type: attachment.mime_type,
            size_bytes: attachment.size_bytes,
            width: attachment.width,
            height: attachment.height,
            rotation_degrees: attachment.rotation_degrees,
            recognition_status: attachment.recognition_status,
            sort_order: attachment.sort_order,
        })
        .collect();
        let adjustments = sqlx::query_as::<_, GradingAdjustmentRow>(
            "SELECT id, sequence, before_score, after_score, reason, adjusted_at \
             FROM grading_adjustments WHERE grading_id = ? ORDER BY sequence ASC",
        )
        .bind(&row.id)
        .fetch_all(&mut *conn)
        .await
        .map_err(database_error)?
        .into_iter()
        .map(|adjustment| GradingAdjustmentView {
            id: adjustment.id,
            sequence: adjustment.sequence,
            before_score: adjustment.before_score,
            after_score: adjustment.after_score,
            reason: adjustment.reason,
            adjusted_at: adjustment.adjusted_at,
        })
        .collect();
        let scoring_points = row
            .scoring_points_json
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let answer_attachments = attachments_for_answer(&mut *conn, &row.answer_id).await?;
        let answer = answer_view(&answer_row, answer_attachments)?;
        Ok(Some(GradingDetail {
            id: row.id,
            answer_id: row.answer_id,
            question_id: row.question_id,
            question_version_id: answer_row.question_version_id.clone(),
            session_id: session.id,
            session_type: session.session_type,
            exam_id: session.exam_id,
            attempt_no: row.attempt_no,
            is_current: row.is_current != 0,
            method: row.method,
            status: row.status,
            raw_score: row.raw_score,
            final_score: row.final_score,
            max_score: row.max_score,
            scoring_points,
            reason: row.reason,
            loss_reason: row.loss_reason,
            reference_answer: row.reference_answer,
            suggestions: row.suggestions,
            confidence: row.confidence,
            provider_id: row.provider_id,
            model_id: row.model_id,
            provider_name: row.provider_name,
            model_name: row.model_name,
            job_id: row.job_id,
            decision_version: row.decision_version,
            confirmed_at: row.confirmed_at,
            rejected_at: row.rejected_at,
            reject_reason: row.reject_reason,
            failure_code: row.failure_code,
            failure_message: row.failure_message,
            created_at: row.created_at,
            updated_at: row.updated_at,
            answer: answer.into(),
            question,
            attachments,
            adjustments,
        }))
    }

    async fn apply_grading_action(
        &self,
        plan: GradingActionPlan,
    ) -> Result<GradingActionResult, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        if let Some(idempotency) = &plan.idempotency {
            if let Some(existing) =
                load_idempotency(&mut *tx, &idempotency.scope, &idempotency.key).await?
            {
                if existing.request_hash != idempotency.request_hash {
                    return Err(RepositoryError::Conflict("幂等键已用于不同请求".to_owned()));
                }
                let result: GradingActionResult = serde_json::from_str(&existing.response_json)
                    .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
                tx.commit().await.map_err(database_error)?;
                return Ok(result);
            }
        }
        let record = sqlx::query_as::<_, GradingRecordRow>(
            "SELECT id, answer_id, question_id, attempt_no, is_current, method, status, \
                    raw_score, final_score, max_score, scoring_points_json, reason, loss_reason, \
                    reference_answer, suggestions, confidence, provider_id, model_id, \
                    provider_name, model_name, job_id, decision_version, confirmed_at, \
                    rejected_at, reject_reason, failure_code, failure_message, created_at, \
                    updated_at \
             FROM grading_records WHERE id = ? AND is_current = 1",
        )
        .bind(&plan.grading_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        let Some(record) = record else {
            let exists: Option<(String,)> =
                sqlx::query_as("SELECT id FROM grading_records WHERE id = ?")
                    .bind(&plan.grading_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(database_error)?;
            if exists.is_some() {
                return Err(RepositoryError::Conflict("评分记录不是当前记录".to_owned()));
            }
            return Err(RepositoryError::NotFound("评分记录不存在".to_owned()));
        };
        let answer: Option<(String, String, String, String)> = sqlx::query_as(
            "SELECT submission_status, session_id, question_id, question_version_id \
             FROM practice_answers WHERE id = ?",
        )
        .bind(&record.answer_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        let Some((submission_status, session_id, question_id, question_version_id)) = answer else {
            return Err(RepositoryError::InvalidData("评分所属作答缺失".to_owned()));
        };
        if submission_status != "submitted" {
            return Err(RepositoryError::Conflict("作答尚未提交".to_owned()));
        }
        if question_id != record.question_id {
            return Err(RepositoryError::InvalidData(
                "评分题目与作答不一致".to_owned(),
            ));
        }
        let session_type: Option<(String,)> =
            sqlx::query_as("SELECT session_type FROM practice_sessions WHERE id = ?")
                .bind(&session_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(database_error)?;
        let Some((session_type,)) = session_type else {
            return Err(RepositoryError::InvalidData("评分所属会话缺失".to_owned()));
        };
        let exam_attempt_id = exam_attempt_id(&mut tx, &session_type, &session_id).await?;

        let final_score: Option<f64>;
        let mut confirmed_at = record.confirmed_at;
        let mut rejected_at = record.rejected_at;
        let mut reject_reason = record.reject_reason.clone();
        let mut failure_code = record.failure_code.clone();
        let mut failure_message = record.failure_message.clone();
        let mut adjustment: Option<(f64, f64, String)> = None;
        let (new_status, event_type, event_action, formal, payload) = match &plan.action {
            GradingAction::Confirm => {
                if record.status != "pending_confirmation" || record.raw_score.is_none() {
                    return Err(RepositoryError::Conflict(
                        "只有待确认且存在原始分的评分可以确认".to_owned(),
                    ));
                }
                final_score = record.raw_score;
                confirmed_at = Some(plan.now);
                (
                    "confirmed",
                    "grading_confirmed",
                    "confirm",
                    true,
                    serde_json::json!({"method": record.method}),
                )
            }
            GradingAction::Adjust { score, reason } => {
                if !record.status.is_empty()
                    && !matches!(
                        record.status.as_str(),
                        "pending_confirmation" | "rejected" | "failed" | "confirmed"
                    )
                {
                    return Err(RepositoryError::Conflict("当前评分状态不能改分".to_owned()));
                }
                if !score.is_finite() || *score < 0.0 || *score > record.max_score {
                    return Err(RepositoryError::InvalidData(
                        "改分必须在 0 到满分之间".to_owned(),
                    ));
                }
                let reason = reason.trim();
                if reason.is_empty() {
                    return Err(RepositoryError::InvalidData("改分原因不能为空".to_owned()));
                }
                let score = (*score * 1_000_000.0).round() / 1_000_000.0;
                let before = record.final_score.or(record.raw_score).unwrap_or(0.0);
                adjustment = Some((before, score, reason.to_owned()));
                final_score = Some(score);
                confirmed_at = Some(record.confirmed_at.unwrap_or(plan.now));
                rejected_at = None;
                reject_reason = None;
                failure_code = None;
                failure_message = None;
                (
                    "confirmed",
                    "grading_adjusted",
                    "adjust",
                    true,
                    serde_json::json!({
                        "method": record.method,
                        "before_score": before,
                        "after_score": score,
                        "reason": reason,
                    }),
                )
            }
            GradingAction::Reject { reason } => {
                if record.status != "pending_confirmation" {
                    return Err(RepositoryError::Conflict(
                        "只有待确认的评分可以驳回".to_owned(),
                    ));
                }
                let reason = reason.trim();
                if reason.is_empty() {
                    return Err(RepositoryError::InvalidData("驳回原因不能为空".to_owned()));
                }
                final_score = None;
                rejected_at = Some(plan.now);
                reject_reason = Some(reason.to_owned());
                (
                    "rejected",
                    "grading_rejected",
                    "reject",
                    false,
                    serde_json::json!({"method": record.method, "reason": reason}),
                )
            }
        };
        let decision_version = record.decision_version + 1;
        let review_eligible = if !formal {
            false
        } else if session_type == "exam" {
            if matches!(plan.action, GradingAction::Adjust { .. }) && record.status == "confirmed" {
                let previous: Option<(i64,)> = sqlx::query_as(
                    "SELECT review_eligible FROM learning_events WHERE grading_id = ? \
                     ORDER BY decision_version DESC LIMIT 1",
                )
                .bind(&record.id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(database_error)?;
                previous.map(|(value,)| value != 0).unwrap_or(false)
            } else {
                review_eligible(&mut *tx, "exam").await?
            }
        } else {
            true
        };
        let updated = sqlx::query(
            "UPDATE grading_records SET status = ?, final_score = ?, confirmed_at = ?, \
                    rejected_at = ?, reject_reason = ?, failure_code = ?, failure_message = ?, \
                    decision_version = ?, updated_at = ? \
             WHERE id = ? AND is_current = 1 AND decision_version = ?",
        )
        .bind(new_status)
        .bind(final_score)
        .bind(confirmed_at)
        .bind(rejected_at)
        .bind(&reject_reason)
        .bind(&failure_code)
        .bind(&failure_message)
        .bind(decision_version)
        .bind(plan.now)
        .bind(&record.id)
        .bind(record.decision_version)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        if updated.rows_affected() != 1 {
            return Err(RepositoryError::Conflict("评分记录已被并发修改".to_owned()));
        }
        if let Some((before_score, after_score, reason)) = &adjustment {
            let sequence: Option<(i64,)> = sqlx::query_as(
                "SELECT COALESCE(MAX(sequence), 0) + 1 FROM grading_adjustments \
                 WHERE grading_id = ?",
            )
            .bind(&record.id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(database_error)?;
            let sequence = sequence.map(|(value,)| value).unwrap_or(1);
            sqlx::query(
                "INSERT INTO grading_adjustments \
                 (id, grading_id, answer_id, sequence, before_score, after_score, reason, \
                  adjusted_at, created_at) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(&record.id)
            .bind(&record.answer_id)
            .bind(sequence)
            .bind(before_score)
            .bind(after_score)
            .bind(reason)
            .bind(plan.now)
            .bind(plan.now)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        }
        let mut payload = payload;
        if let Some((before_score, after_score, reason)) = &adjustment {
            payload["before_score"] = serde_json::json!(before_score);
            payload["after_score"] = serde_json::json!(after_score);
            payload["reason"] = serde_json::json!(reason);
            payload["action"] = serde_json::json!(event_action);
        }
        sqlx::query(
            "INSERT INTO learning_events \
             (id, event_type, grading_id, answer_id, question_id, session_id, exam_attempt_id, \
              decision_version, final_score, max_score, review_eligible, payload_json, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(event_type)
        .bind(&record.id)
        .bind(&record.answer_id)
        .bind(&record.question_id)
        .bind(&session_id)
        .bind(exam_attempt_id.as_deref())
        .bind(decision_version)
        .bind(final_score)
        .bind(record.max_score)
        .bind(if review_eligible { 1 } else { 0 })
        .bind(
            serde_json::to_string(&payload)
                .map_err(|error| RepositoryError::InvalidData(error.to_string()))?,
        )
        .bind(plan.now)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        sqlx::query("UPDATE practice_answers SET grading_status = ?, updated_at = ? WHERE id = ?")
            .bind(new_status)
            .bind(plan.now)
            .bind(&record.answer_id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        let force_clear_manual = matches!(plan.action, GradingAction::Adjust { .. });
        if formal {
            recompute_mistakes(&mut tx, &record.question_id, plan.now, force_clear_manual).await?;
            if review_eligible {
                let quality = quality_for_ratio(
                    final_score.unwrap_or(0.0) / record.max_score.max(f64::EPSILON),
                );
                recompute_review_schedule(
                    &mut tx,
                    &record.question_id,
                    &record.answer_id,
                    &question_version_id,
                    &record.id,
                    event_action,
                    quality,
                    decision_version,
                    plan.now,
                    force_clear_manual,
                )
                .await?;
            }
        }
        reconcile_exam_attempt(&mut *tx, &session_id, plan.now).await?;
        mark_stats_dirty(&mut *tx).await?;
        refresh_finished_session_summary(&mut tx, &session_id, plan.now).await?;
        let result = GradingActionResult {
            grading_id: record.id.clone(),
            answer_id: record.answer_id.clone(),
            status: new_status.to_owned(),
            final_score,
            max_score: record.max_score,
            decision_version,
            review_eligible,
            confirmed_at,
        };
        if let Some(idempotency) = &plan.idempotency {
            let response_json = serde_json::to_string(&result)
                .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
            insert_idempotency(
                &mut tx,
                &idempotency.scope,
                &idempotency.key,
                &idempotency.request_hash,
                &response_json,
                plan.now,
            )
            .await?;
        }
        tx.commit().await.map_err(database_error)?;
        Ok(result)
    }

    async fn regrade_grading(
        &self,
        plan: RegradeGradingPlan,
    ) -> Result<RegradeGradingResult, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        if let Some(idempotency) = &plan.idempotency {
            if let Some(existing) =
                load_idempotency(&mut *tx, &idempotency.scope, &idempotency.key).await?
            {
                if existing.request_hash != idempotency.request_hash {
                    return Err(RepositoryError::Conflict("幂等键已用于不同请求".to_owned()));
                }
                let result: RegradeGradingResult = serde_json::from_str(&existing.response_json)
                    .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
                tx.commit().await.map_err(database_error)?;
                return Ok(result);
            }
        }
        let record = sqlx::query_as::<_, GradingRecordRow>(
            "SELECT id, answer_id, question_id, attempt_no, is_current, method, status, \
                    raw_score, final_score, max_score, scoring_points_json, reason, loss_reason, \
                    reference_answer, suggestions, confidence, provider_id, model_id, \
                    provider_name, model_name, job_id, decision_version, confirmed_at, \
                    rejected_at, reject_reason, failure_code, failure_message, created_at, \
                    updated_at \
             FROM grading_records WHERE id = ? AND is_current = 1",
        )
        .bind(&plan.grading_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        let Some(record) = record else {
            let exists: Option<(String,)> =
                sqlx::query_as("SELECT id FROM grading_records WHERE id = ?")
                    .bind(&plan.grading_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(database_error)?;
            if exists.is_some() {
                return Err(RepositoryError::Conflict("评分记录不是当前记录".to_owned()));
            }
            return Err(RepositoryError::NotFound("评分记录不存在".to_owned()));
        };
        if record.method != "ai" {
            return Err(RepositoryError::Conflict("规则评分不能重判".to_owned()));
        }
        if !matches!(
            record.status.as_str(),
            "pending_confirmation" | "rejected" | "failed"
        ) {
            return Err(RepositoryError::Conflict("当前评分状态不能重判".to_owned()));
        }
        let answer: Option<(String, String, Option<String>)> = sqlx::query_as(
            "SELECT submission_status, session_id, grading_job_id \
             FROM practice_answers WHERE id = ?",
        )
        .bind(&record.answer_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        let Some((submission_status, session_id, _)) = answer else {
            return Err(RepositoryError::InvalidData("评分所属作答缺失".to_owned()));
        };
        if submission_status != "submitted" {
            return Err(RepositoryError::Conflict("作答尚未提交".to_owned()));
        }
        let superseded = sqlx::query(
            "UPDATE grading_records SET is_current = 0, status = 'superseded', updated_at = ? \
             WHERE id = ? AND is_current = 1 AND decision_version = ?",
        )
        .bind(plan.now)
        .bind(&record.id)
        .bind(record.decision_version)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        if superseded.rows_affected() != 1 {
            return Err(RepositoryError::Conflict("评分记录已被并发修改".to_owned()));
        }
        let job_id = Uuid::new_v4().to_string();
        let payload_json = serde_json::to_string(&plan.job_payload)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        sqlx::query(
            "INSERT INTO jobs \
             (id, kind, status, priority, payload_json, max_attempts, related_entity_type, \
              related_entity_id, created_at, updated_at) \
             VALUES (?, ?, 'pending', 0, ?, 3, 'practice_answer', ?, ?, ?)",
        )
        .bind(&job_id)
        .bind(&plan.job_kind)
        .bind(payload_json)
        .bind(&record.answer_id)
        .bind(plan.now)
        .bind(plan.now)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        sqlx::query(
            "UPDATE practice_answers SET grading_status = 'queued', grading_job_id = ?, \
             updated_at = ? WHERE id = ?",
        )
        .bind(&job_id)
        .bind(plan.now)
        .bind(&record.answer_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        refresh_finished_session_summary(&mut tx, &session_id, plan.now).await?;
        let result = RegradeGradingResult {
            grading_id: record.id.clone(),
            answer_id: record.answer_id.clone(),
            job_id,
            grading_status: "queued".to_owned(),
            superseded_grading_id: record.id.clone(),
        };
        if let Some(idempotency) = &plan.idempotency {
            let response_json = serde_json::to_string(&result)
                .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
            insert_idempotency(
                &mut tx,
                &idempotency.scope,
                &idempotency.key,
                &idempotency.request_hash,
                &response_json,
                plan.now,
            )
            .await?;
        }
        tx.commit().await.map_err(database_error)?;
        Ok(result)
    }

    async fn load_attachment_action_context(
        &self,
        answer_id: &str,
    ) -> Result<Option<AttachmentActionContext>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        attachment_action_context_conn(&mut conn, answer_id).await
    }

    async fn add_attachments(
        &self,
        plan: AddAttachmentsPlan,
    ) -> Result<PracticeAnswerRecord, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let context = attachment_action_context_conn(&mut *tx, &plan.answer_id)
            .await?
            .ok_or_else(|| RepositoryError::NotFound("作答不存在".to_owned()))?;
        ensure_answer_draft_mutable(&context, plan.now)?;
        if plan.attachments.is_empty() {
            return Err(RepositoryError::InvalidData("至少上传一张图片".to_owned()));
        }
        let active_count = context.answer.attachments.len();
        if active_count + plan.attachments.len() > 5 {
            return Err(RepositoryError::Conflict(
                "每题活动附件不能超过 5 张".to_owned(),
            ));
        }
        let active_bytes: i64 = context
            .answer
            .attachments
            .iter()
            .map(|attachment| attachment.size_bytes)
            .sum();
        let new_bytes: i64 = plan
            .attachments
            .iter()
            .map(|attachment| attachment.size_bytes)
            .sum();
        if active_bytes.saturating_add(new_bytes) > 25 * 1024 * 1024 {
            return Err(RepositoryError::Conflict(
                "每题附件总大小不能超过 25 MiB".to_owned(),
            ));
        }
        let next_sort = context
            .answer
            .attachments
            .iter()
            .map(|attachment| attachment.sort_order)
            .max()
            .unwrap_or(-1)
            + 1;
        for (index, attachment) in plan.attachments.iter().enumerate() {
            insert_attachment_row(
                &mut *tx,
                &plan.answer_id,
                next_sort + index as i64,
                attachment,
                plan.now,
            )
            .await?;
        }
        invalidate_answer_recognition(&mut *tx, &plan.answer_id, plan.now).await?;
        let answer = load_answer_record_conn(&mut *tx, &plan.answer_id).await?;
        tx.commit().await.map_err(database_error)?;
        Ok(answer)
    }

    async fn reorder_attachments(
        &self,
        answer_id: &str,
        attachment_ids: &[String],
        now: i64,
    ) -> Result<PracticeAnswerRecord, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let context = attachment_action_context_conn(&mut *tx, answer_id)
            .await?
            .ok_or_else(|| RepositoryError::NotFound("作答不存在".to_owned()))?;
        ensure_answer_draft_mutable(&context, now)?;
        let active = &context.answer.attachments;
        let mut unique = HashSet::new();
        if attachment_ids.len() != active.len()
            || attachment_ids.iter().any(|id| !unique.insert(id))
        {
            return Err(RepositoryError::InvalidData(
                "排序必须覆盖全部活动附件且不能重复".to_owned(),
            ));
        }
        for id in attachment_ids {
            if !active.iter().any(|attachment| attachment.id == *id) {
                return Err(RepositoryError::InvalidData(
                    "排序包含不属于当前作答的附件".to_owned(),
                ));
            }
        }
        for (position, id) in attachment_ids.iter().enumerate() {
            sqlx::query(
                "UPDATE answer_attachments SET sort_order = ?, updated_at = ? \
                 WHERE id = ? AND answer_id = ? AND deleted_at IS NULL",
            )
            .bind(position as i64)
            .bind(now)
            .bind(id)
            .bind(answer_id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        }
        let answer = load_answer_record_conn(&mut *tx, answer_id).await?;
        tx.commit().await.map_err(database_error)?;
        Ok(answer)
    }

    async fn delete_attachment(
        &self,
        answer_id: &str,
        attachment_id: &str,
        now: i64,
    ) -> Result<PracticeAnswerRecord, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let context = attachment_action_context_conn(&mut *tx, answer_id)
            .await?
            .ok_or_else(|| RepositoryError::NotFound("作答不存在".to_owned()))?;
        ensure_answer_draft_mutable(&context, now)?;
        if !context
            .answer
            .attachments
            .iter()
            .any(|attachment| attachment.id == attachment_id)
        {
            return Err(RepositoryError::NotFound("附件不存在".to_owned()));
        }
        sqlx::query(
            "UPDATE answer_attachments SET deleted_at = ?, updated_at = ? \
             WHERE id = ? AND answer_id = ? AND deleted_at IS NULL",
        )
        .bind(now)
        .bind(now)
        .bind(attachment_id)
        .bind(answer_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        invalidate_answer_recognition(&mut *tx, answer_id, now).await?;
        let answer = load_answer_record_conn(&mut *tx, answer_id).await?;
        tx.commit().await.map_err(database_error)?;
        Ok(answer)
    }

    async fn update_attachment_processing(
        &self,
        plan: UpdateAttachmentProcessingPlan,
    ) -> Result<PracticeAnswerRecord, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let context = attachment_action_context_conn(&mut *tx, &plan.answer_id)
            .await?
            .ok_or_else(|| RepositoryError::NotFound("作答不存在".to_owned()))?;
        ensure_answer_draft_mutable(&context, plan.now)?;
        if !context
            .answer
            .attachments
            .iter()
            .any(|attachment| attachment.id == plan.attachment_id)
        {
            return Err(RepositoryError::NotFound("附件不存在".to_owned()));
        }
        let crop_json = plan
            .crop
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let compress_json = plan
            .compress
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        sqlx::query(
            "UPDATE answer_attachments SET processed_relative_path = ?, width = ?, height = ?, \
                    rotation_degrees = ?, crop_json = ?, compress_json = ?, \
                    recognition_status = 'none', ocr_text = NULL, ocr_confidence = NULL, \
                    recognition_source = NULL, recognition_job_id = NULL, updated_at = ? \
             WHERE id = ? AND answer_id = ? AND deleted_at IS NULL",
        )
        .bind(&plan.processed_relative_path)
        .bind(plan.width)
        .bind(plan.height)
        .bind(plan.rotation_degrees)
        .bind(crop_json)
        .bind(compress_json)
        .bind(plan.now)
        .bind(&plan.attachment_id)
        .bind(&plan.answer_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        invalidate_answer_recognition(&mut *tx, &plan.answer_id, plan.now).await?;
        let answer = load_answer_record_conn(&mut *tx, &plan.answer_id).await?;
        tx.commit().await.map_err(database_error)?;
        Ok(answer)
    }

    async fn load_attachment(
        &self,
        attachment_id: &str,
    ) -> Result<Option<AttachmentRecord>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let row = sqlx::query_as::<_, AttachmentRow>(
            "SELECT id, answer_id, sort_order, original_filename, original_relative_path, \
                    processed_relative_path, mime_type, size_bytes, sha256, width, height, \
                    rotation_degrees, crop_json, compress_json, recognition_status, ocr_text, \
                    ocr_confidence, recognition_source, recognition_job_id, created_at, updated_at \
             FROM answer_attachments WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(attachment_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(database_error)?;
        row.map(attachment_record).transpose()
    }

    async fn trigger_recognition(
        &self,
        plan: RecognitionTriggerPlan,
    ) -> Result<TriggerRecognitionResult, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let context = attachment_action_context_conn(&mut *tx, &plan.answer_id)
            .await?
            .ok_or_else(|| RepositoryError::NotFound("作答不存在".to_owned()))?;
        ensure_answer_draft_mutable(&context, plan.now)?;
        if let Some(job_id) = &context.active_recognition_job_id {
            return Err(RepositoryError::Conflict(format!(
                "当前已有进行中的识别任务: {job_id}"
            )));
        }
        if plan.attachment_ids.is_empty() {
            return Err(RepositoryError::InvalidData("至少选择一张图片".to_owned()));
        }
        for attachment_id in &plan.attachment_ids {
            if !context
                .answer
                .attachments
                .iter()
                .any(|attachment| attachment.id == *attachment_id)
            {
                return Err(RepositoryError::InvalidData(
                    "识别包含不属于当前作答的附件".to_owned(),
                ));
            }
        }
        let job_id = Uuid::new_v4().to_string();
        let payload_json = serde_json::to_string(&plan.job_payload)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        sqlx::query(
            "INSERT INTO jobs \
             (id, kind, status, priority, payload_json, max_attempts, related_entity_type, \
              related_entity_id, created_at, updated_at) \
             VALUES (?, 'image_recognition', 'pending', 0, ?, 3, 'practice_answer', ?, ?, ?)",
        )
        .bind(&job_id)
        .bind(payload_json)
        .bind(&plan.answer_id)
        .bind(plan.now)
        .bind(plan.now)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        sqlx::query(
            "UPDATE practice_answers SET recognition_status = 'pending', recognition_job_id = ?, \
             recognition_confirmed_at = NULL, updated_at = ? WHERE id = ?",
        )
        .bind(&job_id)
        .bind(plan.now)
        .bind(&plan.answer_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        for attachment_id in &plan.attachment_ids {
            sqlx::query(
                "UPDATE answer_attachments SET recognition_status = 'pending', \
                 recognition_job_id = ?, ocr_text = NULL, ocr_confidence = NULL, \
                 recognition_source = NULL, updated_at = ? \
                 WHERE id = ? AND answer_id = ? AND deleted_at IS NULL",
            )
            .bind(&job_id)
            .bind(plan.now)
            .bind(attachment_id)
            .bind(&plan.answer_id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        }
        tx.commit().await.map_err(database_error)?;
        Ok(TriggerRecognitionResult {
            job_id,
            recognition_status: "pending".to_owned(),
            attachment_ids: plan.attachment_ids,
        })
    }

    async fn confirm_recognition(
        &self,
        plan: ConfirmRecognitionPlan,
    ) -> Result<RecognitionConfirmResult, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let context = attachment_action_context_conn(&mut *tx, &plan.answer_id)
            .await?
            .ok_or_else(|| RepositoryError::NotFound("作答不存在".to_owned()))?;
        ensure_answer_draft_mutable(&context, plan.now)?;
        let text = plan.text.trim();
        if text.is_empty() {
            return Err(RepositoryError::InvalidData("确认文本不能为空".to_owned()));
        }
        if text.chars().count() > 20_000 {
            return Err(RepositoryError::InvalidData("确认文本过长".to_owned()));
        }
        sqlx::query(
            "UPDATE practice_answers SET answer_text = ?, recognition_status = 'confirmed', \
             recognition_confirmed_at = ?, updated_at = ? WHERE id = ?",
        )
        .bind(text)
        .bind(plan.now)
        .bind(plan.now)
        .bind(&plan.answer_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        Ok(RecognitionConfirmResult {
            answer_id: plan.answer_id,
            recognition_status: "confirmed".to_owned(),
            answer_text: text.to_owned(),
            recognition_confirmed_at: plan.now,
        })
    }

    async fn finalize_recognition(
        &self,
        proposal: RecognitionProposal,
    ) -> Result<(), RepositoryError> {
        let now = aqb_common::now_ms();
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let fence: Option<(String,)> = sqlx::query_as(
            "SELECT id FROM jobs WHERE id = ? AND status = 'running' AND worker_id = ? \
             AND attempt = ? AND cancel_requested = 0",
        )
        .bind(&proposal.fence.job_id)
        .bind(&proposal.fence.worker_id)
        .bind(proposal.fence.attempt)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        if fence.is_none() {
            return Err(RepositoryError::Conflict("识别任务租约已失效".to_owned()));
        }
        let answer: Option<(String, i64, Option<String>)> = sqlx::query_as(
            "SELECT submission_status, is_latest, recognition_job_id \
             FROM practice_answers WHERE id = ?",
        )
        .bind(&proposal.answer_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        let Some((submission_status, is_latest, recognition_job_id)) = answer else {
            return Err(RepositoryError::NotFound("作答不存在".to_owned()));
        };
        if submission_status != "draft"
            || is_latest == 0
            || recognition_job_id.as_deref() != Some(proposal.fence.job_id.as_str())
        {
            tx.commit().await.map_err(database_error)?;
            return Ok(());
        }
        for outcome in &proposal.results {
            if !matches!(outcome.status.as_str(), "recognized" | "failed") {
                return Err(RepositoryError::InvalidData(
                    "识别结果状态不合法".to_owned(),
                ));
            }
            let text = outcome
                .text
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_owned);
            let status = if outcome.status == "recognized" && text.is_some() {
                "recognized"
            } else {
                "failed"
            };
            sqlx::query(
                "UPDATE answer_attachments SET ocr_text = ?, ocr_confidence = ?, \
                        recognition_source = ?, recognition_status = ?, updated_at = ? \
                 WHERE id = ? AND answer_id = ? AND recognition_job_id = ? \
                   AND deleted_at IS NULL",
            )
            .bind(&text)
            .bind(if status == "recognized" {
                outcome.confidence
            } else {
                None
            })
            .bind(if status == "recognized" {
                outcome.source.as_deref()
            } else {
                None
            })
            .bind(status)
            .bind(now)
            .bind(&outcome.attachment_id)
            .bind(&proposal.answer_id)
            .bind(&proposal.fence.job_id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        }
        let texts: Vec<(String,)> = sqlx::query_as(
            "SELECT ocr_text FROM answer_attachments \
             WHERE answer_id = ? AND recognition_job_id = ? AND deleted_at IS NULL \
               AND recognition_status = 'recognized' AND ocr_text IS NOT NULL \
             ORDER BY sort_order ASC, id ASC",
        )
        .bind(&proposal.answer_id)
        .bind(&proposal.fence.job_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(database_error)?;
        let aggregate = texts
            .into_iter()
            .map(|(text,)| text.trim().to_owned())
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        let status = if aggregate.is_empty() {
            "failed"
        } else {
            "recognized"
        };
        sqlx::query(
            "UPDATE practice_answers SET recognition_status = ?, recognized_text = ?, \
             updated_at = ? WHERE id = ? AND submission_status = 'draft' \
               AND recognition_job_id = ?",
        )
        .bind(status)
        .bind((!aggregate.is_empty()).then_some(aggregate))
        .bind(now)
        .bind(&proposal.answer_id)
        .bind(&proposal.fence.job_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        Ok(())
    }

    async fn get_setting_json(&self, key: &str) -> Result<Option<Value>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let raw: Option<(String,)> =
            sqlx::query_as("SELECT value_json FROM app_settings WHERE key = ?")
                .bind(key)
                .fetch_optional(&mut *conn)
                .await
                .map_err(database_error)?;
        raw.map(|(raw,)| serde_json::from_str(&raw))
            .transpose()
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))
    }

    async fn list_mistakes(
        &self,
        filter: &MistakeFilter,
    ) -> Result<Page<MistakeItem>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let rows = sqlx::query_as::<_, MistakeRow>(
            "SELECT m.id, m.question_id, m.question_version_id, q.stem, q.type AS question_type, \
                    q.difficulty, q.bank_id, m.wrong_count, m.first_wrong_at, m.last_wrong_at, \
                    m.last_answer_id, m.last_grading_id, m.last_session_id, m.user_note, \
                    m.mastered, m.mastered_at, m.created_at, m.updated_at \
             FROM mistakes m JOIN questions q ON q.id = m.question_id \
             WHERE q.deleted_at IS NULL \
               AND (?1 IS NULL OR m.mastered = ?1) \
               AND (?2 IS NULL OR q.bank_id = ?2) \
               AND (?3 IS NULL OR q.type = ?3) \
             ORDER BY m.last_wrong_at DESC, m.id DESC",
        )
        .bind(
            filter
                .mastered
                .map(|value| if value { 1_i64 } else { 0_i64 }),
        )
        .bind(filter.bank_id.as_deref())
        .bind(filter.question_type.as_deref())
        .fetch_all(&mut *conn)
        .await
        .map_err(database_error)?;
        let items = rows
            .into_iter()
            .map(|row| MistakeItem {
                id: row.id,
                question_id: row.question_id,
                question_version_id: row.question_version_id,
                stem: row.stem,
                question_type: row.question_type,
                difficulty: row.difficulty,
                bank_id: row.bank_id,
                wrong_count: row.wrong_count,
                first_wrong_at: row.first_wrong_at,
                last_wrong_at: row.last_wrong_at,
                last_answer_id: row.last_answer_id,
                last_grading_id: row.last_grading_id,
                last_session_id: row.last_session_id,
                user_note: row.user_note,
                mastered: row.mastered != 0,
                mastered_at: row.mastered_at,
                created_at: row.created_at,
                updated_at: row.updated_at,
            })
            .collect::<Vec<_>>();
        Ok(paginate(items, filter.page, filter.page_size))
    }

    async fn update_mistake(
        &self,
        mistake_id: &str,
        mastered: Option<bool>,
        note: Option<String>,
        now: i64,
    ) -> Result<MistakeItem, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let exists: Option<(String, i64)> =
            sqlx::query_as("SELECT question_id, mastered FROM mistakes WHERE id = ?")
                .bind(mistake_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(database_error)?;
        let Some((_, current_mastered)) = exists else {
            return Err(RepositoryError::NotFound("错题不存在".to_owned()));
        };
        let note_update = note.map(|note| {
            let trimmed = note.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            }
        });
        if let Some(note) = note_update.as_ref().and_then(|value| value.as_ref()) {
            if note.chars().count() > 1_000 {
                return Err(RepositoryError::InvalidData("错题备注过长".to_owned()));
            }
        }
        if let Some(mastered) = mastered {
            let mastered_at = if mastered { Some(now) } else { None };
            sqlx::query(
                "UPDATE mistakes SET mastered = ?, mastered_at = ?, updated_at = ? WHERE id = ?",
            )
            .bind(if mastered { 1_i64 } else { 0_i64 })
            .bind(mastered_at)
            .bind(now)
            .bind(mistake_id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        }
        if let Some(note) = note_update {
            sqlx::query("UPDATE mistakes SET user_note = ?, updated_at = ? WHERE id = ?")
                .bind(note)
                .bind(now)
                .bind(mistake_id)
                .execute(&mut *tx)
                .await
                .map_err(database_error)?;
        }
        let _ = current_mastered;
        let item = mistake_by_id(&mut *tx, mistake_id).await?;
        tx.commit().await.map_err(database_error)?;
        Ok(item)
    }

    async fn list_favorites(
        &self,
        filter: &FavoriteFilter,
    ) -> Result<Page<FavoriteItem>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let rows = sqlx::query_as::<_, FavoriteRow>(
            "SELECT f.id, f.question_id, v.id AS question_version_id, q.stem, \
                    q.type AS question_type, q.difficulty, q.bank_id, f.note, f.created_at, \
                    f.updated_at \
             FROM favorites f JOIN questions q ON q.id = f.question_id \
             JOIN question_versions v ON v.question_id = q.id \
               AND v.version_no = q.current_version_no \
             WHERE q.deleted_at IS NULL AND q.review_status = 'approved' AND q.status = 'active' \
               AND (?1 IS NULL OR q.bank_id = ?1) \
               AND (?2 IS NULL OR q.type = ?2) \
               AND (?3 IS NULL OR f.question_id = ?3) \
             ORDER BY f.created_at DESC, f.id DESC",
        )
        .bind(filter.bank_id.as_deref())
        .bind(filter.question_type.as_deref())
        .bind(filter.question_id.as_deref())
        .fetch_all(&mut *conn)
        .await
        .map_err(database_error)?;
        let items = rows
            .into_iter()
            .map(|row| FavoriteItem {
                id: row.id,
                question_id: row.question_id,
                question_version_id: row.question_version_id,
                stem: row.stem,
                question_type: row.question_type,
                difficulty: row.difficulty,
                bank_id: row.bank_id,
                note: row.note,
                created_at: row.created_at,
                updated_at: row.updated_at,
            })
            .collect::<Vec<_>>();
        Ok(paginate(items, filter.page, filter.page_size))
    }

    async fn create_favorite(
        &self,
        question_id: &str,
        note: Option<String>,
        now: i64,
    ) -> Result<FavoriteItem, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let visible: Option<(String,)> = sqlx::query_as(
            "SELECT id FROM questions WHERE id = ? AND review_status = 'approved' \
             AND status = 'active' AND deleted_at IS NULL",
        )
        .bind(question_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        if visible.is_none() {
            return Err(RepositoryError::NotFound("题目不可见".to_owned()));
        }
        let existing: Option<(String,)> =
            sqlx::query_as("SELECT id FROM favorites WHERE question_id = ?")
                .bind(question_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(database_error)?;
        if existing.is_some() {
            return Err(RepositoryError::Conflict("题目已收藏".to_owned()));
        }
        let note = note
            .map(|note| note.trim().to_owned())
            .filter(|note| !note.is_empty());
        if let Some(note) = &note {
            if note.chars().count() > 1_000 {
                return Err(RepositoryError::InvalidData("收藏备注过长".to_owned()));
            }
        }
        let id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO favorites (id, question_id, note, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(question_id)
        .bind(&note)
        .bind(now)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        let item = favorite_by_id(&mut *tx, &id).await?;
        tx.commit().await.map_err(database_error)?;
        Ok(item)
    }

    async fn update_favorite(
        &self,
        favorite_id: &str,
        note: Option<String>,
        now: i64,
    ) -> Result<FavoriteItem, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let exists: Option<(String,)> = sqlx::query_as("SELECT id FROM favorites WHERE id = ?")
            .bind(favorite_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(database_error)?;
        if exists.is_none() {
            return Err(RepositoryError::NotFound("收藏不存在".to_owned()));
        }
        if let Some(note) = note {
            let note = {
                let trimmed = note.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_owned())
                }
            };
            if let Some(note) = &note {
                if note.chars().count() > 1_000 {
                    return Err(RepositoryError::InvalidData("收藏备注过长".to_owned()));
                }
            }
            sqlx::query("UPDATE favorites SET note = ?, updated_at = ? WHERE id = ?")
                .bind(&note)
                .bind(now)
                .bind(favorite_id)
                .execute(&mut *tx)
                .await
                .map_err(database_error)?;
        }
        let item = favorite_by_id(&mut *tx, favorite_id).await?;
        tx.commit().await.map_err(database_error)?;
        Ok(item)
    }

    async fn delete_favorite(&self, favorite_id: &str) -> Result<bool, RepositoryError> {
        let deleted = sqlx::query("DELETE FROM favorites WHERE id = ?")
            .bind(favorite_id)
            .execute(self.database.pool())
            .await
            .map_err(database_error)?;
        Ok(deleted.rows_affected() == 1)
    }

    async fn list_reviews(
        &self,
        filter: &ReviewFilter,
    ) -> Result<Page<ReviewItem>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let due_cutoff = filter.due_before.unwrap_or_else(aqb_common::now_ms);
        let rows = sqlx::query_as::<_, ReviewRow>(
            "SELECT s.id, s.question_id, s.question_version_id, q.stem, q.type AS question_type, \
                    q.difficulty, q.bank_id, s.due_at, s.interval_days, s.ease_factor, \
                    s.repetitions, s.lapses, s.mastery_level, s.last_reviewed_at, \
                    s.last_quality, s.last_answer_id, s.last_grading_id, s.status, \
                    s.manual_mastered, s.manual_mastered_at, s.created_at, s.updated_at, \
                    v.snapshot_json \
             FROM review_schedules s JOIN questions q ON q.id = s.question_id \
             LEFT JOIN question_versions v ON v.id = s.question_version_id \
             WHERE q.deleted_at IS NULL \
               AND (?1 IS NULL OR s.status = ?1) \
               AND (?2 IS NULL OR s.due_at >= ?2) \
               AND (?3 IS NULL OR s.due_at <= ?3) \
               AND (?4 = 0 OR (s.status <> 'paused' AND s.due_at <= ?5)) \
               AND (?6 = 0 OR s.status <> 'paused') \
               AND (?7 IS NULL OR s.mastery_level = ?7) \
               AND (?8 IS NULL OR s.question_id = ?8) \
               AND (?9 IS NULL OR q.bank_id = ?9) \
             ORDER BY s.due_at ASC, s.id ASC",
        )
        .bind(filter.status.as_deref())
        .bind(filter.due_after)
        .bind(filter.due_before)
        .bind(if filter.due_only == Some(true) {
            1_i64
        } else {
            0_i64
        })
        .bind(due_cutoff)
        .bind(if filter.exclude_paused == Some(true) {
            1_i64
        } else {
            0_i64
        })
        .bind(filter.mastery_level)
        .bind(filter.question_id.as_deref())
        .bind(filter.bank_id.as_deref())
        .fetch_all(&mut *conn)
        .await
        .map_err(database_error)?;
        let mut items = Vec::new();
        for row in rows {
            if let Some(knowledge_point) = filter.knowledge_point_id.as_deref() {
                if !review_row_matches_knowledge_point(&row, knowledge_point)? {
                    continue;
                }
            }
            items.push(review_item_from_row(row));
        }
        Ok(paginate(items, filter.page, filter.page_size))
    }

    async fn review_summary(&self, now: i64) -> Result<ReviewSummary, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let timezone = setting_string(&mut *conn, "stats.timezone", "Asia/Shanghai").await?;
        let include_exams = setting_bool(&mut *conn, "review.include_exams", false).await?;
        let rows = sqlx::query_as::<_, ReviewRow>(
            "SELECT s.id, s.question_id, s.question_version_id, q.stem, q.type AS question_type, \
                    q.difficulty, q.bank_id, s.due_at, s.interval_days, s.ease_factor, \
                    s.repetitions, s.lapses, s.mastery_level, s.last_reviewed_at, \
                    s.last_quality, s.last_answer_id, s.last_grading_id, s.status, \
                    s.manual_mastered, s.manual_mastered_at, s.created_at, s.updated_at, \
                    v.snapshot_json \
             FROM review_schedules s JOIN questions q ON q.id = s.question_id \
             LEFT JOIN question_versions v ON v.id = s.question_version_id \
             WHERE q.deleted_at IS NULL",
        )
        .fetch_all(&mut *conn)
        .await
        .map_err(database_error)?;
        let day_start = aqb_application::learning::time::local_day_start_ms_tz(now, &timezone);
        let day_end = aqb_application::learning::time::local_day_end_ms_tz(now, &timezone);
        let mut summary = ReviewSummary {
            due_now: 0,
            due_today: 0,
            overdue: 0,
            next_due_at: None,
            active_count: 0,
            paused_count: 0,
            mastered_count: 0,
            policy: Sm2Policy {
                initial_interval_days: 1.0,
                ease_default: 2.5,
                min_ease: 1.3,
                mastered_interval_days: 21.0,
            },
            include_exams,
            timezone,
        };
        for row in rows {
            match row.status.as_str() {
                "paused" => summary.paused_count += 1,
                "mastered" => summary.mastered_count += 1,
                _ => summary.active_count += 1,
            }
            if row.status == "paused" {
                continue;
            }
            if row.due_at <= now {
                summary.due_now += 1;
            }
            if row.due_at >= day_start && row.due_at < day_end {
                summary.due_today += 1;
            }
            if row.due_at < day_start {
                summary.overdue += 1;
            }
            if row.due_at > now {
                summary.next_due_at = Some(match summary.next_due_at {
                    Some(current) => current.min(row.due_at),
                    None => row.due_at,
                });
            }
        }
        Ok(summary)
    }

    async fn get_review(&self, schedule_id: &str) -> Result<Option<ReviewItem>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let row = sqlx::query_as::<_, ReviewRow>(
            "SELECT s.id, s.question_id, s.question_version_id, q.stem, q.type AS question_type, \
                    q.difficulty, q.bank_id, s.due_at, s.interval_days, s.ease_factor, \
                    s.repetitions, s.lapses, s.mastery_level, s.last_reviewed_at, \
                    s.last_quality, s.last_answer_id, s.last_grading_id, s.status, \
                    s.manual_mastered, s.manual_mastered_at, s.created_at, s.updated_at, \
                    v.snapshot_json \
             FROM review_schedules s JOIN questions q ON q.id = s.question_id \
             LEFT JOIN question_versions v ON v.id = s.question_version_id \
             WHERE s.id = ? AND q.deleted_at IS NULL",
        )
        .bind(schedule_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(database_error)?;
        Ok(row.map(review_item_from_row))
    }

    async fn list_review_events(
        &self,
        query: &ReviewEventQuery,
    ) -> Result<Page<ReviewEventView>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let rows = sqlx::query_as::<_, ReviewEventRow>(
            "SELECT id, schedule_id, question_id, question_version_id, answer_id, grading_id, \
                    event_kind, event_key, quality, interval_before, ease_before, \
                    repetitions_before, lapses_before, mastery_before, status_before, \
                    interval_after, ease_after, repetitions_after, lapses_after, mastery_after, \
                    status_after, due_after, created_at \
             FROM review_events \
             WHERE (?1 IS NULL OR question_id = ?1) \
               AND (?2 IS NULL OR created_at >= ?2) \
               AND (?3 IS NULL OR created_at < ?3) \
             ORDER BY created_at DESC, id DESC",
        )
        .bind(query.question_id.as_deref())
        .bind(query.from_ms)
        .bind(query.to_ms)
        .fetch_all(&mut *conn)
        .await
        .map_err(database_error)?;
        let items = rows
            .into_iter()
            .filter(|row| {
                query.schedules.is_empty()
                    || query.schedules.iter().any(|id| id == &row.schedule_id)
            })
            .map(review_event_view)
            .collect::<Vec<_>>();
        Ok(paginate(items, query.page, query.page_size))
    }

    async fn apply_review_action(
        &self,
        plan: ReviewActionPlan,
    ) -> Result<ReviewItem, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let state = sqlx::query_as::<_, ReviewScheduleStateRow>(
            "SELECT s.id, s.question_id, s.question_version_id, s.due_at, s.interval_days, \
                    s.ease_factor, s.repetitions, s.lapses, s.mastery_level, \
                    s.status, s.manual_mastered, s.manual_mastered_at \
             FROM review_schedules s JOIN questions q ON q.id = s.question_id \
             WHERE s.id = ? AND q.deleted_at IS NULL",
        )
        .bind(&plan.schedule_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        let Some(state) = state else {
            return Err(RepositoryError::NotFound("复习记录不存在".to_owned()));
        };
        let mut status = state.status.clone();
        let mut manual_mastered = state.manual_mastered != 0;
        let mut manual_mastered_at = state.manual_mastered_at;
        let mut due_at = state.due_at;
        match plan.action {
            ReviewAction::Pause => {
                if status == "paused" {
                    return Err(RepositoryError::Conflict("复习已处于暂停状态".to_owned()));
                }
                status = "paused".to_owned();
            }
            ReviewAction::Resume => {
                if status != "paused" {
                    return Err(RepositoryError::Conflict("复习未暂停".to_owned()));
                }
                status = if manual_mastered || state.interval_days >= 21.0 {
                    "mastered".to_owned()
                } else {
                    "active".to_owned()
                };
            }
            ReviewAction::Master => {
                if !matches!(status.as_str(), "active" | "mastered") {
                    return Err(RepositoryError::Conflict(
                        "当前复习状态不能标记掌握".to_owned(),
                    ));
                }
                manual_mastered = true;
                manual_mastered_at = Some(plan.now);
                status = "mastered".to_owned();
            }
            ReviewAction::Reopen => {
                if status != "mastered" {
                    return Err(RepositoryError::Conflict(
                        "只有已掌握记录可以重新学习".to_owned(),
                    ));
                }
                manual_mastered = false;
                manual_mastered_at = None;
                status = "active".to_owned();
                due_at = plan.now;
            }
        }
        sqlx::query(
            "UPDATE review_schedules SET status = ?, manual_mastered = ?, manual_mastered_at = ?, \
                    due_at = ?, updated_at = ? WHERE id = ?",
        )
        .bind(&status)
        .bind(if manual_mastered { 1_i64 } else { 0_i64 })
        .bind(manual_mastered_at)
        .bind(due_at)
        .bind(plan.now)
        .bind(&plan.schedule_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        let event_key = format!("manual:{}", Uuid::new_v4());
        sqlx::query(
            "INSERT INTO review_events \
             (id, schedule_id, question_id, question_version_id, event_kind, event_key, quality, \
              interval_before, ease_before, repetitions_before, lapses_before, mastery_before, \
              status_before, interval_after, ease_after, repetitions_after, lapses_after, \
              mastery_after, status_after, due_after, created_at) \
             VALUES (?, ?, ?, ?, 'manual', ?, NULL, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(&state.id)
        .bind(&state.question_id)
        .bind(&state.question_version_id)
        .bind(&event_key)
        .bind(state.interval_days)
        .bind(state.ease_factor)
        .bind(state.repetitions)
        .bind(state.lapses)
        .bind(state.mastery_level)
        .bind(&state.status)
        .bind(state.interval_days)
        .bind(state.ease_factor)
        .bind(state.repetitions)
        .bind(state.lapses)
        .bind(state.mastery_level)
        .bind(&status)
        .bind(due_at)
        .bind(plan.now)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        let item = get_review_item_conn(&mut *tx, &plan.schedule_id).await?;
        tx.commit().await.map_err(database_error)?;
        Ok(item)
    }

    async fn select_review_question_ids(
        &self,
        question_ids: &[String],
        knowledge_point_ids: &[String],
        due_before: Option<i64>,
        due_after: Option<i64>,
        exclude_paused: bool,
        limit: i64,
    ) -> Result<Vec<String>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let rows = sqlx::query_as::<_, ReviewRow>(
            "SELECT s.id, s.question_id, s.question_version_id, q.stem, q.type AS question_type, \
                    q.difficulty, q.bank_id, s.due_at, s.interval_days, s.ease_factor, \
                    s.repetitions, s.lapses, s.mastery_level, s.last_reviewed_at, \
                    s.last_quality, s.last_answer_id, s.last_grading_id, s.status, \
                    s.manual_mastered, s.manual_mastered_at, s.created_at, s.updated_at, \
                    v.snapshot_json \
             FROM review_schedules s JOIN questions q ON q.id = s.question_id \
             LEFT JOIN question_versions v ON v.id = s.question_version_id \
             WHERE q.deleted_at IS NULL AND q.review_status = 'approved' \
               AND q.status = 'active' \
               AND (?1 IS NULL OR s.due_at <= ?1) \
               AND (?2 IS NULL OR s.due_at >= ?2) \
               AND (?3 = 0 OR s.status <> 'paused') \
             ORDER BY s.due_at ASC, s.id ASC",
        )
        .bind(due_before)
        .bind(due_after)
        .bind(if exclude_paused { 1_i64 } else { 0_i64 })
        .fetch_all(&mut *conn)
        .await
        .map_err(database_error)?;
        let mut selected = Vec::new();
        for row in rows {
            if !question_ids.is_empty() && !question_ids.iter().any(|id| id == &row.question_id) {
                continue;
            }
            if !knowledge_point_ids.is_empty()
                && !knowledge_point_ids
                    .iter()
                    .any(|id| review_row_matches_knowledge_point(&row, id).unwrap_or(false))
            {
                continue;
            }
            selected.push(row.question_id);
            if selected.len() as i64 >= limit {
                break;
            }
        }
        Ok(selected)
    }

    async fn list_exams(&self, filter: &ExamFilter) -> Result<Page<ExamSummary>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let rows = sqlx::query_as::<_, ExamRow>(
            "SELECT e.id, e.title, e.description, e.status, e.assembly_mode, \
                    e.assembly_config_json, e.duration_minutes, e.total_score, e.question_count, \
                    e.bank_ids_json, e.created_at, e.updated_at, \
                    EXISTS(SELECT 1 FROM exam_attempts a WHERE a.exam_id = e.id) AS has_attempts \
             FROM exams e \
             WHERE e.deleted_at IS NULL \
               AND ((?1 IS NULL AND e.status <> 'archived') OR (?1 IS NOT NULL AND e.status = ?1)) \
             ORDER BY e.created_at DESC, e.id DESC",
        )
        .bind(filter.status.as_deref())
        .fetch_all(&mut *conn)
        .await
        .map_err(database_error)?;
        let items = rows
            .into_iter()
            .map(exam_summary_from_row)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(paginate(items, filter.page, filter.page_size))
    }

    async fn get_exam_detail(&self, exam_id: &str) -> Result<Option<ExamDetail>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        exam_detail_conn(&mut conn, exam_id).await
    }

    async fn create_exam(&self, plan: CreateExamPlan) -> Result<CreateExamResult, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        if let Some(idempotency) = &plan.idempotency {
            if let Some(existing) =
                load_idempotency(&mut *tx, &idempotency.scope, &idempotency.key).await?
            {
                if existing.request_hash != idempotency.request_hash {
                    return Err(RepositoryError::Conflict("幂等键已用于不同请求".to_owned()));
                }
                let exam: ExamDetail = serde_json::from_str(&existing.response_json)
                    .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
                tx.commit().await.map_err(database_error)?;
                return Ok(CreateExamResult {
                    exam,
                    created: false,
                });
            }
        }
        let exam_id = Uuid::new_v4().to_string();
        insert_exam(&mut tx, &exam_id, &plan).await?;
        let exam = exam_detail_conn(&mut *tx, &exam_id)
            .await?
            .ok_or_else(|| RepositoryError::InvalidData("试卷无法读取".to_owned()))?;
        if let Some(idempotency) = &plan.idempotency {
            let response_json = serde_json::to_string(&exam)
                .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
            insert_idempotency(
                &mut tx,
                &idempotency.scope,
                &idempotency.key,
                &idempotency.request_hash,
                &response_json,
                plan.now,
            )
            .await?;
        }
        tx.commit().await.map_err(database_error)?;
        Ok(CreateExamResult {
            exam,
            created: true,
        })
    }

    async fn update_exam(&self, plan: UpdateExamPlan) -> Result<ExamDetail, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let exists: Option<(String,)> =
            sqlx::query_as("SELECT id FROM exams WHERE id = ? AND deleted_at IS NULL")
                .bind(&plan.exam_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(database_error)?;
        if exists.is_none() {
            return Err(RepositoryError::NotFound("试卷不存在".to_owned()));
        }
        let attempts: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM exam_attempts WHERE exam_id = ?")
                .bind(&plan.exam_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(database_error)?;
        if attempts > 0 {
            return Err(RepositoryError::Conflict(
                "已有尝试的试卷不能编辑".to_owned(),
            ));
        }
        let (refs, bank_ids, total) =
            resolve_exam_questions(&mut *tx, &plan.plan.questions).await?;
        validate_exam_total(plan.plan.total_score, total)?;
        let bank_ids = resolve_exam_banks(&mut *tx, &plan.plan.bank_ids, bank_ids).await?;
        let status = if plan.plan.publish {
            "published"
        } else {
            "draft"
        };
        let bank_ids_json = serde_json::to_string(&bank_ids)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let assembly_config_json = serde_json::to_string(&plan.plan.assembly_config)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        sqlx::query(
            "UPDATE exams SET title = ?, description = ?, bank_ids_json = ?, status = ?, \
                    assembly_mode = ?, assembly_config_json = ?, total_score = ?, \
                    duration_minutes = ?, question_count = ?, updated_at = ? WHERE id = ?",
        )
        .bind(&plan.plan.title)
        .bind(&plan.plan.description)
        .bind(bank_ids_json)
        .bind(status)
        .bind(&plan.plan.assembly_mode)
        .bind(assembly_config_json)
        .bind(total)
        .bind(plan.plan.duration_minutes)
        .bind(refs.len() as i64)
        .bind(plan.plan.now)
        .bind(&plan.exam_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        sqlx::query("DELETE FROM exam_questions WHERE exam_id = ?")
            .bind(&plan.exam_id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        insert_exam_questions(&mut *tx, &plan.exam_id, &refs, plan.plan.now).await?;
        let exam = exam_detail_conn(&mut *tx, &plan.exam_id)
            .await?
            .ok_or_else(|| RepositoryError::InvalidData("试卷无法读取".to_owned()))?;
        tx.commit().await.map_err(database_error)?;
        Ok(exam)
    }

    async fn archive_exam(&self, exam_id: &str) -> Result<ExamSummary, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let current = exam_summary_conn(&mut *tx, exam_id).await?;
        if current.status != "archived" {
            sqlx::query("UPDATE exams SET status = 'archived', updated_at = ? WHERE id = ?")
                .bind(aqb_common::now_ms())
                .bind(exam_id)
                .execute(&mut *tx)
                .await
                .map_err(database_error)?;
        }
        let summary = exam_summary_conn(&mut *tx, exam_id).await?;
        tx.commit().await.map_err(database_error)?;
        Ok(summary)
    }

    async fn restore_exam(&self, exam_id: &str) -> Result<ExamSummary, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let current = exam_summary_conn(&mut *tx, exam_id).await?;
        if current.status != "archived" {
            return Err(RepositoryError::Conflict("只有归档试卷可以恢复".to_owned()));
        }
        if current.has_attempts {
            return Err(RepositoryError::Conflict(
                "已有尝试的试卷不能恢复".to_owned(),
            ));
        }
        sqlx::query("UPDATE exams SET status = 'draft', updated_at = ? WHERE id = ?")
            .bind(aqb_common::now_ms())
            .bind(exam_id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        let summary = exam_summary_conn(&mut *tx, exam_id).await?;
        tx.commit().await.map_err(database_error)?;
        Ok(summary)
    }

    async fn publish_exam(&self, exam_id: &str) -> Result<ExamSummary, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let current = exam_summary_conn(&mut *tx, exam_id).await?;
        if current.status == "archived" {
            return Err(RepositoryError::Conflict("归档试卷不能发布".to_owned()));
        }
        if current.status != "published" {
            sqlx::query("UPDATE exams SET status = 'published', updated_at = ? WHERE id = ?")
                .bind(aqb_common::now_ms())
                .bind(exam_id)
                .execute(&mut *tx)
                .await
                .map_err(database_error)?;
        }
        let summary = exam_summary_conn(&mut *tx, exam_id).await?;
        tx.commit().await.map_err(database_error)?;
        Ok(summary)
    }

    async fn start_exam_attempt(
        &self,
        plan: StartExamPlan,
    ) -> Result<StartExamResult, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        if let Some(idempotency) = &plan.idempotency {
            if let Some(existing) =
                load_idempotency(&mut *tx, &idempotency.scope, &idempotency.key).await?
            {
                if existing.request_hash != idempotency.request_hash {
                    return Err(RepositoryError::Conflict("幂等键已用于不同请求".to_owned()));
                }
                let mut result: StartExamResult = serde_json::from_str(&existing.response_json)
                    .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
                result.created = false;
                tx.commit().await.map_err(database_error)?;
                return Ok(result);
            }
        }
        let exam: Option<(String, String, i64, f64, Option<i64>)> = sqlx::query_as(
            "SELECT title, status, duration_minutes, total_score, deleted_at \
             FROM exams WHERE id = ?",
        )
        .bind(&plan.exam_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        let Some((title, status, duration_minutes, total_score, deleted_at)) = exam else {
            return Err(RepositoryError::NotFound("试卷不存在".to_owned()));
        };
        if deleted_at.is_some() || status != "published" {
            return Err(RepositoryError::Conflict("试卷当前不可开始".to_owned()));
        }
        let refs = sqlx::query_as::<_, ExamRefRow>(
            "SELECT eq.question_id, eq.question_version_id, v.version_no, eq.score \
             FROM exam_questions eq \
             JOIN question_versions v ON v.id = eq.question_version_id \
             WHERE eq.exam_id = ? ORDER BY eq.order_no ASC",
        )
        .bind(&plan.exam_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(database_error)?;
        if refs.is_empty() {
            return Err(RepositoryError::InvalidData("试卷没有题目".to_owned()));
        }
        let mut refs = refs;
        let mut seed = None;
        if plan.shuffle_questions {
            let value = plan
                .random_seed
                .unwrap_or((plan.now as u64).wrapping_mul(6364136223846793005));
            seed = Some(value);
            let mut rng = SeededRng::new(value);
            for index in (1..refs.len()).rev() {
                let swap = (rng.next_u64() % (index as u64 + 1)) as usize;
                refs.swap(index, swap);
            }
        }
        let question_refs: Vec<QuestionRef> = refs
            .iter()
            .map(|row| QuestionRef {
                question_id: row.question_id.clone(),
                question_version_id: row.question_version_id.clone(),
                version_no: row.version_no,
                score: row.score,
            })
            .collect();
        let refs_json = serde_json::to_string(&question_refs)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let config_json = serde_json::to_string(&serde_json::json!({
            "exam_id": plan.exam_id,
            "shuffle_questions": plan.shuffle_questions,
            "random_seed": seed,
        }))
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let session_id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO practice_sessions \
             (id, session_type, mode, title, bank_id, exam_id, status, config_json, \
              question_refs_json, question_count, current_index, started_at, last_activity_at, \
              paused_at, finished_at, active_duration_ms, active_since, summary_json, \
              created_at, updated_at) \
             VALUES (?, 'exam', ?, ?, NULL, ?, 'in_progress', ?, ?, ?, 0, ?, ?, NULL, NULL, 0, ?, \
                     NULL, ?, ?)",
        )
        .bind(&session_id)
        .bind("paper")
        .bind(title)
        .bind(&plan.exam_id)
        .bind(config_json)
        .bind(refs_json)
        .bind(question_refs.len() as i64)
        .bind(plan.now)
        .bind(plan.now)
        .bind(plan.now)
        .bind(plan.now)
        .bind(plan.now)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        let attempt_id = Uuid::new_v4().to_string();
        let deadline_at = plan
            .now
            .saturating_add(duration_minutes.saturating_mul(60_000));
        sqlx::query(
            "INSERT INTO exam_attempts \
             (id, exam_id, session_id, status, started_at, deadline_at, max_score, created_at, \
              updated_at) \
             VALUES (?, ?, ?, 'in_progress', ?, ?, ?, ?, ?)",
        )
        .bind(&attempt_id)
        .bind(&plan.exam_id)
        .bind(&session_id)
        .bind(plan.now)
        .bind(deadline_at)
        .bind(total_score)
        .bind(plan.now)
        .bind(plan.now)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        let session = detail_conn(&mut *tx, &session_id)
            .await?
            .ok_or_else(|| RepositoryError::InvalidData("考试会话无法读取".to_owned()))?;
        let attempt = attempt_summary_conn(&mut *tx, &attempt_id).await?;
        let result = StartExamResult {
            attempt,
            session,
            created: true,
        };
        if let Some(idempotency) = &plan.idempotency {
            let response_json = serde_json::to_string(&result)
                .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
            insert_idempotency(
                &mut tx,
                &idempotency.scope,
                &idempotency.key,
                &idempotency.request_hash,
                &response_json,
                plan.now,
            )
            .await?;
        }
        tx.commit().await.map_err(database_error)?;
        Ok(result)
    }

    async fn get_exam_attempt(
        &self,
        attempt_id: &str,
    ) -> Result<Option<ExamAttemptSummary>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let row = sqlx::query_as::<_, ExamAttemptRow>(sqlx::AssertSqlSafe(attempt_summary_query()))
            .bind(attempt_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(database_error)?;
        Ok(row.map(attempt_summary_from_row))
    }

    async fn list_exam_attempts(
        &self,
        filter: &ExamAttemptFilter,
    ) -> Result<Page<ExamAttemptSummary>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let rows = sqlx::query_as::<_, ExamAttemptRow>(sqlx::AssertSqlSafe(format!(
            "{} WHERE (?1 IS NULL OR a.exam_id = ?1) AND (?2 IS NULL OR a.status = ?2) \
             ORDER BY a.started_at DESC, a.id DESC",
            attempt_summary_select()
        )))
        .bind(filter.exam_id.as_deref())
        .bind(filter.status.as_deref())
        .fetch_all(&mut *conn)
        .await
        .map_err(database_error)?;
        let items = rows.into_iter().map(attempt_summary_from_row).collect();
        Ok(paginate(items, filter.page, filter.page_size))
    }

    async fn get_exam_attempt_detail(
        &self,
        attempt_id: &str,
    ) -> Result<Option<ExamAttemptDetail>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let row = sqlx::query_as::<_, ExamAttemptRow>(sqlx::AssertSqlSafe(attempt_summary_query()))
            .bind(attempt_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(database_error)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let attempt = attempt_summary_from_row(row);
        let session = detail_conn(&mut conn, &attempt.session_id)
            .await?
            .ok_or_else(|| RepositoryError::InvalidData("考试会话缺失".to_owned()))?;
        let revealed = attempt.status == "confirmed";
        Ok(Some(ExamAttemptDetail {
            attempt,
            session,
            revealed,
        }))
    }

    async fn submit_exam_attempt(
        &self,
        plan: aqb_application::learning::ExamSubmitPlan,
    ) -> Result<SubmitExamResult, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        if let Some(idempotency) = &plan.idempotency {
            if let Some(existing) =
                load_idempotency(&mut *tx, &idempotency.scope, &idempotency.key).await?
            {
                if existing.request_hash != idempotency.request_hash {
                    return Err(RepositoryError::Conflict("幂等键已用于不同请求".to_owned()));
                }
                let result: SubmitExamResult = serde_json::from_str(&existing.response_json)
                    .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
                tx.commit().await.map_err(database_error)?;
                return Ok(result);
            }
        }
        let attempt: Option<(String, i64, String)> = sqlx::query_as(
            "SELECT status, deadline_at, session_id FROM exam_attempts WHERE id = ?",
        )
        .bind(&plan.attempt_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        let Some((status, deadline_at, session_id)) = attempt else {
            return Err(RepositoryError::NotFound("考试尝试不存在".to_owned()));
        };
        if session_id != plan.session_id {
            return Err(RepositoryError::InvalidData(
                "考试尝试与会话不匹配".to_owned(),
            ));
        }
        if status != "in_progress" {
            return Err(RepositoryError::Conflict("考试已提交".to_owned()));
        }
        if plan.submit_reason == "timeout" {
            if plan.now < deadline_at {
                return Err(RepositoryError::Conflict("考试尚未截止".to_owned()));
            }
        } else if plan.now >= deadline_at {
            return Err(RepositoryError::Conflict("考试已截止".to_owned()));
        }
        let context = context_conn(&mut *tx, &plan.session_id)
            .await?
            .ok_or_else(|| RepositoryError::NotFound("考试会话不存在".to_owned()))?;
        if context.session.session_type != "exam" {
            return Err(RepositoryError::InvalidData("会话不是考试".to_owned()));
        }
        let mut submitted =
            apply_submissions(&mut *tx, &plan.session_id, "exam", &plan.answers, plan.now).await?;
        let eligible = review_eligible(&mut *tx, "exam").await?;
        for missing in &plan.missing {
            submitted.push(
                submit_missing_exam_answer(
                    &mut *tx,
                    &plan.session_id,
                    &plan.attempt_id,
                    missing,
                    plan.now,
                    eligible,
                )
                .await?,
            );
        }
        let active = context
            .session
            .active_since
            .map(|since| (plan.now - since).max(0))
            .unwrap_or(0);
        sqlx::query(
            "UPDATE practice_sessions SET status = 'finished', finished_at = ?, paused_at = NULL, \
             active_since = NULL, active_duration_ms = active_duration_ms + ?, \
             last_activity_at = ?, updated_at = ? WHERE id = ?",
        )
        .bind(plan.now)
        .bind(active)
        .bind(plan.now)
        .bind(plan.now)
        .bind(&plan.session_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        sqlx::query(
            "UPDATE exam_attempts SET status = 'submitted', submit_reason = ?, submitted_at = ?, \
             duration_ms = ?, updated_at = ? WHERE id = ? AND status = 'in_progress'",
        )
        .bind(&plan.submit_reason)
        .bind(plan.now)
        .bind((plan.now - context.session.started_at).max(0))
        .bind(plan.now)
        .bind(&plan.attempt_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        reconcile_exam_attempt(&mut *tx, &plan.session_id, plan.now).await?;
        mark_stats_dirty(&mut *tx).await?;
        let attempt = attempt_summary_conn(&mut *tx, &plan.attempt_id).await?;
        let mut summary =
            practice_summary(&mut *tx, &plan.session_id, context.session.question_count).await?;
        if attempt.status != "confirmed" {
            trim_hidden_exam_scores("exam", Some(&attempt.status), &mut summary);
            for item in &mut submitted {
                item.final_score = None;
            }
        }
        let summary_json = serde_json::to_string(&summary)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        sqlx::query("UPDATE practice_sessions SET summary_json = ? WHERE id = ?")
            .bind(summary_json)
            .bind(&plan.session_id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        let session = detail_conn(&mut *tx, &plan.session_id)
            .await?
            .ok_or_else(|| RepositoryError::InvalidData("考试会话无法读取".to_owned()))?;
        let result = SubmitExamResult {
            attempt,
            session,
            submitted,
            summary,
        };
        if let Some(idempotency) = &plan.idempotency {
            let response_json = serde_json::to_string(&result)
                .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
            insert_idempotency(
                &mut tx,
                &idempotency.scope,
                &idempotency.key,
                &idempotency.request_hash,
                &response_json,
                plan.now,
            )
            .await?;
        }
        tx.commit().await.map_err(database_error)?;
        Ok(result)
    }

    async fn list_expired_exam_attempts(
        &self,
        now: i64,
    ) -> Result<Vec<ExamAttemptSummary>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let rows = sqlx::query_as::<_, ExamAttemptRow>(sqlx::AssertSqlSafe(format!(
            "{} WHERE a.status = 'in_progress' AND a.deadline_at <= ?1 \
             ORDER BY a.deadline_at ASC, a.id ASC",
            attempt_summary_select()
        )))
        .bind(now)
        .fetch_all(&mut *conn)
        .await
        .map_err(database_error)?;
        Ok(rows.into_iter().map(attempt_summary_from_row).collect())
    }

    async fn get_learning_settings(&self) -> Result<LearningSettings, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        learning_settings_conn(&mut conn).await
    }

    async fn save_learning_settings(
        &self,
        settings: &LearningSettings,
        now: i64,
    ) -> Result<(), RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        upsert_setting(
            &mut *tx,
            "review.include_exams",
            serde_json::json!(settings.review_include_exams),
            now,
        )
        .await?;
        upsert_setting(
            &mut *tx,
            "exam.auto_submit_on_timeout",
            serde_json::json!(settings.exam_auto_submit_on_timeout),
            now,
        )
        .await?;
        upsert_setting(
            &mut *tx,
            "stats.timezone",
            serde_json::json!(settings.stats_timezone),
            now,
        )
        .await?;
        upsert_setting(
            &mut *tx,
            "stats.subjective_correct_ratio",
            serde_json::json!(settings.stats_subjective_correct_ratio),
            now,
        )
        .await?;
        tx.commit().await.map_err(database_error)?;
        Ok(())
    }

    async fn stats_state(&self) -> Result<StatsStateView, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        stats_state_view_conn(&mut conn).await
    }

    async fn rebuild_stats(&self, now: i64) -> Result<StatsRebuildResult, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        rebuild_stats_conn(&mut conn, now).await
    }

    async fn stats_overview(
        &self,
        query: &StatsQuery,
        now: i64,
    ) -> Result<StatsOverview, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let settings = ensure_stats_current_conn(&mut conn, now).await?;
        let raw = load_stats_raw(
            &mut *conn,
            &settings.stats_timezone,
            settings.stats_subjective_correct_ratio,
        )
        .await?;
        Ok(compute_overview(
            &raw,
            query,
            &settings.stats_timezone,
            settings.stats_subjective_correct_ratio,
        ))
    }

    async fn stats_trends(
        &self,
        query: &StatsTrendsQuery,
        now: i64,
    ) -> Result<StatsTrends, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let settings = ensure_stats_current_conn(&mut conn, now).await?;
        let raw = load_stats_raw(
            &mut *conn,
            &settings.stats_timezone,
            settings.stats_subjective_correct_ratio,
        )
        .await?;
        compute_trends(
            &raw,
            query,
            &settings.stats_timezone,
            settings.stats_subjective_correct_ratio,
        )
    }

    async fn stats_knowledge_points(
        &self,
        query: &StatsQuery,
        now: i64,
    ) -> Result<StatsKnowledgePoints, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let settings = ensure_stats_current_conn(&mut conn, now).await?;
        let raw = load_stats_raw(
            &mut *conn,
            &settings.stats_timezone,
            settings.stats_subjective_correct_ratio,
        )
        .await?;
        let items = compute_knowledge_points(
            &raw,
            query,
            &settings.stats_timezone,
            settings.stats_subjective_correct_ratio,
        );
        Ok(StatsKnowledgePoints { items })
    }

    async fn stats_mistakes(
        &self,
        query: &StatsQuery,
        now: i64,
    ) -> Result<StatsMistakeDistribution, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        let _ = ensure_stats_current_conn(&mut conn, now).await?;
        let rows: Vec<(i64, String, String)> = sqlx::query_as(
            "SELECT m.mastered, q.type, q.bank_id FROM mistakes m \
             JOIN questions q ON q.id = m.question_id \
             WHERE q.deleted_at IS NULL \
               AND (?1 IS NULL OR q.bank_id = ?1) \
               AND (?2 IS NULL OR q.type = ?2)",
        )
        .bind(query.bank_id.as_deref())
        .bind(query.question_type.as_deref())
        .fetch_all(&mut *conn)
        .await
        .map_err(database_error)?;
        let mut total = 0_i64;
        let mut mastered = 0_i64;
        let mut by_type: std::collections::BTreeMap<String, i64> =
            std::collections::BTreeMap::new();
        let mut by_bank: std::collections::BTreeMap<String, i64> =
            std::collections::BTreeMap::new();
        for (is_mastered, question_type, bank_id) in rows {
            total += 1;
            if is_mastered != 0 {
                mastered += 1;
            }
            *by_type.entry(question_type).or_default() += 1;
            *by_bank.entry(bank_id).or_default() += 1;
        }
        let item = |key: String, count: i64| StatsBreakdownItem {
            key,
            label: None,
            answer_count: count,
            correct_count: 0,
            wrong_count: count,
            accuracy: 0.0,
        };
        Ok(StatsMistakeDistribution {
            total,
            unmastered: total - mastered,
            mastered,
            by_type: by_type
                .into_iter()
                .map(|(key, count)| item(key, count))
                .collect(),
            by_bank: by_bank
                .into_iter()
                .map(|(key, count)| item(key, count))
                .collect(),
        })
    }
}

fn exam_summary_from_row(row: ExamRow) -> Result<ExamSummary, RepositoryError> {
    let bank_ids: Vec<String> = row
        .bank_ids_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))?
        .unwrap_or_default();
    Ok(ExamSummary {
        id: row.id,
        title: row.title,
        description: row.description,
        status: row.status,
        assembly_mode: row.assembly_mode,
        duration_minutes: row.duration_minutes,
        total_score: row.total_score,
        question_count: row.question_count,
        bank_ids,
        has_attempts: row.has_attempts != 0,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

fn exam_row_query() -> &'static str {
    "SELECT e.id, e.title, e.description, e.status, e.assembly_mode, \
            e.assembly_config_json, e.duration_minutes, e.total_score, e.question_count, \
            e.bank_ids_json, e.created_at, e.updated_at, \
            EXISTS(SELECT 1 FROM exam_attempts a WHERE a.exam_id = e.id) AS has_attempts \
     FROM exams e WHERE e.deleted_at IS NULL AND e.id = ?1"
}

async fn exam_summary_conn(
    conn: &mut SqliteConnection,
    exam_id: &str,
) -> Result<ExamSummary, RepositoryError> {
    let row = sqlx::query_as::<_, ExamRow>(exam_row_query())
        .bind(exam_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(database_error)?
        .ok_or_else(|| RepositoryError::NotFound("试卷不存在".to_owned()))?;
    exam_summary_from_row(row)
}

async fn exam_detail_conn(
    conn: &mut SqliteConnection,
    exam_id: &str,
) -> Result<Option<ExamDetail>, RepositoryError> {
    let row = sqlx::query_as::<_, ExamRow>(exam_row_query())
        .bind(exam_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(database_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    let question_rows = sqlx::query_as::<_, ExamQuestionRow>(
        "SELECT eq.order_no, eq.question_id, eq.question_version_id, eq.score, \
                v.snapshot_json \
         FROM exam_questions eq JOIN question_versions v ON v.id = eq.question_version_id \
         WHERE eq.exam_id = ? ORDER BY eq.order_no ASC",
    )
    .bind(exam_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(database_error)?;
    let mut questions = Vec::with_capacity(question_rows.len());
    for question in question_rows {
        let snapshot: QuestionVersionSnapshot = serde_json::from_str(&question.snapshot_json)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        questions.push(aqb_application::learning::ExamQuestionView {
            order_no: question.order_no,
            question_id: question.question_id,
            question_version_id: question.question_version_id,
            score: question.score,
            stem: snapshot.stem,
            question_type: snapshot.question_type.as_str().to_owned(),
            difficulty: snapshot.difficulty.as_str().to_owned(),
            options: snapshot.options,
            knowledge_points: snapshot.knowledge_points,
        });
    }
    let attempt_rows = sqlx::query_as::<_, ExamAttemptRow>(sqlx::AssertSqlSafe(format!(
        "{} WHERE a.exam_id = ?1 ORDER BY a.started_at DESC, a.id DESC",
        attempt_summary_select()
    )))
    .bind(exam_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(database_error)?;
    let attempts = attempt_rows
        .into_iter()
        .map(attempt_summary_from_row)
        .collect();
    let bank_ids: Vec<String> = row
        .bank_ids_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))?
        .unwrap_or_default();
    let assembly_config = row
        .assembly_config_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
    Ok(Some(ExamDetail {
        id: row.id,
        title: row.title,
        description: row.description,
        status: row.status,
        assembly_mode: row.assembly_mode,
        duration_minutes: row.duration_minutes,
        total_score: row.total_score,
        question_count: row.question_count,
        bank_ids,
        assembly_config,
        questions,
        attempts,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }))
}

async fn resolve_exam_questions(
    conn: &mut SqliteConnection,
    questions: &[ExamQuestionPlan],
) -> Result<(Vec<ExamRefRow>, Vec<String>, f64), RepositoryError> {
    if questions.is_empty() {
        return Err(RepositoryError::InvalidData("试卷题目不能为空".to_owned()));
    }
    let mut seen = HashSet::new();
    let mut refs = Vec::with_capacity(questions.len());
    let mut bank_ids = Vec::new();
    let mut total = 0.0;
    for question in questions {
        if !seen.insert(question.question_id.clone()) {
            return Err(RepositoryError::InvalidData("试卷题目重复".to_owned()));
        }
        if !question.score.is_finite() || question.score <= 0.0 {
            return Err(RepositoryError::InvalidData(
                "题目分值必须大于 0".to_owned(),
            ));
        }
        let row: Option<(String, i64)> = sqlx::query_as(
            "SELECT bank_id, current_version_no FROM questions \
             WHERE id = ? AND review_status = 'approved' AND status = 'active' \
               AND deleted_at IS NULL",
        )
        .bind(&question.question_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(database_error)?;
        let Some((bank_id, version_no)) = row else {
            return Err(RepositoryError::Conflict(format!(
                "题目不可用: {}",
                question.question_id
            )));
        };
        let version: Option<(String, i64)> = sqlx::query_as(
            "SELECT id, version_no FROM question_versions WHERE question_id = ? AND version_no = ?",
        )
        .bind(&question.question_id)
        .bind(version_no)
        .fetch_optional(&mut *conn)
        .await
        .map_err(database_error)?;
        let Some((version_id, version_no)) = version else {
            return Err(RepositoryError::Conflict("题目版本不可用".to_owned()));
        };
        if !bank_ids.contains(&bank_id) {
            bank_ids.push(bank_id);
        }
        total += question.score;
        refs.push(ExamRefRow {
            question_id: question.question_id.clone(),
            question_version_id: version_id,
            version_no,
            score: question.score,
        });
    }
    Ok((refs, bank_ids, round6(total)))
}

fn validate_exam_total(requested: f64, computed: f64) -> Result<(), RepositoryError> {
    if requested > 0.0 && (requested - computed).abs() > 1e-6 {
        return Err(RepositoryError::InvalidData(
            "试卷总分与题目分值合计不一致".to_owned(),
        ));
    }
    Ok(())
}

async fn resolve_exam_banks(
    conn: &mut SqliteConnection,
    requested: &[String],
    derived: Vec<String>,
) -> Result<Vec<String>, RepositoryError> {
    if requested.is_empty() {
        return Ok(derived);
    }
    let mut banks = Vec::new();
    for bank_id in requested {
        let exists: Option<(String,)> =
            sqlx::query_as("SELECT id FROM question_banks WHERE id = ? AND deleted_at IS NULL")
                .bind(bank_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(database_error)?;
        if exists.is_none() {
            return Err(RepositoryError::NotFound(format!("题库不存在: {bank_id}")));
        }
        if !banks.contains(bank_id) {
            banks.push(bank_id.clone());
        }
    }
    Ok(banks)
}

async fn insert_exam_questions(
    conn: &mut SqliteConnection,
    exam_id: &str,
    refs: &[ExamRefRow],
    now: i64,
) -> Result<(), RepositoryError> {
    for (index, reference) in refs.iter().enumerate() {
        sqlx::query(
            "INSERT INTO exam_questions \
             (id, exam_id, question_id, question_version_id, order_no, score, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(exam_id)
        .bind(&reference.question_id)
        .bind(&reference.question_version_id)
        .bind(index as i64 + 1)
        .bind(reference.score)
        .bind(now)
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
    }
    Ok(())
}

async fn insert_exam(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    exam_id: &str,
    plan: &CreateExamPlan,
) -> Result<(), RepositoryError> {
    if plan.title.trim().is_empty() {
        return Err(RepositoryError::InvalidData("试卷标题不能为空".to_owned()));
    }
    if !(1..=1440).contains(&plan.duration_minutes) {
        return Err(RepositoryError::InvalidData(
            "考试时长必须在 1 到 1440 分钟之间".to_owned(),
        ));
    }
    let (refs, derived_banks, total) = resolve_exam_questions(&mut *tx, &plan.questions).await?;
    validate_exam_total(plan.total_score, total)?;
    let bank_ids = resolve_exam_banks(&mut *tx, &plan.bank_ids, derived_banks).await?;
    let bank_ids_json = serde_json::to_string(&bank_ids)
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
    let assembly_config_json = serde_json::to_string(&plan.assembly_config)
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
    let status = if plan.publish { "published" } else { "draft" };
    sqlx::query(
        "INSERT INTO exams \
         (id, title, description, bank_ids_json, status, assembly_mode, assembly_config_json, \
          total_score, duration_minutes, question_count, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(exam_id)
    .bind(plan.title.trim())
    .bind(&plan.description)
    .bind(bank_ids_json)
    .bind(status)
    .bind(&plan.assembly_mode)
    .bind(assembly_config_json)
    .bind(total)
    .bind(plan.duration_minutes)
    .bind(refs.len() as i64)
    .bind(plan.now)
    .bind(plan.now)
    .execute(&mut **tx)
    .await
    .map_err(database_error)?;
    insert_exam_questions(&mut **tx, exam_id, &refs, plan.now).await?;
    Ok(())
}

fn attempt_summary_select() -> &'static str {
    "SELECT a.id, a.exam_id, a.session_id, a.status, a.submit_reason, a.started_at, \
            a.deadline_at, a.submitted_at, a.duration_ms, a.max_score, a.raw_score, \
            a.confirmed_score, a.confirmed_at, a.created_at, a.updated_at, \
            (SELECT COUNT(*) FROM practice_answers pa \
             WHERE pa.session_id = a.session_id AND pa.is_latest = 1 \
               AND pa.submission_status = 'submitted' \
               AND pa.grading_status IN ('queued', 'grading', 'pending_confirmation')) \
                AS pending_count, \
            (SELECT COUNT(*) FROM practice_answers pa \
             WHERE pa.session_id = a.session_id AND pa.is_latest = 1 \
               AND pa.submission_status = 'submitted' AND pa.grading_status = 'failed') \
                AS failed_count, \
            (SELECT COUNT(*) FROM practice_answers pa \
             WHERE pa.session_id = a.session_id AND pa.is_latest = 1 \
               AND pa.submission_status = 'submitted' AND pa.grading_status = 'rejected') \
                AS rejected_count, \
            (SELECT COUNT(*) FROM practice_answers pa \
             WHERE pa.session_id = a.session_id AND pa.is_latest = 1 \
               AND pa.submission_status = 'submitted' AND pa.grading_status = 'confirmed') \
                AS confirmed_count, \
            (SELECT question_count FROM practice_sessions ps \
             WHERE ps.id = a.session_id) AS question_count \
     FROM exam_attempts a"
}

fn attempt_summary_query() -> String {
    format!("{} WHERE a.id = ?1", attempt_summary_select())
}

fn attempt_summary_from_row(row: ExamAttemptRow) -> ExamAttemptSummary {
    let revealed = row.status == "confirmed";
    ExamAttemptSummary {
        id: row.id,
        exam_id: row.exam_id,
        session_id: row.session_id,
        status: row.status,
        submit_reason: row.submit_reason,
        started_at: row.started_at,
        deadline_at: row.deadline_at,
        submitted_at: row.submitted_at,
        duration_ms: row.duration_ms,
        max_score: row.max_score,
        raw_score: if revealed { row.raw_score } else { None },
        confirmed_score: if revealed { row.confirmed_score } else { None },
        confirmed_at: if revealed { row.confirmed_at } else { None },
        pending_count: row.pending_count,
        failed_count: row.failed_count,
        rejected_count: row.rejected_count,
        confirmed_count: row.confirmed_count,
        question_count: row.question_count,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

async fn attempt_summary_conn(
    conn: &mut SqliteConnection,
    attempt_id: &str,
) -> Result<ExamAttemptSummary, RepositoryError> {
    let row = sqlx::query_as::<_, ExamAttemptRow>(sqlx::AssertSqlSafe(attempt_summary_query()))
        .bind(attempt_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(database_error)?
        .ok_or_else(|| RepositoryError::NotFound("考试尝试不存在".to_owned()))?;
    Ok(attempt_summary_from_row(row))
}

async fn submit_missing_exam_answer(
    conn: &mut SqliteConnection,
    session_id: &str,
    attempt_id: &str,
    missing: &ExamMissingAnswer,
    now: i64,
    eligible: bool,
) -> Result<SubmittedAnswerView, RepositoryError> {
    let attempt_no: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(attempt_no), 0) + 1 FROM practice_answers \
         WHERE session_id = ? AND question_id = ?",
    )
    .bind(session_id)
    .bind(&missing.question_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(database_error)?;
    sqlx::query(
        "UPDATE practice_answers SET is_latest = 0 WHERE session_id = ? AND question_id = ? \
         AND is_latest = 1",
    )
    .bind(session_id)
    .bind(&missing.question_id)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    let answer_id = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO practice_answers \
         (id, session_id, question_id, question_version_id, question_index, attempt_no, \
          submission_status, grading_status, answer_mode, submitted_at, is_latest, created_at, \
          updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, 'submitted', 'confirmed', 'text', ?, 1, ?, ?)",
    )
    .bind(&answer_id)
    .bind(session_id)
    .bind(&missing.question_id)
    .bind(&missing.question_version_id)
    .bind(missing.question_index)
    .bind(attempt_no)
    .bind(now)
    .bind(now)
    .bind(now)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    let grading_id = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO grading_records \
         (id, answer_id, question_id, attempt_no, is_current, method, status, raw_score, \
          max_score, final_score, confirmed_at, decision_version, created_at, updated_at) \
         VALUES (?, ?, ?, 1, 1, 'rule', 'confirmed', 0.0, ?, 0.0, ?, 1, ?, ?)",
    )
    .bind(&grading_id)
    .bind(&answer_id)
    .bind(&missing.question_id)
    .bind(missing.max_score)
    .bind(now)
    .bind(now)
    .bind(now)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    sqlx::query(
        "INSERT INTO learning_events \
         (id, event_type, grading_id, answer_id, question_id, session_id, exam_attempt_id, \
          decision_version, final_score, max_score, review_eligible, payload_json, created_at) \
         VALUES (?, 'grading_confirmed', ?, ?, ?, ?, ?, 1, 0.0, ?, ?, ?, ?)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(&grading_id)
    .bind(&answer_id)
    .bind(&missing.question_id)
    .bind(session_id)
    .bind(attempt_id)
    .bind(missing.max_score)
    .bind(if eligible { 1 } else { 0 })
    .bind(
        serde_json::to_string(&serde_json::json!({
            "method": "rule",
            "reason": "unanswered"
        }))
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))?,
    )
    .bind(now)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    recompute_mistakes(conn, &missing.question_id, now, false).await?;
    if eligible {
        recompute_review_schedule(
            conn,
            &missing.question_id,
            &answer_id,
            &missing.question_version_id,
            &grading_id,
            "confirm",
            quality_for_ratio(0.0),
            1,
            now,
            false,
        )
        .await?;
    }
    Ok(SubmittedAnswerView {
        answer_id,
        question_id: missing.question_id.clone(),
        grading_status: "confirmed".to_owned(),
        final_score: Some(0.0),
        failure_code: None,
    })
}

async fn reconcile_exam_attempt(
    conn: &mut SqliteConnection,
    session_id: &str,
    now: i64,
) -> Result<(), RepositoryError> {
    let attempt: Option<(String, String, Option<i64>)> =
        sqlx::query_as("SELECT id, status, confirmed_at FROM exam_attempts WHERE session_id = ?")
            .bind(session_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(database_error)?;
    let Some((attempt_id, status, confirmed_at)) = attempt else {
        return Ok(());
    };
    if !matches!(status.as_str(), "submitted" | "confirmed") {
        return Ok(());
    }
    let question_count: i64 =
        sqlx::query_scalar("SELECT question_count FROM practice_sessions WHERE id = ?")
            .bind(session_id)
            .fetch_one(&mut *conn)
            .await
            .map_err(database_error)?;
    let confirmed_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM practice_answers a \
         JOIN grading_records g ON g.answer_id = a.id AND g.is_current = 1 \
         WHERE a.session_id = ? AND a.is_latest = 1 AND a.submission_status = 'submitted' \
           AND g.status = 'confirmed'",
    )
    .bind(session_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(database_error)?;
    let raw_score: f64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(g.raw_score), 0.0) FROM practice_answers a \
         JOIN grading_records g ON g.answer_id = a.id AND g.is_current = 1 \
         WHERE a.session_id = ? AND a.is_latest = 1 AND a.submission_status = 'submitted'",
    )
    .bind(session_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(database_error)?;
    let confirmed_score: f64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(g.final_score), 0.0) FROM practice_answers a \
         JOIN grading_records g ON g.answer_id = a.id AND g.is_current = 1 \
         WHERE a.session_id = ? AND a.is_latest = 1 AND a.submission_status = 'submitted' \
           AND g.status = 'confirmed'",
    )
    .bind(session_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(database_error)?;
    let all_confirmed = question_count > 0 && confirmed_count == question_count;
    let new_status = if all_confirmed || status == "confirmed" {
        "confirmed"
    } else {
        "submitted"
    };
    let confirmed_at = if all_confirmed {
        confirmed_at.or(Some(now))
    } else {
        confirmed_at
    };
    sqlx::query(
        "UPDATE exam_attempts SET status = ?, raw_score = ?, confirmed_score = ?, \
         confirmed_at = ?, updated_at = ? WHERE id = ?",
    )
    .bind(new_status)
    .bind(round6(raw_score))
    .bind(round6(confirmed_score))
    .bind(confirmed_at)
    .bind(now)
    .bind(&attempt_id)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    Ok(())
}

struct StatsUnit {
    session_type: String,
    date: String,
    bank_id: String,
    question_type: String,
    knowledge_points: Vec<(String, String)>,
    final_score: f64,
    max_score: f64,
    correct: bool,
}

struct StatsAttempt {
    date: String,
    bank_id: String,
    question_type: String,
    knowledge_points: Vec<(String, String)>,
}

struct StatsSession {
    date: String,
    session_type: String,
    duration_ms: i64,
    banks: Vec<String>,
}

struct StatsExam {
    date: String,
    banks: Vec<String>,
}

struct StatsRaw {
    units: Vec<StatsUnit>,
    attempts: Vec<StatsAttempt>,
    sessions: Vec<StatsSession>,
    exams: Vec<StatsExam>,
}

async fn setting_f64(
    conn: &mut SqliteConnection,
    key: &str,
    default: f64,
) -> Result<f64, RepositoryError> {
    let raw: Option<(String,)> =
        sqlx::query_as("SELECT value_json FROM app_settings WHERE key = ?")
            .bind(key)
            .fetch_optional(&mut *conn)
            .await
            .map_err(database_error)?;
    let Some((raw,)) = raw else {
        return Ok(default);
    };
    let value: Value = serde_json::from_str(&raw)
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
    Ok(value.as_f64().unwrap_or(default))
}

async fn learning_settings_conn(
    conn: &mut SqliteConnection,
) -> Result<aqb_application::learning::LearningSettings, RepositoryError> {
    Ok(aqb_application::learning::LearningSettings {
        review_include_exams: setting_bool(conn, "review.include_exams", false).await?,
        exam_auto_submit_on_timeout: setting_bool(conn, "exam.auto_submit_on_timeout", true)
            .await?,
        stats_timezone: setting_string(conn, "stats.timezone", "Asia/Shanghai").await?,
        stats_subjective_correct_ratio: setting_f64(conn, "stats.subjective_correct_ratio", 0.6)
            .await?,
    })
}

async fn upsert_setting(
    conn: &mut SqliteConnection,
    key: &str,
    value: Value,
    now: i64,
) -> Result<(), RepositoryError> {
    let value_json = serde_json::to_string(&value)
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
    let existing: Option<(String, String, i64)> =
        sqlx::query_as("SELECT id, value_json, version FROM app_settings WHERE key = ?")
            .bind(key)
            .fetch_optional(&mut *conn)
            .await
            .map_err(database_error)?;
    let (id, old_value_json, version) = match existing {
        Some((id, old_value_json, version)) => (id, Some(old_value_json), version + 1),
        None => (Uuid::new_v4().to_string(), None, 1),
    };
    sqlx::query(
        "INSERT INTO app_settings \
         (id, key, value_json, category, version, created_at, updated_at) \
         VALUES (?, ?, ?, 'learning', ?, ?, ?) \
         ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, \
             version = excluded.version, updated_at = excluded.updated_at",
    )
    .bind(&id)
    .bind(key)
    .bind(&value_json)
    .bind(version)
    .bind(now)
    .bind(now)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    sqlx::query(
        "INSERT INTO settings_audit \
         (id, setting_key, old_value_json, new_value_json, actor, version, created_at) \
         VALUES (?, ?, ?, ?, 'learning-service', ?, ?)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(key)
    .bind(old_value_json)
    .bind(&value_json)
    .bind(version)
    .bind(now)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    Ok(())
}

async fn stats_state_view_conn(
    conn: &mut SqliteConnection,
) -> Result<StatsStateView, RepositoryError> {
    let row: Option<(String, f64, i64, i64)> = sqlx::query_as(
        "SELECT timezone, subjective_correct_ratio, caliber_version, rebuilt_at \
         FROM learning_stats_state WHERE id = 1",
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)?;
    Ok(match row {
        Some((timezone, ratio, caliber_version, rebuilt_at)) => StatsStateView {
            timezone,
            subjective_correct_ratio: ratio,
            caliber_version,
            rebuilt_at,
        },
        None => StatsStateView {
            timezone: String::new(),
            subjective_correct_ratio: -1.0,
            caliber_version: 0,
            rebuilt_at: 0,
        },
    })
}

fn stats_caliber_version() -> i64 {
    1
}

fn stats_is_stale(
    settings: &aqb_application::learning::LearningSettings,
    state: &StatsStateView,
) -> bool {
    state.rebuilt_at == 0
        || state.timezone != settings.stats_timezone
        || state.caliber_version != stats_caliber_version()
        || (state.subjective_correct_ratio - settings.stats_subjective_correct_ratio).abs() > 1e-9
}

async fn begin_immediate_conn(conn: &mut SqliteConnection) -> Result<(), RepositoryError> {
    sqlx::query("BEGIN IMMEDIATE")
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
    Ok(())
}

async fn commit_conn(conn: &mut SqliteConnection) -> Result<(), RepositoryError> {
    sqlx::query("COMMIT")
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
    Ok(())
}

async fn rollback_conn(conn: &mut SqliteConnection) {
    let _ = sqlx::query("ROLLBACK").execute(&mut *conn).await;
}

async fn ensure_stats_current_conn(
    conn: &mut SqliteConnection,
    now: i64,
) -> Result<aqb_application::learning::LearningSettings, RepositoryError> {
    let settings = learning_settings_conn(conn).await?;
    let state = stats_state_view_conn(conn).await?;
    if !stats_is_stale(&settings, &state) {
        return Ok(settings);
    }
    begin_immediate_conn(conn).await?;
    let result: Result<aqb_application::learning::LearningSettings, RepositoryError> = async {
        let settings = learning_settings_conn(conn).await?;
        let state = stats_state_view_conn(conn).await?;
        if stats_is_stale(&settings, &state) {
            rebuild_stats_body_conn(conn, now).await?;
        }
        Ok(settings)
    }
    .await;
    match result {
        Ok(settings) => {
            commit_conn(conn).await?;
            Ok(settings)
        }
        Err(error) => {
            rollback_conn(conn).await;
            Err(error)
        }
    }
}

async fn rebuild_stats_conn(
    conn: &mut SqliteConnection,
    now: i64,
) -> Result<StatsRebuildResult, RepositoryError> {
    begin_immediate_conn(conn).await?;
    match rebuild_stats_body_conn(conn, now).await {
        Ok(result) => {
            commit_conn(conn).await?;
            Ok(result)
        }
        Err(error) => {
            rollback_conn(conn).await;
            Err(error)
        }
    }
}

async fn rebuild_stats_body_conn(
    conn: &mut SqliteConnection,
    now: i64,
) -> Result<StatsRebuildResult, RepositoryError> {
    let settings = learning_settings_conn(conn).await?;
    let raw = load_stats_raw(
        conn,
        &settings.stats_timezone,
        settings.stats_subjective_correct_ratio,
    )
    .await?;
    let mut dates: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for unit in &raw.units {
        dates.insert(unit.date.clone());
    }
    for attempt in &raw.attempts {
        dates.insert(attempt.date.clone());
    }
    for session in &raw.sessions {
        dates.insert(session.date.clone());
    }
    for exam in &raw.exams {
        dates.insert(exam.date.clone());
    }
    sqlx::query("DELETE FROM learning_daily_stats")
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
    let mut rows = 0_i64;
    for date in &dates {
        let query = StatsQuery {
            from_date: Some(date.clone()),
            to_date: Some(date.clone()),
            bank_id: None,
            question_type: None,
            knowledge_point_id: None,
        };
        let overview = compute_overview(
            &raw,
            &query,
            &settings.stats_timezone,
            settings.stats_subjective_correct_ratio,
        );
        let knowledge_points = compute_knowledge_points(
            &raw,
            &query,
            &settings.stats_timezone,
            settings.stats_subjective_correct_ratio,
        );
        let type_json = serde_json::to_string(&overview.by_type)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let kp_json = serde_json::to_string(&knowledge_points)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        sqlx::query(
            "INSERT INTO learning_daily_stats \
             (id, stat_date, practice_session_count, review_session_count, exam_count, \
              answer_count, correct_count, wrong_count, review_count, study_duration_ms, \
              confirmed_score_sum, max_score_sum, type_breakdown_json, \
              knowledge_point_breakdown_json, computed_at, attempt_count) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(date)
        .bind(overview.practice_session_count)
        .bind(overview.review_session_count)
        .bind(overview.exam_count)
        .bind(overview.answer_count)
        .bind(overview.correct_count)
        .bind(overview.wrong_count)
        .bind(overview.review_count)
        .bind(overview.study_duration_ms)
        .bind(overview.confirmed_score_sum)
        .bind(overview.max_score_sum)
        .bind(type_json)
        .bind(kp_json)
        .bind(now)
        .bind(overview.attempt_count)
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
        rows += 1;
    }
    sqlx::query(
        "INSERT INTO learning_stats_state \
         (id, timezone, subjective_correct_ratio, caliber_version, rebuilt_at) \
         VALUES (1, ?, ?, ?, ?) \
         ON CONFLICT(id) DO UPDATE SET timezone = excluded.timezone, \
             subjective_correct_ratio = excluded.subjective_correct_ratio, \
             caliber_version = excluded.caliber_version, rebuilt_at = excluded.rebuilt_at",
    )
    .bind(&settings.stats_timezone)
    .bind(settings.stats_subjective_correct_ratio)
    .bind(stats_caliber_version())
    .bind(now)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    Ok(StatsRebuildResult {
        rows,
        state: StatsStateView {
            timezone: settings.stats_timezone,
            subjective_correct_ratio: settings.stats_subjective_correct_ratio,
            caliber_version: stats_caliber_version(),
            rebuilt_at: now,
        },
    })
}

async fn load_stats_raw(
    conn: &mut SqliteConnection,
    timezone: &str,
    threshold: f64,
) -> Result<StatsRaw, RepositoryError> {
    use aqb_application::learning::time::local_date_string;
    let unit_rows: Vec<StatsUnitRow> = sqlx::query_as(
        "SELECT a.session_id, a.question_id, a.attempt_no, a.submitted_at, s.session_type, \
                v.snapshot_json, g.final_score, g.max_score \
         FROM practice_answers a \
         JOIN practice_sessions s ON s.id = a.session_id \
         JOIN grading_records g ON g.answer_id = a.id AND g.is_current = 1 AND g.status = 'confirmed' \
         JOIN question_versions v ON v.id = a.question_version_id \
         WHERE a.submission_status = 'submitted' AND a.submitted_at IS NOT NULL \
         ORDER BY a.session_id, a.question_id, a.attempt_no",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(database_error)?;
    let mut latest: std::collections::HashMap<(String, String), (i64, StatsUnit)> =
        std::collections::HashMap::new();
    for row in unit_rows {
        let snapshot: QuestionVersionSnapshot = serde_json::from_str(&row.5)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let subjective = snapshot.question_type.is_subjective();
        let ratio = if row.7 > 0.0 { row.6 / row.7 } else { 0.0 };
        let correct = if subjective {
            ratio + 1e-9 >= threshold
        } else {
            row.6 + 1e-9 >= row.7
        };
        let unit = StatsUnit {
            session_type: row.4,
            date: local_date_string(row.3, timezone),
            bank_id: snapshot.bank_id,
            question_type: snapshot.question_type.as_str().to_owned(),
            knowledge_points: snapshot
                .knowledge_points
                .iter()
                .map(|point| (point.id.clone(), point.name.clone()))
                .collect(),
            final_score: row.6,
            max_score: row.7,
            correct,
        };
        latest.insert((row.0, row.1), (row.2, unit));
    }
    let units = latest.into_values().map(|(_, unit)| unit).collect();
    let attempt_rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT a.submitted_at, v.snapshot_json \
         FROM practice_answers a JOIN question_versions v ON v.id = a.question_version_id \
         WHERE a.submission_status = 'submitted' AND a.submitted_at IS NOT NULL",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(database_error)?;
    let mut attempts = Vec::new();
    for (submitted_at, raw) in attempt_rows {
        let snapshot: QuestionVersionSnapshot = serde_json::from_str(&raw)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        attempts.push(StatsAttempt {
            date: local_date_string(submitted_at, timezone),
            bank_id: snapshot.bank_id,
            question_type: snapshot.question_type.as_str().to_owned(),
            knowledge_points: snapshot
                .knowledge_points
                .iter()
                .map(|point| (point.id.clone(), point.name.clone()))
                .collect(),
        });
    }
    let version_rows: Vec<(String, String)> =
        sqlx::query_as("SELECT id, snapshot_json FROM question_versions")
            .fetch_all(&mut *conn)
            .await
            .map_err(database_error)?;
    let mut version_bank: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    for (id, raw) in version_rows {
        if let Ok(snapshot) = serde_json::from_str::<QuestionVersionSnapshot>(&raw) {
            version_bank.insert(id, snapshot.bank_id);
        }
    }
    let exam_bank_rows: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT id, bank_ids_json FROM exams")
            .fetch_all(&mut *conn)
            .await
            .map_err(database_error)?;
    let mut exam_banks: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    for (id, raw) in exam_bank_rows {
        let banks: Vec<String> = raw
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?
            .unwrap_or_default();
        exam_banks.insert(id, banks);
    }
    let session_rows: Vec<StatsSessionRow> = sqlx::query_as(
        "SELECT session_type, bank_id, started_at, active_duration_ms, question_refs_json, exam_id \
         FROM practice_sessions WHERE status = 'finished'",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(database_error)?;
    let mut sessions = Vec::new();
    for (session_type, bank_id, started_at, duration_ms, refs_json, exam_id) in session_rows {
        let mut banks = Vec::new();
        if session_type == "practice" {
            if let Some(bank_id) = bank_id.clone() {
                banks.push(bank_id);
            }
        } else if session_type == "review" {
            for reference in parse_refs(&refs_json)? {
                if let Some(bank_id) = version_bank.get(&reference.question_version_id) {
                    if !banks.contains(bank_id) {
                        banks.push(bank_id.clone());
                    }
                }
            }
        } else if session_type == "exam" {
            if let Some(exam_banks) = exam_id.as_ref().and_then(|id| exam_banks.get(id)) {
                banks = exam_banks.clone();
            }
        }
        sessions.push(StatsSession {
            date: local_date_string(started_at, timezone),
            session_type,
            duration_ms,
            banks,
        });
    }
    let exam_rows: Vec<(i64, Option<String>)> = sqlx::query_as(
        "SELECT a.confirmed_at, e.bank_ids_json FROM exam_attempts a \
         JOIN exams e ON e.id = a.exam_id \
         WHERE a.status = 'confirmed' AND a.confirmed_at IS NOT NULL",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(database_error)?;
    let mut exams = Vec::new();
    for (confirmed_at, raw) in exam_rows {
        let banks: Vec<String> = raw
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?
            .unwrap_or_default();
        exams.push(StatsExam {
            date: local_date_string(confirmed_at, timezone),
            banks,
        });
    }
    Ok(StatsRaw {
        units,
        attempts,
        sessions,
        exams,
    })
}

fn date_in_range(date: &str, from: Option<&str>, to: Option<&str>) -> bool {
    if let Some(from) = from {
        if date < from {
            return false;
        }
    }
    if let Some(to) = to {
        if date > to {
            return false;
        }
    }
    true
}

fn unit_matches(unit: &StatsUnit, query: &StatsQuery) -> bool {
    date_in_range(
        &unit.date,
        query.from_date.as_deref(),
        query.to_date.as_deref(),
    ) && query
        .bank_id
        .as_deref()
        .is_none_or(|bank| unit.bank_id == bank)
        && query
            .question_type
            .as_deref()
            .is_none_or(|kind| unit.question_type == kind)
        && query
            .knowledge_point_id
            .as_deref()
            .is_none_or(|point| unit.knowledge_points.iter().any(|(id, _)| id == point))
}

fn attempt_matches(attempt: &StatsAttempt, query: &StatsQuery) -> bool {
    date_in_range(
        &attempt.date,
        query.from_date.as_deref(),
        query.to_date.as_deref(),
    ) && query
        .bank_id
        .as_deref()
        .is_none_or(|bank| attempt.bank_id == bank)
        && query
            .question_type
            .as_deref()
            .is_none_or(|kind| attempt.question_type == kind)
        && query
            .knowledge_point_id
            .as_deref()
            .is_none_or(|point| attempt.knowledge_points.iter().any(|(id, _)| id == point))
}

fn session_matches(session: &StatsSession, query: &StatsQuery) -> bool {
    date_in_range(
        &session.date,
        query.from_date.as_deref(),
        query.to_date.as_deref(),
    ) && query
        .bank_id
        .as_deref()
        .is_none_or(|bank| session.banks.iter().any(|value| value == bank))
}

fn exam_matches(exam: &StatsExam, query: &StatsQuery) -> bool {
    date_in_range(
        &exam.date,
        query.from_date.as_deref(),
        query.to_date.as_deref(),
    ) && query
        .bank_id
        .as_deref()
        .is_none_or(|bank| exam.banks.iter().any(|value| value == bank))
}

fn ratio(numerator: i64, denominator: i64) -> f64 {
    if denominator > 0 {
        round6(numerator as f64 / denominator as f64)
    } else {
        0.0
    }
}

fn breakdown_item(
    key: String,
    label: Option<String>,
    count: i64,
    correct: i64,
) -> StatsBreakdownItem {
    StatsBreakdownItem {
        key,
        label,
        answer_count: count,
        correct_count: correct,
        wrong_count: count - correct,
        accuracy: ratio(correct, count),
    }
}

fn compute_overview(
    raw: &StatsRaw,
    query: &StatsQuery,
    _timezone: &str,
    _threshold: f64,
) -> StatsOverview {
    let units: Vec<&StatsUnit> = raw
        .units
        .iter()
        .filter(|unit| unit_matches(unit, query))
        .collect();
    let attempts = raw
        .attempts
        .iter()
        .filter(|attempt| attempt_matches(attempt, query))
        .count() as i64;
    let sessions: Vec<&StatsSession> = raw
        .sessions
        .iter()
        .filter(|session| session_matches(session, query))
        .collect();
    let exams = raw
        .exams
        .iter()
        .filter(|exam| exam_matches(exam, query))
        .count() as i64;
    let answer_count = units.len() as i64;
    let correct_count = units.iter().filter(|unit| unit.correct).count() as i64;
    let confirmed_score_sum: f64 = units.iter().map(|unit| unit.final_score).sum();
    let max_score_sum: f64 = units.iter().map(|unit| unit.max_score).sum();
    let review_count = units
        .iter()
        .filter(|unit| unit.session_type == "review")
        .count() as i64;
    let practice_session_count = sessions
        .iter()
        .filter(|session| session.session_type == "practice")
        .count() as i64;
    let review_session_count = sessions
        .iter()
        .filter(|session| session.session_type == "review")
        .count() as i64;
    let study_duration_ms: i64 = sessions.iter().map(|session| session.duration_ms).sum();
    let mut by_type: std::collections::BTreeMap<String, (i64, i64)> =
        std::collections::BTreeMap::new();
    for unit in &units {
        let entry = by_type.entry(unit.question_type.clone()).or_default();
        entry.0 += 1;
        if unit.correct {
            entry.1 += 1;
        }
    }
    StatsOverview {
        from_date: query.from_date.clone(),
        to_date: query.to_date.clone(),
        answer_count,
        correct_count,
        wrong_count: answer_count - correct_count,
        accuracy: ratio(correct_count, answer_count),
        attempt_count: attempts,
        confirmed_score_sum: round6(confirmed_score_sum),
        max_score_sum: round6(max_score_sum),
        score_rate: if max_score_sum > 0.0 {
            round6(confirmed_score_sum / max_score_sum)
        } else {
            0.0
        },
        practice_session_count,
        review_session_count,
        exam_count: exams,
        review_count,
        study_duration_ms,
        by_type: by_type
            .into_iter()
            .map(|(key, (count, correct))| breakdown_item(key, None, count, correct))
            .collect(),
    }
}

fn compute_knowledge_points(
    raw: &StatsRaw,
    query: &StatsQuery,
    _timezone: &str,
    _threshold: f64,
) -> Vec<StatsBreakdownItem> {
    let mut points: std::collections::BTreeMap<String, (Option<String>, i64, i64)> =
        std::collections::BTreeMap::new();
    for unit in raw.units.iter().filter(|unit| unit_matches(unit, query)) {
        for (id, name) in &unit.knowledge_points {
            let entry = points
                .entry(id.clone())
                .or_insert((Some(name.clone()), 0, 0));
            entry.1 += 1;
            if unit.correct {
                entry.2 += 1;
            }
        }
    }
    points
        .into_iter()
        .map(|(key, (label, count, correct))| breakdown_item(key, label, count, correct))
        .collect()
}

#[derive(Default)]
struct TrendBucket {
    answer_count: i64,
    correct_count: i64,
    attempt_count: i64,
    confirmed_score_sum: f64,
    max_score_sum: f64,
    practice_session_count: i64,
    review_session_count: i64,
    exam_count: i64,
    review_count: i64,
    study_duration_ms: i64,
    by_type: std::collections::BTreeMap<String, (i64, i64)>,
}

fn compute_trends(
    raw: &StatsRaw,
    query: &StatsTrendsQuery,
    timezone: &str,
    threshold: f64,
) -> Result<StatsTrends, RepositoryError> {
    use aqb_application::learning::time::{add_days, week_start_date};
    let granularity = query
        .granularity
        .clone()
        .unwrap_or_else(|| "day".to_owned());
    let week = granularity == "week";
    let from = query.from_date.clone().unwrap_or_default();
    let to = query.to_date.clone().unwrap_or_default();
    if from.is_empty() || to.is_empty() || from > to {
        return Ok(StatsTrends {
            granularity,
            from_date: from,
            to_date: to,
            points: Vec::new(),
        });
    }
    let base_query = StatsQuery {
        from_date: query.from_date.clone(),
        to_date: query.to_date.clone(),
        bank_id: query.bank_id.clone(),
        question_type: query.question_type.clone(),
        knowledge_point_id: query.knowledge_point_id.clone(),
    };
    let bucket_key = |date: &str| -> String {
        if week {
            week_start_date(date).unwrap_or_else(|| date.to_owned())
        } else {
            date.to_owned()
        }
    };
    let mut buckets: std::collections::BTreeMap<String, TrendBucket> =
        std::collections::BTreeMap::new();
    for unit in raw
        .units
        .iter()
        .filter(|unit| unit_matches(unit, &base_query))
    {
        let bucket = buckets.entry(bucket_key(&unit.date)).or_default();
        bucket.answer_count += 1;
        if unit.correct {
            bucket.correct_count += 1;
        }
        bucket.confirmed_score_sum += unit.final_score;
        bucket.max_score_sum += unit.max_score;
        if unit.session_type == "review" {
            bucket.review_count += 1;
        }
        let entry = bucket
            .by_type
            .entry(unit.question_type.clone())
            .or_default();
        entry.0 += 1;
        if unit.correct {
            entry.1 += 1;
        }
    }
    for attempt in raw
        .attempts
        .iter()
        .filter(|attempt| attempt_matches(attempt, &base_query))
    {
        buckets
            .entry(bucket_key(&attempt.date))
            .or_default()
            .attempt_count += 1;
    }
    for session in raw
        .sessions
        .iter()
        .filter(|session| session_matches(session, &base_query))
    {
        let bucket = buckets.entry(bucket_key(&session.date)).or_default();
        match session.session_type.as_str() {
            "practice" => bucket.practice_session_count += 1,
            "review" => bucket.review_session_count += 1,
            _ => {}
        }
        bucket.study_duration_ms += session.duration_ms;
    }
    for exam in raw
        .exams
        .iter()
        .filter(|exam| exam_matches(exam, &base_query))
    {
        buckets
            .entry(bucket_key(&exam.date))
            .or_default()
            .exam_count += 1;
    }
    let mut points = Vec::new();
    let mut cursor = if week {
        week_start_date(&from).unwrap_or_else(|| from.clone())
    } else {
        from.clone()
    };
    let last = if week {
        week_start_date(&to).unwrap_or_else(|| to.clone())
    } else {
        to.clone()
    };
    while cursor <= last {
        let bucket = buckets.remove(&cursor).unwrap_or_default();
        points.push(StatsTrendPoint {
            date: cursor.clone(),
            answer_count: bucket.answer_count,
            correct_count: bucket.correct_count,
            wrong_count: bucket.answer_count - bucket.correct_count,
            accuracy: ratio(bucket.correct_count, bucket.answer_count),
            attempt_count: bucket.attempt_count,
            confirmed_score_sum: round6(bucket.confirmed_score_sum),
            max_score_sum: round6(bucket.max_score_sum),
            practice_session_count: bucket.practice_session_count,
            review_session_count: bucket.review_session_count,
            exam_count: bucket.exam_count,
            review_count: bucket.review_count,
            study_duration_ms: bucket.study_duration_ms,
            by_type: bucket
                .by_type
                .into_iter()
                .map(|(key, (count, correct))| breakdown_item(key, None, count, correct))
                .collect(),
        });
        let Some(next) = add_days(&cursor, if week { 7 } else { 1 }) else {
            break;
        };
        cursor = next;
    }
    let _ = (timezone, threshold);
    Ok(StatsTrends {
        granularity,
        from_date: from,
        to_date: to,
        points,
    })
}

fn paginate<T>(items: Vec<T>, page: i64, page_size: i64) -> Page<T> {
    let total = items.len() as i64;
    let page = page.max(1);
    let page_size = page_size.clamp(1, 100);
    let start = ((page - 1) * page_size) as usize;
    Page {
        items: items
            .into_iter()
            .skip(start)
            .take(page_size as usize)
            .collect(),
        total,
        page,
        page_size,
    }
}

fn review_item_from_row(row: ReviewRow) -> ReviewItem {
    ReviewItem {
        id: row.id,
        question_id: row.question_id,
        question_version_id: row.question_version_id,
        stem: row.stem,
        question_type: row.question_type,
        difficulty: row.difficulty,
        bank_id: row.bank_id,
        due_at: row.due_at,
        interval_days: row.interval_days,
        ease_factor: row.ease_factor,
        repetitions: row.repetitions,
        lapses: row.lapses,
        mastery_level: row.mastery_level,
        last_reviewed_at: row.last_reviewed_at,
        last_quality: row.last_quality,
        last_answer_id: row.last_answer_id,
        last_grading_id: row.last_grading_id,
        status: row.status,
        manual_mastered: row.manual_mastered != 0,
        manual_mastered_at: row.manual_mastered_at,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

fn review_event_view(row: ReviewEventRow) -> ReviewEventView {
    ReviewEventView {
        id: row.id,
        schedule_id: row.schedule_id,
        question_id: row.question_id,
        question_version_id: row.question_version_id,
        answer_id: row.answer_id,
        grading_id: row.grading_id,
        event_kind: row.event_kind,
        event_key: row.event_key,
        quality: row.quality,
        interval_before: row.interval_before,
        ease_before: row.ease_before,
        repetitions_before: row.repetitions_before,
        lapses_before: row.lapses_before,
        mastery_before: row.mastery_before,
        status_before: row.status_before,
        interval_after: row.interval_after,
        ease_after: row.ease_after,
        repetitions_after: row.repetitions_after,
        lapses_after: row.lapses_after,
        mastery_after: row.mastery_after,
        status_after: row.status_after,
        due_after: row.due_after,
        created_at: row.created_at,
    }
}

fn review_row_matches_knowledge_point(
    row: &ReviewRow,
    knowledge_point_id: &str,
) -> Result<bool, RepositoryError> {
    let Some(raw) = row.snapshot_json.as_deref() else {
        return Ok(false);
    };
    let snapshot: QuestionVersionSnapshot = serde_json::from_str(raw)
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
    Ok(snapshot
        .knowledge_points
        .iter()
        .any(|point| point.id == knowledge_point_id))
}

async fn mistake_by_id(
    conn: &mut SqliteConnection,
    mistake_id: &str,
) -> Result<MistakeItem, RepositoryError> {
    let row = sqlx::query_as::<_, MistakeRow>(
        "SELECT m.id, m.question_id, m.question_version_id, q.stem, q.type AS question_type, \
                q.difficulty, q.bank_id, m.wrong_count, m.first_wrong_at, m.last_wrong_at, \
                m.last_answer_id, m.last_grading_id, m.last_session_id, m.user_note, \
                m.mastered, m.mastered_at, m.created_at, m.updated_at \
         FROM mistakes m JOIN questions q ON q.id = m.question_id WHERE m.id = ?",
    )
    .bind(mistake_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)?;
    let Some(row) = row else {
        return Err(RepositoryError::NotFound("错题不存在".to_owned()));
    };
    Ok(MistakeItem {
        id: row.id,
        question_id: row.question_id,
        question_version_id: row.question_version_id,
        stem: row.stem,
        question_type: row.question_type,
        difficulty: row.difficulty,
        bank_id: row.bank_id,
        wrong_count: row.wrong_count,
        first_wrong_at: row.first_wrong_at,
        last_wrong_at: row.last_wrong_at,
        last_answer_id: row.last_answer_id,
        last_grading_id: row.last_grading_id,
        last_session_id: row.last_session_id,
        user_note: row.user_note,
        mastered: row.mastered != 0,
        mastered_at: row.mastered_at,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

async fn favorite_by_id(
    conn: &mut SqliteConnection,
    favorite_id: &str,
) -> Result<FavoriteItem, RepositoryError> {
    let row = sqlx::query_as::<_, FavoriteRow>(
        "SELECT f.id, f.question_id, v.id AS question_version_id, q.stem, \
                q.type AS question_type, q.difficulty, q.bank_id, f.note, f.created_at, \
                f.updated_at \
         FROM favorites f JOIN questions q ON q.id = f.question_id \
         JOIN question_versions v ON v.question_id = q.id \
           AND v.version_no = q.current_version_no \
         WHERE f.id = ?",
    )
    .bind(favorite_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)?;
    let Some(row) = row else {
        return Err(RepositoryError::NotFound("收藏不存在".to_owned()));
    };
    Ok(FavoriteItem {
        id: row.id,
        question_id: row.question_id,
        question_version_id: row.question_version_id,
        stem: row.stem,
        question_type: row.question_type,
        difficulty: row.difficulty,
        bank_id: row.bank_id,
        note: row.note,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

async fn get_review_item_conn(
    conn: &mut SqliteConnection,
    schedule_id: &str,
) -> Result<ReviewItem, RepositoryError> {
    let row = sqlx::query_as::<_, ReviewRow>(
        "SELECT s.id, s.question_id, s.question_version_id, q.stem, q.type AS question_type, \
                q.difficulty, q.bank_id, s.due_at, s.interval_days, s.ease_factor, \
                s.repetitions, s.lapses, s.mastery_level, s.last_reviewed_at, \
                s.last_quality, s.last_answer_id, s.last_grading_id, s.status, \
                s.manual_mastered, s.manual_mastered_at, s.created_at, s.updated_at, \
                v.snapshot_json \
         FROM review_schedules s JOIN questions q ON q.id = s.question_id \
         LEFT JOIN question_versions v ON v.id = s.question_version_id \
         WHERE s.id = ?",
    )
    .bind(schedule_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)?;
    let Some(row) = row else {
        return Err(RepositoryError::NotFound("复习记录不存在".to_owned()));
    };
    Ok(review_item_from_row(row))
}

async fn setting_string(
    conn: &mut SqliteConnection,
    key: &str,
    default: &str,
) -> Result<String, RepositoryError> {
    let raw: Option<(String,)> =
        sqlx::query_as("SELECT value_json FROM app_settings WHERE key = ?")
            .bind(key)
            .fetch_optional(&mut *conn)
            .await
            .map_err(database_error)?;
    let Some((raw,)) = raw else {
        return Ok(default.to_owned());
    };
    let value: Value = serde_json::from_str(&raw)
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
    Ok(value.as_str().unwrap_or(default).to_owned())
}

async fn setting_bool(
    conn: &mut SqliteConnection,
    key: &str,
    default: bool,
) -> Result<bool, RepositoryError> {
    let raw: Option<(String,)> =
        sqlx::query_as("SELECT value_json FROM app_settings WHERE key = ?")
            .bind(key)
            .fetch_optional(&mut *conn)
            .await
            .map_err(database_error)?;
    let Some((raw,)) = raw else {
        return Ok(default);
    };
    let value: Value = serde_json::from_str(&raw)
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
    Ok(value.as_bool().unwrap_or(default))
}

async fn mark_stats_dirty(conn: &mut SqliteConnection) -> Result<(), RepositoryError> {
    sqlx::query("UPDATE learning_stats_state SET rebuilt_at = 0 WHERE id = 1")
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
    Ok(())
}

async fn recompute_mistakes(
    conn: &mut SqliteConnection,
    question_id: &str,
    now: i64,
    force_clear_manual: bool,
) -> Result<(), RepositoryError> {
    let rows: Vec<(String, f64, f64, i64, String, String, String)> = sqlx::query_as(
        "SELECT g.id, g.final_score, g.max_score, g.confirmed_at, g.answer_id, a.session_id, \
                a.question_version_id \
         FROM grading_records g JOIN practice_answers a ON a.id = g.answer_id \
         WHERE g.question_id = ? AND g.is_current = 1 AND g.status = 'confirmed' \
           AND g.max_score > 0 AND g.final_score IS NOT NULL \
           AND g.final_score + 1e-9 < g.max_score \
         ORDER BY g.confirmed_at ASC, g.id ASC",
    )
    .bind(question_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(database_error)?;
    if rows.is_empty() {
        sqlx::query("DELETE FROM mistakes WHERE question_id = ?")
            .bind(question_id)
            .execute(&mut *conn)
            .await
            .map_err(database_error)?;
        return Ok(());
    }
    let wrong_count = rows.len() as i64;
    let first_wrong_at = rows.first().map(|row| row.3).unwrap_or(now);
    let last = rows.last().expect("non-empty rows");
    let last_wrong_at = last.3;
    let existing: Option<MistakeExistingRow> = sqlx::query_as(
        "SELECT id, user_note, mastered, mastered_at, created_at FROM mistakes \
         WHERE question_id = ?",
    )
    .bind(question_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)?;
    let clear_manual = existing.as_ref().is_some_and(|existing| {
        existing.2 == 1 && (force_clear_manual || last_wrong_at > existing.3.unwrap_or(0))
    });
    let mastered = existing
        .as_ref()
        .map(|existing| {
            if existing.2 == 1 && !clear_manual {
                1
            } else {
                0
            }
        })
        .unwrap_or(0);
    let mastered_at = existing
        .as_ref()
        .filter(|_| mastered == 1)
        .and_then(|existing| existing.3);
    if let Some((id, _, _, _, _)) = existing {
        sqlx::query(
            "UPDATE mistakes SET question_version_id = ?, wrong_count = ?, first_wrong_at = ?, \
                    last_wrong_at = ?, last_answer_id = ?, last_grading_id = ?, last_session_id = ?, \
                    mastered = ?, mastered_at = ?, updated_at = ? WHERE id = ?",
        )
        .bind(&last.6)
        .bind(wrong_count)
        .bind(first_wrong_at)
        .bind(last_wrong_at)
        .bind(&last.4)
        .bind(&last.0)
        .bind(&last.5)
        .bind(mastered)
        .bind(mastered_at)
        .bind(now)
        .bind(id)
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
    } else {
        sqlx::query(
            "INSERT INTO mistakes \
             (id, question_id, question_version_id, wrong_count, first_wrong_at, last_wrong_at, \
              last_answer_id, last_grading_id, last_session_id, mastered, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(question_id)
        .bind(&last.6)
        .bind(wrong_count)
        .bind(first_wrong_at)
        .bind(last_wrong_at)
        .bind(&last.4)
        .bind(&last.0)
        .bind(&last.5)
        .bind(now)
        .bind(now)
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn recompute_review_schedule(
    conn: &mut SqliteConnection,
    question_id: &str,
    answer_id: &str,
    question_version_id: &str,
    grading_id: &str,
    event_kind: &str,
    quality: i64,
    decision_version: i64,
    now: i64,
    force_clear_manual: bool,
) -> Result<(), RepositoryError> {
    let rows: Vec<(String, f64, f64, Option<i64>, i64)> = sqlx::query_as(
        "SELECT g.id, g.final_score, g.max_score, g.confirmed_at, \
                COALESCE((SELECT le.review_eligible FROM learning_events le \
                          WHERE le.grading_id = g.id \
                          ORDER BY le.decision_version DESC LIMIT 1), 0) \
         FROM grading_records g JOIN practice_answers a ON a.id = g.answer_id \
         WHERE g.question_id = ? AND g.is_current = 1 AND g.status = 'confirmed' \
           AND g.max_score > 0 AND g.final_score IS NOT NULL \
         ORDER BY g.confirmed_at ASC, g.id ASC",
    )
    .bind(question_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(database_error)?;
    let existing: Option<ReviewScheduleExistingRow> = sqlx::query_as(
        "SELECT id, status, interval_days, ease_factor, repetitions, lapses, mastery_level, \
                    manual_mastered, manual_mastered_at \
             FROM review_schedules WHERE question_id = ?",
    )
    .bind(question_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)?;
    let paused = existing.as_ref().is_some_and(|value| value.1 == "paused");
    let manual_before = existing.as_ref().is_some_and(|value| value.7 == 1);
    let any_nonfull = rows.iter().any(|row| row.1 + 1e-9 < row.2);
    let clear_manual = manual_before
        && (force_clear_manual && any_nonfull
            || existing.as_ref().is_some_and(|value| {
                value.8.is_some_and(|mastered_at| {
                    rows.iter().any(|row| {
                        row.1 + 1e-9 < row.2
                            && row.3.is_some_and(|confirmed_at| confirmed_at > mastered_at)
                    })
                })
            })
            || (!force_clear_manual && existing.as_ref().is_some_and(|value| value.8.is_none())));
    let manual = manual_before && !clear_manual;
    let mut inputs = Vec::new();
    for (_, final_score, max_score, confirmed_at, eligible) in &rows {
        if *eligible == 0 {
            continue;
        }
        let Some(confirmed_at) = confirmed_at else {
            continue;
        };
        inputs.push(ReviewInput {
            quality: quality_for_ratio(final_score / max_score.max(f64::EPSILON)),
            confirmed_at: *confirmed_at,
            review_eligible: true,
        });
    }
    let result = recompute_review(&inputs, paused, manual, now);
    let (
        interval_before,
        ease_before,
        repetitions_before,
        lapses_before,
        mastery_before,
        status_before,
    ) = match &existing {
        Some(value) => (
            Some(value.2),
            Some(value.3),
            Some(value.4),
            Some(value.5),
            Some(value.6),
            Some(value.1.clone()),
        ),
        None => (None, None, None, None, None, None),
    };
    let schedule_id = match &existing {
        Some(value) => value.0.clone(),
        None => Uuid::new_v4().to_string(),
    };
    let manual_mastered = if result.manual_mastered { 1 } else { 0 };
    let manual_mastered_at = if result.manual_mastered {
        existing.as_ref().and_then(|value| value.8)
    } else {
        None
    };
    if existing.is_some() {
        sqlx::query(
            "UPDATE review_schedules SET question_version_id = ?, due_at = ?, interval_days = ?, \
                    ease_factor = ?, repetitions = ?, lapses = ?, mastery_level = ?, \
                    last_reviewed_at = ?, last_quality = ?, last_answer_id = ?, \
                    last_grading_id = ?, status = ?, manual_mastered = ?, manual_mastered_at = ?, \
                    updated_at = ? WHERE id = ?",
        )
        .bind(question_version_id)
        .bind(result.due_at)
        .bind(result.interval_days)
        .bind(result.ease_factor)
        .bind(result.repetitions)
        .bind(result.lapses)
        .bind(result.mastery_level)
        .bind(now)
        .bind(quality)
        .bind(answer_id)
        .bind(grading_id)
        .bind(result.status.as_str())
        .bind(manual_mastered)
        .bind(manual_mastered_at)
        .bind(now)
        .bind(&schedule_id)
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
    } else {
        sqlx::query(
            "INSERT INTO review_schedules \
             (id, question_id, question_version_id, due_at, interval_days, ease_factor, \
              repetitions, lapses, mastery_level, last_reviewed_at, last_quality, last_answer_id, \
              last_grading_id, strategy, status, manual_mastered, manual_mastered_at, \
              created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'sm2', ?, ?, ?, ?, ?)",
        )
        .bind(&schedule_id)
        .bind(question_id)
        .bind(question_version_id)
        .bind(result.due_at)
        .bind(result.interval_days)
        .bind(result.ease_factor)
        .bind(result.repetitions)
        .bind(result.lapses)
        .bind(result.mastery_level)
        .bind(now)
        .bind(quality)
        .bind(answer_id)
        .bind(grading_id)
        .bind(result.status.as_str())
        .bind(manual_mastered)
        .bind(manual_mastered_at)
        .bind(now)
        .bind(now)
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
    }
    let event_key = format!("grading:{grading_id}:v{decision_version}");
    sqlx::query(
        "INSERT OR IGNORE INTO review_events \
         (id, schedule_id, question_id, question_version_id, answer_id, grading_id, event_kind, \
          event_key, quality, interval_before, ease_before, repetitions_before, lapses_before, \
          mastery_before, status_before, interval_after, ease_after, repetitions_after, \
          lapses_after, mastery_after, status_after, due_after, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(&schedule_id)
    .bind(question_id)
    .bind(question_version_id)
    .bind(answer_id)
    .bind(grading_id)
    .bind(event_kind)
    .bind(&event_key)
    .bind(quality)
    .bind(interval_before)
    .bind(ease_before)
    .bind(repetitions_before)
    .bind(lapses_before)
    .bind(mastery_before)
    .bind(status_before)
    .bind(result.interval_days)
    .bind(result.ease_factor)
    .bind(result.repetitions)
    .bind(result.lapses)
    .bind(result.mastery_level)
    .bind(result.status.as_str())
    .bind(result.due_at)
    .bind(now)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    Ok(())
}

async fn refresh_finished_session_summary(
    conn: &mut SqliteConnection,
    session_id: &str,
    now: i64,
) -> Result<(), RepositoryError> {
    let row: Option<(String, i64)> =
        sqlx::query_as("SELECT status, question_count FROM practice_sessions WHERE id = ?")
            .bind(session_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(database_error)?;
    let Some((status, question_count)) = row else {
        return Ok(());
    };
    if status != "finished" {
        return Ok(());
    }
    let summary = practice_summary(conn, session_id, question_count).await?;
    let summary_json = serde_json::to_string(&summary)
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
    sqlx::query("UPDATE practice_sessions SET summary_json = ?, updated_at = ? WHERE id = ?")
        .bind(summary_json)
        .bind(now)
        .bind(session_id)
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
    Ok(())
}

async fn answer_row_by_id(
    conn: &mut SqliteConnection,
    answer_id: &str,
) -> Result<Option<AnswerRow>, RepositoryError> {
    sqlx::query_as::<_, AnswerRow>(
        "SELECT id, session_id, question_id, question_version_id, question_index, attempt_no, \
                submission_status, grading_status, answer_mode, answer_text, answer_json, \
                recognition_status, recognized_text, recognition_job_id, grading_job_id, \
                is_latest, time_spent_ms, submitted_at, created_at, updated_at \
         FROM practice_answers WHERE id = ?",
    )
    .bind(answer_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)
}

async fn load_answer_record_conn(
    conn: &mut SqliteConnection,
    answer_id: &str,
) -> Result<PracticeAnswerRecord, RepositoryError> {
    let row = answer_row_by_id(conn, answer_id)
        .await?
        .ok_or_else(|| RepositoryError::NotFound("作答不存在".to_owned()))?;
    let attachments = attachments_for_answer(conn, answer_id).await?;
    practice_answer_record(&row, attachments)
}

async fn attachment_action_context_conn(
    conn: &mut SqliteConnection,
    answer_id: &str,
) -> Result<Option<AttachmentActionContext>, RepositoryError> {
    let Some(row) = answer_row_by_id(conn, answer_id).await? else {
        return Ok(None);
    };
    let session = session_row(conn, &row.session_id)
        .await?
        .ok_or_else(|| RepositoryError::InvalidData("作答所属会话缺失".to_owned()))?;
    let (exam_status, exam_deadline_at) = if session.session_type == "exam" {
        let attempt: Option<(String, i64)> =
            sqlx::query_as("SELECT status, deadline_at FROM exam_attempts WHERE session_id = ?")
                .bind(&session.id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(database_error)?;
        match attempt {
            Some((status, deadline)) => (Some(status), Some(deadline)),
            None => (None, None),
        }
    } else {
        (None, None)
    };
    let attachments = attachments_for_answer(conn, answer_id).await?;
    let answer = practice_answer_record(&row, attachments)?;
    let active_recognition_job_id = match &answer.recognition_job_id {
        Some(job_id) => {
            let status: Option<(String,)> = sqlx::query_as("SELECT status FROM jobs WHERE id = ?")
                .bind(job_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(database_error)?;
            status
                .filter(|(status,)| matches!(status.as_str(), "pending" | "running"))
                .map(|_| job_id.clone())
        }
        None => None,
    };
    Ok(Some(AttachmentActionContext {
        answer,
        session_type: session.session_type,
        session_status: session.status,
        exam_status,
        exam_deadline_at,
        active_recognition_job_id,
    }))
}

fn ensure_answer_draft_mutable(
    context: &AttachmentActionContext,
    now: i64,
) -> Result<(), RepositoryError> {
    if context.answer.submission_status != "draft" || !context.answer.is_latest {
        return Err(RepositoryError::Conflict(
            "仅最新草稿可以修改附件".to_owned(),
        ));
    }
    if context.session_type == "exam" {
        if context.exam_status.as_deref() != Some("in_progress") {
            return Err(RepositoryError::Conflict("考试当前不可作答".to_owned()));
        }
        if context
            .exam_deadline_at
            .is_some_and(|deadline| now >= deadline)
        {
            return Err(RepositoryError::Conflict("考试已截止".to_owned()));
        }
        return Ok(());
    }
    if !matches!(context.session_status.as_str(), "in_progress" | "paused") {
        return Err(RepositoryError::Conflict("会话已结束".to_owned()));
    }
    Ok(())
}

async fn insert_attachment_row(
    conn: &mut SqliteConnection,
    answer_id: &str,
    sort_order: i64,
    attachment: &NewAttachment,
    now: i64,
) -> Result<(), RepositoryError> {
    sqlx::query(
        "INSERT INTO answer_attachments \
         (id, answer_id, sort_order, original_filename, original_relative_path, mime_type, \
          size_bytes, sha256, width, height, rotation_degrees, recognition_status, created_at, \
          updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, 'none', ?, ?)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(answer_id)
    .bind(sort_order)
    .bind(&attachment.original_filename)
    .bind(&attachment.original_relative_path)
    .bind(&attachment.mime_type)
    .bind(attachment.size_bytes)
    .bind(&attachment.sha256)
    .bind(attachment.width)
    .bind(attachment.height)
    .bind(now)
    .bind(now)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    Ok(())
}

async fn invalidate_answer_recognition(
    conn: &mut SqliteConnection,
    answer_id: &str,
    now: i64,
) -> Result<(), RepositoryError> {
    let row: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT recognition_status, recognition_job_id FROM practice_answers WHERE id = ?",
    )
    .bind(answer_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)?;
    if let Some((_, Some(job_id))) = row {
        cancel_pending_or_running_job(conn, &job_id, now).await?;
    }
    sqlx::query(
        "UPDATE practice_answers SET recognition_status = 'none', recognized_text = NULL, \
         recognition_job_id = NULL, recognition_confirmed_at = NULL, updated_at = ? \
         WHERE id = ?",
    )
    .bind(now)
    .bind(answer_id)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    Ok(())
}

async fn settle_recognition_on_submit(
    conn: &mut SqliteConnection,
    answer_id: &str,
    now: i64,
) -> Result<(), RepositoryError> {
    let row: Option<AnswerRecognitionRow> = sqlx::query_as(
        "SELECT submission_status, is_latest, recognition_status, recognition_job_id, \
                recognized_text FROM practice_answers WHERE id = ?",
    )
    .bind(answer_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)?;
    let Some((submission_status, is_latest, recognition_status, job_id, recognized_text)) = row
    else {
        return Ok(());
    };
    if submission_status != "draft" || is_latest == 0 {
        return Ok(());
    }
    let has_text = recognized_text
        .as_deref()
        .is_some_and(|text| !text.trim().is_empty());
    let settled = match recognition_status.as_str() {
        "confirmed" => "confirmed",
        _ => {
            if has_text {
                "recognized"
            } else {
                "failed"
            }
        }
    };
    let job_is_active = match &job_id {
        Some(job_id) => {
            let status: Option<(String,)> = sqlx::query_as("SELECT status FROM jobs WHERE id = ?")
                .bind(job_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(database_error)?;
            status.is_some_and(|(status,)| matches!(status.as_str(), "pending" | "running"))
        }
        None => false,
    };
    if let Some(job_id) = &job_id {
        if job_is_active {
            cancel_pending_or_running_job(conn, job_id, now).await?;
        }
        sqlx::query(
            "UPDATE answer_attachments SET recognition_status = 'failed', updated_at = ? \
             WHERE answer_id = ? AND recognition_job_id = ? \
               AND recognition_status = 'pending' AND deleted_at IS NULL",
        )
        .bind(now)
        .bind(answer_id)
        .bind(job_id)
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
    }
    if (job_is_active || recognition_status == "pending") && recognition_status != "confirmed" {
        sqlx::query(
            "UPDATE practice_answers SET recognition_status = ?, updated_at = ? WHERE id = ?",
        )
        .bind(settled)
        .bind(now)
        .bind(answer_id)
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
    }
    Ok(())
}

async fn cancel_pending_or_running_job(
    conn: &mut SqliteConnection,
    job_id: &str,
    now: i64,
) -> Result<(), RepositoryError> {
    sqlx::query(
        "UPDATE jobs SET status = 'cancelled', cancel_requested = 1, error_code = 'cancelled', \
         error_message = 'job cancelled', finished_at = ?, updated_at = ? \
         WHERE id = ? AND status = 'pending'",
    )
    .bind(now)
    .bind(now)
    .bind(job_id)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    sqlx::query(
        "UPDATE jobs SET cancel_requested = 1, updated_at = ? \
         WHERE id = ? AND status = 'running'",
    )
    .bind(now)
    .bind(job_id)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    Ok(())
}
