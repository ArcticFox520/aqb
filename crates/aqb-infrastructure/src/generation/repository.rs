use aqb_application::content::NewQuestionRecord;
use aqb_application::content::Page;
use aqb_application::generation::{
    CreateGenerationOutcome, GenerationCounts, GenerationFilter, GenerationRepository,
    KnowledgePointUpsertSummary, NewGeneration, PreparedKnowledgePoint,
};
use aqb_application::jobs::JobFence;
use aqb_application::repositories::RepositoryError;
use aqb_domain::{
    Generation, GenerationItem, GenerationStatus, GenerationTaskType, JobKind, NewJob, ReviewStatus,
};
use async_trait::async_trait;
use serde_json::{json, Map, Value};
use sqlx::FromRow;
use uuid::Uuid;

use crate::content::{insert_question_record, upsert_ai_root_knowledge_points};
use crate::database::Database;

use super::super::repositories::database_error;

#[derive(Clone)]
pub struct SqliteGenerationRepository {
    database: Database,
}

impl SqliteGenerationRepository {
    pub fn new(database: Database) -> Self {
        Self { database }
    }

    async fn get_generation_by_idempotency(
        &self,
        key: &str,
    ) -> Result<Option<Generation>, RepositoryError> {
        let row = sqlx::query_as::<_, GenerationRow>(
            "SELECT id, job_id, task_type, status, provider_id, model_id, provider_name, \
             model_name, bank_id, document_id, params_json, result_json, result_count, \
             error_code, error_message, created_at, updated_at, started_at, finished_at \
             FROM ai_generation_jobs WHERE idempotency_key = ?",
        )
        .bind(key)
        .fetch_optional(self.database.pool())
        .await
        .map_err(database_error)?;
        row.map(GenerationRow::into_domain).transpose()
    }
}

#[derive(FromRow)]
struct GenerationRow {
    id: String,
    job_id: Option<String>,
    task_type: String,
    status: String,
    provider_id: Option<String>,
    model_id: Option<String>,
    provider_name: Option<String>,
    model_name: Option<String>,
    bank_id: Option<String>,
    document_id: Option<String>,
    params_json: String,
    result_json: Option<String>,
    result_count: i64,
    error_code: Option<String>,
    error_message: Option<String>,
    created_at: i64,
    updated_at: i64,
    started_at: Option<i64>,
    finished_at: Option<i64>,
}

impl GenerationRow {
    fn into_domain(self) -> Result<Generation, RepositoryError> {
        let task_type = GenerationTaskType::parse(&self.task_type).ok_or_else(|| {
            RepositoryError::InvalidData(format!("unknown generation task {}", self.task_type))
        })?;
        let status = GenerationStatus::parse(&self.status).ok_or_else(|| {
            RepositoryError::InvalidData(format!("unknown generation status {}", self.status))
        })?;
        let params = serde_json::from_str(&self.params_json)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let result = self
            .result_json
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        Ok(Generation {
            id: self.id,
            job_id: self.job_id,
            task_type,
            status,
            provider_id: self.provider_id,
            model_id: self.model_id,
            provider_name: self.provider_name,
            model_name: self.model_name,
            bank_id: self.bank_id,
            document_id: self.document_id,
            params,
            result,
            result_count: self.result_count,
            error_code: self.error_code,
            error_message: self.error_message,
            created_at: self.created_at,
            updated_at: self.updated_at,
            started_at: self.started_at,
            finished_at: self.finished_at,
        })
    }
}

#[derive(FromRow)]
struct GenerationItemRow {
    id: String,
    generation_id: String,
    item_index: i64,
    question_id: Option<String>,
    question_snapshot_json: String,
    review_status: String,
    validation_warnings_json: Option<String>,
    created_at: i64,
    reviewed_at: Option<i64>,
    rejected_reason: Option<String>,
}

impl GenerationItemRow {
    fn into_domain(self) -> Result<GenerationItem, RepositoryError> {
        let question_snapshot = serde_json::from_str(&self.question_snapshot_json)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let review_status = ReviewStatus::parse(&self.review_status).ok_or_else(|| {
            RepositoryError::InvalidData(format!(
                "unknown generation item review status {}",
                self.review_status
            ))
        })?;
        let validation_warnings = self
            .validation_warnings_json
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        Ok(GenerationItem {
            id: self.id,
            generation_id: self.generation_id,
            item_index: self.item_index,
            question_id: self.question_id,
            question_snapshot,
            review_status,
            validation_warnings,
            created_at: self.created_at,
            reviewed_at: self.reviewed_at,
            rejected_reason: self.rejected_reason,
        })
    }
}

