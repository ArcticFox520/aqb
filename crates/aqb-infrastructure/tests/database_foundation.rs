use aqb_infrastructure::{DataPaths, Database};
use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::Row;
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
    "export_files",
    "favorites",
    "grading_adjustments",
    "grading_records",
    "job_events",
    "job_logs",
    "jobs",
    "knowledge_points",
    "learning_daily_stats",
    "learning_events",
    "learning_stats_state",
    "mistakes",
    "practice_answers",
    "practice_sessions",
    "question_banks",
    "question_knowledge_points",
    "question_review_events",
    "question_tag_relations",
    "question_tags",
    "question_versions",
    "questions",
    "request_idempotency",
    "review_events",
    "review_schedules",
    "settings_audit",
];

async fn migrated_database(paths: &DataPaths) -> Database {
    let database = Database::connect(&paths.database_path())
        .await
        .expect("database should open");
    database.migrate().await.expect("migration should run");
    database
}

async fn insert_bank(database: &Database, id: &str, name: &str) {
    sqlx::query(
        "INSERT INTO question_banks (id, name, sort_order, status, created_at, updated_at) \
         VALUES (?, ?, 0, 'active', 1, 1)",
    )
    .bind(id)
    .bind(name)
    .execute(database.pool())
    .await
    .expect("insert bank");
}

async fn insert_category(
    database: &Database,
    id: &str,
    bank_id: &str,
    parent_id: Option<&str>,
    name: &str,
) {
    sqlx::query(
        "INSERT INTO categories \
         (id, bank_id, parent_id, name, sort_order, created_at, updated_at) \
         VALUES (?, ?, ?, ?, 0, 1, 1)",
    )
    .bind(id)
    .bind(bank_id)
    .bind(parent_id)
    .bind(name)
    .execute(database.pool())
    .await
    .expect("insert category");
}

async fn insert_knowledge_point(
    database: &Database,
    id: &str,
    bank_id: &str,
    parent_id: Option<&str>,
    name: &str,
) {
    sqlx::query(
        "INSERT INTO knowledge_points \
         (id, bank_id, parent_id, name, origin, status, sort_order, created_at, updated_at) \
         VALUES (?, ?, ?, ?, 'manual', 'active', 0, 1, 1)",
    )
    .bind(id)
    .bind(bank_id)
    .bind(parent_id)
    .bind(name)
    .execute(database.pool())
    .await
    .expect("insert knowledge point");
}

async fn insert_question(database: &Database, id: &str, bank_id: &str, category_id: Option<&str>) {
    sqlx::query(
        "INSERT INTO questions \
         (id, bank_id, category_id, type, stem, difficulty, default_score, review_status, \
          status, created_via, ai_generated, current_version_no, created_at, updated_at) \
         VALUES (?, ?, ?, 'single_choice', 'stem', 'medium', 1.0, 'approved', 'active', \
                 'manual', 0, 1, 1, 1)",
    )
    .bind(id)
    .bind(bank_id)
    .bind(category_id)
    .execute(database.pool())
    .await
    .expect("insert question");
}

