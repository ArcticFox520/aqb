//! Consistent SQLite snapshots packaged with a manifest and optional user files.
//!
//! Archives are ordinary zip files containing `database.sqlite`, `manifest.json`
//! and, when requested, `uploads/` and `documents/` trees. Secrets such as
//! `secrets/master.key` are never included.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use aqb_application::backup::{
    BackupApplication, BackupArchive, BackupFilter, BackupView, CreateBackupRequest,
    RestorePrepareResult, RestoreStatus,
};
use aqb_application::content::Page;
use aqb_application::ops::OperationGate;
use aqb_application::repositories::{BackupRepository, RepositoryError, SettingsRepository};
use aqb_common::now_ms;
use aqb_common::{AppError, ErrorCode};
use aqb_domain::{BackupRecord, BackupStatus, BackupType, NewBackupRecord};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::database::Database;
use crate::files::FILE_TEMP_PREFIX;
use crate::paths::DataPaths;
use crate::repositories::SqliteBackupRepository;

pub const BACKUP_FORMAT: &str = "aqb-backup";
pub const BACKUP_FORMAT_VERSION: i32 = 1;
pub const BACKUP_DATABASE_FILE: &str = "database.sqlite";
pub const BACKUP_MANIFEST_FILE: &str = "manifest.json";
pub const CONTENT_AREAS: &[&str] = &["uploads", "documents", "pages", "answers", "config"];
pub const PROTECTED_AREAS: &[&str] = &[
    "backups", "logs", "indexes", "exports", "imports", "secrets",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupOptions {
    pub include_uploads: bool,
    pub include_documents: bool,
    pub include_pages: bool,
    pub include_answers: bool,
    pub include_config: bool,
    pub backup_type: BackupType,
    pub job_id: Option<String>,
    pub note: Option<String>,
}

impl Default for BackupOptions {
    fn default() -> Self {
        Self {
            include_uploads: true,
            include_documents: true,
            include_pages: true,
            include_answers: true,
            include_config: true,
            backup_type: BackupType::Manual,
            job_id: None,
            note: None,
        }
    }
}

/// Manifest stored as `manifest.json` inside every backup archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupManifest {
    pub format: String,
    pub format_version: i32,
    pub app_version: String,
    pub schema_version: i64,
    pub created_at: i64,
    pub database_file: String,
    pub database_size_bytes: u64,
    pub database_sha256: String,
    pub includes_uploads: bool,
    pub includes_documents: bool,
    #[serde(default)]
    pub master_key_fingerprint: Option<String>,
    #[serde(default)]
    pub backup_id: Option<String>,
    #[serde(default)]
    pub backup_type: Option<String>,
    #[serde(default)]
    pub included_areas: Option<Vec<String>>,
    #[serde(default)]
    pub excluded_areas: Option<Vec<String>>,
    pub files: Vec<BackupFileEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupFileEntry {
    pub area: String,
    pub relative_path: String,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Error)]
