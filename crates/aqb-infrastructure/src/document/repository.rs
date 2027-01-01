use aqb_application::content::Page;
use aqb_application::document::{
    DocumentChunkWrite, DocumentFilter, DocumentJob, DocumentRepository, NewDocument,
};
use aqb_application::jobs::JobFence;
use aqb_application::repositories::RepositoryError;
use aqb_domain::{
    Document, DocumentChunk, DocumentPage, DocumentPageStatus, DocumentStatus, ExtractionMethod,
    JobKind, NewJob,
};
use async_trait::async_trait;
use serde_json::Value;
use sqlx::FromRow;
use uuid::Uuid;

use crate::database::Database;

use super::super::repositories::database_error;

const DOCUMENT_SELECT: &str = "SELECT d.id, d.bank_id, d.title, d.original_filename, \
    d.stored_filename, d.relative_path, d.file_ext, d.mime_type, d.size_bytes, d.sha256, \
    d.status, d.page_count, d.parsed_page_count, d.ocr_page_count, d.parse_config_json, \
    d.error_message, d.latest_job_id, d.parse_started_at, d.parse_finished_at, \
    d.created_at, d.updated_at, d.deleted_at, \
    (SELECT COUNT(*) FROM document_chunks c WHERE c.document_id = d.id) AS chunk_count \
    FROM documents d";

#[derive(Clone)]
pub struct SqliteDocumentRepository {
    database: Database,
}

impl SqliteDocumentRepository {
    pub fn new(database: Database) -> Self {
        Self { database }
    }
}

#[derive(FromRow)]
struct DocumentRow {
    id: String,
    bank_id: Option<String>,
    title: String,
    original_filename: String,
    stored_filename: String,
    relative_path: String,
    file_ext: String,
    mime_type: String,
    size_bytes: i64,
    sha256: String,
    status: String,
    page_count: i64,
    parsed_page_count: i64,
    ocr_page_count: i64,
    parse_config_json: Option<String>,
    error_message: Option<String>,
    latest_job_id: Option<String>,
    parse_started_at: Option<i64>,
    parse_finished_at: Option<i64>,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
    chunk_count: i64,
}

impl DocumentRow {
    fn into_domain(self) -> Result<Document, RepositoryError> {
        let status = DocumentStatus::parse(&self.status).ok_or_else(|| {
            RepositoryError::InvalidData(format!("unknown document status {}", self.status))
        })?;
        let parse_config = self
            .parse_config_json
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        Ok(Document {
            id: self.id,
            bank_id: self.bank_id,
            title: self.title,
            original_filename: self.original_filename,
            stored_filename: self.stored_filename,
            relative_path: self.relative_path,
            file_ext: self.file_ext,
            mime_type: self.mime_type,
            size_bytes: self.size_bytes,
            sha256: self.sha256,
            status,
            page_count: self.page_count,
            parsed_page_count: self.parsed_page_count,
            ocr_page_count: self.ocr_page_count,
            parse_config,
            error_message: self.error_message,
            latest_job_id: self.latest_job_id,
            parse_started_at: self.parse_started_at,
            parse_finished_at: self.parse_finished_at,
            chunk_count: self.chunk_count,
            created_at: self.created_at,
            updated_at: self.updated_at,
            deleted_at: self.deleted_at,
        })
    }
}

#[derive(FromRow)]
struct DocumentPageRow {
    id: String,
    document_id: String,
    page_no: i64,
    status: String,
    extraction_method: Option<String>,
    content_text: Option<String>,
    ocr_confidence: Option<f64>,
    image_relative_path: Option<String>,
    width: Option<i32>,
    height: Option<i32>,
    char_count: i64,
    error_message: Option<String>,
    created_at: i64,
    updated_at: i64,
}

