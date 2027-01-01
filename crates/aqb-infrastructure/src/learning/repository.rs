use std::collections::{HashMap, HashSet};

use aqb_application::content::Page;
use aqb_application::learning::{
    AnswerSubmissionPlan, CreatePracticeOutcome, CreatePracticePlan, FinishPracticePlan,
    GradingOutcome, IdempotencyRecord, LearningRepository, PracticeAnswerRecord, PracticeContext,
    PracticeSessionDetail, PracticeSessionFilter, PracticeSessionQuestion, PracticeSessionSummary,
    PracticeSummary, QuestionReveal, SaveAnswerPlan, SubmitPracticeOutcome, SubmitPracticePlan,
    SubmitPracticeResult, SubmittedAnswerView,
};
use aqb_application::repositories::RepositoryError;
use aqb_domain::content::QuestionVersionSnapshot;
use aqb_domain::{AnswerMode, Difficulty, QuestionCandidate, QuestionRef, QuestionType};
use async_trait::async_trait;
use serde_json::Value;
use sqlx::{FromRow, SqliteConnection};
use uuid::Uuid;

use crate::repositories::database_error;
use crate::Database;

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

fn answer_view(row: &AnswerRow) -> Result<PracticeAnswerRecordView, RepositoryError> {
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
        }
    }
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
    let mut answer_by_question = HashMap::new();
    for answer in &answers {
        answer_by_question.insert(answer.question_id.clone(), answer);
    }
    let summary = practice_summary(conn, session_id, row.question_count).await?;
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
        let reveal = if row.session_type != "exam"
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
            .map(|answer| answer_view(answer).map(Into::into))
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
    let mut latest_answers = Vec::with_capacity(latest.len());
    for answer in &latest {
        let view = answer_view(answer)?;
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
        }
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
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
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
             VALUES (?, 'practice', ?, ?, ?, NULL, 'in_progress', ?, ?, ?, 0, ?, ?, NULL, NULL, \
                     0, ?, NULL, ?, ?)",
        )
        .bind(&session_id)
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
            let summary = practice_summary(&mut conn, &row.id, row.question_count).await?;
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
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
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
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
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
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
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
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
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
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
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
        let detail = detail_conn(&mut *tx, &plan.session_id)
            .await?
            .ok_or_else(|| RepositoryError::InvalidData("会话无法读取".to_owned()))?;
        tx.commit().await.map_err(database_error)?;
        Ok(detail)
    }
}