async fn table_columns(database: &Database, table: &str) -> Vec<String> {
    let sql = match table {
        "question_banks" => "PRAGMA table_info('question_banks')",
        "categories" => "PRAGMA table_info('categories')",
        "knowledge_points" => "PRAGMA table_info('knowledge_points')",
        "questions" => "PRAGMA table_info('questions')",
        "question_tags" => "PRAGMA table_info('question_tags')",
        "question_versions" => "PRAGMA table_info('question_versions')",
        "question_review_events" => "PRAGMA table_info('question_review_events')",
        _ => panic!("table_columns called for unknown table {table}"),
    };
    let rows = sqlx::query(sql)
        .fetch_all(database.pool())
        .await
        .expect("table info");
    rows.into_iter()
        .map(|row| row.get::<String, _>("name"))
        .collect()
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
        vec![
            20270101000001,
            20270101000002,
            20270101000003,
            20270101000004,
            20270101000005,
            20270101000006,
            20270101000007,
        ]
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

#[tokio::test]
async fn phase_4_migration_adds_generation_idempotency_and_job_filter_index() {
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
        "20270101000003_cross_field_invariants.sql",
        "20270101000004_phase3_content.sql",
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
        "INSERT INTO ai_generation_jobs \
         (id, task_type, status, params_json, created_at, updated_at) \
         VALUES ('g-existing', 'knowledge_extraction', 'pending', '{}', 1, 1)",
    )
    .execute(&old_pool)
    .await
    .expect("insert existing generation");
    old_pool.close().await;

    let database = migrated_database(&paths).await;
    let versions: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
            .fetch_all(database.pool())
            .await
            .expect("migration versions");
    assert_eq!(
        versions,
        vec![
            20270101000001,
            20270101000002,
            20270101000003,
            20270101000004,
            20270101000005,
            20270101000006,
            20270101000007,
        ]
    );
    let existing: Option<String> = sqlx::query_scalar(
        "SELECT idempotency_key FROM ai_generation_jobs WHERE id = 'g-existing'",
    )
    .fetch_one(database.pool())
    .await
    .expect("existing generation");
    assert_eq!(existing, None);
    let index_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' \
         AND name IN ('idx_jobs_kind_status_created', 'uq_ai_generation_jobs_idempotency')",
    )
    .fetch_one(database.pool())
    .await
    .expect("phase 4 indexes");
    assert_eq!(index_count, 2);

    sqlx::query(
        "UPDATE ai_generation_jobs SET idempotency_key = 'same-key' WHERE id = 'g-existing'",
    )
    .execute(database.pool())
    .await
    .expect("set idempotency key");
    let duplicate = sqlx::query(
        "INSERT INTO ai_generation_jobs \
         (id, task_type, status, params_json, idempotency_key, created_at, updated_at) \
         VALUES ('g-duplicate', 'knowledge_extraction', 'pending', '{}', 'same-key', 1, 1)",
    )
    .execute(database.pool())
    .await;
    assert!(duplicate.is_err(), "idempotency key must be unique");
}

#[tokio::test]
async fn phase_3_migration_adds_revision_snapshot_columns_and_review_events() {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("directories");
    let database = migrated_database(&paths).await;

    for table in [
        "question_banks",
        "categories",
        "knowledge_points",
        "questions",
        "question_tags",
    ] {
        assert!(
            table_columns(&database, table)
                .await
                .contains(&"revision".to_owned()),
            "{table} must have revision"
        );
    }
    assert!(table_columns(&database, "question_tags")
        .await
        .contains(&"deleted_at".to_owned()));
    assert!(table_columns(&database, "question_versions")
        .await
        .contains(&"snapshot_version".to_owned()));
    assert!(table_columns(&database, "question_review_events")
        .await
        .contains(&"reason".to_owned()));

    let index_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name IN ( \
         'idx_categories_tree', 'idx_knowledge_points_tree', \
         'idx_questions_bank_deleted_created', 'idx_questions_bank_category_deleted', \
         'uq_question_tags_name_nocase')",
    )
    .fetch_one(database.pool())
    .await
    .expect("index count");
    assert_eq!(index_count, 5);
    let tag_index_sql: String = sqlx::query_scalar(
        "SELECT sql FROM sqlite_master WHERE type = 'index' AND name = 'uq_question_tags_name_nocase'",
    )
    .fetch_one(database.pool())
    .await
    .expect("tag unique index sql");
    assert!(tag_index_sql.contains("deleted_at IS NULL"));
}