pub enum BackupError {
    #[error("backup I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("backup database error: {0}")]
    Sqlx(#[from] sqlx::Error),
    #[error("backup repository error: {0}")]
    Repository(#[from] RepositoryError),
    #[error("backup archive error: {0}")]
    Archive(#[from] zip::result::ZipError),
    #[error("backup manifest error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("backup failed: {0}")]
    Failed(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    NotFound(String),
}

/// Creates snapshot archives and records them through [`BackupRepository`].
#[derive(Clone)]
pub struct BackupService {
    database: Database,
    paths: DataPaths,
    gate: Option<OperationGate>,
    settings: Option<Arc<dyn SettingsRepository>>,
    maintenance: Option<Arc<AtomicBool>>,
    restore_quiet_timeout: Duration,
}

impl BackupService {
    pub fn new(database: Database, paths: DataPaths) -> Self {
        Self {
            database,
            paths,
            gate: None,
            settings: None,
            maintenance: None,
            restore_quiet_timeout: Duration::from_secs(30),
        }
    }

    pub fn with_gate(mut self, gate: OperationGate) -> Self {
        self.gate = Some(gate);
        self
    }

    pub fn with_settings(mut self, settings: Arc<dyn SettingsRepository>) -> Self {
        self.settings = Some(settings);
        self
    }

    pub fn with_maintenance(mut self, maintenance: Arc<AtomicBool>) -> Self {
        self.maintenance = Some(maintenance);
        self
    }

    /// Maximum time `restore_prepare` waits for active writers/jobs to finish.
    pub fn with_restore_quiet_timeout(mut self, timeout: Duration) -> Self {
        self.restore_quiet_timeout = timeout;
        self
    }

    pub(crate) fn restore_quiet_timeout(&self) -> Duration {
        self.restore_quiet_timeout
    }

    pub fn is_maintenance(&self) -> bool {
        self.maintenance
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst))
    }

    pub(crate) fn set_maintenance(&self, value: bool) {
        if let Some(flag) = self.maintenance.as_ref() {
            flag.store(value, Ordering::SeqCst);
        }
    }

    pub(crate) fn database(&self) -> &Database {
        &self.database
    }

    pub(crate) fn paths(&self) -> &DataPaths {
        &self.paths
    }

    pub(crate) fn gate(&self) -> Option<&OperationGate> {
        self.gate.as_ref()
    }

    /// Create a new archive while holding the write gate exclusively.
    pub async fn create(&self, options: BackupOptions) -> Result<BackupRecord, BackupError> {
        if self.is_maintenance() {
            return Err(BackupError::Conflict("maintenance".to_owned()));
        }
        let _guard = match &self.gate {
            Some(gate) => Some(gate.clone().acquire_exclusive().await),
            None => None,
        };
        if self.is_maintenance() {
            return Err(BackupError::Conflict("maintenance".to_owned()));
        }
        self.create_inner(options).await
    }

    /// Create a new archive. Callers that already hold the write gate use this.
    pub(crate) async fn create_inner(
        &self,
        options: BackupOptions,
    ) -> Result<BackupRecord, BackupError> {
        let created_at = now_ms();
        let backup_id = Uuid::new_v4().to_string();
        let filename = format!("aqb-backup-{created_at}-{}.zip", Uuid::new_v4().simple());
        let relative_path = format!("data/backups/{filename}");
        if let Err(error) = self.paths.ensure() {
            let message = error.to_string();
            let _ = self
                .record_failed_attempt(&filename, &relative_path, &options, &message)
                .await;
            return Err(BackupError::Io(error));
        }

        // Snapshot before inserting this backup's own record so the archived
        // database never contains an unfinished copy of itself.
        let snapshot = async {
            let snapshot_dir = tempfile::tempdir_in(self.paths.backups_dir())?;
            let snapshot_path = snapshot_dir.path().join(BACKUP_DATABASE_FILE);
            let snapshot_name = snapshot_path.to_str().ok_or_else(|| {
                BackupError::Failed("snapshot path is not valid UTF-8".to_owned())
            })?;
            sqlx::query("VACUUM INTO ?")
                .bind(snapshot_name)
                .execute(self.database.pool())
                .await?;
            let schema_version = self.schema_version().await?;
            Ok::<_, BackupError>((snapshot_dir, snapshot_path, schema_version))
        }
        .await;
        let (_snapshot_dir, snapshot_path, schema_version) = match snapshot {
            Ok(snapshot) => snapshot,
            Err(error) => {
                let message = error.to_string();
                let _ = self
                    .record_failed_attempt(&filename, &relative_path, &options, &message)
                    .await;
                return Err(error);
            }
        };

        let repository = SqliteBackupRepository::new(self.database.clone());
        let record = repository
            .create(&NewBackupRecord {
                id: Some(backup_id.clone()),
                filename: filename.clone(),
                relative_path: relative_path.clone(),
                format_version: BACKUP_FORMAT_VERSION,
                backup_type: options.backup_type,
                includes_uploads: options.include_uploads,
                includes_documents: options.include_documents,
                job_id: options.job_id.clone(),
                note: options.note.clone(),
            })
            .await?;
        let record = repository
            .update_status(&record.id, BackupStatus::Running, None, None, None, None)
            .await?
            .ok_or_else(|| {
                BackupError::Failed("backup record disappeared while starting".to_owned())
            })?;

        match self
            .write_archive(
                &record,
                &snapshot_path,
                &options,
                created_at,
                schema_version,
            )
            .await
        {
            Ok(artifact) => {
                let size_bytes = i64::try_from(artifact.size_bytes).map_err(|_| {
                    BackupError::Failed("backup archive is too large to record".to_owned())
                })?;
                match repository
                    .update_status(
                        &record.id,
                        BackupStatus::Succeeded,
                        Some(size_bytes),
                        Some(&artifact.sha256),
                        None,
                        Some(now_ms()),
                    )
                    .await
                {
                    Ok(Some(updated)) => {
                        if matches!(options.backup_type, BackupType::Manual | BackupType::Auto) {
                            self.apply_retention().await;
                        }
                        Ok(updated)
                    }
                    Ok(None) => {
                        self.remove_archive(&record);
                        Err(BackupError::Failed(
                            "backup record disappeared while completing".to_owned(),
                        ))
                    }
                    Err(error) => {
                        self.remove_archive(&record);
                        Err(error.into())
                    }
                }
            }
            Err(error) => {
                self.remove_archive(&record);
                let _ = repository
                    .update_status(
                        &record.id,
                        BackupStatus::Failed,
                        None,
                        None,
                        Some(&error.to_string()),
                        Some(now_ms()),
                    )
                    .await;
                Err(error)
            }
        }
    }

    async fn record_failed_attempt(
        &self,
        filename: &str,
        relative_path: &str,
        options: &BackupOptions,
        error: &str,
    ) -> Result<(), BackupError> {
        let repository = SqliteBackupRepository::new(self.database.clone());
        let record = repository
            .create(&NewBackupRecord {
                id: None,
                filename: filename.to_owned(),
                relative_path: relative_path.to_owned(),
                format_version: BACKUP_FORMAT_VERSION,
                backup_type: options.backup_type,
                includes_uploads: options.include_uploads,
                includes_documents: options.include_documents,
                job_id: options.job_id.clone(),
                note: options.note.clone(),
            })
            .await?;
        repository
            .update_status(
                &record.id,
                BackupStatus::Failed,
                None,
                None,
                Some(error),
                Some(now_ms()),
            )
            .await?;
        Ok(())
    }

    fn remove_archive(&self, record: &BackupRecord) {
        let _ = std::fs::remove_file(self.paths.backups_dir().join(&record.filename));
    }

    async fn write_archive(
        &self,
        record: &BackupRecord,
        snapshot_path: &Path,
        options: &BackupOptions,
        created_at: i64,
        schema_version: i64,
    ) -> Result<ArchiveArtifact, BackupError> {
        let mut collected = Vec::new();
        for (area, include, directory) in area_directories(&self.paths, options) {
            if include {
                collect_files(area, &directory, &mut collected)?;
            }
        }
        collected.sort_by(|left, right| {
            (left.area, &left.relative_path).cmp(&(right.area, &right.relative_path))
        });

        let mut temporary = tempfile::Builder::new()
            .prefix(".aqb-backup-")
            .suffix(".zip.tmp")
            .tempfile_in(self.paths.backups_dir())?;
        {
            let mut writer = ZipWriter::new(temporary.as_file_mut());
            let entry_options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

            writer.start_file(BACKUP_DATABASE_FILE, entry_options)?;
            let (database_size_bytes, database_sha256) = copy_hashed(&mut writer, snapshot_path)?;

            let mut files = Vec::with_capacity(collected.len());
            for file in &collected {
                let entry_name = format!("{}/{}", file.area, file.relative_path);
                writer.start_file(entry_name, entry_options)?;
                let (size_bytes, sha256) = copy_hashed(&mut writer, &file.path)?;
                files.push(BackupFileEntry {
                    area: file.area.to_owned(),
                    relative_path: file.relative_path.clone(),
                    size_bytes,
                    sha256,
                });
            }

            let included_areas = included_areas(options);
            let excluded_areas = excluded_areas(options);
            let manifest = BackupManifest {
                format: BACKUP_FORMAT.to_owned(),
                format_version: BACKUP_FORMAT_VERSION,
                app_version: env!("CARGO_PKG_VERSION").to_owned(),
                schema_version,
                created_at,
                database_file: BACKUP_DATABASE_FILE.to_owned(),
                database_size_bytes,
                database_sha256,
                includes_uploads: options.include_uploads,
                includes_documents: options.include_documents,
                master_key_fingerprint: master_key_fingerprint(&self.paths),
                backup_id: Some(record.id.clone()),
                backup_type: Some(options.backup_type.as_str().to_owned()),
                included_areas: Some(included_areas),
                excluded_areas: Some(excluded_areas),
                files,
            };
            let manifest_json = serde_json::to_vec_pretty(&manifest)?;
            writer.start_file(BACKUP_MANIFEST_FILE, entry_options)?;
            writer.write_all(&manifest_json)?;
            writer.finish()?;
        }

        temporary.as_file().sync_all()?;
        let (size_bytes, sha256) = file_size_and_hash(temporary.path())?;
        let final_path = self.paths.backups_dir().join(&record.filename);
        temporary
            .persist_noclobber(&final_path)
            .map_err(|error| BackupError::Io(error.error))?;
        sync_directory(&self.paths.backups_dir())?;
        Ok(ArchiveArtifact { size_bytes, sha256 })
    }

    pub async fn list(&self, filter: BackupFilter) -> Result<Page<BackupView>, BackupError> {
        let page = filter.page.max(1);
        let page_size = filter.page_size.clamp(1, 200);
        let repository = SqliteBackupRepository::new(self.database.clone());
        let include_deleted = filter.include_deleted || filter.status.as_deref() == Some("deleted");
        let records = repository.list(500, include_deleted).await?;
        let mut views: Vec<BackupView> = records
            .into_iter()
            .filter(|record| {
                filter
                    .backup_type
                    .as_deref()
                    .is_none_or(|kind| record.backup_type.as_str() == kind)
                    && filter
                        .status
                        .as_deref()
                        .is_none_or(|status| record.status.as_str() == status)
            })
            .map(|record| self.view_for_record(record))
            .collect();
        let total = views.len() as i64;
        let offset = ((page - 1) * page_size) as usize;
        let items = if offset >= views.len() {
            Vec::new()
        } else {
            views
                .split_off(offset)
                .into_iter()
                .take(page_size as usize)
                .collect()
        };
        Ok(Page {
            items,
            total,
            page,
            page_size,
        })
    }

    pub async fn get(&self, id: &str) -> Result<Option<BackupView>, BackupError> {
        let repository = SqliteBackupRepository::new(self.database.clone());
        Ok(repository
            .get(id)
            .await?
            .filter(|record| record.deleted_at.is_none())
            .map(|record| self.view_for_record(record)))
    }

    pub async fn delete(&self, id: &str) -> Result<bool, BackupError> {
        if self.is_maintenance() {
            return Err(BackupError::Conflict("maintenance".to_owned()));
        }
        let _guard = match &self.gate {
            Some(gate) => Some(gate.clone().acquire_exclusive().await),
            None => None,
        };
        if self.is_maintenance() {
            return Err(BackupError::Conflict("maintenance".to_owned()));
        }
        let repository = SqliteBackupRepository::new(self.database.clone());
        let Some(record) = repository.get(id).await? else {
            return Err(BackupError::NotFound("备份不存在".to_owned()));
        };
        if record.deleted_at.is_some() {
            return Ok(false);
        }
        if record.status == BackupStatus::Running || record.status == BackupStatus::Pending {
            return Err(BackupError::Conflict("备份进行中，不能删除".to_owned()));
        }
        self.delete_record(&record).await?;
        Ok(true)
    }

    async fn delete_inner(&self, record: &BackupRecord) -> Result<(), BackupError> {
        self.delete_record(record).await
    }

    async fn delete_record(&self, record: &BackupRecord) -> Result<(), BackupError> {
        let repository = SqliteBackupRepository::new(self.database.clone());
        if let Some(updated) = repository
            .get(&record.id)
            .await?
            .filter(|current| current.deleted_at.is_none())
        {
            let path = self.paths.backups_dir().join(&updated.filename);
            if path.is_file() {
                std::fs::remove_file(&path)?;
            }
            repository.mark_deleted(&updated.id, now_ms()).await?;
        }
        Ok(())
    }

    async fn apply_retention(&self) {
        let retention = match &self.settings {
            Some(settings) => settings
                .get("backup.retention_count")
                .await
                .ok()
                .flatten()
                .and_then(|setting| setting.value.as_i64())
                .unwrap_or(20)
                .clamp(1, 100),
            None => 20,
        };
        let repository = SqliteBackupRepository::new(self.database.clone());
        let Ok(records) = repository.list(500, false).await else {
            return;
        };
        let mut regular: Vec<&BackupRecord> = records
            .iter()
            .filter(|record| {
                matches!(record.backup_type, BackupType::Manual | BackupType::Auto)
                    && record.status == BackupStatus::Succeeded
                    && record.deleted_at.is_none()
            })
            .collect();
        regular.sort_by_key(|record| {
            std::cmp::Reverse((
                record.completed_at.unwrap_or(record.created_at),
                record.created_at,
            ))
        });
        for record in regular.into_iter().skip(retention as usize) {
            let _ = self.delete_inner(record).await;
        }
        let mut pre_restore: Vec<&BackupRecord> = records
            .iter()
            .filter(|record| {
                record.backup_type == BackupType::PreRestore
                    && record.status == BackupStatus::Succeeded
                    && record.deleted_at.is_none()
            })
            .collect();
        pre_restore.sort_by_key(|record| {
            std::cmp::Reverse((
                record.completed_at.unwrap_or(record.created_at),
                record.created_at,
            ))
        });
        for record in pre_restore.into_iter().skip(3) {
            let _ = self.delete_inner(record).await;
        }
    }

    fn manifest_for_record(&self, record: &BackupRecord) -> Option<BackupManifest> {
        let path = self.paths.backups_dir().join(&record.filename);
        let file = File::open(path).ok()?;
        let mut archive = zip::ZipArchive::new(file).ok()?;
        let mut entry = archive.by_name(BACKUP_MANIFEST_FILE).ok()?;
        let mut raw = String::new();
        entry.read_to_string(&mut raw).ok()?;
        serde_json::from_str(&raw).ok()
    }

    fn view_for_record(&self, record: BackupRecord) -> BackupView {
        let manifest = self.manifest_for_record(&record);
        let (included_areas, excluded_areas) = if let Some(manifest) = &manifest {
            (
                manifest.included_areas.clone().unwrap_or_else(|| {
                    fallback_included_areas(record.includes_uploads, record.includes_documents)
                }),
                manifest.excluded_areas.clone().unwrap_or_else(|| {
                    fallback_excluded_areas(record.includes_uploads, record.includes_documents)
                }),
            )
        } else {
            (
                fallback_included_areas(record.includes_uploads, record.includes_documents),
                fallback_excluded_areas(record.includes_uploads, record.includes_documents),
            )
        };
        let backup_type = manifest
            .and_then(|manifest| manifest.backup_type)
            .unwrap_or_else(|| record.backup_type.as_str().to_owned());
        BackupView {
            id: record.id,
            filename: record.filename,
            backup_type,
            status: record.status.as_str().to_owned(),
            format_version: record.format_version,
            size_bytes: record.size_bytes,
            sha256: record.sha256,
            includes_uploads: record.includes_uploads,
            includes_documents: record.includes_documents,
            included_areas,
            excluded_areas,
            note: record.note,
            error_message: record.error_message,
            created_at: record.created_at,
            completed_at: record.completed_at,
            last_restored_at: record.last_restored_at,
            restore_count: record.restore_count,
        }
    }

    pub async fn restore_prepare(
        &self,
        backup_id: &str,
    ) -> Result<RestorePrepareResult, BackupError> {
        crate::restore::prepare_restore(self, backup_id).await
    }

    pub async fn restore_status(&self) -> Result<RestoreStatus, BackupError> {
        crate::restore::read_restore_status(&self.paths).await
    }

    pub async fn complete_pending_restore(
        paths: &DataPaths,
    ) -> Result<Option<RestoreStatus>, BackupError> {
        crate::restore::complete_pending_restore(paths).await
    }

    pub async fn startup_reconcile(&self) -> Result<(), BackupError> {
        crate::restore::reconcile_startup(&self.database, &self.paths).await
    }

    async fn schema_version(&self) -> Result<i64, BackupError> {
        let version: Option<i64> =
            sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations WHERE success = 1")
                .fetch_one(self.database.pool())
                .await?;
        Ok(version.unwrap_or(0))
    }
}

fn area_included(options: &BackupOptions, area: &str) -> bool {
    match area {
        "uploads" => options.include_uploads,
        "documents" => options.include_documents,
        "pages" => options.include_pages,
        "answers" => options.include_answers,
        "config" => options.include_config,
        _ => false,
    }
}

fn area_directories(
    paths: &DataPaths,
    options: &BackupOptions,
) -> Vec<(&'static str, bool, PathBuf)> {
    CONTENT_AREAS
        .iter()
        .map(|area| {
            let directory = match *area {
                "uploads" => paths.uploads_dir(),
                "documents" => paths.documents_dir(),
                "pages" => paths.pages_dir(),
                "answers" => paths.answers_dir(),
                "config" => paths.config_dir(),
                _ => unreachable!("content area"),
            };
            (*area, area_included(options, area), directory)
        })
        .collect()
}

fn included_areas(options: &BackupOptions) -> Vec<String> {
    CONTENT_AREAS
        .iter()
        .filter(|area| area_included(options, area))
        .map(|area| (*area).to_owned())
        .collect()
}

fn excluded_areas(options: &BackupOptions) -> Vec<String> {
    let mut areas: Vec<String> = CONTENT_AREAS
        .iter()
        .filter(|area| !area_included(options, area))
        .map(|area| (*area).to_owned())
        .collect();
    areas.extend(PROTECTED_AREAS.iter().map(|area| (*area).to_owned()));
    areas
}

fn fallback_included_areas(includes_uploads: bool, includes_documents: bool) -> Vec<String> {
    let mut areas = Vec::new();
    if includes_uploads {
        areas.push("uploads".to_owned());
    }
    if includes_documents {
        areas.push("documents".to_owned());
    }
    areas
}

fn fallback_excluded_areas(includes_uploads: bool, includes_documents: bool) -> Vec<String> {
    let mut areas = Vec::new();
    if !includes_uploads {
        areas.push("uploads".to_owned());
    }
    if !includes_documents {
        areas.push("documents".to_owned());
    }
    areas.push("pages".to_owned());
    areas.push("answers".to_owned());
    areas.push("config".to_owned());
    areas.extend(PROTECTED_AREAS.iter().map(|area| (*area).to_owned()));
    areas
}

#[async_trait]
impl BackupApplication for BackupService {
    async fn list_backups(&self, filter: BackupFilter) -> Result<Page<BackupView>, AppError> {
        self.list(filter).await.map_err(backup_app_error)
    }

    async fn get_backup(&self, id: &str) -> Result<Option<BackupView>, AppError> {
        self.get(id).await.map_err(backup_app_error)
    }

    async fn create_backup(&self, request: CreateBackupRequest) -> Result<BackupView, AppError> {
        let record = self
            .create(BackupOptions {
                include_uploads: request.include_uploads.unwrap_or(true),
                include_documents: request.include_documents.unwrap_or(true),
                include_pages: request.include_pages.unwrap_or(true),
                include_answers: request.include_answers.unwrap_or(true),
                include_config: request.include_config.unwrap_or(true),
                backup_type: BackupType::Manual,
                job_id: None,
                note: request.note,
            })
            .await
            .map_err(backup_app_error)?;
        Ok(self.view_for_record(record))
    }

    async fn delete_backup(&self, id: &str) -> Result<bool, AppError> {
        self.delete(id).await.map_err(backup_app_error)
    }

    async fn restore_prepare(&self, backup_id: &str) -> Result<RestorePrepareResult, AppError> {
        BackupService::restore_prepare(self, backup_id)
            .await
            .map_err(backup_app_error)
    }

    async fn restore_status(&self) -> Result<RestoreStatus, AppError> {
        BackupService::restore_status(self)
            .await
            .map_err(backup_app_error)
    }

    async fn download_backup(&self, id: &str) -> Result<BackupArchive, AppError> {
        let repository = SqliteBackupRepository::new(self.database.clone());
        let record = repository
            .get(id)
            .await
            .map_err(|error| backup_app_error(BackupError::Repository(error)))?
            .filter(|record| record.deleted_at.is_none())
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "备份不存在"))?;
        let path = self.paths.backups_dir().join(&record.filename);
        let bytes = std::fs::read(&path)
            .map_err(|_| AppError::new(ErrorCode::NotFound, "备份文件不存在"))?;
        Ok(BackupArchive {
            filename: record.filename,
            bytes,
        })
    }
}