impl DocumentPageRow {
    fn into_domain(self) -> Result<DocumentPage, RepositoryError> {
        let status = DocumentPageStatus::parse(&self.status).ok_or_else(|| {
            RepositoryError::InvalidData(format!("unknown document page status {}", self.status))
        })?;
        let extraction_method = self
            .extraction_method
            .as_deref()
            .map(|value| {
                ExtractionMethod::parse(value).ok_or_else(|| {
                    RepositoryError::InvalidData(format!("unknown extraction method {value}"))
                })
            })
            .transpose()?;
        Ok(DocumentPage {
            id: self.id,
            document_id: self.document_id,
            page_no: self.page_no,
            status,
            extraction_method,
            content_text: self.content_text,
            ocr_confidence: self.ocr_confidence,
            image_relative_path: self.image_relative_path,
            width: self.width,
            height: self.height,
            char_count: self.char_count,
            error_message: self.error_message,
            created_at: self.created_at,
            updated_at: self.updated_at,
        })
    }
}

#[derive(FromRow)]
struct DocumentChunkRow {
    id: String,
    document_id: String,
    chunk_index: i64,
    page_numbers_json: String,
    content_text: String,
    char_start: i64,
    char_end: i64,
    content_hash: String,
    created_at: i64,
}

impl DocumentChunkRow {
    fn into_domain(self) -> Result<DocumentChunk, RepositoryError> {
        let page_numbers = serde_json::from_str(&self.page_numbers_json)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        Ok(DocumentChunk {
            id: self.id,
            document_id: self.document_id,
            chunk_index: self.chunk_index,
            page_numbers,
            content_text: self.content_text,
            char_start: self.char_start,
            char_end: self.char_end,
            content_hash: self.content_hash,
            created_at: self.created_at,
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

fn serialize_job_payload(job: &NewJob) -> Result<String, RepositoryError> {
    serde_json::to_string(&job.payload)
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))
}

#[async_trait]
impl DocumentRepository for SqliteDocumentRepository {
    async fn bank_exists(&self, bank_id: &str) -> Result<bool, RepositoryError> {
        let exists: i64 = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM question_banks WHERE id = ? AND deleted_at IS NULL)",
        )
        .bind(bank_id)
        .fetch_one(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(exists != 0)
    }

    async fn create_document(
        &self,
        document: &NewDocument,
        auto_parse_job: Option<&NewJob>,
        now_ms: i64,
    ) -> Result<Document, RepositoryError> {
        let parse_config_json = document
            .parse_config
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let job_id = if let Some(job) = auto_parse_job {
            validate_job(job)?;
            if job.kind != JobKind::DocumentParse {
                return Err(RepositoryError::InvalidData(
                    "auto parse job must be document_parse".to_owned(),
                ));
            }
            let payload_json = serialize_job_payload(job)?;
            let job_id = Uuid::new_v4().to_string();
            sqlx::query(
                "INSERT INTO jobs \
                 (id, kind, status, priority, payload_json, max_attempts, timeout_seconds, \
                  related_entity_type, related_entity_id, created_at, updated_at) \
                 VALUES (?, ?, 'pending', ?, ?, ?, ?, 'document', ?, ?, ?)",
            )
            .bind(&job_id)
            .bind(job.kind.as_str())
            .bind(job.priority)
            .bind(payload_json)
            .bind(job.max_attempts)
            .bind(job.timeout_seconds)
            .bind(&document.id)
            .bind(now_ms)
            .bind(now_ms)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
            Some(job_id)
        } else {
            None
        };
        let status = if job_id.is_some() {
            "queued"
        } else {
            "uploaded"
        };
        sqlx::query(
            "INSERT INTO documents \
             (id, bank_id, title, original_filename, stored_filename, relative_path, file_ext, \
              mime_type, size_bytes, sha256, status, page_count, parsed_page_count, ocr_page_count, \
              parse_config_json, error_message, latest_job_id, parse_started_at, \
              parse_finished_at, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, 0, 0, ?, NULL, ?, NULL, NULL, ?, ?)",
        )
        .bind(&document.id)
        .bind(document.bank_id.as_deref())
        .bind(&document.title)
        .bind(&document.original_filename)
        .bind(&document.stored_filename)
        .bind(&document.relative_path)
        .bind(&document.file_ext)
        .bind(&document.mime_type)
        .bind(document.size_bytes)
        .bind(&document.sha256)
        .bind(status)
        .bind(parse_config_json)
        .bind(job_id.as_deref())
        .bind(now_ms)
        .bind(now_ms)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        self.get_document(&document.id, true)
            .await?
            .ok_or_else(|| RepositoryError::Backend("created document disappeared".to_owned()))
    }

    async fn list_documents(
        &self,
        filter: &DocumentFilter,
    ) -> Result<Page<Document>, RepositoryError> {
        let page = filter.page.max(1);
        let page_size = filter.page_size.clamp(1, 200);
        let offset = (page - 1) * page_size;
        let status = filter.status.map(DocumentStatus::as_str);
        let bank_id = filter.bank_id.as_deref();
        let pattern = filter.q.as_deref().map(like_pattern);
        let include_deleted = i64::from(filter.include_deleted);
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM documents d \
             WHERE (? IS NULL OR d.status = ?) \
               AND (? IS NULL OR d.bank_id = ?) \
               AND (? = 1 OR d.deleted_at IS NULL) \
               AND (? IS NULL OR d.title LIKE ? ESCAPE '!' \
                    OR d.original_filename LIKE ? ESCAPE '!')",
        )
        .bind(status)
        .bind(status)
        .bind(bank_id)
        .bind(bank_id)
        .bind(include_deleted)
        .bind(pattern.as_deref())
        .bind(pattern.as_deref())
        .bind(pattern.as_deref())
        .fetch_one(self.database.pool())
        .await
        .map_err(database_error)?;
        let sql = format!(
            "{DOCUMENT_SELECT} \
             WHERE (? IS NULL OR d.status = ?) \
               AND (? IS NULL OR d.bank_id = ?) \
               AND (? = 1 OR d.deleted_at IS NULL) \
               AND (? IS NULL OR d.title LIKE ? ESCAPE '!' \
                    OR d.original_filename LIKE ? ESCAPE '!') \
             ORDER BY d.created_at DESC, d.id DESC LIMIT ? OFFSET ?"
        );
        let rows = sqlx::query_as::<_, DocumentRow>(sqlx::AssertSqlSafe(sql))
            .bind(status)
            .bind(status)
            .bind(bank_id)
            .bind(bank_id)
            .bind(include_deleted)
            .bind(pattern.as_deref())
            .bind(pattern.as_deref())
            .bind(pattern.as_deref())
            .bind(page_size)
            .bind(offset)
            .fetch_all(self.database.pool())
            .await
            .map_err(database_error)?;
        Ok(Page {
            items: rows
                .into_iter()
                .map(DocumentRow::into_domain)
                .collect::<Result<_, _>>()?,
            total,
            page,
            page_size,
        })
    }

