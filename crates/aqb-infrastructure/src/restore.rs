//! Restart-based backup restore coordinator, startup reconciliation and journal.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use aqb_application::backup::{RestorePrepareResult, RestoreStatus};
use aqb_application::jobs::JobFilter;
use aqb_application::repositories::{BackupRepository, JobRepository};
use aqb_common::now_ms;
use aqb_domain::{BackupStatus, BackupType, JobStatus};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zip::ZipArchive;

use crate::backup::{
    master_key_fingerprint, BackupError, BackupManifest, BackupOptions, BackupService,
    BACKUP_DATABASE_FILE, BACKUP_FORMAT, BACKUP_FORMAT_VERSION, BACKUP_MANIFEST_FILE,
    CONTENT_AREAS,
};
use crate::database::Database;
use crate::paths::DataPaths;
use crate::repositories::{SqliteBackupRepository, SqliteJobRepository};
use crate::runtime_lock::MaintenanceLock;
use crate::StorageError;

const MAX_ARCHIVE_ENTRIES: usize = 10_000;
const MAX_ENTRY_BYTES: u64 = 256 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AuditRow {
    id: String,
    setting_key: String,
    old_value_json: Option<String>,
    new_value_json: String,
    actor: String,
    version: i64,
    created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RestoreJournal {
    phase: String,
    backup_id: String,
    target_filename: String,
    pre_restore_backup_id: Option<String>,
    pre_restore_filename: Option<String>,
    staging_dir: String,
    included_areas: Vec<String>,
    excluded_areas: Vec<String>,
    preserved_audit: Vec<AuditRow>,
    master_key_present: bool,
    master_key_fingerprint: Option<String>,
    warnings: Vec<String>,
    error: Option<String>,
    created_at: i64,
    app_version: String,
    schema_version: i64,
}

fn backup_error_io(error: impl std::fmt::Display) -> BackupError {
    BackupError::Failed(format!("restore operation failed: {error}"))
}

fn safe_archive_component(component: &str) -> bool {
    !component.is_empty()
        && component != "."
        && component != ".."
        && !component.contains('\\')
        && !component.contains(':')
        && !component.chars().any(char::is_control)
}

fn validate_zip_entry_name(name: &str) -> Result<(), BackupError> {
    if name.is_empty() || name.starts_with('/') || name.contains('\\') {
        return Err(BackupError::Failed("非法归档条目路径".to_owned()));
    }
    if name.split('/').any(|part| !safe_archive_component(part)) {
        return Err(BackupError::Failed("非法归档条目路径".to_owned()));
    }
    Ok(())
}

fn resolve_manifest_areas(manifest: &BackupManifest) -> Result<Vec<String>, BackupError> {
    let areas = match &manifest.included_areas {
        Some(areas) => {
            let mut resolved = Vec::new();
            let mut seen = HashSet::new();
            for area in areas {
                if !CONTENT_AREAS.contains(&area.as_str()) {
                    return Err(BackupError::Failed("备份包含未知或受保护区域".to_owned()));
                }
                if seen.insert(area.as_str()) {
                    resolved.push(area.clone());
                }
            }
            resolved
        }
        None => {
            let mut resolved = Vec::new();
            if manifest.includes_uploads {
                resolved.push("uploads".to_owned());
            }
            if manifest.includes_documents {
                resolved.push("documents".to_owned());
            }
            resolved
        }
    };
    Ok(areas)
}

fn hash_reader(reader: &mut impl Read, limit: u64) -> Result<(u64, String), BackupError> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 64 * 1024];
    let mut total = 0_u64;
    loop {
        let read = reader.read(&mut buffer).map_err(backup_error_io)?;
        if read == 0 {
            break;
        }
        total = total.saturating_add(read as u64);
        if total > limit {
            return Err(BackupError::Failed("备份解压大小超过上限".to_owned()));
        }
        hasher.update(&buffer[..read]);
    }
    Ok((total, hex::encode(hasher.finalize())))
}

fn hash_file(path: &Path) -> Result<(u64, String), BackupError> {
    let mut file = File::open(path).map_err(backup_error_io)?;
    hash_reader(&mut file, MAX_ENTRY_BYTES)
}

fn read_manifest_from_archive(archive_path: &Path) -> Result<BackupManifest, BackupError> {
    let file = File::open(archive_path).map_err(backup_error_io)?;
    let mut archive = ZipArchive::new(file)?;
    let mut entry = archive
        .by_name(BACKUP_MANIFEST_FILE)
        .map_err(|_| BackupError::Failed("备份缺少 manifest.json".to_owned()))?;
    let mut raw = String::new();
    entry.read_to_string(&mut raw).map_err(backup_error_io)?;
    let manifest: BackupManifest =
        serde_json::from_str(&raw).map_err(|_| BackupError::Failed("备份清单无效".to_owned()))?;
    if manifest.format != BACKUP_FORMAT {
        return Err(BackupError::Failed("备份格式不受支持".to_owned()));
    }
    if manifest.format_version != BACKUP_FORMAT_VERSION {
        return Err(BackupError::Failed("备份格式版本不受支持".to_owned()));
    }
    Ok(manifest)
}

