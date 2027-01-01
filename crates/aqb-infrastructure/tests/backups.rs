use std::fs::File;
use std::io::Read;

use aqb_application::repositories::{BackupRepository, SettingsRepository};
use aqb_domain::BackupStatus;
use aqb_infrastructure::backup::{
    BackupError, BackupManifest, BackupOptions, BackupService, BACKUP_FORMAT, BACKUP_FORMAT_VERSION,
};
use aqb_infrastructure::repositories::{SqliteBackupRepository, SqliteSettingsRepository};
use aqb_infrastructure::{DataPaths, Database, FileStorage, StorageArea};
use serde_json::json;
use sha2::{Digest, Sha256};
use tempfile::tempdir;
use zip::ZipArchive;

async fn initialized() -> (tempfile::TempDir, DataPaths, Database) {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("ensure paths");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    (temp, paths, database)
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn read_entry(archive: &mut ZipArchive<File>, name: &str) -> Vec<u8> {
    let mut entry = archive
        .by_name(name)
        .unwrap_or_else(|error| panic!("missing zip entry {name}: {error}"));
    let mut bytes = Vec::new();
    entry.read_to_end(&mut bytes).expect("read zip entry");
    bytes
}

fn open_archive(path: &std::path::Path) -> ZipArchive<File> {
    ZipArchive::new(File::open(path).expect("open archive")).expect("parse zip")
}

#[tokio::test]
async fn backup_creates_an_openable_snapshot_with_a_verified_manifest() {
    let (_temp, paths, database) = initialized().await;
    let settings = SqliteSettingsRepository::new(database.clone());
    settings
        .upsert("backup.marker", &json!("present"), "test", None)
        .await
        .expect("insert setting");
    let expected_schema_version: i64 =
        sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations WHERE success = 1")
            .fetch_one(database.pool())
            .await
            .expect("schema version");

    let service = BackupService::new(database.clone(), paths.clone());
    let record = service
        .create(BackupOptions::default())
        .await
        .expect("create backup");

    assert_eq!(record.status, BackupStatus::Succeeded);
    assert_eq!(record.format_version, BACKUP_FORMAT_VERSION);
    assert!(record.includes_uploads);
    assert!(record.includes_documents);
    assert!(record.size_bytes.unwrap() > 0);
    assert!(record.completed_at.is_some());
    let archive_sha = record.sha256.clone().expect("archive sha256");
    let archive_path = paths.root().join(&record.relative_path);
    assert!(archive_path.is_file());
    assert_eq!(
        sha256_hex(&std::fs::read(&archive_path).expect("read archive")),
        archive_sha
    );

    let mut archive = open_archive(&archive_path);
    let manifest: BackupManifest =
        serde_json::from_slice(&read_entry(&mut archive, "manifest.json")).expect("manifest json");
    assert_eq!(manifest.format, BACKUP_FORMAT);
    assert_eq!(manifest.format_version, BACKUP_FORMAT_VERSION);
    assert_eq!(manifest.app_version, env!("CARGO_PKG_VERSION"));
    assert_eq!(manifest.schema_version, expected_schema_version);
    assert!(manifest.created_at > 0);
    assert_eq!(manifest.database_file, "database.sqlite");
    assert!(manifest.includes_uploads);
    assert!(manifest.includes_documents);
    assert!(manifest.files.is_empty());

    let snapshot = read_entry(&mut archive, "database.sqlite");
    assert_eq!(manifest.database_size_bytes, snapshot.len() as u64);
    assert_eq!(manifest.database_sha256, sha256_hex(&snapshot));

    let extracted = tempdir().expect("extracted tempdir");
    let extracted_path = extracted.path().join("snapshot.sqlite");
    std::fs::write(&extracted_path, &snapshot).expect("write snapshot");
    let snapshot_db = Database::connect(&extracted_path)
        .await
        .expect("open snapshot");
    let current_record_in_snapshot: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM backup_records WHERE id = ?")
            .bind(&record.id)
            .fetch_one(snapshot_db.pool())
            .await
            .expect("snapshot backup records");
    assert_eq!(
        current_record_in_snapshot, 0,
        "the snapshot must not contain its own unfinished backup record"
    );
    let value: String =
        sqlx::query_scalar("SELECT value_json FROM app_settings WHERE key = 'backup.marker'")
            .fetch_one(snapshot_db.pool())
            .await
            .expect("snapshot data");
    assert_eq!(value, "\"present\"");
}

#[tokio::test]
async fn backup_includes_uploaded_and_document_files_with_hashes() {
    let (_temp, paths, database) = initialized().await;
    let storage = FileStorage::new(paths.clone());
    let upload = storage
        .save(StorageArea::Uploads, Some("upload.txt"), b"upload-body")
        .expect("save upload");
    let document = storage
        .save(
            StorageArea::Documents,
            Some("document.pdf"),
            b"document-body",
        )
        .expect("save document");

    let service = BackupService::new(database.clone(), paths.clone());
    let record = service
        .create(BackupOptions {
            include_uploads: true,
            include_documents: true,
            ..BackupOptions::default()
        })
        .await
        .expect("create backup");

    assert!(record.includes_uploads);
    assert!(record.includes_documents);
    let archive_path = paths.root().join(&record.relative_path);
    let mut archive = open_archive(&archive_path);
    let manifest: BackupManifest =
        serde_json::from_slice(&read_entry(&mut archive, "manifest.json")).expect("manifest json");
    assert_eq!(manifest.files.len(), 2);

    let upload_entry = manifest
        .files
        .iter()
        .find(|entry| entry.area == "uploads")
        .expect("upload manifest entry");
    assert_eq!(upload_entry.relative_path, upload.relative_path);
    assert_eq!(upload_entry.size_bytes, 11);
    assert_eq!(upload_entry.sha256, sha256_hex(b"upload-body"));
    assert_eq!(
        read_entry(&mut archive, &format!("uploads/{}", upload.relative_path)),
        b"upload-body"
    );

    let document_entry = manifest
        .files
        .iter()
        .find(|entry| entry.area == "documents")
        .expect("document manifest entry");
    assert_eq!(document_entry.relative_path, document.relative_path);
    assert_eq!(document_entry.size_bytes, 13);
    assert_eq!(document_entry.sha256, sha256_hex(b"document-body"));
    assert_eq!(
        read_entry(
            &mut archive,
            &format!("documents/{}", document.relative_path)
        ),
        b"document-body"
    );
}

#[tokio::test]
async fn backup_can_exclude_user_files() {
    let (_temp, paths, database) = initialized().await;
    let storage = FileStorage::new(paths.clone());
    let upload = storage
        .save(StorageArea::Uploads, Some("upload.txt"), b"upload-body")
        .expect("save upload");

    let service = BackupService::new(database.clone(), paths.clone());
    let record = service
        .create(BackupOptions {
            include_uploads: false,
            include_documents: false,
            ..BackupOptions::default()
        })
        .await
        .expect("create backup");

    assert!(!record.includes_uploads);
    assert!(!record.includes_documents);
    let archive_path = paths.root().join(&record.relative_path);
    let mut archive = open_archive(&archive_path);
    let manifest: BackupManifest =
        serde_json::from_slice(&read_entry(&mut archive, "manifest.json")).expect("manifest json");
    assert!(!manifest.includes_uploads);
    assert!(!manifest.includes_documents);
    assert!(manifest.files.is_empty());
    assert!(archive
        .by_name(&format!("uploads/{}", upload.relative_path))
        .is_err());
}

#[tokio::test]
async fn repeated_backups_never_overwrite_existing_archives() {
    let (_temp, paths, database) = initialized().await;
    let service = BackupService::new(database.clone(), paths.clone());

    let first = service
        .create(BackupOptions::default())
        .await
        .expect("first backup");
    let first_path = paths.root().join(&first.relative_path);
    let first_bytes = std::fs::read(&first_path).expect("read first archive");

    let second = service
        .create(BackupOptions::default())
        .await
        .expect("second backup");
    let second_path = paths.root().join(&second.relative_path);

    assert_ne!(first.id, second.id);
    assert_ne!(first.relative_path, second.relative_path);
    assert!(first_path.is_file());
    assert!(second_path.is_file());
    assert_eq!(
        std::fs::read(&first_path).expect("reread first archive"),
        first_bytes,
        "creating a second backup must not overwrite the first archive"
    );
    assert_ne!(
        first.sha256.as_deref(),
        second.sha256.as_deref(),
        "distinct archives must have distinct hashes"
    );
}

#[tokio::test]
async fn backup_preserves_nested_directory_structure() {
    let (_temp, paths, database) = initialized().await;
    let uploads = paths.uploads_dir();
    std::fs::create_dir_all(uploads.join("nested").join("deep")).expect("nested dirs");
    std::fs::create_dir_all(uploads.join("other")).expect("other dir");
    std::fs::write(
        uploads.join("nested").join("deep").join("same.txt"),
        b"deep",
    )
    .expect("write deep file");
    std::fs::write(uploads.join("other").join("same.txt"), b"other").expect("write other file");
    std::fs::write(uploads.join(".aqb-file-partial"), b"partial")
        .expect("write temporary upload file");

    let service = BackupService::new(database, paths.clone());
    let record = service
        .create(BackupOptions {
            include_uploads: true,
            include_documents: false,
            ..BackupOptions::default()
        })
        .await
        .expect("create backup");

    let archive_path = paths.root().join(&record.relative_path);
    let mut archive = open_archive(&archive_path);
    let manifest: BackupManifest =
        serde_json::from_slice(&read_entry(&mut archive, "manifest.json")).expect("manifest json");
    let entries: Vec<(&str, &str)> = manifest
        .files
        .iter()
        .map(|entry| (entry.area.as_str(), entry.relative_path.as_str()))
        .collect();
    assert_eq!(
        entries,
        vec![
            ("uploads", "nested/deep/same.txt"),
            ("uploads", "other/same.txt"),
        ]
    );
    assert_eq!(
        read_entry(&mut archive, "uploads/nested/deep/same.txt"),
        b"deep"
    );
    assert_eq!(read_entry(&mut archive, "uploads/other/same.txt"), b"other");
}

#[cfg(unix)]
#[tokio::test]
async fn backup_rejects_unsafe_archive_paths_and_records_failure() {
    let (_temp, paths, database) = initialized().await;
    std::fs::write(paths.uploads_dir().join("..\\evil.txt"), b"bad")
        .expect("write unsafe file name");
    std::fs::write(paths.uploads_dir().join("bad:name.txt"), b"bad")
        .expect("write unsafe colon name");

    let service = BackupService::new(database.clone(), paths.clone());
    let error = service
        .create(BackupOptions::default())
        .await
        .expect_err("unsafe archive paths must be rejected");
    assert!(matches!(error, BackupError::Failed(_)));

    let repository = SqliteBackupRepository::new(database);
    let records = repository.list(10, true).await.expect("list records");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].status, BackupStatus::Failed);
    assert!(records[0].error_message.is_some());
    let published_archives = std::fs::read_dir(paths.backups_dir())
        .expect("read backups dir")
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".zip"))
        .count();
    assert_eq!(published_archives, 0);
}

#[tokio::test]
async fn pre_record_backup_failures_are_recorded_as_failed() {
    let (_temp, paths, database) = initialized().await;
    std::fs::remove_dir_all(paths.backups_dir()).expect("remove backups directory");
    std::fs::write(paths.backups_dir(), b"not a directory").expect("occupy backups path");

    let service = BackupService::new(database.clone(), paths);
    let error = service
        .create(BackupOptions::default())
        .await
        .expect_err("backup must fail before recording");
    assert!(matches!(error, BackupError::Io(_)));

    let repository = SqliteBackupRepository::new(database);
    let records = repository.list(10, true).await.expect("list records");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].status, BackupStatus::Failed);
    assert!(records[0].error_message.is_some());
}