fn validate_job(job: &NewJob) -> Result<(), RepositoryError> {
    if job.max_attempts < 1 {
        return Err(RepositoryError::InvalidData(
            "max_attempts must be at least 1".to_owned(),
        ));
    }
    if job.timeout_seconds.is_some_and(|timeout| timeout <= 0) {
        return Err(RepositoryError::InvalidData(
            "timeout_seconds must be positive".to_owned(),
        ));
    }
    Ok(())
}

fn expected_job_kind(task_type: GenerationTaskType) -> JobKind {
    match task_type {
        GenerationTaskType::KnowledgeExtraction => JobKind::KnowledgeExtraction,
        GenerationTaskType::QuestionGeneration => JobKind::QuestionGeneration,
    }
}

#[async_trait]
impl GenerationRepository for SqliteGenerationRepository {
    async fn create_generation_with_job(
        &self,
        generation: &NewGeneration,
        job: &NewJob,
        idempotency_key: Option<&str>,
        canonical_params: &Value,
        now_ms: i64,
    ) -> Result<CreateGenerationOutcome, RepositoryError> {
        validate_job(job)?;
        if job.kind != expected_job_kind(generation.task_type) {
            return Err(RepositoryError::InvalidData(
                "job kind does not match generation task".to_owned(),
            ));
        }
        let params_json = serde_json::to_string(canonical_params)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let payload_json = serde_json::to_string(&job.payload)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let inserted = sqlx::query(
            "INSERT INTO ai_generation_jobs \
             (id, task_type, status, provider_id, model_id, provider_name, model_name, \
              bank_id, document_id, params_json, result_count, idempotency_key, \
              created_at, updated_at) \
             VALUES (?, ?, 'pending', ?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?) \
             ON CONFLICT(idempotency_key) WHERE idempotency_key IS NOT NULL DO NOTHING",
        )
        .bind(&generation.id)
        .bind(generation.task_type.as_str())
        .bind(generation.provider_id.as_deref())
        .bind(generation.model_id.as_deref())
        .bind(generation.provider_name.as_deref())
        .bind(generation.model_name.as_deref())
        .bind(generation.bank_id.as_deref())
        .bind(generation.document_id.as_deref())
        .bind(params_json)
        .bind(idempotency_key)
        .bind(now_ms)
        .bind(now_ms)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        if inserted.rows_affected() == 0 {
            tx.rollback().await.map_err(database_error)?;
            let Some(key) = idempotency_key else {
                return Err(RepositoryError::Backend(
                    "generation insert was ignored without idempotency key".to_owned(),
                ));
            };
            let Some(existing) = self.get_generation_by_idempotency(key).await? else {
                return Err(RepositoryError::Backend(
                    "idempotency conflict without an existing generation".to_owned(),
                ));
            };
            if existing.params == *canonical_params {
                let job_id = existing.job_id.clone().unwrap_or_default();
                return Ok(CreateGenerationOutcome::Existing {
                    generation: existing,
                    job_id,
                });
            }
            return Ok(CreateGenerationOutcome::IdempotencyConflict);
        }
        let job_id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO jobs \
             (id, kind, status, priority, payload_json, max_attempts, timeout_seconds, \
              related_entity_type, related_entity_id, created_at, updated_at) \
             VALUES (?, ?, 'pending', ?, ?, ?, ?, 'generation', ?, ?, ?)",
        )
        .bind(&job_id)
        .bind(job.kind.as_str())
        .bind(job.priority)
        .bind(payload_json)
        .bind(job.max_attempts)
        .bind(job.timeout_seconds)
        .bind(&generation.id)
        .bind(now_ms)
        .bind(now_ms)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        sqlx::query("UPDATE ai_generation_jobs SET job_id = ?, updated_at = ? WHERE id = ?")
            .bind(&job_id)
            .bind(now_ms)
            .bind(&generation.id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        let created = self
            .get_generation(&generation.id)
            .await?
            .ok_or_else(|| RepositoryError::Backend("created generation disappeared".to_owned()))?;
        Ok(CreateGenerationOutcome::Created {
            generation: created,
            job_id,
        })
    }

