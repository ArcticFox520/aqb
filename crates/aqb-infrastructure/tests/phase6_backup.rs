use std::fs::{self, File};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use aqb_application::ops::OperationGate;
use aqb_application::repositories::{BackupRepository, JobRepository, SettingsRepository};
use aqb_common::now_ms;
use aqb_domain::{BackupStatus, BackupType, JobKind, NewBackupRecord, NewJob};
use aqb_infrastructure::backup::{
    BackupError, BackupManifest, BackupOptions, BackupScheduler, BackupService,
    BACKUP_DATABASE_FILE, BACKUP_FORMAT_VERSION, BACKUP_MANIFEST_FILE,
};
use aqb_infrastructure::bootstrap::bootstrap_runtime;
use aqb_infrastructure::repositories::{
    SqliteBackupRepository, SqliteJobRepository, SqliteSettingsRepository,
};
use aqb_infrastructure::runtime_lock::DataRootLock;
use aqb_infrastructure::{DataPaths, Database, StorageError};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::tempdir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

async fn initialized() -> (tempfile::TempDir, DataPaths, Database) {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("ensure");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    (temp, paths, database)
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn read_archive_entry(path: &std::path::Path, name: &str) -> Vec<u8> {
    let file = File::open(path).expect("open archive");
    let mut archive = ZipArchive::new(file).expect("zip");
    let mut entry = archive.by_name(name).expect("entry");
    let mut bytes = Vec::new();
    entry.read_to_end(&mut bytes).expect("read");
    bytes
}

fn read_manifest(path: &std::path::Path) -> BackupManifest {
    serde_json::from_slice(&read_archive_entry(path, BACKUP_MANIFEST_FILE)).expect("manifest")
}

fn rewrite_archive_manifest(archive: &std::path::Path, mut mutate: impl FnMut(&mut Value)) {
    let file = File::open(archive).expect("open archive");
    let mut zip = ZipArchive::new(file).expect("zip");
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).expect("entry");
        let name = entry.name().expect("name").to_string();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).expect("read");
        entries.push((name, bytes));
    }
    drop(zip);
    let temp = archive.with_extension("rewrite");
    {
        let out = File::create(&temp).expect("create");
        let mut writer = ZipWriter::new(out);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, mut bytes) in entries {
            if name == BACKUP_MANIFEST_FILE {
                let mut manifest: Value = serde_json::from_slice(&bytes).expect("manifest");
                mutate(&mut manifest);
                bytes = serde_json::to_vec_pretty(&manifest).expect("manifest json");
            }
            writer.start_file(name, options).expect("entry");
            writer.write_all(&bytes).expect("write");
        }
        writer.finish().expect("finish");
    }
    fs::rename(&temp, archive).expect("replace archive");
}

fn archive_names(path: &std::path::Path) -> Vec<String> {
    let file = File::open(path).expect("open archive");
    let mut archive = ZipArchive::new(file).expect("zip");
    (0..archive.len())
        .map(|index| {
            archive
                .by_index(index)
                .expect("entry")
                .name()
                .expect("name")
                .to_string()
        })
        .collect()
}

fn write_file(paths: &DataPaths, area: &str, name: &str, body: &[u8]) {
    let directory = match area {
        "uploads" => paths.uploads_dir(),
        "documents" => paths.documents_dir(),
        "pages" => paths.pages_dir(),
        "answers" => paths.answers_dir(),
        "config" => paths.config_dir(),
        "secrets" => paths.secrets_dir(),
        "backups" => paths.backups_dir(),
        "logs" => paths.logs_dir(),
        "exports" => paths.exports_dir(),
        "indexes" => paths.indexes_dir(),
        "imports" => paths.imports_dir(),
        _ => panic!("unknown area"),
    };
    fs::create_dir_all(&directory).expect("area dir");
    fs::write(directory.join(name), body).expect("write file");
}

async fn insert_backup_record(
    database: &Database,
    filename: &str,
    bytes: &[u8],
    backup_type: BackupType,
) -> String {
    let repo = SqliteBackupRepository::new(database.clone());
    let created = repo
        .create(&NewBackupRecord {
            id: None,
            filename: filename.to_owned(),
            relative_path: format!("data/backups/{filename}"),
            format_version: BACKUP_FORMAT_VERSION,
            backup_type,
            includes_uploads: true,
            includes_documents: true,
            job_id: None,
            note: None,
        })
        .await
        .expect("record");
    repo.update_status(
        &created.id,
        BackupStatus::Succeeded,
        Some(bytes.len() as i64),
        Some(&sha256_hex(bytes)),
        None,
        Some(now_ms()),
    )
    .await
    .expect("status")
    .expect("updated");
    created.id
}

fn build_zip(path: &std::path::Path, manifest: &Value, extra: &[(&str, &[u8], Option<u32>)]) {
    let file = File::create(path).expect("create zip");
    let mut writer = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    writer
        .start_file(BACKUP_MANIFEST_FILE, options)
        .expect("manifest");
    writer
        .write_all(&serde_json::to_vec(&manifest).expect("json"))
        .expect("write manifest");
    for (name, bytes, mode) in extra {
        let mut options =
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        if let Some(mode) = mode {
            options = options.unix_permissions(*mode);
        }
        writer.start_file(*name, options).expect("entry");
        writer.write_all(bytes).expect("write");
    }
    writer.finish().expect("finish zip");
}

