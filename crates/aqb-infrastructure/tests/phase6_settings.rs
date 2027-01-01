use std::collections::BTreeMap;

use aqb_application::ai::{CreateModel, CreateProvider};
use aqb_application::document::{CreateDocument, DocumentParseRequest};
use aqb_application::generation::CreateGeneration;
use aqb_application::settings::{BatchUpdateSettingsRequest, SettingChange, UpdateSettingRequest};
use aqb_common::ErrorCode;
use aqb_infrastructure::bootstrap::{build_application, AppRuntime};
use aqb_infrastructure::{DataPaths, Database};
use serde_json::{json, Value};
use tempfile::tempdir;

struct Harness {
    _temp: tempfile::TempDir,
    database: Database,
    runtime: AppRuntime,
}

async fn setup() -> Harness {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("paths");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    let runtime = build_application(paths.clone(), database.clone())
        .await
        .expect("runtime");
    Harness {
        _temp: temp,
        database,
        runtime,
    }
}

fn entry_version(view: &aqb_application::settings::SettingsView, key: &str) -> i64 {
    view.entries
        .iter()
        .find(|entry| entry.key == key)
        .unwrap_or_else(|| panic!("missing setting {key}"))
        .version
}

#[tokio::test]
async fn whitelist_validation_versions_and_audit_are_enforced() {
    let harness = setup().await;
    let settings = harness.runtime.application.settings().expect("settings");
    let view = settings.list().await.expect("list");
    assert_eq!(view.entries.len(), 10);
    assert_eq!(view.read_only.schema_version, 20270101000007);
    assert_eq!(entry_version(&view, "review.include_exams"), 1);
    assert_eq!(entry_version(&view, "backup.retention_count"), 0);
    assert_eq!(
        view.entries
            .iter()
            .find(|entry| entry.key == "backup.retention_count")
            .expect("retention")
            .value,
        json!(20)
    );

    let unknown = settings
        .update_one(
            "unknown.key",
            UpdateSettingRequest {
                value: json!(true),
                expected_version: 0,
            },
            "test",
        )
        .await
        .expect_err("unknown setting");
    assert_eq!(unknown.code, ErrorCode::Validation);

    let read_only = settings
        .update_one(
            "sm2.ease_default",
            UpdateSettingRequest {
                value: json!(2.7),
                expected_version: 0,
            },
            "test",
        )
        .await
        .expect_err("sm2 is read-only");
    assert_eq!(read_only.code, ErrorCode::Validation);

    for invalid in [
        ("stats.subjective_correct_ratio", json!(0.0)),
        ("stats.subjective_correct_ratio", json!(1.5)),
        ("stats.timezone", json!("No/SuchZone")),
        ("backup.auto_interval_hours", json!(169)),
        ("backup.retention_count", json!(0)),
        ("generation.default_count", json!(51)),
        ("generation.default_types", json!([])),
        ("generation.default_types", json!(["not_a_type"])),
        ("generation.default_difficulty", json!("impossible")),
        ("document.ocr_languages", json!("chi_sim+../bad")),
        ("review.include_exams", json!("yes")),
    ] {
        let error = settings
            .update_one(
                invalid.0,
                UpdateSettingRequest {
                    value: invalid.1,
                    expected_version: 0,
                },
                "test",
            )
            .await
            .expect_err(invalid.0);
        assert_eq!(error.code, ErrorCode::Validation, "{}", invalid.0);
    }

    let updated = settings
        .update_one(
            "stats.subjective_correct_ratio",
            UpdateSettingRequest {
                value: json!(1.0),
                expected_version: 1,
            },
            "test",
        )
        .await
        .expect("update ratio");
    assert_eq!(updated.version, 2);
    assert_eq!(updated.value, json!(1.0));

    let conflict = settings
        .update_one(
            "stats.subjective_correct_ratio",
            UpdateSettingRequest {
                value: json!(0.5),
                expected_version: 1,
            },
            "test",
        )
        .await
        .expect_err("stale version");
    assert_eq!(conflict.code, ErrorCode::Conflict);

    let timezone = settings
        .update_one(
            "stats.timezone",
            UpdateSettingRequest {
                value: json!("UTC"),
                expected_version: 1,
            },
            "test",
        )
        .await
        .expect("update timezone");
    assert_eq!(timezone.version, 2);
    let state = settings.learning_settings_view().await.expect("view");
    assert_eq!(state.stats_state.timezone, "UTC");
    assert_eq!(state.stats_state.subjective_correct_ratio, 1.0);

    let audit = settings
        .audit_list(Some("stats.timezone"), 1, 20)
        .await
        .expect("audit");
    assert_eq!(audit.total, 1);
    let row = &audit.items[0];
    assert_eq!(row.setting_key, "stats.timezone");
    assert_eq!(row.old_value, Some(json!("Asia/Shanghai")));
    assert_eq!(row.new_value, json!("UTC"));
    assert_eq!(row.actor, "test");
    assert_eq!(row.version, 2);
}