#[tokio::test]
async fn phase_3_triggers_protect_versions_ai_gate_and_review_events() {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("directories");
    let database = migrated_database(&paths).await;
    insert_bank(&database, "b1", "Bank 1").await;
    insert_bank(&database, "b2", "Bank 2").await;
    insert_question(&database, "q1", "b1", None).await;

    let ai_approved = sqlx::query(
        "INSERT INTO questions \
         (id, bank_id, type, stem, difficulty, default_score, review_status, status, \
          created_via, ai_generated, current_version_no, created_at, updated_at) \
         VALUES ('q-ai-bad', 'b1', 'single_choice', 'stem', 'medium', 1.0, 'approved', \
                 'active', 'ai', 1, 1, 1, 1)",
    )
    .execute(database.pool())
    .await;
    assert!(
        ai_approved.is_err(),
        "AI questions must start pending_review"
    );

    sqlx::query(
        "INSERT INTO questions \
         (id, bank_id, type, stem, difficulty, default_score, review_status, status, \
          created_via, ai_generated, current_version_no, created_at, updated_at) \
         VALUES ('q-ai-ok', 'b1', 'single_choice', 'stem', 'medium', 1.0, 'pending_review', \
                 'active', 'ai', 1, 1, 1, 1)",
    )
    .execute(database.pool())
    .await
    .expect("pending AI question");

    let change_bank = sqlx::query("UPDATE questions SET bank_id = 'b2' WHERE id = 'q1'")
        .execute(database.pool())
        .await;
    assert!(change_bank.is_err(), "question bank must be immutable");

    sqlx::query(
        "INSERT INTO question_versions \
         (id, question_id, version_no, snapshot_json, change_type, created_at) \
         VALUES ('v1', 'q1', 1, '{}', 'create', 1)",
    )
    .execute(database.pool())
    .await
    .expect("insert version");
    let update_version =
        sqlx::query("UPDATE question_versions SET change_note = 'x' WHERE id = 'v1'")
            .execute(database.pool())
            .await;
    assert!(update_version.is_err(), "versions must be append-only");
    let delete_version = sqlx::query("DELETE FROM question_versions WHERE id = 'v1'")
        .execute(database.pool())
        .await;
    assert!(delete_version.is_err(), "versions must be append-only");

    sqlx::query(
        "INSERT INTO question_review_events \
         (id, question_id, action, from_status, to_status, reason, created_at) \
         VALUES ('e1', 'q-ai-ok', 'confirm', 'pending_review', 'approved', NULL, 1)",
    )
    .execute(database.pool())
    .await
    .expect("insert review event");
    let update_event =
        sqlx::query("UPDATE question_review_events SET reason = 'changed' WHERE id = 'e1'")
            .execute(database.pool())
            .await;
    assert!(update_event.is_err(), "review events must be append-only");
    let delete_event = sqlx::query("DELETE FROM question_review_events WHERE id = 'e1'")
        .execute(database.pool())
        .await;
    assert!(delete_event.is_err(), "review events must be append-only");
    let reject_without_reason = sqlx::query(
        "INSERT INTO question_review_events \
         (id, question_id, action, from_status, to_status, reason, created_at) \
         VALUES ('e2', 'q-ai-ok', 'reject', 'pending_review', 'rejected', NULL, 1)",
    )
    .execute(database.pool())
    .await;
    assert!(
        reject_without_reason.is_err(),
        "reject events require a reason"
    );
}