fn validate_archive(
    archive_path: &Path,
    current_schema_version: i64,
) -> Result<(BackupManifest, Vec<String>), BackupError> {
    let manifest = read_manifest_from_archive(archive_path)?;
    if manifest.schema_version > current_schema_version {
        return Err(BackupError::Failed(
            "备份数据库版本高于当前应用版本".to_owned(),
        ));
    }
    if manifest.database_size_bytes > MAX_ENTRY_BYTES {
        return Err(BackupError::Failed("备份解压大小超过上限".to_owned()));
    }
    let included_areas = resolve_manifest_areas(&manifest)?;
    let mut expected_files: HashMap<(String, String), (u64, String)> = HashMap::new();
    for entry in &manifest.files {
        if !included_areas.contains(&entry.area) {
            return Err(BackupError::Failed(
                "备份清单包含未声明区域的文件".to_owned(),
            ));
        }
        if entry.size_bytes > MAX_ENTRY_BYTES {
            return Err(BackupError::Failed("备份解压大小超过上限".to_owned()));
        }
        validate_zip_entry_name(&format!("{}/{}", entry.area, entry.relative_path))?;
        expected_files.insert(
            (entry.area.clone(), entry.relative_path.clone()),
            (entry.size_bytes, entry.sha256.clone()),
        );
    }
    let file = File::open(archive_path).map_err(backup_error_io)?;
    let mut archive = ZipArchive::new(file)?;
    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err(BackupError::Failed("备份条目数量超过上限".to_owned()));
    }
    let mut seen_files: HashSet<(String, String)> = HashSet::new();
    let mut database_seen = false;
    let mut total_bytes = 0_u64;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let name = entry
            .name()
            .map_err(|_| BackupError::Failed("备份条目名称无效".to_owned()))?
            .to_string();
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(BackupError::Failed("备份拒绝符号链接".to_owned()));
        }
        if name == BACKUP_MANIFEST_FILE {
            continue;
        }
        if name == BACKUP_DATABASE_FILE {
            if database_seen {
                return Err(BackupError::Failed("备份包含重复数据库".to_owned()));
            }
            database_seen = true;
            let (size, sha) = hash_reader(&mut entry, MAX_ENTRY_BYTES)?;
            total_bytes = total_bytes.saturating_add(size);
            if size != manifest.database_size_bytes || sha != manifest.database_sha256 {
                return Err(BackupError::Failed("备份数据库校验失败".to_owned()));
            }
            continue;
        }
        validate_zip_entry_name(&name)?;
        let mut parts = name.splitn(2, '/');
        let area = parts.next().unwrap_or_default().to_owned();
        let relative = parts.next().unwrap_or_default().to_owned();
        if entry.is_dir() {
            if relative.is_empty() && included_areas.contains(&area) {
                continue;
            }
            return Err(BackupError::Failed("备份包含非法目录条目".to_owned()));
        }
        if !included_areas.contains(&area) {
            return Err(BackupError::Failed("备份包含未声明或受保护区域".to_owned()));
        }
        if relative.is_empty() {
            return Err(BackupError::Failed("备份条目路径无效".to_owned()));
        }
        let key = (area, relative);
        let Some((expected_size, expected_sha)) = expected_files.get(&key) else {
            return Err(BackupError::Failed("备份包含未在清单列出的文件".to_owned()));
        };
        if !seen_files.insert(key) {
            return Err(BackupError::Failed("备份包含重复文件".to_owned()));
        }
        let (size, sha) = hash_reader(&mut entry, MAX_ENTRY_BYTES)?;
        total_bytes = total_bytes.saturating_add(size);
        if total_bytes > MAX_TOTAL_BYTES {
            return Err(BackupError::Failed("备份解压大小超过上限".to_owned()));
        }
        if size != *expected_size || sha != *expected_sha {
            return Err(BackupError::Failed("备份文件校验失败".to_owned()));
        }
    }
    if !database_seen {
        return Err(BackupError::Failed("备份缺少数据库快照".to_owned()));
    }
    if seen_files.len() != expected_files.len() {
        return Err(BackupError::Failed("备份缺少清单中的文件".to_owned()));
    }
    Ok((manifest, included_areas))
}