    async fn get_generation(&self, id: &str) -> Result<Option<Generation>, RepositoryError> {
        let row = sqlx::query_as::<_, GenerationRow>(
            "SELECT id, job_id, task_type, status, provider_id, model_id, provider_name, \
             model_name, bank_id, document_id, params_json, result_json, result_count, \
             error_code, error_message, created_at, updated_at, started_at, finished_at \
             FROM ai_generation_jobs WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(self.database.pool())
        .await
        .map_err(database_error)?;
        row.map(GenerationRow::into_domain).transpose()
    }

    async fn list_generations(
        &self,
        filter: &GenerationFilter,
    ) -> Result<Page<Generation>, RepositoryError> {
        let page = filter.page.max(1);
        let page_size = filter.page_size.clamp(1, 200);
        let offset = (page - 1) * page_size;
        let task_type = filter.task_type.map(GenerationTaskType::as_str);
        let status = filter.status.map(GenerationStatus::as_str);
        let bank_id = filter.bank_id.as_deref();
        let document_id = filter.document_id.as_deref();
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ai_generation_jobs \
             WHERE (? IS NULL OR task_type = ?) \
               AND (? IS NULL OR status = ?) \
               AND (? IS NULL OR bank_id = ?) \
               AND (? IS NULL OR document_id = ?)",
        )
        .bind(task_type)
        .bind(task_type)
        .bind(status)
        .bind(status)
        .bind(bank_id)
        .bind(bank_id)
        .bind(document_id)
        .bind(document_id)
        .fetch_one(self.database.pool())
        .await
        .map_err(database_error)?;
        let rows = sqlx::query_as::<_, GenerationRow>(
            "SELECT id, job_id, task_type, status, provider_id, model_id, provider_name, \
             model_name, bank_id, document_id, params_json, result_json, result_count, \
             error_code, error_message, created_at, updated_at, started_at, finished_at \
             FROM ai_generation_jobs \
             WHERE (? IS NULL OR task_type = ?) \
               AND (? IS NULL OR status = ?) \
               AND (? IS NULL OR bank_id = ?) \
               AND (? IS NULL OR document_id = ?) \
             ORDER BY created_at DESC, id DESC LIMIT ? OFFSET ?",
        )
        .bind(task_type)
        .bind(task_type)
        .bind(status)
        .bind(status)
        .bind(bank_id)
        .bind(bank_id)
        .bind(document_id)
        .bind(document_id)
        .bind(page_size)
        .bind(offset)
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(Page {
            items: rows
                .into_iter()
                .map(GenerationRow::into_domain)
                .collect::<Result<_, _>>()?,
            total,
            page,
            page_size,
        })
    }

    async fn list_items(
        &self,
        generation_id: &str,
    ) -> Result<Vec<GenerationItem>, RepositoryError> {
        let rows = sqlx::query_as::<_, GenerationItemRow>(
            "SELECT * FROM ai_generation_items WHERE generation_id = ? ORDER BY item_index ASC",
        )
        .bind(generation_id)
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        rows.into_iter()
            .map(GenerationItemRow::into_domain)
            .collect()
    }