#[tokio::test]
async fn backup_manifest_marks_areas_and_excludes_protected_directories() {
    let (_temp, paths, database) = initialized().await;
    for area in ["uploads", "documents", "pages", "answers", "config"] {
        write_file(&paths, area, "file.txt", area.as_bytes());
    }
    for area in ["secrets", "logs", "exports", "indexes", "imports"] {
        write_file(&paths, area, "private.txt", area.as_bytes());
    }
    write_file(&paths, "backups", "old.bin", b"old-backup");
    let settings = SqliteSettingsRepository::new(database.clone());
    let service = BackupService::new(database.clone(), paths.clone())
        .with_settings(std::sync::Arc::new(settings));
    let record = service
        .create(BackupOptions::default())
        .await
        .expect("backup");
    let archive = paths.backups_dir().join(&record.filename);
    let manifest = read_manifest(&archive);
    assert_eq!(manifest.backup_id.as_deref(), Some(record.id.as_str()));
    assert_eq!(manifest.backup_type.as_deref(), Some("manual"));
    let included = manifest.included_areas.clone().expect("included areas");
    for area in ["uploads", "documents", "pages", "answers", "config"] {
        assert!(included.contains(&area.to_owned()), "{area}");
    }
    let excluded = manifest.excluded_areas.clone().expect("excluded areas");
    for area in ["secrets", "logs", "exports", "indexes", "imports"] {
        assert!(excluded.contains(&area.to_owned()), "{area}");
    }
    assert!(!excluded.contains(&"pages".to_owned()));
    let names = archive_names(&archive);
    for name in &names {
        for protected in [
            "secrets/", "logs/", "exports/", "indexes/", "imports/", "backups/",
        ] {
            assert!(!name.starts_with(protected), "archive leaked {name}");
        }
    }
    for area in ["uploads", "documents", "pages", "answers", "config"] {
        assert!(
            names.contains(&format!("{area}/file.txt")),
            "missing {area} file"
        );
    }
}

#[tokio::test]
async fn backup_waits_for_active_writers_through_the_operation_gate() {
    let (_temp, paths, database) = initialized().await;
    let gate = OperationGate::new();
    let service = BackupService::new(database, paths).with_gate(gate.clone());
    let shared = gate.clone().acquire_shared().await;
    let task = {
        let service = service.clone();
        tokio::spawn(async move { service.create(BackupOptions::default()).await })
    };
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(!task.is_finished(), "backup must wait for shared writers");
    drop(shared);
    let record = tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("backup finish")
        .expect("join")
        .expect("backup");
    assert_eq!(record.status, BackupStatus::Succeeded);
}

async fn prepare_target(paths: &DataPaths, database: &Database) -> (BackupService, String) {
    let settings = std::sync::Arc::new(SqliteSettingsRepository::new(database.clone()));
    let service = BackupService::new(database.clone(), paths.clone())
        .with_gate(OperationGate::new())
        .with_settings(settings.clone());
    settings
        .upsert_audited(
            "backup.test_marker",
            &json!("before"),
            "test",
            Some("marker"),
            None,
            "test",
            now_ms(),
        )
        .await
        .expect("marker");
    for area in ["uploads", "documents", "pages", "answers", "config"] {
        write_file(paths, area, "keep.txt", format!("before-{area}").as_bytes());
        write_file(paths, area, "extra.txt", b"before-extra");
    }
    write_file(paths, "secrets", "master.key", b"test-master-key-material");
    let record = service
        .create(BackupOptions::default())
        .await
        .expect("target backup");
    (service, record.id)
}