    async fn get_document(
        &self,
        id: &str,
        include_deleted: bool,
    ) -> Result<Option<Document>, RepositoryError> {
        let sql = format!("{DOCUMENT_SELECT} WHERE d.id = ? AND (? = 1 OR d.deleted_at IS NULL)");
        let row = sqlx::query_as::<_, DocumentRow>(sqlx::AssertSqlSafe(sql))
            .bind(id)
            .bind(i64::from(include_deleted))
            .fetch_optional(self.database.pool())
            .await
            .map_err(database_error)?;
        row.map(DocumentRow::into_domain).transpose()
    }

    async fn delete_document(&self, id: &str, now_ms: i64) -> Result<bool, RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let updated = sqlx::query(
            "UPDATE documents \
             SET status = 'cancelled', deleted_at = ?, error_message = '资料已删除', updated_at = ? \
             WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(now_ms)
        .bind(now_ms)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        if updated.rows_affected() == 0 {
            tx.commit().await.map_err(database_error)?;
            return Ok(false);
        }
        sqlx::query(
            "UPDATE jobs SET status = 'cancelled', cancel_requested = 1, finished_at = ?, \
             error_code = 'cancelled', error_message = 'job cancelled', updated_at = ?, \
             lease_expires_at = NULL, heartbeat_at = NULL \
             WHERE related_entity_type = 'document' AND related_entity_id = ? \
               AND kind IN ('document_parse', 'ocr') AND status = 'pending'",
        )
        .bind(now_ms)
        .bind(now_ms)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        sqlx::query(
            "UPDATE jobs SET cancel_requested = 1, updated_at = ? \
             WHERE related_entity_type = 'document' AND related_entity_id = ? \
               AND kind IN ('document_parse', 'ocr') AND status = 'running'",
        )
        .bind(now_ms)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        Ok(true)
    }