fn extract_archive(
    archive_path: &Path,
    staging_dir: &Path,
    manifest: &BackupManifest,
    included_areas: &[String],
) -> Result<(), BackupError> {
    if staging_dir.exists() {
        fs::remove_dir_all(staging_dir).map_err(backup_error_io)?;
    }
    fs::create_dir_all(staging_dir).map_err(backup_error_io)?;
    for area in included_areas {
        fs::create_dir_all(staging_dir.join(area)).map_err(backup_error_io)?;
    }
    let file = File::open(archive_path).map_err(backup_error_io)?;
    let mut archive = ZipArchive::new(file)?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let name = entry
            .name()
            .map_err(|_| BackupError::Failed("备份条目名称无效".to_owned()))?
            .to_string();
        if name == BACKUP_MANIFEST_FILE || entry.is_dir() {
            continue;
        }
        let destination = if name == BACKUP_DATABASE_FILE {
            staging_dir.join(BACKUP_DATABASE_FILE)
        } else {
            validate_zip_entry_name(&name)?;
            let mut parts = name.splitn(2, '/');
            let area = parts.next().unwrap_or_default();
            let relative = parts.next().unwrap_or_default();
            if !included_areas.iter().any(|item| item == area) || relative.is_empty() {
                return Err(BackupError::Failed("备份条目区域无效".to_owned()));
            }
            let mut target = staging_dir.join(area);
            for component in relative.split('/') {
                if !safe_archive_component(component) {
                    return Err(BackupError::Failed("备份条目路径无效".to_owned()));
                }
                target.push(component);
            }
            target
        };
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(backup_error_io)?;
        }
        let mut output = File::create(&destination).map_err(backup_error_io)?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0_u8; 64 * 1024];
        let mut total = 0_u64;
        loop {
            let read = entry.read(&mut buffer).map_err(backup_error_io)?;
            if read == 0 {
                break;
            }
            total = total.saturating_add(read as u64);
            if total > MAX_ENTRY_BYTES {
                return Err(BackupError::Failed("备份解压大小超过上限".to_owned()));
            }
            hasher.update(&buffer[..read]);
            output.write_all(&buffer[..read]).map_err(backup_error_io)?;
        }
        output.sync_all().map_err(backup_error_io)?;
        if name == BACKUP_DATABASE_FILE {
            let sha = hex::encode(hasher.finalize());
            if total != manifest.database_size_bytes || sha != manifest.database_sha256 {
                return Err(BackupError::Failed("备份数据库校验失败".to_owned()));
            }
        }
    }
    if !staging_dir.join(BACKUP_DATABASE_FILE).is_file() {
        return Err(BackupError::Failed("备份缺少数据库快照".to_owned()));
    }
    Ok(())
}

async fn current_schema_version(database: &Database) -> Result<i64, BackupError> {
    let version: Option<i64> =
        sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations WHERE success = 1")
            .fetch_one(database.pool())
            .await?;
    Ok(version.unwrap_or(0))
}

async fn prepare_staging_database(
    staging_db: &Path,
    current_version: i64,
) -> Result<bool, BackupError> {
    let database = Database::connect(staging_db)
        .await
        .map_err(|error| BackupError::Failed(format!("无法打开备份数据库: {error}")))?;
    let has_migrations: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = '_sqlx_migrations'",
    )
    .fetch_one(database.pool())
    .await?;
    if has_migrations == 0 {
        return Err(BackupError::Failed("备份数据库缺少迁移元数据".to_owned()));
    }
    let existing: Option<i64> =
        sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations WHERE success = 1")
            .fetch_one(database.pool())
            .await?;
    if existing.unwrap_or(0) > current_version {
        return Err(BackupError::Failed(
            "备份数据库版本高于当前应用版本".to_owned(),
        ));
    }
    database
        .migrate()
        .await
        .map_err(|error| BackupError::Failed(format!("备份数据库迁移失败: {error}")))?;
    let integrity: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(database.pool())
        .await?;
    if integrity != "ok" {
        return Err(BackupError::Failed("备份数据库完整性检查失败".to_owned()));
    }
    let fk = sqlx::query("PRAGMA foreign_key_check")
        .fetch_all(database.pool())
        .await?;
    if !fk.is_empty() {
        return Err(BackupError::Failed("备份数据库外键检查失败".to_owned()));
    }
    let ai_keys: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM ai_providers WHERE api_key_ciphertext IS NOT NULL",
    )
    .fetch_one(database.pool())
    .await?;
    let _ = sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
        .execute(database.pool())
        .await;
    database.pool().close().await;
    Ok(ai_keys > 0)
}

fn area_path(paths: &DataPaths, area: &str) -> Option<PathBuf> {
    match area {
        "uploads" => Some(paths.uploads_dir()),
        "documents" => Some(paths.documents_dir()),
        "pages" => Some(paths.pages_dir()),
        "answers" => Some(paths.answers_dir()),
        "config" => Some(paths.config_dir()),
        _ => None,
    }
}

fn copy_dir_recursive(source: &Path, destination: &Path) -> io::Result<()> {
    fs::create_dir_all(destination)?;
    let entries = match fs::read_dir(source) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let path = entry.path();
        let target = destination.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&path, &target)?;
        } else if file_type.is_file() {
            fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

fn replace_areas(
    paths: &DataPaths,
    staging_dir: &Path,
    areas: &[String],
) -> Result<(), BackupError> {
    for area in areas {
        let Some(destination) = area_path(paths, area) else {
            return Err(BackupError::Failed("备份区域无效".to_owned()));
        };
        if destination.exists() {
            fs::remove_dir_all(&destination).map_err(backup_error_io)?;
        }
        copy_dir_recursive(&staging_dir.join(area), &destination).map_err(backup_error_io)?;
    }
    Ok(())
}

fn replace_database(paths: &DataPaths, staging_dir: &Path) -> Result<(), BackupError> {
    let staging_db = staging_dir.join(BACKUP_DATABASE_FILE);
    let database_path = paths.database_path();
    if let Some(parent) = database_path.parent() {
        fs::create_dir_all(parent).map_err(backup_error_io)?;
    }
    for suffix in ["", "-wal", "-shm"] {
        let target = PathBuf::from(format!("{}{}", database_path.display(), suffix));
        if target.exists() {
            fs::remove_file(&target).map_err(backup_error_io)?;
        }
    }
    fs::copy(&staging_db, &database_path).map_err(backup_error_io)?;
    fs::File::open(&database_path)
        .and_then(|file| file.sync_all())
        .map_err(backup_error_io)?;
    Ok(())
}

async fn read_audit_rows(database: &Database) -> Result<Vec<AuditRow>, BackupError> {
    let rows = sqlx::query_as::<_, (String, String, Option<String>, String, String, i64, i64)>(
        "SELECT id, setting_key, old_value_json, new_value_json, actor, version, created_at \
         FROM settings_audit ORDER BY created_at ASC, id ASC",
    )
    .fetch_all(database.pool())
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| AuditRow {
            id: row.0,
            setting_key: row.1,
            old_value_json: row.2,
            new_value_json: row.3,
            actor: row.4,
            version: row.5,
            created_at: row.6,
        })
        .collect())
}

