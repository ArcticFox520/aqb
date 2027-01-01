use aqb_infrastructure::{DataPaths, Database};
use tempfile::tempdir;

const EXPECTED_TABLES: &[&str] = &[
    "_sqlx_migrations",
    "ai_generation_items",
    "ai_generation_jobs",
    "ai_models",
    "ai_providers",
    "ai_usage_logs",
    "answer_attachments",
    "app_settings",
    "backup_records",
    "categories",
    "document_chunks",
    "document_pages",
    "documents",
    "exam_attempts",
    "exam_questions",
    "exams",
    "favorites",
    "grading_adjustments",
    "grading_records",
    "job_logs",
    "jobs",
    "knowledge_points",
    "learning_daily_stats",
    "mistakes",
    "practice_answers",
    "practice_sessions",
    "question_banks",
    "question_knowledge_points",
    "question_tag_relations",
    "question_tags",
    "question_versions",
    "questions",
    "review_events",
    "review_schedules",
];

async fn migrated_database(paths: &DataPaths) -> Database {
    let database = Database::connect(&paths.database_path())
        .await
        .expect("database should open");
    database.migrate().await.expect("migration should run");
    database
}

#[test]
fn data_paths_create_the_complete_isolated_layout() {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));

    paths.ensure().expect("directories should be created");
    paths.ensure().expect("ensure must be idempotent");

    for directory in [
        paths.config_dir(),
        paths.data_dir(),
        paths.uploads_dir(),
        paths.documents_dir(),
        paths.pages_dir(),
        paths.exports_dir(),
        paths.backups_dir(),
        paths.indexes_dir(),
        paths.logs_dir(),
        paths.secrets_dir(),
    ] {
        assert!(directory.is_dir(), "missing {}", directory.display());
    }
    assert!(paths.database_path().ends_with("data/aqb.db"));
    assert!(paths.master_key_path().ends_with("secrets/master.key"));
    assert_eq!(
        paths.database_path().parent(),
        Some(paths.data_dir().as_path())
    );
}

#[tokio::test]
async fn migrations_create_the_complete_new_schema() {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("directories");
    let database = migrated_database(&paths).await;

    let tables = sqlx::query_scalar::<_, String>(
        "SELECT name FROM sqlite_master \
         WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
    )
    .fetch_all(database.pool())
    .await
    .expect("schema query");

    let mut expected = EXPECTED_TABLES.to_vec();
    expected.sort_unstable();
    assert_eq!(tables, expected);

    let foreign_keys = sqlx::query_scalar::<_, i64>("PRAGMA foreign_keys")
        .fetch_one(database.pool())
        .await
        .expect("foreign_keys pragma");
    assert_eq!(foreign_keys, 1);

    let journal_mode = sqlx::query_scalar::<_, String>("PRAGMA journal_mode")
        .fetch_one(database.pool())
        .await
        .expect("journal_mode pragma");
    assert_eq!(journal_mode.to_lowercase(), "wal");
}

#[tokio::test]
async fn schema_enforces_key_constraints_and_foreign_keys() {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("directories");
    let database = migrated_database(&paths).await;

    let invalid_status = sqlx::query(
        "INSERT INTO backup_records \
         (id, filename, relative_path, status, backup_type, includes_uploads, restore_count, created_at) \
         VALUES ('b1', 'a.zip', 'a.zip', 'bogus', 'manual', 1, 0, 1)",
    )
    .execute(database.pool())
    .await;
    assert!(invalid_status.is_err(), "invalid backup status must fail");

    let orphan_log = sqlx::query(
        "INSERT INTO job_logs (id, job_id, level, message, created_at) \
         VALUES ('l1', 'missing-job', 'info', 'hello', 1)",
    )
    .execute(database.pool())
    .await;
    assert!(orphan_log.is_err(), "foreign key must reject an orphan log");

    sqlx::query(
        "INSERT INTO question_banks (id, name, sort_order, status, created_at, updated_at) \
         VALUES ('bank-1', 'Bank', 0, 'active', 1, 1)",
    )
    .execute(database.pool())
    .await
    .expect("valid bank");
    let bad_question = sqlx::query(
        "INSERT INTO questions \
         (id, bank_id, type, stem, difficulty, default_score, review_status, status, created_via, \
          ai_generated, current_version_no, created_at, updated_at) \
         VALUES ('q1', 'bank-1', 'essay', 'stem', 'medium', 1.0, 'approved', 'active', 'manual', \
                 0, 1, 1, 1)",
    )
    .execute(database.pool())
    .await;
    assert!(bad_question.is_err(), "invalid question type must fail");
}

#[tokio::test]
async fn data_survives_closing_and_reopening_the_database() {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("directories");

    {
        let database = migrated_database(&paths).await;
        sqlx::query(
            "INSERT INTO app_settings \
             (id, key, value_json, category, version, created_at, updated_at) \
             VALUES ('s1', 'app.theme_default', '\"dark\"', 'app', 1, 1, 1)",
        )
        .execute(database.pool())
        .await
        .expect("insert setting");
    }

    let reopened = Database::connect(&paths.database_path())
        .await
        .expect("reopen");
    let value = sqlx::query_scalar::<_, String>(
        "SELECT value_json FROM app_settings WHERE key = 'app.theme_default'",
    )
    .fetch_one(reopened.pool())
    .await
    .expect("read setting");
    assert_eq!(value, "\"dark\"");
}