#[tokio::test]
async fn restore_replaces_contained_areas_merges_audit_and_keeps_master_key() {
    let (_temp, paths, database) = initialized().await;
    let (service, target_id) = prepare_target(&paths, &database).await;
    let master_before = fs::read(paths.master_key_path()).expect("master key");

    let settings = SqliteSettingsRepository::new(database.clone());
    settings
        .upsert_audited(
            "backup.test_marker",
            &json!("after"),
            "test",
            Some("marker"),
            None,
            "post-backup",
            now_ms(),
        )
        .await
        .expect("post audit");
    for area in ["uploads", "documents", "pages", "answers", "config"] {
        write_file(&paths, area, "keep.txt", b"after-mutation");
        write_file(&paths, area, "new.txt", b"new-file");
    }

    let prepared = service
        .restore_prepare(&target_id)
        .await
        .expect("restore prepare");
    assert!(prepared.restart_required);
    assert!(prepared.pre_restore_backup_id.is_some());
    assert!(paths.restore_journal_path().is_file());
    let journal: Value =
        serde_json::from_str(&fs::read_to_string(paths.restore_journal_path()).expect("journal"))
            .expect("journal json");
    let staging = paths
        .root()
        .join(journal["staging_dir"].as_str().expect("staging"));
    assert!(staging.join(BACKUP_DATABASE_FILE).is_file());
    let pre_restore_filename = journal["pre_restore_filename"]
        .as_str()
        .expect("pre filename")
        .to_owned();
    database.pool().close().await;

    let status = BackupService::complete_pending_restore(&paths)
        .await
        .expect("complete")
        .expect("status");
    assert_eq!(status.phase, "completed");
    assert!(!status.restart_required);
    assert!(!paths.restore_journal_path().exists());
    assert!(!staging.exists());

    let restored = Database::connect(&paths.database_path())
        .await
        .expect("restored database");
    let marker: String =
        sqlx::query_scalar("SELECT value_json FROM app_settings WHERE key = 'backup.test_marker'")
            .fetch_one(restored.pool())
            .await
            .expect("marker");
    assert_eq!(marker, "\"before\"");
    let post_audit: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM settings_audit WHERE actor = 'post-backup' AND new_value_json = '\"after\"'",
    )
    .fetch_one(restored.pool())
    .await
    .expect("audit merged");
    assert_eq!(post_audit, 1);
    let restore_audit: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM settings_audit WHERE actor = 'restore' AND setting_key = 'system.restore'",
    )
    .fetch_one(restored.pool())
    .await
    .expect("restore audit");
    assert_eq!(restore_audit, 1);
    let record: (i64, Option<i64>) =
        sqlx::query_as("SELECT restore_count, last_restored_at FROM backup_records WHERE id = ?")
            .bind(&target_id)
            .fetch_one(restored.pool())
            .await
            .expect("target record");
    assert!(record.0 >= 1 && record.1.is_some());
    let pre_record: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM backup_records WHERE id = ?")
        .bind(prepared.pre_restore_backup_id.as_deref().expect("pre id"))
        .fetch_one(restored.pool())
        .await
        .expect("pre record");
    assert_eq!(pre_record, 1);
    restored.pool().close().await;
    assert!(paths.backups_dir().join(&pre_restore_filename).is_file());

    for area in ["uploads", "documents", "pages", "answers", "config"] {
        let directory = match area {
            "uploads" => paths.uploads_dir(),
            "documents" => paths.documents_dir(),
            "pages" => paths.pages_dir(),
            "answers" => paths.answers_dir(),
            "config" => paths.config_dir(),
            _ => unreachable!(),
        };
        assert_eq!(
            fs::read(directory.join("keep.txt")).expect("keep"),
            format!("before-{area}").as_bytes()
        );
        assert!(
            !directory.join("new.txt").exists(),
            "{area} extra must be removed"
        );
        assert_eq!(
            fs::read(directory.join("extra.txt")).expect("extra"),
            b"before-extra"
        );
    }
    assert_eq!(
        fs::read(paths.master_key_path()).expect("master"),
        master_before
    );
    let status = service.restore_status().await.expect("status");
    assert_eq!(status.phase, "completed");
}

#[tokio::test]
async fn old_v1_archive_preserves_areas_that_were_not_included() {
    let (_temp, paths, database) = initialized().await;
    for area in ["uploads", "documents", "pages", "answers", "config"] {
        write_file(
            &paths,
            area,
            "value.txt",
            format!("archive-{area}").as_bytes(),
        );
    }
    let settings = std::sync::Arc::new(SqliteSettingsRepository::new(database.clone()));
    let service = BackupService::new(database.clone(), paths.clone()).with_settings(settings);
    let record = service
        .create(BackupOptions {
            include_uploads: true,
            include_documents: true,
            include_pages: false,
            include_answers: false,
            include_config: false,
            ..BackupOptions::default()
        })
        .await
        .expect("old style backup");
    let archive = paths.backups_dir().join(&record.filename);
    // Rewrite the archive manifest to mimic a pre-Phase-6 v1 manifest that has
    // no backup_id/backup_type/included_areas/excluded_areas fields.
    let mut file = File::open(&archive).expect("open");
    let mut zip = ZipArchive::new(&mut file).expect("zip");
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).expect("entry");
        let name = entry.name().expect("name").to_string();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).expect("read");
        entries.push((name, bytes));
    }
    drop(zip);
    drop(file);
    let temp_archive = archive.with_extension("rewrite");
    {
        let out = File::create(&temp_archive).expect("create");
        let mut writer = ZipWriter::new(out);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, mut bytes) in entries {
            if name == BACKUP_MANIFEST_FILE {
                let mut manifest: Value = serde_json::from_slice(&bytes).expect("manifest");
                let object = manifest.as_object_mut().expect("object");
                object.remove("backup_id");
                object.remove("backup_type");
                object.remove("included_areas");
                object.remove("excluded_areas");
                bytes = serde_json::to_vec(&manifest).expect("json");
            }
            writer.start_file(name, options).expect("entry");
            writer.write_all(&bytes).expect("write");
        }
        writer.finish().expect("finish");
    }
    fs::rename(&temp_archive, &archive).expect("replace archive");
    let bytes = fs::read(&archive).expect("read archive");
    let repo = SqliteBackupRepository::new(database.clone());
    repo.update_status(
        &record.id,
        BackupStatus::Succeeded,
        Some(bytes.len() as i64),
        Some(&sha256_hex(&bytes)),
        None,
        Some(now_ms()),
    )
    .await
    .expect("update sha");

    for area in ["uploads", "documents", "pages", "answers", "config"] {
        write_file(
            &paths,
            area,
            "value.txt",
            format!("current-{area}").as_bytes(),
        );
    }
    let prepared = service.restore_prepare(&record.id).await.expect("prepare");
    assert!(prepared.restart_required);
    database.pool().close().await;
    let status = BackupService::complete_pending_restore(&paths)
        .await
        .expect("complete")
        .expect("status");
    assert_eq!(status.phase, "completed");
    assert_eq!(
        fs::read(paths.uploads_dir().join("value.txt")).expect("uploads"),
        b"archive-uploads"
    );
    assert_eq!(
        fs::read(paths.documents_dir().join("value.txt")).expect("documents"),
        b"archive-documents"
    );
    for (area, directory) in [
        ("pages", paths.pages_dir()),
        ("answers", paths.answers_dir()),
        ("config", paths.config_dir()),
    ] {
        assert_eq!(
            fs::read(directory.join("value.txt")).expect("preserved"),
            format!("current-{area}").as_bytes()
        );
    }
}