async fn merge_audit_rows(
    database: &Database,
    rows: &[AuditRow],
    backup_id: &str,
    pre_restore_backup_id: Option<&str>,
    now: i64,
) -> Result<(), BackupError> {
    for row in rows {
        sqlx::query(
            "INSERT OR IGNORE INTO settings_audit \
             (id, setting_key, old_value_json, new_value_json, actor, version, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&row.id)
        .bind(&row.setting_key)
        .bind(&row.old_value_json)
        .bind(&row.new_value_json)
        .bind(&row.actor)
        .bind(row.version)
        .bind(row.created_at)
        .execute(database.pool())
        .await?;
    }
    let restore_payload = serde_json::json!({
        "backup_id": backup_id,
        "pre_restore_backup_id": pre_restore_backup_id,
    })
    .to_string();
    sqlx::query(
        "INSERT OR IGNORE INTO settings_audit \
         (id, setting_key, old_value_json, new_value_json, actor, version, created_at) \
         VALUES (?, 'system.restore', NULL, ?, 'restore', 1, ?)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(restore_payload)
    .bind(now)
    .execute(database.pool())
    .await?;
    Ok(())
}

async fn ensure_record_from_manifest(
    database: &Database,
    manifest: &BackupManifest,
    filename: &str,
    archive_path: &Path,
    fallback_id: Option<&str>,
    now: i64,
) -> Result<String, BackupError> {
    let size_bytes = fs::metadata(archive_path)
        .map(|meta| meta.len())
        .unwrap_or(0);
    let (_, sha256) = hash_file(archive_path).unwrap_or((0, String::new()));
    let backup_id = manifest
        .backup_id
        .clone()
        .filter(|id| !id.trim().is_empty())
        .or_else(|| fallback_id.map(str::to_owned))
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let existing: Option<(String, Option<i64>)> = sqlx::query_as(
        "SELECT id, deleted_at FROM backup_records WHERE id = ? OR filename = ? \
         ORDER BY CASE WHEN id = ? THEN 0 ELSE 1 END LIMIT 1",
    )
    .bind(&backup_id)
    .bind(filename)
    .bind(&backup_id)
    .fetch_optional(database.pool())
    .await?;
    let id = match existing {
        Some((id, deleted_at)) => {
            if deleted_at.is_none() {
                sqlx::query(
                    "UPDATE backup_records SET status = 'succeeded', size_bytes = ?, sha256 = ?, \
                     completed_at = COALESCE(completed_at, ?), error_message = NULL \
                     WHERE id = ? AND deleted_at IS NULL",
                )
                .bind(size_bytes as i64)
                .bind(&sha256)
                .bind(now)
                .bind(&id)
                .execute(database.pool())
                .await?;
            }
            id
        }
        None => {
            let backup_type = manifest
                .backup_type
                .as_deref()
                .and_then(BackupType::parse)
                .unwrap_or(BackupType::Manual);
            sqlx::query(
                "INSERT INTO backup_records \
                 (id, filename, relative_path, format_version, size_bytes, sha256, status, \
                  backup_type, includes_uploads, includes_documents, created_at, completed_at, \
                  restore_count) \
                 VALUES (?, ?, ?, ?, ?, ?, 'succeeded', ?, ?, ?, ?, ?, 0)",
            )
            .bind(&backup_id)
            .bind(filename)
            .bind(format!("data/backups/{filename}"))
            .bind(manifest.format_version)
            .bind(size_bytes as i64)
            .bind(&sha256)
            .bind(backup_type.as_str())
            .bind(i64::from(manifest.includes_uploads))
            .bind(i64::from(manifest.includes_documents))
            .bind(manifest.created_at)
            .bind(now)
            .execute(database.pool())
            .await?;
            backup_id
        }
    };
    Ok(id)
}

async fn apply_restore(paths: &DataPaths, journal: &RestoreJournal) -> Result<(), BackupError> {
    let staging_dir = paths.root().join(&journal.staging_dir);
    if !staging_dir.join(BACKUP_DATABASE_FILE).is_file() {
        return Err(BackupError::Failed("恢复暂存数据库缺失".to_owned()));
    }
    replace_areas(paths, &staging_dir, &journal.included_areas)?;
    replace_database(paths, &staging_dir)?;
    let database = Database::connect(&paths.database_path())
        .await
        .map_err(|error| BackupError::Failed(format!("恢复后数据库无法打开: {error}")))?;
    let now = now_ms();
    merge_audit_rows(
        &database,
        &journal.preserved_audit,
        &journal.backup_id,
        journal.pre_restore_backup_id.as_deref(),
        now,
    )
    .await?;
    let target_archive = paths.backups_dir().join(&journal.target_filename);
    if target_archive.is_file() {
        let manifest = read_manifest_from_archive(&target_archive)?;
        let id = ensure_record_from_manifest(
            &database,
            &manifest,
            &journal.target_filename,
            &target_archive,
            Some(&journal.backup_id),
            now,
        )
        .await?;
        sqlx::query(
            "UPDATE backup_records SET restore_count = restore_count + 1, last_restored_at = ? \
             WHERE id = ?",
        )
        .bind(now)
        .bind(&id)
        .execute(database.pool())
        .await?;
    }
    if let Some(filename) = &journal.pre_restore_filename {
        let archive = paths.backups_dir().join(filename);
        if archive.is_file() {
            let manifest = read_manifest_from_archive(&archive)?;
            ensure_record_from_manifest(
                &database,
                &manifest,
                filename,
                &archive,
                journal.pre_restore_backup_id.as_deref(),
                now,
            )
            .await?;
        }
    }
    database.pool().close().await;
    Ok(())
}

async fn rollback_from_pre_restore(
    paths: &DataPaths,
    journal: &RestoreJournal,
) -> Result<(), BackupError> {
    let filename = journal
        .pre_restore_filename
        .as_deref()
        .ok_or_else(|| BackupError::Failed("缺少回滚备份".to_owned()))?;
    let archive_path = paths.backups_dir().join(filename);
    if !archive_path.is_file() {
        return Err(BackupError::Failed("回滚备份文件不存在".to_owned()));
    }
    let (manifest, included_areas) = validate_archive(&archive_path, i64::MAX)?;
    let staging = paths
        .restore_staging_dir()
        .join(format!("rollback-{}", Uuid::new_v4()));
    extract_archive(&archive_path, &staging, &manifest, &included_areas)?;
    let _ = prepare_staging_database(&staging.join(BACKUP_DATABASE_FILE), i64::MAX).await?;
    replace_areas(paths, &staging, &included_areas)?;
    replace_database(paths, &staging)?;
    let _ = fs::remove_dir_all(&staging);
    Ok(())
}

fn journal_path(paths: &DataPaths) -> PathBuf {
    paths.restore_journal_path()
}

fn read_journal(paths: &DataPaths) -> Result<Option<RestoreJournal>, BackupError> {
    let path = journal_path(paths);
    if !path.is_file() {
        return Ok(None);
    }
    let raw = fs::read_to_string(&path).map_err(backup_error_io)?;
    let journal: RestoreJournal =
        serde_json::from_str(&raw).map_err(|_| BackupError::Failed("恢复日志无效".to_owned()))?;
    Ok(Some(journal))
}

fn write_journal(paths: &DataPaths, journal: &RestoreJournal) -> Result<(), BackupError> {
    let path = journal_path(paths);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(backup_error_io)?;
    }
    let raw = serde_json::to_vec_pretty(journal)?;
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, raw).map_err(backup_error_io)?;
    fs::rename(&temporary, &path).map_err(backup_error_io)?;
    Ok(())
}

