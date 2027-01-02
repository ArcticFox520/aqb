//! SQLite repository for persisted export files.

use aqb_application::content::Page;
use aqb_application::repositories::RepositoryError;
use aqb_application::transfers::ExportFileView;
use sqlx::FromRow;

use crate::database::Database;

use super::database_error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewExportFileRecord {
    pub id: String,
    pub job_id: Option<String>,
    pub filename: String,
    pub relative_path: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub created_at: i64,
}

#[derive(Clone, FromRow)]
pub struct ExportFileRow {
    pub id: String,
    pub job_id: Option<String>,
    pub filename: String,
    pub relative_path: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub created_at: i64,
    pub deleted_at: Option<i64>,
}

impl ExportFileRow {
    pub fn into_view(self) -> ExportFileView {
        ExportFileView {
            id: self.id,
            job_id: self.job_id,
            filename: self.filename,
            mime_type: self.mime_type,
            size_bytes: self.size_bytes,
            sha256: self.sha256,
            created_at: self.created_at,
            deleted_at: self.deleted_at,
        }
    }
}

#[derive(Clone)]
pub struct SqliteExportFileRepository {
    database: Database,
}

impl SqliteExportFileRepository {
    pub fn new(database: Database) -> Self {
        Self { database }
    }

    pub async fn insert(
        &self,
        record: &NewExportFileRecord,
    ) -> Result<ExportFileView, RepositoryError> {
        let row = sqlx::query_as::<_, ExportFileRow>(
            "INSERT INTO export_files \
             (id, job_id, filename, relative_path, mime_type, size_bytes, sha256, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING *",
        )
        .bind(&record.id)
        .bind(record.job_id.as_deref())
        .bind(&record.filename)
        .bind(&record.relative_path)
        .bind(&record.mime_type)
        .bind(record.size_bytes)
        .bind(&record.sha256)
        .bind(record.created_at)
        .fetch_one(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(row.into_view())
    }

    pub async fn get_active(&self, id: &str) -> Result<Option<ExportFileRow>, RepositoryError> {
        sqlx::query_as::<_, ExportFileRow>(
            "SELECT * FROM export_files WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(self.database.pool())
        .await
        .map_err(database_error)
    }

    pub async fn get_by_job_id(
        &self,
        job_id: &str,
    ) -> Result<Option<ExportFileRow>, RepositoryError> {
        sqlx::query_as::<_, ExportFileRow>(
            "SELECT * FROM export_files WHERE job_id = ? AND deleted_at IS NULL \
             ORDER BY created_at ASC, id ASC LIMIT 1",
        )
        .bind(job_id)
        .fetch_optional(self.database.pool())
        .await
        .map_err(database_error)
    }

    pub async fn list(
        &self,
        page: i64,
        page_size: i64,
        include_deleted: bool,
    ) -> Result<Page<ExportFileView>, RepositoryError> {
        let page = page.max(1);
        let page_size = page_size.clamp(1, 200);
        let offset = (page - 1) * page_size;
        let include = if include_deleted { 1_i64 } else { 0_i64 };
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM export_files WHERE (? = 1 OR deleted_at IS NULL)",
        )
        .bind(include)
        .fetch_one(self.database.pool())
        .await
        .map_err(database_error)?;
        let rows = sqlx::query_as::<_, ExportFileRow>(
            "SELECT * FROM export_files WHERE (? = 1 OR deleted_at IS NULL) \
             ORDER BY created_at DESC, id DESC LIMIT ? OFFSET ?",
        )
        .bind(include)
        .bind(page_size)
        .bind(offset)
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(Page {
            items: rows.into_iter().map(ExportFileRow::into_view).collect(),
            total,
            page,
            page_size,
        })
    }

    pub async fn mark_deleted(&self, id: &str, now_ms: i64) -> Result<bool, RepositoryError> {
        let updated = sqlx::query(
            "UPDATE export_files SET deleted_at = ? WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(now_ms)
        .bind(id)
        .execute(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(updated.rows_affected() == 1)
    }
}