#[tokio::test]
async fn restore_prepare_enters_maintenance_and_blocks_backup_mutations() {
    let (_temp, paths, database) = initialized().await;
    let maintenance = Arc::new(AtomicBool::new(false));
    let settings = Arc::new(SqliteSettingsRepository::new(database.clone()));
    let service = BackupService::new(database.clone(), paths.clone())
        .with_gate(OperationGate::new())
        .with_settings(settings.clone())
        .with_maintenance(maintenance.clone());
    settings
        .upsert_audited(
            "backup.auto_interval_hours",
            &json!(1),
            "backup",
            None,
            None,
            "test",
            now_ms(),
        )
        .await
        .expect("auto setting");
    let record = service
        .create(BackupOptions::default())
        .await
        .expect("target backup");
    let prepared = service.restore_prepare(&record.id).await.expect("prepare");
    assert!(prepared.restart_required);
    assert!(maintenance.load(Ordering::SeqCst));
    assert!(service.is_maintenance());
    assert!(matches!(
        service.create(BackupOptions::default()).await,
        Err(BackupError::Conflict(_))
    ));
    assert!(matches!(
        service.delete(&record.id).await,
        Err(BackupError::Conflict(_))
    ));
    let scheduler = BackupScheduler::new(service.clone(), settings);
    assert!(scheduler
        .tick(now_ms() + 1_000_000_000)
        .await
        .expect("tick")
        .is_none());
}

