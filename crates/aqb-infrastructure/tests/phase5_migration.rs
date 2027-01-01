use aqb_infrastructure::{DataPaths, Database};
use sqlx::Row;
use tempfile::tempdir;

async fn migrated() -> (tempfile::TempDir, Database) {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("paths");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    (temp, database)
}

async fn columns(database: &Database, table: &str) -> Vec<String> {
    let sql = match table {
        "practice_answers" => "PRAGMA table_info('practice_answers')",
        "grading_records" => "PRAGMA table_info('grading_records')",
        "review_schedules" => "PRAGMA table_info('review_schedules')",
        "learning_daily_stats" => "PRAGMA table_info('learning_daily_stats')",
        _ => panic!("unknown table {table}"),
    };
    let rows = sqlx::query(sql)
        .fetch_all(database.pool())
        .await
        .expect("table info");
    rows.into_iter()
        .map(|row| row.get::<String, _>("name"))
        .collect()
}

async fn object_exists(database: &Database, kind: &str, name: &str) -> bool {
    sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM sqlite_master WHERE type = ? AND name = ?")
        .bind(kind)
        .bind(name)
        .fetch_one(database.pool())
        .await
        .expect("sqlite master")
        > 0
}

#[tokio::test]
async fn phase_5_migration_adds_tables_columns_indexes_and_settings() {
    let (_temp, database) = migrated().await;

    for table in [
        "learning_events",
        "request_idempotency",
        "learning_stats_state",
    ] {
        assert!(object_exists(&database, "table", table).await, "{table}");
    }

    let practice_columns = columns(&database, "practice_answers").await;
    assert!(practice_columns.contains(&"grading_job_id".to_owned()));
    let grading_columns = columns(&database, "grading_records").await;
    assert!(grading_columns.contains(&"failure_code".to_owned()));
    assert!(grading_columns.contains(&"failure_message".to_owned()));
    let review_columns = columns(&database, "review_schedules").await;
    assert!(review_columns.contains(&"manual_mastered".to_owned()));
    assert!(review_columns.contains(&"manual_mastered_at".to_owned()));
    let stat_columns = columns(&database, "learning_daily_stats").await;
    assert!(stat_columns.contains(&"attempt_count".to_owned()));

    for index in [
        "uq_grading_records_job",
        "idx_practice_answers_work",
        "idx_grading_records_question_current",
        "idx_exam_attempts_status_deadline",
        "idx_review_schedules_status_due",
        "idx_exams_status_deleted",
        "idx_learning_events_question",
        "idx_learning_events_answer",
    ] {
        assert!(object_exists(&database, "index", index).await, "{index}");
    }

    for trigger in [
        "trg_learning_events_immutable_update",
        "trg_learning_events_immutable_delete",
        "trg_review_events_immutable_update",
        "trg_review_events_immutable_delete",
        "trg_grading_adjustments_immutable_update",
        "trg_grading_adjustments_immutable_delete",
    ] {
        assert!(
            object_exists(&database, "trigger", trigger).await,
            "{trigger}"
        );
    }

    let settings: Vec<(String, String)> =
        sqlx::query_as("SELECT key, value_json FROM app_settings ORDER BY key")
            .fetch_all(database.pool())
            .await
            .expect("settings");
    assert_eq!(
        settings,
        vec![
            ("exam.auto_submit_on_timeout".to_owned(), "true".to_owned()),
            ("review.include_exams".to_owned(), "false".to_owned()),
            (
                "stats.subjective_correct_ratio".to_owned(),
                "0.6".to_owned()
            ),
            ("stats.timezone".to_owned(), "\"Asia/Shanghai\"".to_owned()),
        ]
    );

    let version: i64 =
        sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations WHERE success = 1")
            .fetch_one(database.pool())
            .await
            .expect("version");
    assert_eq!(version, 20270101000007);

    let violations: Vec<(String, String, String)> = sqlx::query_as("PRAGMA foreign_key_check")
        .fetch_all(database.pool())
        .await
        .expect("foreign key check");
    assert!(violations.is_empty(), "{violations:?}");
}

#[tokio::test]
async fn audit_tables_reject_updates_and_deletes() {
    let (_temp, database) = migrated().await;
    let mut connection = database.pool().acquire().await.expect("connection");
    sqlx::query("PRAGMA foreign_keys = OFF")
        .execute(&mut *connection)
        .await
        .expect("disable foreign keys");

    sqlx::query(
        "INSERT INTO learning_events \
         (id, event_type, grading_id, answer_id, question_id, session_id, \
          decision_version, max_score, review_eligible, created_at) \
         VALUES ('le1', 'grading_confirmed', 'g1', 'a1', 'q1', 's1', 1, 10, 1, 1)",
    )
    .execute(&mut *connection)
    .await
    .expect("insert learning event");
    assert!(
        sqlx::query("UPDATE learning_events SET max_score = 9 WHERE id = 'le1'")
            .execute(&mut *connection)
            .await
            .is_err()
    );
    assert!(sqlx::query("DELETE FROM learning_events WHERE id = 'le1'")
        .execute(&mut *connection)
        .await
        .is_err());

    sqlx::query(
        "INSERT INTO review_events \
         (id, schedule_id, question_id, event_kind, event_key, quality, \
          interval_after, ease_after, repetitions_after, lapses_after, mastery_after, \
          status_after, due_after, created_at) \
         VALUES ('re1', 'rs1', 'q1', 'confirm', 'event-key', 5, 1, 2.5, 1, 0, 5, \
                 'active', 100, 1)",
    )
    .execute(&mut *connection)
    .await
    .expect("insert review event");
    assert!(
        sqlx::query("UPDATE review_events SET quality = 4 WHERE id = 're1'")
            .execute(&mut *connection)
            .await
            .is_err()
    );
    assert!(sqlx::query("DELETE FROM review_events WHERE id = 're1'")
        .execute(&mut *connection)
        .await
        .is_err());

    sqlx::query(
        "INSERT INTO grading_adjustments \
         (id, grading_id, answer_id, sequence, before_score, after_score, reason, \
          adjusted_at, created_at) \
         VALUES ('ga1', 'g1', 'a1', 1, 3, 5, 'manual', 1, 1)",
    )
    .execute(&mut *connection)
    .await
    .expect("insert adjustment");
    assert!(
        sqlx::query("UPDATE grading_adjustments SET after_score = 4 WHERE id = 'ga1'")
            .execute(&mut *connection)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("DELETE FROM grading_adjustments WHERE id = 'ga1'")
            .execute(&mut *connection)
            .await
            .is_err()
    );
}