fn cleanup_restore_files(paths: &DataPaths, journal: Option<&RestoreJournal>) {
    let _ = fs::remove_file(journal_path(paths));
    if let Some(journal) = journal {
        let staging = paths.root().join(&journal.staging_dir);
        if staging.starts_with(paths.restore_staging_dir()) {
            let _ = fs::remove_dir_all(staging);
        }
    }
    let _ = fs::remove_dir(paths.restore_staging_dir());
}

fn append_history(
    paths: &DataPaths,
    phase: &str,
    backup_id: Option<&str>,
    pre_restore_backup_id: Option<&str>,
    warnings: &[String],
    error: Option<&str>,
    restart_required: bool,
) -> Result<(), BackupError> {
    let logs = paths.logs_dir();
    fs::create_dir_all(&logs).map_err(backup_error_io)?;
    let line = serde_json::json!({
        "time": now_ms(),
        "phase": phase,
        "backup_id": backup_id,
        "pre_restore_backup_id": pre_restore_backup_id,
        "restart_required": restart_required,
        "warnings": warnings,
        "error": error,
        "app_version": env!("CARGO_PKG_VERSION"),
    });
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(paths.restore_history_path())
        .map_err(backup_error_io)?;
    writeln!(file, "{}", serde_json::to_string(&line)?).map_err(backup_error_io)?;
    Ok(())
}

fn append_security_event(paths: &DataPaths, event: &str, detail: &str) {
    let logs = paths.logs_dir();
    if fs::create_dir_all(&logs).is_err() {
        return;
    }
    let line = serde_json::json!({
        "time": now_ms(),
        "event": event,
        "detail": detail,
    });
    if let Ok(mut file) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(paths.security_log_path())
    {
        let _ = writeln!(file, "{line}");
    }
}