#[tokio::test]
async fn restore_prepare_rejects_unsafe_archives_without_touching_data() {
    let (_temp, paths, database) = initialized().await;
    let master_key = paths.master_key_path();
    write_file(&paths, "secrets", "master.key", b"master");
    let base_manifest = json!({
        "format": "aqb-backup",
        "format_version": 1,
        "app_version": "0.1.0",
        "schema_version": 20270101000007i64,
        "created_at": 1,
        "database_file": "database.sqlite",
        "database_size_bytes": 0,
        "database_sha256": "",
        "includes_uploads": true,
        "includes_documents": true,
        "files": []
    });
    type MaliciousCase = (
        &'static str,
        Value,
        Vec<(&'static str, Vec<u8>, Option<u32>)>,
    );
    let cases: Vec<MaliciousCase> = vec![
        (
            "traversal.zip",
            base_manifest.clone(),
            vec![("uploads/../evil.txt", b"evil".to_vec(), None)],
        ),
        (
            "protected.zip",
            base_manifest.clone(),
            vec![("secrets/master.key", b"evil".to_vec(), None)],
        ),
        (
            "symlink.zip",
            base_manifest.clone(),
            vec![("uploads/link.txt", b"target".to_vec(), Some(0o120777))],
        ),
        (
            "oversize.zip",
            {
                let mut manifest = base_manifest.clone();
                manifest["database_size_bytes"] = json!(300 * 1024 * 1024u64);
                manifest
            },
            vec![],
        ),
    ];
    let service = BackupService::new(database.clone(), paths.clone());
    for (filename, manifest, extra) in cases {
        let archive = paths.backups_dir().join(filename);
        let extra_refs: Vec<(&str, &[u8], Option<u32>)> = extra
            .iter()
            .map(|(name, bytes, mode)| (*name, bytes.as_slice(), *mode))
            .collect();
        build_zip(&archive, &manifest, &extra_refs);
        let bytes = fs::read(&archive).expect("read");
        let id = insert_backup_record(&database, filename, &bytes, BackupType::Manual).await;
        let error = service
            .restore_prepare(&id)
            .await
            .expect_err("unsafe archive must fail");
        assert!(
            matches!(error, BackupError::Failed(_)),
            "{filename}: {error}"
        );
        assert!(!paths.restore_journal_path().exists(), "{filename}");
        assert!(!paths.restore_staging_dir().exists(), "{filename}");
    }
    assert!(master_key.is_file());
    let backups: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM backup_records WHERE backup_type = 'pre_restore'")
            .fetch_one(database.pool())
            .await
            .expect("pre restore count");
    assert_eq!(backups, 0);
}

#[tokio::test]
async fn failed_restore_rolls_back_and_failed_rollback_blocks_startup() {
    let (_temp, paths, database) = initialized().await;
    let (service, target_id) = prepare_target(&paths, &database).await;
    let prepared = service.restore_prepare(&target_id).await.expect("prepare");
    let journal: Value =
        serde_json::from_str(&fs::read_to_string(paths.restore_journal_path()).expect("journal"))
            .expect("json");
    let staging = paths
        .root()
        .join(journal["staging_dir"].as_str().expect("staging"));
    fs::write(staging.join(BACKUP_DATABASE_FILE), b"not-a-database").expect("corrupt staging");
    database.pool().close().await;
    let status = BackupService::complete_pending_restore(&paths)
        .await
        .expect("complete should roll back")
        .expect("status");
    assert_eq!(status.phase, "rolled_back");
    assert!(status.error.is_some());
    assert!(!paths.restore_journal_path().exists());
    let restored = Database::connect(&paths.database_path())
        .await
        .expect("old database reopened");
    let marker: String =
        sqlx::query_scalar("SELECT value_json FROM app_settings WHERE key = 'backup.test_marker'")
            .fetch_one(restored.pool())
            .await
            .expect("marker");
    assert_eq!(marker, "\"before\"");
    restored.pool().close().await;
    let _ = prepared;

    let (_temp2, paths2, database2) = initialized().await;
    let (service2, target_id2) = prepare_target(&paths2, &database2).await;
    let prepared2 = service2
        .restore_prepare(&target_id2)
        .await
        .expect("prepare");
    let journal2: Value =
        serde_json::from_str(&fs::read_to_string(paths2.restore_journal_path()).expect("journal"))
            .expect("json");
    let staging2 = paths2
        .root()
        .join(journal2["staging_dir"].as_str().expect("staging"));
    fs::write(staging2.join(BACKUP_DATABASE_FILE), b"not-a-database").expect("corrupt staging");
    let pre_filename = journal2["pre_restore_filename"]
        .as_str()
        .expect("pre filename");
    fs::write(paths2.backups_dir().join(pre_filename), b"not-a-zip").expect("corrupt pre restore");
    database2.pool().close().await;
    let error = BackupService::complete_pending_restore(&paths2)
        .await
        .expect_err("rollback failure must block startup");
    assert!(matches!(error, BackupError::Failed(_)));
    assert!(paths2.restore_journal_path().is_file());
    let failed: Value = serde_json::from_str(
        &fs::read_to_string(paths2.restore_journal_path()).expect("failed journal"),
    )
    .expect("json");
    assert_eq!(failed["phase"], "failed");
    assert!(BackupService::complete_pending_restore(&paths2)
        .await
        .is_err());
    let _ = prepared2;
}

#[tokio::test]
async fn startup_reconciliation_repairs_records_files_and_import_jobs() {
    let (_temp, paths, database) = initialized().await;
    let settings = std::sync::Arc::new(SqliteSettingsRepository::new(database.clone()));
    let service = BackupService::new(database.clone(), paths.clone()).with_settings(settings);
    let created = service
        .create(BackupOptions::default())
        .await
        .expect("backup");
    let manifest = read_manifest(&paths.backups_dir().join(&created.filename));
    let backup_id = manifest.backup_id.clone().expect("backup id");
    let original = paths.backups_dir().join(&created.filename);
    let orphan = paths.backups_dir().join("orphan-renamed.zip");
    fs::rename(&original, &orphan).expect("rename orphan");
    sqlx::query("DELETE FROM backup_records WHERE id = ?")
        .bind(&created.id)
        .execute(database.pool())
        .await
        .expect("delete record");

    let repo = SqliteBackupRepository::new(database.clone());
    let pending = repo
        .create(&NewBackupRecord {
            id: None,
            filename: "pending.zip".to_owned(),
            relative_path: "data/backups/pending.zip".to_owned(),
            format_version: 1,
            backup_type: BackupType::Manual,
            includes_uploads: true,
            includes_documents: true,
            job_id: None,
            note: None,
        })
        .await
        .expect("pending record");
    repo.update_status(&pending.id, BackupStatus::Running, None, None, None, None)
        .await
        .expect("running");
    fs::write(paths.backups_dir().join(".aqb-backup-temp.zip.tmp"), b"tmp").expect("temp");

    sqlx::query(
        "INSERT INTO export_files \
         (id, job_id, filename, relative_path, mime_type, size_bytes, sha256, created_at) \
         VALUES ('export-missing', NULL, 'missing.xlsx', 'data/exports/missing.xlsx', \
                 'application/octet-stream', 1, 'abc', 1)",
    )
    .execute(database.pool())
    .await
    .expect("export row");
    write_file(&paths, "exports", "orphan.xlsx", b"orphan");

    sqlx::query(
        "INSERT INTO jobs (id, kind, status, payload_json, max_attempts, created_at, updated_at) \
         VALUES ('import-1', 'question_import', 'pending', ?, 3, 1, 1)",
    )
    .bind(json!({"bank_id":"bank-1","filename":"missing.csv","relative_path":"data/imports/missing.csv"}).to_string())
    .execute(database.pool())
    .await
    .expect("import job");

    service.startup_reconcile().await.expect("reconcile");

    let orphan_row: (String, String) =
        sqlx::query_as("SELECT id, status FROM backup_records WHERE id = ?")
            .bind(&backup_id)
            .fetch_one(database.pool())
            .await
            .expect("orphan registered");
    assert_eq!(orphan_row.1, "succeeded");
    let pending_status: (String, Option<String>) =
        sqlx::query_as("SELECT status, error_message FROM backup_records WHERE id = ?")
            .bind(&pending.id)
            .fetch_one(database.pool())
            .await
            .expect("pending status");
    assert_eq!(pending_status.0, "failed");
    assert_eq!(pending_status.1.as_deref(), Some("startup_interrupted"));
    assert!(!paths
        .backups_dir()
        .join(".aqb-backup-temp.zip.tmp")
        .exists());
    let deleted_at: Option<i64> =
        sqlx::query_scalar("SELECT deleted_at FROM export_files WHERE id = 'export-missing'")
            .fetch_one(database.pool())
            .await
            .expect("export row");
    assert!(deleted_at.is_some());
    assert!(!paths.exports_dir().join("orphan.xlsx").exists());
    let job: (String, Option<String>) =
        sqlx::query_as("SELECT status, error_code FROM jobs WHERE id = 'import-1'")
            .fetch_one(database.pool())
            .await
            .expect("job");
    assert_eq!(
        job,
        ("failed".to_owned(), Some("import_file_missing".to_owned()))
    );
    let event: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM job_events WHERE job_id = 'import-1' AND event_type = 'failed'",
    )
    .fetch_one(database.pool())
    .await
    .expect("event");
    assert_eq!(event, 1);
}