#[tokio::test]
async fn batch_updates_are_atomic_and_ai_bindings_are_audited() {
    let harness = setup().await;
    let settings = harness.runtime.application.settings().expect("settings");
    let view = settings.list().await.expect("list");
    let retention_version = entry_version(&view, "backup.retention_count");
    let count_version = entry_version(&view, "generation.default_count");

    let all_or_nothing = settings
        .update_batch(
            BatchUpdateSettingsRequest {
                changes: vec![
                    SettingChange {
                        key: "generation.default_count".to_owned(),
                        value: json!(7),
                        expected_version: count_version,
                    },
                    SettingChange {
                        key: "backup.retention_count".to_owned(),
                        value: json!(5),
                        expected_version: retention_version + 10,
                    },
                ],
            },
            "test",
        )
        .await
        .expect_err("second change conflicts");
    assert_eq!(all_or_nothing.code, ErrorCode::Conflict);
    let view = settings.list().await.expect("list after rollback");
    assert_eq!(
        entry_version(&view, "generation.default_count"),
        count_version
    );
    assert_eq!(
        settings
            .audit_list(None, 1, 100)
            .await
            .expect("audit")
            .total,
        0
    );

    let batch = settings
        .update_batch(
            BatchUpdateSettingsRequest {
                changes: vec![
                    SettingChange {
                        key: "generation.default_count".to_owned(),
                        value: json!(7),
                        expected_version: count_version,
                    },
                    SettingChange {
                        key: "backup.retention_count".to_owned(),
                        value: json!(5),
                        expected_version: retention_version,
                    },
                ],
            },
            "test",
        )
        .await
        .expect("batch");
    assert_eq!(entry_version(&batch, "generation.default_count"), 1);
    assert_eq!(entry_version(&batch, "backup.retention_count"), 1);
    assert_eq!(
        settings
            .audit_list(None, 1, 100)
            .await
            .expect("audit")
            .total,
        2
    );

    let ai = harness.runtime.application.ai().expect("ai");
    let provider = ai
        .create_provider(CreateProvider {
            name: "Provider".to_owned(),
            base_url: "http://127.0.0.1:9/v1".to_owned(),
            api_key: Some("sk-test-settings-123456".to_owned()),
            timeout_seconds: 5.0,
            max_retries: 0,
            custom_headers: BTreeMap::new(),
            enabled: true,
        })
        .await
        .expect("provider");
    let model = ai
        .create_model(CreateModel {
            provider_id: provider.id.clone(),
            model_name: "model".to_owned(),
            display_name: None,
            context_window: None,
            max_output_tokens: None,
            default_temperature: None,
            capabilities: BTreeMap::new(),
            enabled: true,
        })
        .await
        .expect("model");
    let bindings = BTreeMap::from([("question_generation".to_owned(), Some(model.id.clone()))]);
    ai.set_bindings(bindings).await.expect("bindings");

    let audit = settings
        .audit_list(Some("ai.purpose_bindings"), 1, 20)
        .await
        .expect("ai audit");
    assert_eq!(audit.total, 1);
    assert_eq!(audit.items[0].actor, "ai-service");
    assert_eq!(
        audit.items[0].new_value["question_generation"],
        json!(model.id)
    );
    let setting: Option<String> =
        sqlx::query_scalar("SELECT value_json FROM app_settings WHERE key = 'ai.purpose_bindings'")
            .fetch_optional(harness.database.pool())
            .await
            .expect("binding row");
    assert!(setting.is_some());
}

