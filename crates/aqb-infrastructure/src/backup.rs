//! Consistent SQLite snapshots packaged with a manifest and optional user files.
//!
//! Archives are ordinary zip files containing `database.sqlite`, `manifest.json`
//! and, when requested, `uploads/` and `documents/` trees. Secrets such as
//! `secrets/master.key` are never included.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use aqb_application::repositories::{BackupRepository, RepositoryError};
use aqb_common::now_ms;
use aqb_domain::{BackupRecord, BackupStatus, BackupType, NewBackupRecord};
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupOptions {
    pub include_uploads: bool,
    pub include_documents: bool,
    pub backup_type: BackupType,
    pub job_id: Option<String>,
    pub note: Option<String>,
}

impl Default for BackupOptions {
    fn default() -> Self {
        Self {
            include_uploads: true,
            include_documents: true,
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
}

/// Creates snapshot archives and records them through [`BackupRepository`].
#[derive(Debug, Clone)]
pub struct BackupService {
    database: Database,
    paths: DataPaths,
}

impl BackupService {
    pub fn new(database: Database, paths: DataPaths) -> Self {
        Self { database, paths }
    }

    /// Create a new archive. The archive name is unique and is never allowed to
    /// overwrite an existing file.
    pub async fn create(&self, options: BackupOptions) -> Result<BackupRecord, BackupError> {
        let created_at = now_ms();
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
                    Ok(Some(updated)) => Ok(updated),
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
        if options.include_uploads {
            collect_files("uploads", &self.paths.uploads_dir(), &mut collected)?;
        }
        if options.include_documents {
            collect_files("documents", &self.paths.documents_dir(), &mut collected)?;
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

    async fn schema_version(&self) -> Result<i64, BackupError> {
        let version: Option<i64> =
            sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations WHERE success = 1")
                .fetch_one(self.database.pool())
                .await?;
        Ok(version.unwrap_or(0))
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