#[tokio::test]
async fn retention_and_scheduler_prune_regular_backups_and_keep_pre_restore() {
    let (_temp, paths, database) = initialized().await;
    let settings = std::sync::Arc::new(SqliteSettingsRepository::new(database.clone()));
    let service = BackupService::new(database.clone(), paths.clone())
        .with_gate(OperationGate::new())
        .with_settings(settings.clone());
    settings
        .upsert_audited(
            "backup.retention_count",
            &json!(2),
            "backup",
            None,
            None,
            "test",
            now_ms(),
        )
        .await
        .expect("retention setting");
    for _ in 0..3 {
        service
            .create(BackupOptions::default())
            .await
            .expect("manual backup");
    }
    let repo = SqliteBackupRepository::new(database.clone());
    let records = repo.list(50, false).await.expect("records");
    let regular: Vec<_> = records
        .iter()
        .filter(|record| {
            matches!(record.backup_type, BackupType::Manual | BackupType::Auto)
                && record.status == BackupStatus::Succeeded
        })
        .collect();
    assert_eq!(regular.len(), 2);
    let deleted: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM backup_records WHERE deleted_at IS NOT NULL")
            .fetch_one(database.pool())
            .await
            .expect("deleted");
    assert_eq!(deleted, 1);

    settings
        .upsert_audited(
            "backup.auto_interval_hours",
            &json!(1),
            "backup",
            None,
            None,
            "test",
            now_ms(),
        )
        .await
        .expect("auto setting");
    let scheduler = BackupScheduler::new(service.clone(), settings.clone());
    let future = now_ms() + 3_600_000 + 60_000;
    let auto = scheduler
        .tick(future)
        .await
        .expect("tick")
        .expect("auto backup created");
    assert_eq!(auto.backup_type, BackupType::Auto);
    assert!(scheduler.tick(now_ms()).await.expect("tick").is_none());
    let second = scheduler
        .tick(now_ms() + 3_600_000 + 60_000)
        .await
        .expect("tick")
        .expect("second auto backup");
    assert_eq!(second.backup_type, BackupType::Auto);

    // Pre-restore backups do not count against retention_count and keep at least 3.
    for _ in 0..4 {
        service
            .create(BackupOptions {
                backup_type: BackupType::PreRestore,
                ..BackupOptions::default()
            })
            .await
            .expect("pre restore backup");
    }
    let pre: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM backup_records WHERE backup_type = 'pre_restore' \
         AND status = 'succeeded' AND deleted_at IS NULL",
    )
    .fetch_one(database.pool())
    .await
    .expect("pre count");
    assert!(pre >= 3);
}

