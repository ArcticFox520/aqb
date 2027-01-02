use std::fs;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use aqb_application::content::{
    CreateBank, CreateQuestion, ExportFormat, ExportQuestions, ImportQuestions, QuestionFilter,
};
use aqb_application::jobs::{JobContext, JobFence, JobHandler, JobOutcomeStatus};
use aqb_application::transfers::ExportFileFilter;
use aqb_domain::content::{Difficulty, QuestionOption, QuestionType};
use aqb_domain::{JobKind, JobStatus};
use aqb_infrastructure::bootstrap::bootstrap_runtime;
use aqb_infrastructure::content::QuestionImportHandler;
use aqb_infrastructure::repositories::SqliteJobRepository;
use aqb_infrastructure::{DataPaths, Database};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::tempdir;

async fn setup() -> (
    tempfile::TempDir,
    DataPaths,
    aqb_infrastructure::bootstrap::AppRuntime,
) {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    let runtime = bootstrap_runtime(paths.clone())
        .await
        .expect("bootstrap runtime");
    (temp, paths, runtime)
}

fn base64_json(value: &Value) -> String {
    STANDARD.encode(serde_json::to_vec(value).expect("json"))
}

async fn create_bank(runtime: &aqb_infrastructure::bootstrap::AppRuntime, name: &str) -> String {
    runtime
        .application
        .content()
        .expect("content")
        .create_bank(CreateBank {
            name: name.to_owned(),
            description: None,
            sort_order: 0,
        })
        .await
        .expect("bank")
        .id
}

async fn create_question(
    runtime: &aqb_infrastructure::bootstrap::AppRuntime,
    bank_id: &str,
    stem: &str,
) {
    runtime
        .application
        .content()
        .expect("content")
        .create_question(CreateQuestion {
            bank_id: bank_id.to_owned(),
            category_id: None,
            question_type: QuestionType::SingleChoice,
            stem: stem.to_owned(),
            options: vec![
                QuestionOption {
                    key: "A".to_owned(),
                    text: "Alpha".to_owned(),
                },
                QuestionOption {
                    key: "B".to_owned(),
                    text: "Beta".to_owned(),
                },
            ],
            answer_json: Some(json!("A")),
            reference_answer: None,
            explanation: None,
            difficulty: Difficulty::Medium,
            default_score: 1.0,
            scoring_rubric: Vec::new(),
            knowledge_point_ids: Vec::new(),
            primary_knowledge_point_id: None,
            tag_ids: Vec::new(),
            source_document_id: None,
            source_page_numbers: Vec::new(),
            source_excerpt: None,
        })
        .await
        .expect("question");
}

fn import_rows() -> Value {
    json!([
        {
            "type": "single_choice",
            "stem": "Async Imported",
            "options": [
                {"key": "A", "text": "Alpha"},
                {"key": "B", "text": "Beta"}
            ],
            "answer_json": "A"
        },
        {
            "type": "single_choice",
            "stem": "Broken Row",
            "options": [{"key": "A", "text": "Alpha"}],
            "answer_json": "A"
        }
    ])
}

#[tokio::test]
async fn async_import_job_reports_partial_success_cleans_input_and_hides_paths() {
    let (_temp, paths, runtime) = setup().await;
    let bank_id = create_bank(&runtime, "Import Bank").await;
    let transfer = runtime.application.transfers().expect("transfers");
    let job = transfer
        .create_import_job(ImportQuestions {
            bank_id: bank_id.clone(),
            filename: "questions.json".to_owned(),
            content_base64: base64_json(&import_rows()),
        })
        .await
        .expect("import job");
    assert_eq!(job.kind, JobKind::QuestionImport);
    assert_eq!(job.status, JobStatus::Pending);
    let relative_path = job.payload["relative_path"]
        .as_str()
        .expect("relative path")
        .to_owned();
    assert!(relative_path.starts_with("data/imports/"));
    assert_eq!(job.payload["filename"], "questions.json");
    assert_eq!(job.payload["bank_id"], bank_id);
    assert!(job.payload.get("content_base64").is_none());
    let input_path = paths.root().join(&relative_path);
    assert!(input_path.is_file());

    let finished = runtime
        .worker
        .run_once()
        .await
        .expect("worker")
        .expect("job finished");
    assert_eq!(finished.id, job.id);
    assert_eq!(finished.status, JobStatus::Partial);
    let result = finished.result.expect("result");
    assert_eq!(result["imported"], 1);
    assert_eq!(result["failed"], 1);
    assert_eq!(result["errors"][0]["row"], 2);
    let result_text = result.to_string();
    assert!(!result_text.contains("data/imports"));
    assert!(!result_text.contains(&paths.root().to_string_lossy().to_string()));
    assert!(!input_path.exists());

    let questions = runtime
        .application
        .content()
        .expect("content")
        .list_questions(&QuestionFilter {
            bank_id: Some(bank_id),
            ..QuestionFilter::default()
        })
        .await
        .expect("questions");
    assert_eq!(questions.total, 1);
    assert_eq!(questions.items[0].stem, "Async Imported");

    let logs = runtime
        .application
        .jobs()
        .expect("jobs")
        .logs(&job.id, 1, 100)
        .await
        .expect("logs");
    let logs_text = serde_json::to_string(
        &logs
            .items
            .iter()
            .map(|log| json!({"message": log.message, "details": log.details}))
            .collect::<Vec<_>>(),
    )
    .expect("logs json");
    assert!(!logs_text.contains("data/imports"));
    assert!(!logs_text.contains(&paths.root().to_string_lossy().to_string()));
}