    async fn list_pages(
        &self,
        document_id: &str,
        page: i64,
        page_size: i64,
    ) -> Result<Page<DocumentPage>, RepositoryError> {
        let page = page.max(1);
        let page_size = page_size.clamp(1, 200);
        let offset = (page - 1) * page_size;
        let total: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM document_pages WHERE document_id = ?")
                .bind(document_id)
                .fetch_one(self.database.pool())
                .await
                .map_err(database_error)?;
        let rows = sqlx::query_as::<_, DocumentPageRow>(
            "SELECT * FROM document_pages WHERE document_id = ? \
             ORDER BY page_no ASC LIMIT ? OFFSET ?",
        )
        .bind(document_id)
        .bind(page_size)
        .bind(offset)
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(Page {
            items: rows
                .into_iter()
                .map(DocumentPageRow::into_domain)
                .collect::<Result<_, _>>()?,
            total,
            page,
            page_size,
        })
    }

    async fn get_page(
        &self,
        document_id: &str,
        page_no: i64,
    ) -> Result<Option<DocumentPage>, RepositoryError> {
        let row = sqlx::query_as::<_, DocumentPageRow>(
            "SELECT * FROM document_pages WHERE document_id = ? AND page_no = ?",
        )
        .bind(document_id)
        .bind(page_no)
        .fetch_optional(self.database.pool())
        .await
        .map_err(database_error)?;
        row.map(DocumentPageRow::into_domain).transpose()
    }

    async fn list_all_pages(
        &self,
        document_id: &str,
    ) -> Result<Vec<DocumentPage>, RepositoryError> {
        let rows = sqlx::query_as::<_, DocumentPageRow>(
            "SELECT * FROM document_pages WHERE document_id = ? ORDER BY page_no ASC",
        )
        .bind(document_id)
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        rows.into_iter().map(DocumentPageRow::into_domain).collect()
    }

    async fn list_chunks(&self, document_id: &str) -> Result<Vec<DocumentChunk>, RepositoryError> {
        let rows = sqlx::query_as::<_, DocumentChunkRow>(
            "SELECT * FROM document_chunks WHERE document_id = ? ORDER BY chunk_index ASC",
        )
        .bind(document_id)
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        rows.into_iter()
            .map(DocumentChunkRow::into_domain)
            .collect()
    }