fn backup_app_error(error: BackupError) -> AppError {
    match error {
        BackupError::NotFound(message) => AppError::new(ErrorCode::NotFound, message),
        BackupError::Conflict(message) => AppError::new(ErrorCode::Conflict, message),
        other => AppError::new(ErrorCode::Internal, other.to_string()),
    }
}

/// Periodic automatic backup loop. Uses the shared BackupService (which takes
/// the exclusive operation gate) and reads `backup.*` settings live.
#[derive(Clone)]
pub struct BackupScheduler {
    service: BackupService,
    settings: Arc<dyn SettingsRepository>,
}

impl BackupScheduler {
    pub fn new(service: BackupService, settings: Arc<dyn SettingsRepository>) -> Self {
        Self { service, settings }
    }

    pub async fn tick(&self, now: i64) -> Result<Option<BackupRecord>, BackupError> {
        if self.service.is_maintenance() {
            return Ok(None);
        }
        let hours = self
            .settings
            .get("backup.auto_interval_hours")
            .await?
            .and_then(|setting| setting.value.as_i64())
            .unwrap_or(0)
            .clamp(0, 168);
        if hours <= 0 {
            return Ok(None);
        }
        let repository = SqliteBackupRepository::new(self.service.database.clone());
        let records = repository.list(500, false).await?;
        if records
            .iter()
            .any(|record| matches!(record.status, BackupStatus::Pending | BackupStatus::Running))
        {
            return Ok(None);
        }
        let last = records
            .iter()
            .filter(|record| {
                matches!(record.backup_type, BackupType::Manual | BackupType::Auto)
                    && record.status == BackupStatus::Succeeded
                    && record.deleted_at.is_none()
            })
            .filter_map(|record| record.completed_at.or(Some(record.created_at)))
            .max();
        let interval_ms = hours * 3_600_000;
        if last.is_some_and(|last| now.saturating_sub(last) < interval_ms) {
            return Ok(None);
        }
        let record = self
            .service
            .create(BackupOptions {
                backup_type: BackupType::Auto,
                ..BackupOptions::default()
            })
            .await?;
        Ok(Some(record))
    }