#[tokio::test]
async fn restore_prepare_requests_cancellation_for_running_jobs() {
    let (_temp, paths, database) = initialized().await;
    let service = BackupService::new(database.clone(), paths.clone());
    let record = service
        .create(BackupOptions::default())
        .await
        .expect("backup");
    let jobs = SqliteJobRepository::new(database);
    let job = jobs
        .enqueue(&NewJob::new(JobKind::Backup, json!({})))
        .await
        .expect("enqueue");
    let now = now_ms();
    let claimed = jobs
        .claim_next("worker-1", now + 10_000, now)
        .await
        .expect("claim")
        .expect("claimed job");
    assert_eq!(claimed.id, job.id);
    let prepared = service
        .restore_prepare(&record.id)
        .await
        .expect("prepare restore");
    assert!(prepared.restart_required);
    let updated = jobs
        .get(&job.id)
        .await
        .expect("job")
        .expect("running job still present");
    assert!(updated.cancel_requested);
}

#[tokio::test]
async fn restore_prepare_times_out_when_writers_do_not_quiet() {
    let (_temp, paths, database) = initialized().await;
    let gate = OperationGate::new();
    let maintenance = Arc::new(AtomicBool::new(false));
    let service = BackupService::new(database.clone(), paths.clone())
        .with_gate(gate.clone())
        .with_maintenance(maintenance.clone())
        .with_restore_quiet_timeout(Duration::from_millis(50));
    let record = service
        .create(BackupOptions::default())
        .await
        .expect("backup");
    let shared = gate.clone().acquire_shared().await;
    let result = service.restore_prepare(&record.id).await;
    assert!(
        matches!(result, Err(BackupError::Conflict(_))),
        "{result:?}"
    );
    assert!(!maintenance.load(Ordering::SeqCst));
    assert!(!paths.restore_journal_path().exists());
    let repo = SqliteBackupRepository::new(database);
    let records = repo.list(50, false).await.expect("records");
    assert!(records
        .iter()
        .all(|record| record.backup_type != BackupType::PreRestore));
    drop(shared);
    let prepared = service
        .restore_prepare(&record.id)
        .await
        .expect("retry succeeds");
    assert!(prepared.restart_required);
    assert!(maintenance.load(Ordering::SeqCst));
}

#[tokio::test]
async fn restore_compares_master_key_fingerprints_and_handles_old_archives() {
    let (_temp_a, paths_a, database_a) = initialized().await;
    write_file(&paths_a, "secrets", "master.key", b"key-a");
    sqlx::query(
        "INSERT INTO ai_providers \
         (id, name, base_url, api_key_ciphertext, api_key_hint, timeout_seconds, max_retries, \
          created_at, updated_at) \
         VALUES ('provider-1', 'Provider', 'http://127.0.0.1:1/v1', 'ciphertext', '1234', 5, 0, 1, 1)",
    )
    .execute(database_a.pool())
    .await
    .expect("provider");
    let service_a = BackupService::new(database_a, paths_a.clone());
    let record = service_a
        .create(BackupOptions::default())
        .await
        .expect("backup");
    let archive = paths_a.backups_dir().join(&record.filename);
    let manifest = read_manifest(&archive);
    assert!(manifest.master_key_fingerprint.is_some());
    let _ = manifest;

    let (_temp_same, paths_same, database_same) = initialized().await;
    write_file(&paths_same, "secrets", "master.key", b"key-a");
    let copied = paths_same.backups_dir().join(&record.filename);
    fs::copy(&archive, &copied).expect("copy archive");
    let bytes = fs::read(&copied).expect("read archive");
    let id =
        insert_backup_record(&database_same, &record.filename, &bytes, BackupType::Manual).await;
    let service_same = BackupService::new(database_same, paths_same);
    let prepared = service_same
        .restore_prepare(&id)
        .await
        .expect("prepare same key");
    assert!(prepared.warnings.is_empty(), "{:?}", prepared.warnings);

    let (_temp_diff, paths_diff, database_diff) = initialized().await;
    write_file(&paths_diff, "secrets", "master.key", b"key-b");
    let copied = paths_diff.backups_dir().join(&record.filename);
    fs::copy(&archive, &copied).expect("copy archive");
    let bytes = fs::read(&copied).expect("read archive");
    let id =
        insert_backup_record(&database_diff, &record.filename, &bytes, BackupType::Manual).await;
    let service_diff = BackupService::new(database_diff, paths_diff);
    let prepared = service_diff
        .restore_prepare(&id)
        .await
        .expect("prepare different key");
    assert!(
        prepared
            .warnings
            .contains(&"ai_keys_require_reentry".to_owned()),
        "{:?}",
        prepared.warnings
    );

    let (_temp_old, paths_old, database_old) = initialized().await;
    write_file(&paths_old, "secrets", "master.key", b"key-a");
    let copied = paths_old.backups_dir().join(&record.filename);
    fs::copy(&archive, &copied).expect("copy archive");
    rewrite_archive_manifest(&copied, |manifest| {
        manifest
            .as_object_mut()
            .expect("manifest object")
            .remove("master_key_fingerprint");
    });
    let bytes = fs::read(&copied).expect("read archive");
    let id =
        insert_backup_record(&database_old, &record.filename, &bytes, BackupType::Manual).await;
    let service_old = BackupService::new(database_old, paths_old);
    let prepared = service_old
        .restore_prepare(&id)
        .await
        .expect("prepare old archive");
    assert!(
        prepared
            .warnings
            .contains(&"ai_keys_require_reentry".to_owned()),
        "{:?}",
        prepared.warnings
    );
}