    async fn start_document_job(
        &self,
        document_id: &str,
        job: &NewJob,
        parse_config: &Value,
        force: bool,
        now_ms: i64,
    ) -> Result<DocumentJob, RepositoryError> {
        validate_job(job)?;
        if !matches!(job.kind, JobKind::DocumentParse | JobKind::Ocr) {
            return Err(RepositoryError::InvalidData(
                "document job must be document_parse or ocr".to_owned(),
            ));
        }
        let payload_json = serialize_job_payload(job)?;
        let parse_config_json = serde_json::to_string(parse_config)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let exists: Option<i64> =
            sqlx::query_scalar("SELECT 1 FROM documents WHERE id = ? AND deleted_at IS NULL")
                .bind(document_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(database_error)?;
        if exists.is_none() {
            return Err(RepositoryError::NotFound("资料不存在".to_owned()));
        }
        if !force {
            let active: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM jobs \
                 WHERE related_entity_type = 'document' AND related_entity_id = ? \
                   AND kind IN ('document_parse', 'ocr') AND status IN ('pending', 'running')",
            )
            .bind(document_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(database_error)?;
            if active > 0 {
                return Err(RepositoryError::Conflict(
                    "资料已有进行中的解析任务".to_owned(),
                ));
            }
        } else {
            sqlx::query(
                "UPDATE jobs SET status = 'cancelled', cancel_requested = 1, finished_at = ?, \
                 error_code = 'cancelled', error_message = 'job cancelled', updated_at = ?, \
                 lease_expires_at = NULL, heartbeat_at = NULL \
                 WHERE related_entity_type = 'document' AND related_entity_id = ? \
                   AND kind IN ('document_parse', 'ocr') AND status = 'pending'",
            )
            .bind(now_ms)
            .bind(now_ms)
            .bind(document_id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
            sqlx::query(
                "UPDATE jobs SET cancel_requested = 1, updated_at = ? \
                 WHERE related_entity_type = 'document' AND related_entity_id = ? \
                   AND kind IN ('document_parse', 'ocr') AND status = 'running'",
            )
            .bind(now_ms)
            .bind(document_id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        }
        let job_id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO jobs \
             (id, kind, status, priority, payload_json, max_attempts, timeout_seconds, \
              related_entity_type, related_entity_id, created_at, updated_at) \
             VALUES (?, ?, 'pending', ?, ?, ?, ?, 'document', ?, ?, ?)",
        )
        .bind(&job_id)
        .bind(job.kind.as_str())
        .bind(job.priority)
        .bind(payload_json)
        .bind(job.max_attempts)
        .bind(job.timeout_seconds)
        .bind(document_id)
        .bind(now_ms)
        .bind(now_ms)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        let updated = sqlx::query(
            "UPDATE documents \
             SET status = 'queued', latest_job_id = ?, parse_config_json = ?, \
                 error_message = NULL, parse_started_at = NULL, parse_finished_at = NULL, \
                 updated_at = ? \
             WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(&job_id)
        .bind(&parse_config_json)
        .bind(now_ms)
        .bind(document_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        if updated.rows_affected() != 1 {
            return Err(RepositoryError::Conflict("资料状态已变化".to_owned()));
        }
        tx.commit().await.map_err(database_error)?;
        Ok(DocumentJob { job_id })
    }

    async fn mark_document_parsing(
        &self,
        fence: &JobFence,
        document_id: &str,
        now_ms: i64,
    ) -> Result<bool, RepositoryError> {
        let updated = sqlx::query(
            "UPDATE documents \
             SET status = 'parsing', parse_started_at = ?, parse_finished_at = NULL, \
                 error_message = NULL, updated_at = ? \
             WHERE id = ? AND latest_job_id = ? AND deleted_at IS NULL \
               AND EXISTS (SELECT 1 FROM jobs WHERE id = ? AND status = 'running' \
                           AND worker_id = ? AND attempt = ? AND cancel_requested = 0)",
        )
        .bind(now_ms)
        .bind(now_ms)
        .bind(document_id)
        .bind(&fence.job_id)
        .bind(&fence.job_id)
        .bind(&fence.worker_id)
        .bind(fence.attempt)
        .execute(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(updated.rows_affected() == 1)
    }

    async fn mark_document_failed(
        &self,
        fence: &JobFence,
        document_id: &str,
        error: &str,
        now_ms: i64,
    ) -> Result<bool, RepositoryError> {
        let updated = sqlx::query(
            "UPDATE documents \
             SET status = 'failed', error_message = ?, parse_finished_at = ?, updated_at = ? \
             WHERE id = ? AND latest_job_id = ? AND deleted_at IS NULL \
               AND EXISTS (SELECT 1 FROM jobs WHERE id = ? AND status = 'running' \
                           AND worker_id = ? AND attempt = ? AND cancel_requested = 0)",
        )
        .bind(error)
        .bind(now_ms)
        .bind(now_ms)
        .bind(document_id)
        .bind(&fence.job_id)
        .bind(&fence.job_id)
        .bind(&fence.worker_id)
        .bind(fence.attempt)
        .execute(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(updated.rows_affected() == 1)
    }

    async fn mark_document_cancelled(
        &self,
        fence: &JobFence,
        document_id: &str,
        now_ms: i64,
    ) -> Result<bool, RepositoryError> {
        let updated = sqlx::query(
            "UPDATE documents \
             SET status = 'cancelled', error_message = '解析已取消', \
                 parse_finished_at = ?, updated_at = ? \
             WHERE id = ? AND latest_job_id = ? AND deleted_at IS NULL \
               AND EXISTS (SELECT 1 FROM jobs WHERE id = ? AND status = 'running' \
                           AND worker_id = ? AND attempt = ? AND cancel_requested = 1)",
        )
        .bind(now_ms)
        .bind(now_ms)
        .bind(document_id)
        .bind(&fence.job_id)
        .bind(&fence.job_id)
        .bind(&fence.worker_id)
        .bind(fence.attempt)
        .execute(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(updated.rows_affected() == 1)
    }

    async fn commit_document_pages(
        &self,
        fence: &JobFence,
        document_id: &str,
        pages: &[DocumentPage],
        chunks: &[DocumentChunkWrite],
        status: DocumentStatus,
        error: Option<&str>,
        page_count: i64,
        parsed_page_count: i64,
        ocr_page_count: i64,
        now_ms: i64,
    ) -> Result<Option<Document>, RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let allowed: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM documents d JOIN jobs j ON j.id = d.latest_job_id \
             WHERE d.id = ? AND d.latest_job_id = ? AND d.deleted_at IS NULL \
               AND j.id = ? AND j.status = 'running' AND j.worker_id = ? \
               AND j.attempt = ? AND j.cancel_requested = 0",
        )
        .bind(document_id)
        .bind(&fence.job_id)
        .bind(&fence.job_id)
        .bind(&fence.worker_id)
        .bind(fence.attempt)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        if allowed == 0 {
            tx.rollback().await.map_err(database_error)?;
            return Ok(None);
        }

        sqlx::query("DELETE FROM document_chunks WHERE document_id = ?")
            .bind(document_id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        sqlx::query("DELETE FROM document_pages WHERE document_id = ?")
            .bind(document_id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        for page in pages {
            sqlx::query(
                "INSERT INTO document_pages \
                 (id, document_id, page_no, status, extraction_method, content_text, \
                  ocr_confidence, image_relative_path, width, height, char_count, error_message, \
                  created_at, updated_at) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&page.id)
            .bind(document_id)
            .bind(page.page_no)
            .bind(page.status.as_str())
            .bind(page.extraction_method.map(ExtractionMethod::as_str))
            .bind(page.content_text.as_deref())
            .bind(page.ocr_confidence)
            .bind(page.image_relative_path.as_deref())
            .bind(page.width)
            .bind(page.height)
            .bind(page.char_count)
            .bind(page.error_message.as_deref())
            .bind(page.created_at)
            .bind(page.updated_at)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        }
        for chunk in chunks {
            let page_numbers_json = serde_json::to_string(&chunk.page_numbers)
                .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
            sqlx::query(
                "INSERT INTO document_chunks \
                 (id, document_id, chunk_index, page_numbers_json, content_text, char_start, \
                  char_end, content_hash, created_at) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(document_id)
            .bind(chunk.chunk_index)
            .bind(page_numbers_json)
            .bind(&chunk.content_text)
            .bind(chunk.char_start)
            .bind(chunk.char_end)
            .bind(&chunk.content_hash)
            .bind(now_ms)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        }
        sqlx::query(
            "UPDATE documents \
             SET status = ?, error_message = ?, page_count = ?, parsed_page_count = ?, \
                 ocr_page_count = ?, parse_started_at = COALESCE(parse_started_at, ?), \
                 parse_finished_at = ?, updated_at = ? \
             WHERE id = ? AND latest_job_id = ? AND deleted_at IS NULL",
        )
        .bind(status.as_str())
        .bind(error)
        .bind(page_count)
        .bind(parsed_page_count)
        .bind(ocr_page_count)
        .bind(now_ms)
        .bind(now_ms)
        .bind(now_ms)
        .bind(document_id)
        .bind(&fence.job_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        self.get_document(document_id, false).await
    }
}

fn like_pattern(query: &str) -> String {
    let mut pattern = String::with_capacity(query.len() + 4);
    pattern.push('%');
    for character in query.chars() {
        match character {
            '!' => pattern.push_str("!!"),
            '%' => pattern.push_str("!%"),
            '_' => pattern.push_str("!_"),
            _ => pattern.push(character),
        }
    }
    pattern.push('%');
    pattern
}