pub async fn read_restore_status(paths: &DataPaths) -> Result<RestoreStatus, BackupError> {
    if let Some(journal) = read_journal(paths)? {
        return Ok(RestoreStatus {
            phase: journal.phase.clone(),
            backup_id: Some(journal.backup_id.clone()),
            pre_restore_backup_id: journal.pre_restore_backup_id.clone(),
            restart_required: matches!(journal.phase.as_str(), "ready" | "swapping" | "failed"),
            warnings: journal.warnings.clone(),
            error: journal.error.clone(),
        });
    }
    let history = paths.restore_history_path();
    if !history.is_file() {
        return Ok(RestoreStatus {
            phase: "none".to_owned(),
            ..RestoreStatus::default()
        });
    }
    let raw = fs::read_to_string(&history).map_err(backup_error_io)?;
    let Some(last) = raw.lines().rev().find(|line| !line.trim().is_empty()) else {
        return Ok(RestoreStatus {
            phase: "none".to_owned(),
            ..RestoreStatus::default()
        });
    };
    let value: serde_json::Value =
        serde_json::from_str(last).map_err(|_| BackupError::Failed("恢复历史无效".to_owned()))?;
    Ok(RestoreStatus {
        phase: value
            .get("phase")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("none")
            .to_owned(),
        backup_id: value
            .get("backup_id")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        pre_restore_backup_id: value
            .get("pre_restore_backup_id")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        restart_required: false,
        warnings: value
            .get("warnings")
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        error: value
            .get("error")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
    })
}

async fn cancel_running_jobs(database: &Database) -> Result<(), BackupError> {
    let repository = SqliteJobRepository::new(database.clone());
    let page = repository
        .list(&JobFilter {
            status: Some(JobStatus::Running),
            page: 1,
            page_size: 200,
            ..JobFilter::default()
        })
        .await?;
    let now = now_ms();
    for job in page.items {
        if !job.cancel_requested {
            let _ = repository.cancel(&job.id, now).await?;
        }
    }
    Ok(())
}

pub async fn prepare_restore(
    service: &BackupService,
    backup_id: &str,
) -> Result<RestorePrepareResult, BackupError> {
    let paths = service.paths().clone();
    if read_journal(&paths)?.is_some() {
        return Err(BackupError::Conflict("已有待完成的恢复".to_owned()));
    }
    let repository = SqliteBackupRepository::new(service.database().clone());
    let record = repository
        .get(backup_id)
        .await?
        .filter(|record| record.deleted_at.is_none())
        .ok_or_else(|| BackupError::NotFound("备份不存在".to_owned()))?;
    if record.status != BackupStatus::Succeeded {
        return Err(BackupError::Conflict("备份尚未完成，不能恢复".to_owned()));
    }
    let archive_path = paths.backups_dir().join(&record.filename);
    if !archive_path.is_file() {
        return Err(BackupError::NotFound("备份文件不存在".to_owned()));
    }
    let current_version = current_schema_version(service.database()).await?;
    let (manifest, included_areas) = validate_archive(&archive_path, current_version)?;
    let _maintenance = MaintenanceLock::acquire(&paths).map_err(|error| match error {
        StorageError::MaintenanceLocked => BackupError::Conflict("另一个恢复正在进行".to_owned()),
        _ => BackupError::Failed("无法获取维护锁".to_owned()),
    })?;
    if service.is_maintenance() {
        return Err(BackupError::Conflict("维护模式中".to_owned()));
    }
    service.set_maintenance(true);
    let result = async {
        cancel_running_jobs(service.database()).await?;
        let _gate = match service.gate() {
            Some(gate) => Some(
                tokio::time::timeout(
                    service.restore_quiet_timeout(),
                    gate.clone().acquire_exclusive(),
                )
                .await
                .map_err(|_| {
                    BackupError::Conflict("等待写操作与任务结束超时，请稍后重试恢复".to_owned())
                })?,
            ),
            None => None,
        };
        if read_journal(&paths)?.is_some() {
            return Err(BackupError::Conflict("已有待完成的恢复".to_owned()));
        }
        let pre_restore = service
            .create_inner(BackupOptions {
                backup_type: BackupType::PreRestore,
                ..BackupOptions::default()
            })
            .await?;
        let preserved_audit = read_audit_rows(service.database()).await?;
        let staging_rel = format!("data/.restore-staging/{}", Uuid::new_v4());
        let staging_dir = paths.root().join(&staging_rel);
        let staging_result = async {
            extract_archive(&archive_path, &staging_dir, &manifest, &included_areas)?;
            prepare_staging_database(&staging_dir.join(BACKUP_DATABASE_FILE), current_version).await
        }
        .await;
        let has_ai_keys = match staging_result {
            Ok(value) => value,
            Err(error) => {
                let _ = fs::remove_dir_all(&staging_dir);
                return Err(error);
            }
        };
        let warnings = if has_ai_keys {
            let backup_fingerprint = manifest.master_key_fingerprint.as_deref();
            let current_fingerprint = master_key_fingerprint(&paths);
            if backup_fingerprint.is_some() && backup_fingerprint == current_fingerprint.as_deref()
            {
                Vec::new()
            } else {
                vec!["ai_keys_require_reentry".to_owned()]
            }
        } else {
            Vec::new()
        };
        let journal = RestoreJournal {
            phase: "ready".to_owned(),
            backup_id: record.id.clone(),
            target_filename: record.filename.clone(),
            pre_restore_backup_id: Some(pre_restore.id.clone()),
            pre_restore_filename: Some(pre_restore.filename.clone()),
            staging_dir: staging_rel,
            included_areas,
            excluded_areas: manifest.excluded_areas.clone().unwrap_or_default(),
            preserved_audit,
            master_key_present: paths.master_key_path().is_file(),
            master_key_fingerprint: master_key_fingerprint(&paths),
            warnings: warnings.clone(),
            error: None,
            created_at: now_ms(),
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            schema_version: current_version,
        };
        write_journal(&paths, &journal)?;
        Ok(RestorePrepareResult {
            backup_id: record.id,
            pre_restore_backup_id: Some(pre_restore.id),
            restart_required: true,
            warnings,
        })
    }
    .await;
    if result.is_err() {
        service.set_maintenance(false);
    }
    result
}