    async fn mark_generation_running(
        &self,
        fence: &JobFence,
        generation_id: &str,
        now_ms: i64,
    ) -> Result<bool, RepositoryError> {
        let updated = sqlx::query(
            "UPDATE ai_generation_jobs \
             SET status = 'running', started_at = COALESCE(started_at, ?), updated_at = ? \
             WHERE id = ? AND job_id = ? AND status IN ('pending', 'running') \
               AND EXISTS (SELECT 1 FROM jobs WHERE id = ? AND status = 'running' \
                           AND worker_id = ? AND attempt = ? AND cancel_requested = 0)",
        )
        .bind(now_ms)
        .bind(now_ms)
        .bind(generation_id)
        .bind(&fence.job_id)
        .bind(&fence.job_id)
        .bind(&fence.worker_id)
        .bind(fence.attempt)
        .execute(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(updated.rows_affected() == 1)
    }

    async fn finalize_knowledge_extraction(
        &self,
        fence: &JobFence,
        generation_id: &str,
        job_id: &str,
        status: GenerationStatus,
        result: &Value,
        points: &[PreparedKnowledgePoint],
        now_ms: i64,
    ) -> Result<Option<Generation>, RepositoryError> {
        if !matches!(
            status,
            GenerationStatus::Succeeded
                | GenerationStatus::Partial
                | GenerationStatus::Failed
                | GenerationStatus::Cancelled
        ) {
            return Err(RepositoryError::InvalidData(
                "final generation status must be terminal".to_owned(),
            ));
        }
        if fence.job_id != job_id {
            return Ok(None);
        }
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let expected_cancel = i64::from(status == GenerationStatus::Cancelled);
        let fence_ok: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ai_generation_jobs g \
             JOIN jobs j ON j.id = g.job_id \
             WHERE g.id = ? AND g.job_id = ? AND g.task_type = 'knowledge_extraction' \
               AND g.status NOT IN ('succeeded', 'partial', 'failed', 'cancelled') \
               AND j.id = ? AND j.status = 'running' AND j.worker_id = ? \
               AND j.attempt = ? AND j.cancel_requested = ?",
        )
        .bind(generation_id)
        .bind(job_id)
        .bind(job_id)
        .bind(&fence.worker_id)
        .bind(fence.attempt)
        .bind(expected_cancel)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        if fence_ok == 0 {
            tx.rollback().await.map_err(database_error)?;
            return Ok(None);
        }
        let (bank_id, document_id): (Option<String>, Option<String>) =
            sqlx::query_as("SELECT bank_id, document_id FROM ai_generation_jobs WHERE id = ?")
                .bind(generation_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(database_error)?;
        let mut summary = KnowledgePointUpsertSummary {
            created: 0,
            existing: 0,
            points: Vec::new(),
        };
        if matches!(
            status,
            GenerationStatus::Succeeded | GenerationStatus::Partial
        ) && !points.is_empty()
        {
            let bank_id = bank_id
                .ok_or_else(|| RepositoryError::InvalidData("生成记录缺少题库".to_owned()))?;
            let document_id = document_id
                .ok_or_else(|| RepositoryError::InvalidData("生成记录缺少资料".to_owned()))?;
            summary = upsert_ai_root_knowledge_points(
                &mut tx,
                &bank_id,
                generation_id,
                &document_id,
                points,
                now_ms,
            )
            .await?;
        }
        let mut result_object: Map<String, Value> = result.as_object().cloned().unwrap_or_default();
        result_object.insert("created".to_owned(), json!(summary.created));
        result_object.insert("existing".to_owned(), json!(summary.existing));
        result_object.insert(
            "points".to_owned(),
            serde_json::to_value(&summary.points)
                .map_err(|error| RepositoryError::InvalidData(error.to_string()))?,
        );
        let result_json = serde_json::to_string(&Value::Object(result_object))
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let result_count = summary.points.len() as i64;
        let (error_code, error_message) = match status {
            GenerationStatus::Failed => (Some("extraction_failed"), Some("知识点提取失败")),
            GenerationStatus::Cancelled => (Some("cancelled"), Some("job cancelled")),
            _ => (None, None),
        };
        sqlx::query(
            "UPDATE ai_generation_jobs \
             SET status = ?, result_json = ?, result_count = ?, error_code = ?, \
                 error_message = ?, started_at = COALESCE(started_at, ?), \
                 finished_at = ?, updated_at = ? \
             WHERE id = ? AND job_id = ?",
        )
        .bind(status.as_str())
        .bind(result_json)
        .bind(result_count)
        .bind(error_code)
        .bind(error_message)
        .bind(now_ms)
        .bind(now_ms)
        .bind(now_ms)
        .bind(generation_id)
        .bind(job_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        self.get_generation(generation_id).await
    }

    async fn upsert_auto_extraction_points(
        &self,
        fence: &JobFence,
        generation_id: &str,
        bank_id: &str,
        document_id: &str,
        points: &[PreparedKnowledgePoint],
        now_ms: i64,
    ) -> Result<Option<KnowledgePointUpsertSummary>, RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let fence_ok: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ai_generation_jobs g \
             JOIN jobs j ON j.id = g.job_id \
             WHERE g.id = ? AND g.job_id = ? AND g.task_type = 'question_generation' \
               AND g.status IN ('pending', 'running') \
               AND j.id = ? AND j.status = 'running' AND j.worker_id = ? \
               AND j.attempt = ? AND j.cancel_requested = 0",
        )
        .bind(generation_id)
        .bind(&fence.job_id)
        .bind(&fence.job_id)
        .bind(&fence.worker_id)
        .bind(fence.attempt)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        if fence_ok == 0 {
            tx.rollback().await.map_err(database_error)?;
            return Ok(None);
        }
        let summary = upsert_ai_root_knowledge_points(
            &mut tx,
            bank_id,
            generation_id,
            document_id,
            points,
            now_ms,
        )
        .await?;
        tx.commit().await.map_err(database_error)?;
        Ok(Some(summary))
    }