#[tokio::test]
async fn generation_and_ocr_defaults_are_read_live() {
    let harness = setup().await;
    sqlx::query(
        "INSERT INTO question_banks (id, name, sort_order, status, created_at, updated_at) \
         VALUES ('bank-1', 'Bank', 0, 'active', 1, 1)",
    )
    .execute(harness.database.pool())
    .await
    .expect("bank");
    sqlx::query(
        "INSERT INTO knowledge_points \
         (id, bank_id, name, origin, status, sort_order, created_at, updated_at) \
         VALUES ('kp-1', 'bank-1', 'KP', 'manual', 'active', 0, 1, 1)",
    )
    .execute(harness.database.pool())
    .await
    .expect("knowledge point");

    let settings = harness.runtime.application.settings().expect("settings");
    let view = settings.list().await.expect("list");
    settings
        .update_batch(
            BatchUpdateSettingsRequest {
                changes: vec![
                    SettingChange {
                        key: "generation.default_count".to_owned(),
                        value: json!(7),
                        expected_version: entry_version(&view, "generation.default_count"),
                    },
                    SettingChange {
                        key: "generation.default_types".to_owned(),
                        value: json!(["true_false"]),
                        expected_version: entry_version(&view, "generation.default_types"),
                    },
                    SettingChange {
                        key: "generation.default_difficulty".to_owned(),
                        value: json!("hard"),
                        expected_version: entry_version(&view, "generation.default_difficulty"),
                    },
                    SettingChange {
                        key: "document.ocr_languages".to_owned(),
                        value: json!("eng"),
                        expected_version: entry_version(&view, "document.ocr_languages"),
                    },
                ],
            },
            "test",
        )
        .await
        .expect("settings");

    let ai = harness.runtime.application.ai().expect("ai");
    let provider = ai
        .create_provider(CreateProvider {
            name: "Provider".to_owned(),
            base_url: "http://127.0.0.1:9/v1".to_owned(),
            api_key: Some("sk-test-settings-123456".to_owned()),
            timeout_seconds: 5.0,
            max_retries: 0,
            custom_headers: BTreeMap::new(),
            enabled: true,
        })
        .await
        .expect("provider");
    let model = ai
        .create_model(CreateModel {
            provider_id: provider.id.clone(),
            model_name: "model".to_owned(),
            display_name: None,
            context_window: None,
            max_output_tokens: None,
            default_temperature: None,
            capabilities: BTreeMap::new(),
            enabled: true,
        })
        .await
        .expect("model");
    let bindings = BTreeMap::from([("question_generation".to_owned(), Some(model.id.clone()))]);
    ai.set_bindings(bindings).await.expect("bindings");

    let generation = harness
        .runtime
        .application
        .generations()
        .expect("generations")
        .create_generation(CreateGeneration {
            bank_id: "bank-1".to_owned(),
            knowledge_point_ids: vec!["kp-1".to_owned()],
            auto_extract_knowledge: false,
            ..CreateGeneration::default()
        })
        .await
        .expect("generation");
    let detail = harness
        .runtime
        .application
        .generations()
        .expect("generations")
        .get_generation(&generation.generation_id)
        .await
        .expect("generation detail");
    assert_eq!(detail.generation.params["count"], json!(7));
    assert_eq!(
        detail.generation.params["question_types"],
        json!(["true_false"])
    );
    assert_eq!(detail.generation.params["difficulty"], json!("hard"));

    let document = harness
        .runtime
        .application
        .documents()
        .expect("documents")
        .create_document(CreateDocument {
            filename: "probe.png".to_owned(),
            content_base64: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=".to_owned(),
            title: Some("Probe".to_owned()),
            bank_id: Some("bank-1".to_owned()),
            auto_parse: false,
        })
        .await
        .expect("document");
    let parse = harness
        .runtime
        .application
        .documents()
        .expect("documents")
        .trigger_parse(
            &document.id,
            DocumentParseRequest {
                force: false,
                force_ocr: false,
                ocr_languages: None,
            },
        )
        .await
        .expect("trigger parse");
    let _ = parse;
    let parse_config: String =
        sqlx::query_scalar("SELECT parse_config_json FROM documents WHERE id = ?")
            .bind(&document.id)
            .fetch_one(harness.database.pool())
            .await
            .expect("parse config");
    let parse_config: Value = serde_json::from_str(&parse_config).expect("config json");
    assert_eq!(parse_config["ocr_languages"], json!("eng"));
}