pub async fn complete_pending_restore(
    paths: &DataPaths,
) -> Result<Option<RestoreStatus>, BackupError> {
    let Some(journal) = read_journal(paths)? else {
        return Ok(None);
    };
    match journal.phase.as_str() {
        "failed" => match rollback_from_pre_restore(paths, &journal).await {
            Ok(()) => {
                let _ = append_history(
                    paths,
                    "rolled_back",
                    Some(&journal.backup_id),
                    journal.pre_restore_backup_id.as_deref(),
                    &journal.warnings,
                    journal.error.as_deref(),
                    false,
                );
                cleanup_restore_files(paths, Some(&journal));
                Ok(Some(RestoreStatus {
                    phase: "rolled_back".to_owned(),
                    backup_id: Some(journal.backup_id),
                    pre_restore_backup_id: journal.pre_restore_backup_id,
                    restart_required: false,
                    warnings: journal.warnings,
                    error: journal.error,
                }))
            }
            Err(error) => {
                let message = format!(
                    "恢复失败且回滚失败，需要人工恢复（pre_restore 备份 {}）",
                    journal.pre_restore_backup_id.as_deref().unwrap_or("未知")
                );
                let mut failed = journal.clone();
                failed.phase = "failed".to_owned();
                failed.error = Some(format!(
                    "{}: {}",
                    journal.error.clone().unwrap_or_default(),
                    error
                ));
                let _ = write_journal(paths, &failed);
                let _ = append_history(
                    paths,
                    "failed",
                    Some(&failed.backup_id),
                    failed.pre_restore_backup_id.as_deref(),
                    &failed.warnings,
                    failed.error.as_deref(),
                    true,
                );
                Err(BackupError::Failed(message))
            }
        },
        "ready" | "swapping" => {
            let mut swapping = journal.clone();
            swapping.phase = "swapping".to_owned();
            write_journal(paths, &swapping)?;
            match apply_restore(paths, &swapping).await {
                Ok(()) => {
                    let _ = append_history(
                        paths,
                        "completed",
                        Some(&swapping.backup_id),
                        swapping.pre_restore_backup_id.as_deref(),
                        &swapping.warnings,
                        None,
                        false,
                    );
                    cleanup_restore_files(paths, Some(&swapping));
                    Ok(Some(RestoreStatus {
                        phase: "completed".to_owned(),
                        backup_id: Some(swapping.backup_id),
                        pre_restore_backup_id: swapping.pre_restore_backup_id,
                        restart_required: false,
                        warnings: swapping.warnings,
                        error: None,
                    }))
                }
                Err(error) => match rollback_from_pre_restore(paths, &swapping).await {
                    Ok(()) => {
                        let _ = append_history(
                            paths,
                            "rolled_back",
                            Some(&swapping.backup_id),
                            swapping.pre_restore_backup_id.as_deref(),
                            &swapping.warnings,
                            Some(&error.to_string()),
                            false,
                        );
                        cleanup_restore_files(paths, Some(&swapping));
                        Ok(Some(RestoreStatus {
                            phase: "rolled_back".to_owned(),
                            backup_id: Some(swapping.backup_id),
                            pre_restore_backup_id: swapping.pre_restore_backup_id,
                            restart_required: false,
                            warnings: swapping.warnings,
                            error: Some(error.to_string()),
                        }))
                    }
                    Err(rollback_error) => {
                        let mut failed = swapping.clone();
                        failed.phase = "failed".to_owned();
                        failed.error = Some(format!("{error}; rollback: {rollback_error}"));
                        write_journal(paths, &failed)?;
                        let _ = append_history(
                            paths,
                            "failed",
                            Some(&failed.backup_id),
                            failed.pre_restore_backup_id.as_deref(),
                            &failed.warnings,
                            failed.error.as_deref(),
                            true,
                        );
                        Err(BackupError::Failed(format!(
                            "恢复失败且回滚失败，需要人工恢复（pre_restore 备份 {}）",
                            failed.pre_restore_backup_id.as_deref().unwrap_or("未知")
                        )))
                    }
                },
            }
        }
        other => {
            let _ = append_history(
                paths,
                other,
                Some(&journal.backup_id),
                journal.pre_restore_backup_id.as_deref(),
                &journal.warnings,
                journal.error.as_deref(),
                false,
            );
            cleanup_restore_files(paths, Some(&journal));
            Ok(Some(RestoreStatus {
                phase: other.to_owned(),
                backup_id: Some(journal.backup_id),
                pre_restore_backup_id: journal.pre_restore_backup_id,
                restart_required: false,
                warnings: journal.warnings,
                error: journal.error,
            }))
        }
    }
}