    pub async fn run_with_shutdown(self, mut shutdown: tokio::sync::watch::Receiver<bool>) {
        if *shutdown.borrow() {
            return;
        }
        loop {
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(60)) => {
                    if let Err(error) = self.tick(now_ms()).await {
                        tracing::error!(%error, "backup scheduler iteration failed");
                    }
                }
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        break;
                    }
                }
            }
        }
    }
}

struct ArchiveArtifact {
    size_bytes: u64,
    sha256: String,
}

struct CollectedFile {
    area: &'static str,
    relative_path: String,
    path: PathBuf,
}

/// Collect regular files recursively. Symlinks and special files are skipped
/// so an archive can never pull in content outside the storage area.
fn collect_files(
    area: &'static str,
    directory: &Path,
    collected: &mut Vec<CollectedFile>,
) -> Result<(), BackupError> {
    collect_files_in(area, directory, directory, collected)
}

fn collect_files_in(
    area: &'static str,
    area_root: &Path,
    directory: &Path,
    collected: &mut Vec<CollectedFile>,
) -> Result<(), BackupError> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)?;
        let file_type = metadata.file_type();
        if file_type.is_dir() {
            collect_files_in(area, area_root, &path, collected)?;
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with(FILE_TEMP_PREFIX))
        {
            continue;
        }
        let relative = path.strip_prefix(area_root).map_err(|_| {
            BackupError::Failed(format!("file is outside area {area}: {}", path.display()))
        })?;
        let relative_path = archive_relative_path(relative)?;
        collected.push(CollectedFile {
            area,
            relative_path,
            path,
        });
    }
    Ok(())
}

