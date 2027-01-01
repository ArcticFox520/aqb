// Job repository mutation methods mirror the explicit fence/outcome columns.
#![allow(clippy::too_many_arguments)]

use aqb_domain::{
    AppSetting, BackupRecord, BackupStatus, Job, JobEvent, JobLog, JobLogLevel, JobStatus,
    NewBackupRecord, NewJob,
};
use async_trait::async_trait;
use serde_json::Value;
use thiserror::Error;

use crate::content::Page;
use crate::jobs::{JobFailureOutcome, JobFilter};
use crate::settings::{SettingWrite, SettingsAuditEntry};

#[derive(Debug, Error)]
pub enum RepositoryError {
    #[error("repository backend error: {0}")]
    Backend(String),
    #[error("invalid persisted value: {0}")]
    InvalidData(String),
    #[error("repository conflict: {0}")]
    Conflict(String),
    #[error("repository record not found: {0}")]
    NotFound(String),
}

#[async_trait]
pub trait SettingsRepository: Send + Sync {
    async fn get(&self, key: &str) -> Result<Option<AppSetting>, RepositoryError>;
    async fn list(&self) -> Result<Vec<AppSetting>, RepositoryError>;
    async fn upsert(
        &self,
        key: &str,
        value: &Value,
        category: &str,
        description: Option<&str>,
    ) -> Result<AppSetting, RepositoryError>;
    /// Write one setting and a settings_audit row in a single transaction.
    async fn upsert_audited(
        &self,
        key: &str,
        value: &Value,
        category: &str,
        description: Option<&str>,
        expected_version: Option<i64>,
        actor: &str,
        now: i64,
    ) -> Result<AppSetting, RepositoryError>;
    /// Atomically validate versions, write settings and append audit rows.
    async fn upsert_many_audited(
        &self,
        writes: &[SettingWrite],
        now: i64,
    ) -> Result<Vec<AppSetting>, RepositoryError>;
    async fn list_audit(
        &self,
        key: Option<&str>,
        page: i64,
        page_size: i64,
    ) -> Result<Page<SettingsAuditEntry>, RepositoryError>;
    async fn schema_version(&self) -> Result<i64, RepositoryError>;
    async fn delete(&self, key: &str) -> Result<bool, RepositoryError>;
}

#[async_trait]
pub trait JobRepository: Send + Sync {
    async fn enqueue(&self, job: &NewJob) -> Result<Job, RepositoryError>;
    async fn get(&self, id: &str) -> Result<Option<Job>, RepositoryError>;
    async fn list_recent(&self, limit: i64) -> Result<Vec<Job>, RepositoryError>;
    async fn list(&self, filter: &JobFilter) -> Result<Page<Job>, RepositoryError>;
    async fn list_logs(
        &self,
        job_id: &str,
        page: i64,
        page_size: i64,
    ) -> Result<Page<JobLog>, RepositoryError>;
    /// Return the job events with `id > after_id` in ascending order.
    async fn list_job_events(
        &self,
        job_id: &str,
        after_id: i64,
        limit: i64,
    ) -> Result<Vec<JobEvent>, RepositoryError>;
    async fn latest_job_event_id(&self, job_id: &str) -> Result<Option<i64>, RepositoryError>;
    async fn append_log(
        &self,
        job_id: &str,
        level: JobLogLevel,
        message: &str,
        details: Option<&Value>,
        now_ms: i64,
    ) -> Result<JobLog, RepositoryError>;
    async fn update_progress(
        &self,
        id: &str,
        worker_id: &str,
        attempt: i32,
        progress: i32,
        now_ms: i64,
    ) -> Result<bool, RepositoryError>;
    async fn retry_or_fail(
        &self,
        id: &str,
        worker_id: &str,
        attempt: i32,
        retryable: bool,
        error_code: &str,
        error_message: &str,
        now_ms: i64,
    ) -> Result<Option<JobFailureOutcome>, RepositoryError>;
    async fn finish_cancelled(
        &self,
        id: &str,
        worker_id: &str,
        attempt: i32,
        now_ms: i64,
    ) -> Result<bool, RepositoryError>;
    async fn claim_next(
        &self,
        worker_id: &str,
        lease_expires_at: i64,
        now_ms: i64,
    ) -> Result<Option<Job>, RepositoryError>;
    async fn complete(
        &self,
        id: &str,
        worker_id: &str,
        attempt: i32,
        status: JobStatus,
        result: Option<&Value>,
        now_ms: i64,
    ) -> Result<bool, RepositoryError>;
    async fn fail(
        &self,
        id: &str,
        worker_id: &str,
        attempt: i32,
        error_code: &str,
        error_message: &str,
        now_ms: i64,
    ) -> Result<bool, RepositoryError>;
    async fn heartbeat(
        &self,
        id: &str,
        worker_id: &str,
        attempt: i32,
        lease_expires_at: i64,
        now_ms: i64,
    ) -> Result<bool, RepositoryError>;
    /// Reclaim running jobs whose lease has expired. Retryable jobs return to
    /// `pending` with the next attempt; exhausted jobs become `failed`.
    async fn reclaim_expired(&self, now_ms: i64) -> Result<Vec<Job>, RepositoryError>;
    async fn cancel(&self, id: &str, now_ms: i64) -> Result<Option<Job>, RepositoryError>;
}

#[async_trait]
pub trait BackupRepository: Send + Sync {
    async fn create(&self, record: &NewBackupRecord) -> Result<BackupRecord, RepositoryError>;
    async fn get(&self, id: &str) -> Result<Option<BackupRecord>, RepositoryError>;
    async fn list(
        &self,
        limit: i64,
        include_deleted: bool,
    ) -> Result<Vec<BackupRecord>, RepositoryError>;
    async fn update_status(
        &self,
        id: &str,
        status: BackupStatus,
        size_bytes: Option<i64>,
        sha256: Option<&str>,
        error_message: Option<&str>,
        completed_at: Option<i64>,
    ) -> Result<Option<BackupRecord>, RepositoryError>;
    async fn mark_deleted(
        &self,
        id: &str,
        now_ms: i64,
    ) -> Result<Option<BackupRecord>, RepositoryError>;
}