fn walk_files(directory: &Path, base: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            walk_files(&path, base, out)?;
        } else if file_type.is_file() {
            if entry
                .file_name()
                .to_string_lossy()
                .starts_with(".aqb-file-")
            {
                continue;
            }
            if let Ok(relative) = path.strip_prefix(base) {
                out.push(relative.to_path_buf());
            }
        }
    }
    Ok(())
}

pub async fn reconcile_startup(database: &Database, paths: &DataPaths) -> Result<(), BackupError> {
    let now = now_ms();
    sqlx::query(
        "UPDATE backup_records SET status = 'failed', error_message = 'startup_interrupted', \
         completed_at = COALESCE(completed_at, ?) WHERE status IN ('pending', 'running')",
    )
    .bind(now)
    .execute(database.pool())
    .await
    .ok();
    if let Ok(entries) = fs::read_dir(paths.backups_dir()) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(".aqb-backup-") || name.starts_with(".aqb-file-") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    let mut archives = Vec::new();
    if let Ok(entries) = fs::read_dir(paths.backups_dir()) {
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_name().to_string_lossy().ends_with(".zip") && path.is_file() {
                archives.push(path);
            }
        }
    }
    archives.sort();
    for archive_path in archives {
        let filename = archive_path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        let manifest = match read_manifest_from_archive(&archive_path) {
            Ok(manifest) => manifest,
            Err(_) => {
                append_security_event(paths, "orphan_backup_invalid", &filename);
                continue;
            }
        };
        ensure_record_from_manifest(database, &manifest, &filename, &archive_path, None, now)
            .await?;
    }

    // export_files reconciliation
    let export_rows: Vec<(String, String)> =
        sqlx::query_as("SELECT id, relative_path FROM export_files WHERE deleted_at IS NULL")
            .fetch_all(database.pool())
            .await
            .unwrap_or_default();
    let mut known_exports: HashSet<String> = HashSet::new();
    for (id, relative_path) in &export_rows {
        known_exports.insert(relative_path.clone());
        let path = paths.root().join(relative_path);
        if !path.is_file() {
            let _ = sqlx::query("UPDATE export_files SET deleted_at = ? WHERE id = ?")
                .bind(now)
                .bind(id)
                .execute(database.pool())
                .await;
        }
    }
    let mut export_files = Vec::new();
    let _ = walk_files(&paths.exports_dir(), paths.root(), &mut export_files);
    for relative in export_files {
        let relative_text = relative.to_string_lossy().replace('\\', "/");
        if !known_exports.contains(&relative_text) {
            let full = paths.root().join(&relative);
            append_security_event(paths, "orphan_export_removed", &relative_text);
            let _ = fs::remove_file(full);
        }
    }

    // question_import jobs whose input file is missing
    let import_jobs: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, payload_json FROM jobs WHERE kind = 'question_import' \
         AND status IN ('pending', 'running')",
    )
    .fetch_all(database.pool())
    .await
    .unwrap_or_default();
    let mut known_imports: HashSet<String> = HashSet::new();
    for (job_id, payload) in import_jobs {
        let value: serde_json::Value = match serde_json::from_str(&payload) {
            Ok(value) => value,
            Err(_) => continue,
        };
        let Some(relative) = value
            .get("relative_path")
            .and_then(serde_json::Value::as_str)
        else {
            continue;
        };
        let input = paths.root().join(relative);
        if input.is_file() {
            known_imports.insert(relative.replace('\\', "/"));
            continue;
        }
        let _ = sqlx::query(
            "UPDATE jobs SET status = 'failed', error_code = 'import_file_missing', \
             error_message = '导入输入文件缺失', finished_at = ?, updated_at = ? \
             WHERE id = ? AND status IN ('pending', 'running')",
        )
        .bind(now)
        .bind(now)
        .bind(&job_id)
        .execute(database.pool())
        .await;
        let _ = sqlx::query(
            "INSERT INTO job_events (job_id, event_type, payload_json, created_at) \
             VALUES (?, 'failed', ?, ?)",
        )
        .bind(&job_id)
        .bind(
            serde_json::json!({"code":"import_file_missing","message":"导入输入文件缺失"})
                .to_string(),
        )
        .bind(now)
        .execute(database.pool())
        .await;
    }
    // Remove import files that no pending/running job still needs (cancelled
    // jobs and previous terminal runs must not leave input copies behind).
    let mut import_files = Vec::new();
    let _ = walk_files(&paths.imports_dir(), paths.root(), &mut import_files);
    for relative in import_files {
        let relative_text = relative.to_string_lossy().replace('\\', "/");
        if known_imports.contains(&relative_text) {
            continue;
        }
        let full = paths.root().join(&relative);
        append_security_event(paths, "orphan_import_removed", &relative_text);
        let _ = fs::remove_file(full);
    }
    Ok(())
}