#[tokio::test]
async fn cross_install_restore_warns_when_ai_keys_need_reentry() {
    let (_temp_a, paths_a, database_a) = initialized().await;
    write_file(&paths_a, "secrets", "master.key", b"key-a");
    sqlx::query(
        "INSERT INTO ai_providers \
         (id, name, base_url, api_key_ciphertext, api_key_hint, timeout_seconds, max_retries, \
          created_at, updated_at) \
         VALUES ('provider-1', 'Provider', 'http://127.0.0.1:1/v1', 'ciphertext', '1234', 5, 0, 1, 1)",
    )
    .execute(database_a.pool())
    .await
    .expect("provider");
    let service_a = BackupService::new(database_a.clone(), paths_a.clone());
    let record = service_a
        .create(BackupOptions::default())
        .await
        .expect("backup");
    let archive = paths_a.backups_dir().join(&record.filename);
    let manifest = read_manifest(&archive);

    let (_temp_b, paths_b, database_b) = initialized().await;
    fs::remove_file(paths_b.master_key_path()).ok();
    let copied = paths_b.backups_dir().join(&record.filename);
    fs::copy(&archive, &copied).expect("copy archive");
    let bytes = fs::read(&copied).expect("read copied");
    let id = insert_backup_record(&database_b, &record.filename, &bytes, BackupType::Manual).await;
    let service_b = BackupService::new(database_b, paths_b.clone());
    let prepared = service_b
        .restore_prepare(&id)
        .await
        .expect("prepare cross install");
    assert!(prepared.restart_required);
    assert!(
        prepared
            .warnings
            .contains(&"ai_keys_require_reentry".to_owned()),
        "{:?}",
        prepared.warnings
    );
    assert!(!paths_b.master_key_path().exists());
    let journal: Value =
        serde_json::from_str(&fs::read_to_string(paths_b.restore_journal_path()).expect("journal"))
            .expect("json");
    assert!(journal["warnings"]
        .as_array()
        .expect("warnings")
        .contains(&json!("ai_keys_require_reentry")));
    let _ = manifest;
}

#[tokio::test]
async fn pending_restore_waits_for_the_data_root_instance_lock() {
    let (_temp, paths, database) = initialized().await;
    let service = BackupService::new(database.clone(), paths.clone());
    let record = service
        .create(BackupOptions::default())
        .await
        .expect("target backup");
    let prepared = service.restore_prepare(&record.id).await.expect("prepare");
    assert!(prepared.restart_required);
    assert!(paths.restore_journal_path().is_file());
    database.pool().close().await;
    drop(service);

    let lock = DataRootLock::acquire(&paths).expect("hold instance lock");
    let blocked = bootstrap_runtime(paths.clone()).await;
    assert!(matches!(blocked, Err(StorageError::DataRootLocked)));
    assert!(paths.restore_journal_path().is_file());
    assert!(
        !paths.restore_history_path().exists(),
        "a locked bootstrap must not complete the restore"
    );
    drop(lock);

    let runtime = bootstrap_runtime(paths.clone())
        .await
        .expect("bootstrap completes restore after lock release");
    assert!(!paths.restore_journal_path().exists());
    let status = runtime.backups.restore_status().await.expect("status");
    assert_eq!(status.phase, "completed");
}

#[tokio::test]
async fn bootstrap_completes_pending_restore_before_opening_the_database() {
    let (_temp, paths, database) = initialized().await;
    let (service, target_id) = prepare_target(&paths, &database).await;
    let settings = SqliteSettingsRepository::new(database.clone());
    settings
        .upsert_audited(
            "backup.test_marker",
            &json!("after"),
            "test",
            Some("marker"),
            None,
            "post-backup",
            now_ms(),
        )
        .await
        .expect("post mutation");
    let prepared = service.restore_prepare(&target_id).await.expect("prepare");
    assert!(prepared.restart_required);
    database.pool().close().await;
    // The test fixture wrote an intentionally short master.key; remove it so
    // SecretStore creates a valid key during bootstrap.
    fs::remove_file(paths.master_key_path()).ok();
    let runtime = aqb_infrastructure::bootstrap::bootstrap_runtime(paths.clone())
        .await
        .expect("bootstrap completes pending restore");
    assert!(!paths.restore_journal_path().exists());
    let verify = Database::connect(&paths.database_path())
        .await
        .expect("verify database");
    let marker: String =
        sqlx::query_scalar("SELECT value_json FROM app_settings WHERE key = 'backup.test_marker'")
            .fetch_one(verify.pool())
            .await
            .expect("marker");
    assert_eq!(marker, "\"before\"");
    let restored_units = verify.pool().acquire().await.expect("verify connection");
    drop(restored_units);
    assert!(runtime.application.backups().is_ok());
    drop(runtime);
}