    async fn finalize_question_generation(
        &self,
        fence: &JobFence,
        generation_id: &str,
        job_id: &str,
        status: GenerationStatus,
        result: &Value,
        records: &[NewQuestionRecord],
        now_ms: i64,
    ) -> Result<Option<Generation>, RepositoryError> {
        if !matches!(
            status,
            GenerationStatus::Succeeded
                | GenerationStatus::Partial
                | GenerationStatus::Failed
                | GenerationStatus::Cancelled
        ) {
            return Err(RepositoryError::InvalidData(
                "final generation status must be terminal".to_owned(),
            ));
        }
        if fence.job_id != job_id {
            return Ok(None);
        }
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let expected_cancel = i64::from(status == GenerationStatus::Cancelled);
        let fence_ok: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ai_generation_jobs g \
             JOIN jobs j ON j.id = g.job_id \
             WHERE g.id = ? AND g.job_id = ? AND g.task_type = 'question_generation' \
               AND g.status NOT IN ('succeeded', 'partial', 'failed', 'cancelled') \
               AND j.id = ? AND j.status = 'running' AND j.worker_id = ? \
               AND j.attempt = ? AND j.cancel_requested = ?",
        )
        .bind(generation_id)
        .bind(job_id)
        .bind(job_id)
        .bind(&fence.worker_id)
        .bind(fence.attempt)
        .bind(expected_cancel)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        if fence_ok == 0 {
            tx.rollback().await.map_err(database_error)?;
            return Ok(None);
        }
        let generated = if matches!(
            status,
            GenerationStatus::Succeeded | GenerationStatus::Partial
        ) {
            records.len() as i64
        } else {
            0
        };
        if matches!(
            status,
            GenerationStatus::Succeeded | GenerationStatus::Partial
        ) {
            for (item_index, record) in records.iter().enumerate() {
                let question_id = insert_question_record(&mut tx, record).await?;
                let snapshot_json = serde_json::to_string(&record.snapshot)
                    .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
                sqlx::query(
                    "INSERT INTO ai_generation_items \
                     (id, generation_id, item_index, question_id, question_snapshot_json, \
                      review_status, validation_warnings_json, created_at, reviewed_at, \
                      rejected_reason) \
                     VALUES (?, ?, ?, ?, ?, 'pending_review', NULL, ?, NULL, NULL)",
                )
                .bind(Uuid::new_v4().to_string())
                .bind(generation_id)
                .bind(item_index as i64)
                .bind(&question_id)
                .bind(snapshot_json)
                .bind(now_ms)
                .execute(&mut *tx)
                .await
                .map_err(database_error)?;
            }
        }
        let mut result_object: Map<String, Value> = result.as_object().cloned().unwrap_or_default();
        result_object.insert("generated".to_owned(), json!(generated));
        result_object.insert(
            "counts".to_owned(),
            json!({
                "total": generated,
                "pending_review": generated,
                "approved": 0,
                "rejected": 0,
            }),
        );
        let result_json = serde_json::to_string(&Value::Object(result_object))
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let (error_code, error_message) = match status {
            GenerationStatus::Failed => (Some("generation_failed"), Some("题目生成失败")),
            GenerationStatus::Cancelled => (Some("cancelled"), Some("job cancelled")),
            _ => (None, None),
        };
        sqlx::query(
            "UPDATE ai_generation_jobs \
             SET status = ?, result_json = ?, result_count = ?, error_code = ?, \
                 error_message = ?, started_at = COALESCE(started_at, ?), \
                 finished_at = ?, updated_at = ? \
             WHERE id = ? AND job_id = ?",
        )
        .bind(status.as_str())
        .bind(result_json)
        .bind(generated)
        .bind(error_code)
        .bind(error_message)
        .bind(now_ms)
        .bind(now_ms)
        .bind(now_ms)
        .bind(generation_id)
        .bind(job_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        self.get_generation(generation_id).await
    }

    async fn generation_counts(
        &self,
        generation_id: &str,
    ) -> Result<GenerationCounts, RepositoryError> {
        let (total, pending, approved, rejected): (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT COUNT(*), \
                    COALESCE(SUM(CASE WHEN review_status = 'pending_review' THEN 1 ELSE 0 END), 0), \
                    COALESCE(SUM(CASE WHEN review_status = 'approved' THEN 1 ELSE 0 END), 0), \
                    COALESCE(SUM(CASE WHEN review_status = 'rejected' THEN 1 ELSE 0 END), 0) \
             FROM ai_generation_items WHERE generation_id = ?",
        )
        .bind(generation_id)
        .fetch_one(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(GenerationCounts {
            total,
            pending_review: pending,
            approved,
            rejected,
        })
    }
}