#[tokio::test]
async fn async_import_job_retries_transient_read_failure_and_keeps_input_until_success() {
    let (_temp, paths, runtime) = setup().await;
    let bank_id = create_bank(&runtime, "Retry Bank").await;
    let content_base64 = base64_json(&json!([
        {
            "type": "true_false",
            "stem": "Retry Question",
            "answer_json": true
        }
    ]));
    let input_bytes = STANDARD.decode(&content_base64).expect("bytes");
    let job = runtime
        .application
        .transfers()
        .expect("transfers")
        .create_import_job(ImportQuestions {
            bank_id: bank_id.clone(),
            filename: "retry.json".to_owned(),
            content_base64,
        })
        .await
        .expect("job");
    let relative_path = job.payload["relative_path"]
        .as_str()
        .expect("relative path")
        .to_owned();
    let input_path = paths.root().join(&relative_path);
    fs::remove_file(&input_path).expect("remove file");
    fs::create_dir(&input_path).expect("directory at input path");

    let retried = runtime
        .worker
        .run_once()
        .await
        .expect("worker")
        .expect("retried job");
    assert_eq!(retried.status, JobStatus::Pending);
    assert_eq!(retried.attempt, 2);
    assert!(input_path.is_dir());
    let events = runtime
        .application
        .jobs()
        .expect("jobs")
        .list_events(&job.id, 0, 100)
        .await
        .expect("events");
    assert!(events
        .iter()
        .any(|event| event.event_type == "retried" && event.payload["attempt"] == 2));

    fs::remove_dir(&input_path).expect("remove dir");
    fs::write(&input_path, &input_bytes).expect("restore input");
    let finished = runtime
        .worker
        .run_once()
        .await
        .expect("worker")
        .expect("finished job");
    assert_eq!(finished.status, JobStatus::Succeeded);
    assert_eq!(finished.attempt, 2);
    assert_eq!(finished.result.expect("result")["imported"], 1);
    assert!(!input_path.exists());
}

#[tokio::test]
async fn cancelled_import_handler_removes_the_input_file() {
    let (_temp, paths, runtime) = setup().await;
    let bank_id = create_bank(&runtime, "Cancel Bank").await;
    let job = runtime
        .application
        .transfers()
        .expect("transfers")
        .create_import_job(ImportQuestions {
            bank_id,
            filename: "cancel.json".to_owned(),
            content_base64: base64_json(&json!([
                {"type": "true_false", "stem": "Cancelled", "answer_json": true}
            ])),
        })
        .await
        .expect("job");
    let relative_path = job.payload["relative_path"]
        .as_str()
        .expect("relative path")
        .to_owned();
    let input_path = paths.root().join(&relative_path);
    assert!(input_path.is_file());
    let database = Database::connect(&paths.database_path())
        .await
        .expect("database");
    let repository = Arc::new(SqliteJobRepository::new(database));
    let context = JobContext::new(
        JobFence {
            job_id: job.id.clone(),
            worker_id: "test-worker".to_owned(),
            attempt: job.attempt,
        },
        repository,
        Arc::new(AtomicBool::new(true)),
    );
    let handler = QuestionImportHandler::new(
        Arc::new(runtime.application.content().expect("content").clone()),
        paths.clone(),
    );
    let outcome = handler
        .handle(&job, &context)
        .await
        .expect("cancelled outcome");
    assert_eq!(outcome.status, JobOutcomeStatus::Cancelled);
    assert!(!input_path.exists());
}

#[tokio::test]
async fn permanent_import_failure_removes_the_input_file() {
    let (_temp, paths, runtime) = setup().await;
    let bank_id = create_bank(&runtime, "Failing Bank").await;
    let job = runtime
        .application
        .transfers()
        .expect("transfers")
        .create_import_job(ImportQuestions {
            bank_id,
            filename: "bad.json".to_owned(),
            content_base64: STANDARD.encode("not json"),
        })
        .await
        .expect("job");
    let relative_path = job.payload["relative_path"]
        .as_str()
        .expect("relative path")
        .to_owned();
    let input_path = paths.root().join(&relative_path);
    assert!(input_path.is_file());
    let finished = runtime
        .worker
        .run_once()
        .await
        .expect("worker")
        .expect("failed job");
    assert_eq!(finished.status, JobStatus::Failed);
    assert_eq!(finished.error_code.as_deref(), Some("invalid_import"));
    assert!(!input_path.exists());
}