#[tokio::test]
async fn phase_3_triggers_guard_trees_cross_references_merge_and_tags() {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("directories");
    let database = migrated_database(&paths).await;
    insert_bank(&database, "b1", "Bank 1").await;
    insert_bank(&database, "b2", "Bank 2").await;
    insert_category(&database, "c1", "b1", None, "Root").await;
    insert_category(&database, "c1a", "b1", Some("c1"), "Child").await;
    insert_category(&database, "c2", "b2", None, "Other root").await;
    insert_knowledge_point(&database, "kp1", "b1", None, "Root KP").await;
    insert_knowledge_point(&database, "kp1a", "b1", Some("kp1"), "Child KP").await;
    insert_knowledge_point(&database, "kp2", "b2", None, "Other KP").await;
    insert_question(&database, "q1", "b1", Some("c1")).await;

    let cross_bank_parent = sqlx::query(
        "INSERT INTO categories \
         (id, bank_id, parent_id, name, sort_order, created_at, updated_at) \
         VALUES ('c3', 'b2', 'c1', 'Bad child', 0, 1, 1)",
    )
    .execute(database.pool())
    .await;
    assert!(cross_bank_parent.is_err());
    let category_cycle = sqlx::query("UPDATE categories SET parent_id = 'c1a' WHERE id = 'c1'")
        .execute(database.pool())
        .await;
    assert!(category_cycle.is_err(), "category cycle must fail");

    let cross_bank_kp_parent = sqlx::query(
        "INSERT INTO knowledge_points \
         (id, bank_id, parent_id, name, origin, status, sort_order, created_at, updated_at) \
         VALUES ('kp3', 'b2', 'kp1', 'Bad KP child', 'manual', 'active', 0, 1, 1)",
    )
    .execute(database.pool())
    .await;
    assert!(cross_bank_kp_parent.is_err());
    let kp_cycle = sqlx::query("UPDATE knowledge_points SET parent_id = 'kp1a' WHERE id = 'kp1'")
        .execute(database.pool())
        .await;
    assert!(kp_cycle.is_err(), "knowledge point cycle must fail");

    let question_cross_bank_category =
        sqlx::query("UPDATE questions SET category_id = 'c2' WHERE id = 'q1'")
            .execute(database.pool())
            .await;
    assert!(question_cross_bank_category.is_err());

    let cross_bank_qkp = sqlx::query(
        "INSERT INTO question_knowledge_points \
         (id, question_id, knowledge_point_id, is_primary, created_at) \
         VALUES ('qkp-bad', 'q1', 'kp2', 1, 1)",
    )
    .execute(database.pool())
    .await;
    assert!(cross_bank_qkp.is_err());
    sqlx::query(
        "INSERT INTO question_knowledge_points \
         (id, question_id, knowledge_point_id, is_primary, created_at) \
         VALUES ('qkp-ok', 'q1', 'kp1', 1, 1)",
    )
    .execute(database.pool())
    .await
    .expect("same-bank active knowledge point relation");

    let merged_without_target = sqlx::query(
        "INSERT INTO knowledge_points \
         (id, bank_id, name, origin, status, merged_into_id, sort_order, created_at, updated_at) \
         VALUES ('kp-merged-bad', 'b1', 'Bad merged', 'manual', 'merged', NULL, 0, 1, 1)",
    )
    .execute(database.pool())
    .await;
    assert!(merged_without_target.is_err());
    let merged_cross_bank = sqlx::query(
        "UPDATE knowledge_points SET status = 'merged', merged_into_id = 'kp2' WHERE id = 'kp1a'",
    )
    .execute(database.pool())
    .await;
    assert!(merged_cross_bank.is_err());
    let active_with_merged_target =
        sqlx::query("UPDATE knowledge_points SET merged_into_id = 'kp1' WHERE id = 'kp1a'")
            .execute(database.pool())
            .await;
    assert!(active_with_merged_target.is_err());
    sqlx::query(
        "UPDATE knowledge_points SET status = 'merged', merged_into_id = 'kp1' WHERE id = 'kp1a'",
    )
    .execute(database.pool())
    .await
    .expect("valid merge target");

    sqlx::query(
        "INSERT INTO question_tags (id, name, created_at, updated_at) \
         VALUES ('t1', 'Tag', 1, 1)",
    )
    .execute(database.pool())
    .await
    .expect("insert tag");
    let duplicate_tag = sqlx::query(
        "INSERT INTO question_tags (id, name, created_at, updated_at) \
         VALUES ('t2', 'tag', 1, 1)",
    )
    .execute(database.pool())
    .await;
    assert!(duplicate_tag.is_err(), "tag names are NOCASE unique");
    sqlx::query(
        "INSERT INTO question_tags (id, name, deleted_at, created_at, updated_at) \
         VALUES ('t3', 'TAG', 1, 1, 1)",
    )
    .execute(database.pool())
    .await
    .expect("soft-deleted tag can share a name");
    let relation_to_deleted_tag = sqlx::query(
        "INSERT INTO question_tag_relations \
         (id, question_id, tag_id, created_at) VALUES ('qtr-bad', 'q1', 't3', 1)",
    )
    .execute(database.pool())
    .await;
    assert!(relation_to_deleted_tag.is_err());
    sqlx::query(
        "INSERT INTO question_tag_relations \
         (id, question_id, tag_id, created_at) VALUES ('qtr-ok', 'q1', 't1', 1)",
    )
    .execute(database.pool())
    .await
    .expect("relation to active tag");
}
