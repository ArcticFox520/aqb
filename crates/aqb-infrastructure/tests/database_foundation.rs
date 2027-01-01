use aqb_infrastructure::{DataPaths, Database};
use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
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

#[allow(clippy::too_many_arguments)]
async fn insert_grading_record(
    connection: &mut sqlx::SqliteConnection,
    id: &str,
    answer_id: &str,
    attempt_no: i64,
    is_current: i64,
    status: &str,
    raw_score: Option<f64>,
    final_score: Option<f64>,
    confirmed_at: Option<i64>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO grading_records \
         (id, answer_id, question_id, attempt_no, is_current, method, status, raw_score, \
          max_score, final_score, confirmed_at, created_at, updated_at) \
         VALUES (?, ?, 'q1', ?, ?, 'rule', ?, ?, 10, ?, ?, 1, 1)",
    )
    .bind(id)
    .bind(answer_id)
    .bind(attempt_no)
    .bind(is_current)
    .bind(status)
    .bind(raw_score)
    .bind(final_score)
    .bind(confirmed_at)
    .execute(connection)
    .await
    .map(|_| ())
}

async fn insert_exam_attempt(
    connection: &mut sqlx::SqliteConnection,
    id: &str,
    session_id: &str,
    status: &str,
    raw_score: Option<f64>,
    confirmed_score: Option<f64>,
    confirmed_at: Option<i64>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO exam_attempts \
         (id, exam_id, session_id, status, started_at, deadline_at, max_score, raw_score, \
          confirmed_score, confirmed_at, created_at, updated_at) \
         VALUES (?, 'e1', ?, ?, 1, 100, 10, ?, ?, ?, 1, 1)",
    )
    .bind(id)
    .bind(session_id)
    .bind(status)
    .bind(raw_score)
    .bind(confirmed_score)
    .bind(confirmed_at)
    .execute(connection)
    .await
    .map(|_| ())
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
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(paths.secrets_dir())
            .expect("secrets metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o700);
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

#[tokio::test]
async fn schema_enforces_grading_and_exam_cross_field_invariants() {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("directories");
    let database = migrated_database(&paths).await;
    let mut connection = database.pool().acquire().await.expect("connection");
    sqlx::query("PRAGMA foreign_keys = OFF")
        .execute(&mut *connection)
        .await
        .expect("disable foreign keys");

    assert!(
        insert_grading_record(
            &mut connection,
            "g-missing-final",
            "a1",
            1,
            1,
            "confirmed",
            Some(8.0),
            None,
            Some(5),
        )
        .await
        .is_err(),
        "confirmed grading must have a final score and confirmed_at"
    );
    assert!(
        insert_grading_record(
            &mut connection,
            "g-rejected-final",
            "a1",
            1,
            1,
            "rejected",
            None,
            Some(8.0),
            None,
        )
        .await
        .is_err(),
        "rejected grading must not have a final score"
    );
    assert!(
        insert_grading_record(
            &mut connection,
            "g-raw-over",
            "a1",
            1,
            1,
            "pending_confirmation",
            Some(11.0),
            None,
            None,
        )
        .await
        .is_err(),
        "grading raw score must stay within max_score"
    );

    insert_grading_record(
        &mut connection,
        "g-high",
        "a2",
        2,
        0,
        "pending_confirmation",
        Some(5.0),
        None,
        None,
    )
    .await
    .expect("higher attempt");
    insert_grading_record(
        &mut connection,
        "g-low",
        "a2",
        1,
        0,
        "pending_confirmation",
        Some(5.0),
        None,
        None,
    )
    .await
    .expect("lower non-current attempt");
    let lower_current = sqlx::query("UPDATE grading_records SET is_current = 1 WHERE id = 'g-low'")
        .execute(&mut *connection)
        .await;
    assert!(
        lower_current.is_err(),
        "a lower attempt must not become the current grading"
    );
    insert_grading_record(
        &mut connection,
        "g-ok",
        "a3",
        1,
        1,
        "confirmed",
        Some(8.0),
        Some(8.0),
        Some(5),
    )
    .await
    .expect("valid confirmed grading");
    let rejected_with_final =
        sqlx::query("UPDATE grading_records SET status = 'rejected' WHERE id = 'g-ok'")
            .execute(&mut *connection)
            .await;
    assert!(
        rejected_with_final.is_err(),
        "rejecting a grading must not leave a final score"
    );

    assert!(
        insert_exam_attempt(
            &mut connection,
            "e-missing",
            "s1",
            "confirmed",
            None,
            None,
            Some(5),
        )
        .await
        .is_err(),
        "confirmed exam attempt must have a confirmed score and time"
    );
    assert!(
        insert_exam_attempt(
            &mut connection,
            "e-over",
            "s2",
            "confirmed",
            None,
            Some(11.0),
            Some(5),
        )
        .await
        .is_err(),
        "confirmed exam score must stay within max_score"
    );
    assert!(
        insert_exam_attempt(
            &mut connection,
            "e-raw-over",
            "s3",
            "submitted",
            Some(11.0),
            None,
            None,
        )
        .await
        .is_err(),
        "exam raw score must stay within max_score"
    );
    insert_exam_attempt(
        &mut connection,
        "e-ok",
        "s4",
        "confirmed",
        Some(7.0),
        Some(8.0),
        Some(5),
    )
    .await
    .expect("valid confirmed exam attempt");
    let unconfirm =
        sqlx::query("UPDATE exam_attempts SET status = 'in_progress' WHERE id = 'e-ok'")
            .execute(&mut *connection)
            .await;
    assert!(
        unconfirm.is_err(),
        "a non-confirmed exam attempt must not retain confirmed_at"
    );

    sqlx::query("PRAGMA foreign_keys = ON")
        .execute(&mut *connection)
        .await
        .expect("enable foreign keys");
}

#[tokio::test]
async fn migrations_upgrade_an_existing_phase_2_database() {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("directories");
    let old_migrations = temp.path().join("old-migrations");
    std::fs::create_dir_all(&old_migrations).expect("old migration directory");
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("migrations");
    for name in [
        "20270101000001_initial_schema.sql",
        "20270101000002_backup_includes_documents.sql",
    ] {
        std::fs::copy(source.join(name), old_migrations.join(name)).expect("copy old migration");
    }

    let migrator = Migrator::new(old_migrations).await.expect("old migrator");
    let old_pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(paths.database_path())
                .create_if_missing(true),
        )
        .await
        .expect("old database");
    migrator.run(&old_pool).await.expect("apply old migrations");
    sqlx::query(
        "INSERT INTO backup_records \
         (id, filename, relative_path, format_version, status, backup_type, includes_uploads, \
          includes_documents, restore_count, created_at) \
         VALUES ('existing', 'a.zip', 'data/backups/a.zip', 1, 'succeeded', 'manual', 1, 1, 0, 1)",
    )
    .execute(&old_pool)
    .await
    .expect("insert existing data");
    old_pool.close().await;

    let database = migrated_database(&paths).await;
    let versions: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
            .fetch_all(database.pool())
            .await
            .expect("migration versions");
    assert_eq!(
        versions,
        vec![20270101000001, 20270101000002, 20270101000003]
    );
    let surviving: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM backup_records WHERE id = 'existing'")
            .fetch_one(database.pool())
            .await
            .expect("existing row");
    assert_eq!(surviving, 1);
    let triggers: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'trigger' AND name LIKE 'trg_%'",
    )
    .fetch_one(database.pool())
    .await
    .expect("trigger count");
    assert!(triggers >= 4, "new invariant triggers must be installed");
}