#[tokio::test]
async fn async_export_job_persists_file_metadata_download_and_delete() {
    let (_temp, paths, runtime) = setup().await;
    let bank_id = create_bank(&runtime, "Export Bank").await;
    create_question(&runtime, &bank_id, "Export Me").await;
    let transfer = runtime.application.transfers().expect("transfers");
    let job = transfer
        .create_export_job(ExportQuestions {
            format: ExportFormat::Json,
            filter: QuestionFilter {
                bank_id: Some(bank_id),
                ..QuestionFilter::default()
            },
        })
        .await
        .expect("export job");
    assert_eq!(job.kind, JobKind::QuestionExport);
    let finished = runtime
        .worker
        .run_once()
        .await
        .expect("worker")
        .expect("job finished");
    assert_eq!(finished.status, JobStatus::Succeeded);
    let result = finished.result.expect("result");
    let export_id = result["export_id"].as_str().expect("export id").to_owned();
    let filename = result["filename"].as_str().expect("filename").to_owned();
    assert!(filename.starts_with("questions-export-"));
    assert!(filename.ends_with(".json"));
    assert!(result["size_bytes"].as_i64().unwrap_or(0) > 0);
    assert_eq!(result["sha256"].as_str().expect("sha").len(), 64);
    let result_text = result.to_string();
    assert!(!result_text.contains("data/exports"));
    assert!(!result_text.contains("relative_path"));

    let export_path = paths.exports_dir().join(&filename);
    let bytes = fs::read(&export_path).expect("export bytes");
    assert_eq!(result["size_bytes"], bytes.len() as i64);
    assert_eq!(result["sha256"], hex::encode(Sha256::digest(&bytes)));
    let wrapper: Value = serde_json::from_slice(&bytes).expect("export json");
    assert_eq!(wrapper["format"], "aqb-questions");
    assert_eq!(wrapper["questions"][0]["stem"], "Export Me");

    let page = transfer
        .list_exports(ExportFileFilter {
            page: 1,
            page_size: 20,
            ..ExportFileFilter::default()
        })
        .await
        .expect("exports");
    assert_eq!(page.total, 1);
    let view = &page.items[0];
    assert_eq!(view.id, export_id);
    assert_eq!(view.job_id.as_deref(), Some(job.id.as_str()));
    assert_eq!(view.filename, filename);
    assert_eq!(view.mime_type, "application/json");
    assert_eq!(view.size_bytes, bytes.len() as i64);
    assert_eq!(view.sha256, result["sha256"]);
    assert!(view.deleted_at.is_none());
    let view_json = serde_json::to_string(view).expect("view json");
    assert!(!view_json.contains("relative_path"));
    assert!(!view_json.contains(&paths.root().to_string_lossy().to_string()));

    let fetched = transfer
        .get_export(&export_id)
        .await
        .expect("get")
        .expect("view");
    assert_eq!(fetched.id, export_id);
    let download = transfer
        .download_export(&export_id)
        .await
        .expect("download");
    assert_eq!(download.filename, filename);
    assert_eq!(download.bytes, bytes);

    assert!(transfer.delete_export(&export_id).await.expect("delete"));
    assert!(!export_path.exists());
    assert!(!transfer
        .delete_export(&export_id)
        .await
        .expect("delete again"));
    assert!(transfer
        .get_export(&export_id)
        .await
        .expect("get")
        .is_none());
    assert_eq!(
        transfer
            .list_exports(ExportFileFilter::default())
            .await
            .expect("list")
            .total,
        0
    );
    let error = transfer
        .download_export(&export_id)
        .await
        .expect_err("deleted export");
    assert_eq!(error.code, aqb_common::ErrorCode::NotFound);
}

#[tokio::test]
async fn startup_reconciliation_removes_orphan_import_files() {
    let (_temp, paths, runtime) = setup().await;
    let bank_id = create_bank(&runtime, "Reconcile Bank").await;
    let job = runtime
        .application
        .transfers()
        .expect("transfers")
        .create_import_job(ImportQuestions {
            bank_id,
            filename: "pending.json".to_owned(),
            content_base64: base64_json(&json!([
                {"type": "true_false", "stem": "Still Pending", "answer_json": true}
            ])),
        })
        .await
        .expect("job");
    let relative_path = job.payload["relative_path"]
        .as_str()
        .expect("relative path")
        .to_owned();
    let pending_path = paths.root().join(&relative_path);
    assert!(pending_path.is_file());
    let orphan = paths.imports_dir().join("orphan.json");
    fs::write(&orphan, b"[]").expect("orphan");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("database");
    aqb_infrastructure::restore::reconcile_startup(&database, &paths)
        .await
        .expect("reconcile");
    assert!(!orphan.exists());
    assert!(pending_path.is_file());
}
