use aqb_application::repositories::{BackupRepository, RepositoryError};
use aqb_common::now_ms;
use aqb_domain::{BackupRecord, BackupStatus, BackupType, NewBackupRecord};
use async_trait::async_trait;
use sqlx::FromRow;
use uuid::Uuid;

use crate::database::Database;

use super::database_error;

#[derive(Clone)]
pub struct SqliteBackupRepository {
    database: Database,
}

impl SqliteBackupRepository {
    pub fn new(database: Database) -> Self {
        Self { database }
    }
}

#[derive(FromRow)]
struct BackupRow {
    id: String,
    filename: String,
    relative_path: String,
    format_version: i32,
    size_bytes: Option<i64>,
    sha256: Option<String>,
    status: String,
    backup_type: String,
    includes_uploads: i64,
    includes_documents: i64,
    job_id: Option<String>,
    note: Option<String>,
    error_message: Option<String>,
    created_at: i64,
    completed_at: Option<i64>,
    deleted_at: Option<i64>,
    last_restored_at: Option<i64>,
    restore_count: i64,
}

impl BackupRow {
    fn into_domain(self) -> Result<BackupRecord, RepositoryError> {
        let status = BackupStatus::parse(&self.status).ok_or_else(|| {
            RepositoryError::InvalidData(format!("unknown backup status {}", self.status))
        })?;
        let backup_type = BackupType::parse(&self.backup_type).ok_or_else(|| {
            RepositoryError::InvalidData(format!("unknown backup type {}", self.backup_type))
        })?;
        Ok(BackupRecord {
            id: self.id,
            filename: self.filename,
            relative_path: self.relative_path,
            format_version: self.format_version,
            size_bytes: self.size_bytes,
            sha256: self.sha256,
            status,
            backup_type,
            includes_uploads: self.includes_uploads != 0,
            includes_documents: self.includes_documents != 0,
            job_id: self.job_id,
            note: self.note,
            error_message: self.error_message,
            created_at: self.created_at,
            completed_at: self.completed_at,
            deleted_at: self.deleted_at,
            last_restored_at: self.last_restored_at,
            restore_count: self.restore_count,
        })
    }
}

#[async_trait]
impl BackupRepository for SqliteBackupRepository {
    async fn create(&self, record: &NewBackupRecord) -> Result<BackupRecord, RepositoryError> {
        if record.format_version < 1 {
            return Err(RepositoryError::InvalidData(
                "format_version must be at least 1".to_owned(),
            ));
        }
        let now = now_ms();
        let row = sqlx::query_as::<_, BackupRow>(
            "INSERT INTO backup_records \
             (id, filename, relative_path, format_version, status, backup_type, \
              includes_uploads, includes_documents, job_id, note, created_at) \
             VALUES (?, ?, ?, ?, 'pending', ?, ?, ?, ?, ?, ?) RETURNING *",
        )
        .bind(
            record
                .id
                .clone()
                .unwrap_or_else(|| Uuid::new_v4().to_string()),
        )
        .bind(&record.filename)
        .bind(&record.relative_path)
        .bind(record.format_version)
        .bind(record.backup_type.as_str())
        .bind(i64::from(record.includes_uploads))
        .bind(i64::from(record.includes_documents))
        .bind(record.job_id.as_deref())
        .bind(record.note.as_deref())
        .bind(now)
        .fetch_one(self.database.pool())
        .await
        .map_err(database_error)?;
        row.into_domain()
    }

    async fn get(&self, id: &str) -> Result<Option<BackupRecord>, RepositoryError> {
        let row = sqlx::query_as::<_, BackupRow>("SELECT * FROM backup_records WHERE id = ?")
            .bind(id)
            .fetch_optional(self.database.pool())
            .await
            .map_err(database_error)?;
        row.map(BackupRow::into_domain).transpose()
    }

    async fn list(
        &self,
        limit: i64,
        include_deleted: bool,
    ) -> Result<Vec<BackupRecord>, RepositoryError> {
        let limit = limit.clamp(1, 500);
        let rows = if include_deleted {
            sqlx::query_as::<_, BackupRow>(
                "SELECT * FROM backup_records ORDER BY created_at DESC, id DESC LIMIT ?",
            )
            .bind(limit)
            .fetch_all(self.database.pool())
            .await
            .map_err(database_error)?
        } else {
            sqlx::query_as::<_, BackupRow>(
                "SELECT * FROM backup_records WHERE deleted_at IS NULL \
                 ORDER BY created_at DESC, id DESC LIMIT ?",
            )
            .bind(limit)
            .fetch_all(self.database.pool())
            .await
            .map_err(database_error)?
        };
        rows.into_iter().map(BackupRow::into_domain).collect()
    }

    async fn update_status(
        &self,
        id: &str,
        status: BackupStatus,
        size_bytes: Option<i64>,
        sha256: Option<&str>,
        error_message: Option<&str>,
        completed_at: Option<i64>,
    ) -> Result<Option<BackupRecord>, RepositoryError> {
        if size_bytes.is_some_and(|size| size < 0) {
            return Err(RepositoryError::InvalidData(
                "size_bytes must be non-negative".to_owned(),
            ));
        }
        let row = sqlx::query_as::<_, BackupRow>(
            "UPDATE backup_records \
             SET status = ?, size_bytes = ?, sha256 = ?, error_message = ?, completed_at = ? \
             WHERE id = ? AND deleted_at IS NULL RETURNING *",
        )
        .bind(status.as_str())
        .bind(size_bytes)
        .bind(sha256)
        .bind(error_message)
        .bind(completed_at)
        .bind(id)
        .fetch_optional(self.database.pool())
        .await
        .map_err(database_error)?;
        row.map(BackupRow::into_domain).transpose()
    }

    async fn mark_deleted(
        &self,
        id: &str,
        now_ms: i64,
    ) -> Result<Option<BackupRecord>, RepositoryError> {
        let row = sqlx::query_as::<_, BackupRow>(
            "UPDATE backup_records \
             SET status = 'deleted', deleted_at = ?, \
                 error_message = COALESCE(error_message, 'backup deleted') \
             WHERE id = ? AND deleted_at IS NULL RETURNING *",
        )
        .bind(now_ms)
        .bind(id)
        .fetch_optional(self.database.pool())
        .await
        .map_err(database_error)?;
        row.map(BackupRow::into_domain).transpose()
    }
}