/// Convert a relative filesystem path into a portable zip path. Backslashes
/// are rejected rather than normalized, so a Unix file named `..\evil` can
/// never become a traversal-like archive entry.
fn archive_relative_path(relative: &Path) -> Result<String, BackupError> {
    let mut parts = Vec::new();
    for component in relative.components() {
        match component {
            Component::Normal(part) => {
                let Some(text) = part.to_str() else {
                    return Err(BackupError::Failed(format!(
                        "file name is not valid UTF-8: {}",
                        relative.display()
                    )));
                };
                if text.is_empty()
                    || text == "."
                    || text == ".."
                    || text.contains('\\')
                    || text.contains(':')
                    || text.chars().any(char::is_control)
                {
                    return Err(BackupError::Failed(format!(
                        "unsafe archive path component: {text}"
                    )));
                }
                parts.push(text);
            }
            _ => {
                return Err(BackupError::Failed(format!(
                    "unsafe archive path: {}",
                    relative.display()
                )));
            }
        }
    }
    if parts.is_empty() {
        return Err(BackupError::Failed("empty archive path".to_owned()));
    }
    Ok(parts.join("/"))
}

fn copy_hashed<W: Write>(writer: &mut W, path: &Path) -> Result<(u64, String), BackupError> {
    let mut source = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 64 * 1024];
    let mut size_bytes = 0_u64;
    loop {
        let read = source.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        writer.write_all(&buffer[..read])?;
        size_bytes += read as u64;
    }
    Ok((size_bytes, hex::encode(hasher.finalize())))
}

fn file_size_and_hash(path: &Path) -> Result<(u64, String), BackupError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 64 * 1024];
    let mut size_bytes = 0_u64;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        size_bytes += read as u64;
    }
    Ok((size_bytes, hex::encode(hasher.finalize())))
}

/// SHA-256 fingerprint of the local master key, or `None` when no key exists.
/// Only the digest enters backup manifests; the key itself is never included.
pub(crate) fn master_key_fingerprint(paths: &DataPaths) -> Option<String> {
    let bytes = fs::read(paths.master_key_path()).ok()?;
    Some(hex::encode(Sha256::digest(&bytes)))
}

fn sync_directory(directory: &Path) -> Result<(), BackupError> {
    #[cfg(unix)]
    {
        File::open(directory)?.sync_all()?;
    }
    #[cfg(not(unix))]
    {
        let _ = directory;
    }
    Ok(())
}
