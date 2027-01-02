use aqb_application::content::{
    CreateBank, ExportFormat, ExportQuestions, ImportQuestions, QuestionFilter,
};
use aqb_application::transfers::ExportFileFilter;
use aqb_desktop_lib::commands_transfers::{
    create_export_job_for, create_import_job_for, delete_export_for, download_export_for,
    get_export_for, list_exports_for,
};
use aqb_desktop_lib::initialize_desktop_runtime;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use tempfile::tempdir;

#[test]
fn transfer_commands_create_jobs_and_manage_export_files() {
    let temp = tempdir().expect("tempdir");
    let runtime =
        initialize_desktop_runtime(&temp.path().join("com.aqb.next")).expect("desktop runtime");
    tauri::async_runtime::block_on(async {
        let bank = runtime
            .application
            .content()
            .expect("content")
            .create_bank(CreateBank {
                name: "Desktop Bank".to_owned(),
                description: None,
                sort_order: 0,
            })
            .await
            .expect("bank");
        let rows = json!([
            {"type": "true_false", "stem": "Desktop Import", "answer_json": true}
        ]);
        let import_job = create_import_job_for(
            &runtime.application,
            ImportQuestions {
                bank_id: bank.id.clone(),
                filename: "desktop.json".to_owned(),
                content_base64: STANDARD.encode(serde_json::to_vec(&rows).expect("rows")),
            },
        )
        .await
        .expect("import job");
        assert_eq!(import_job.kind, "question_import");
        assert_eq!(import_job.status, "pending");
        let finished_import = runtime
            .worker
            .run_once()
            .await
            .expect("worker")
            .expect("import finished");
        assert_eq!(finished_import.status, aqb_domain::JobStatus::Succeeded);
        assert_eq!(
            finished_import.result.expect("import result")["imported"],
            1
        );

        let export_job = create_export_job_for(
            &runtime.application,
            ExportQuestions {
                format: ExportFormat::Json,
                filter: QuestionFilter {
                    bank_id: Some(bank.id.clone()),
                    ..QuestionFilter::default()
                },
            },
        )
        .await
        .expect("export job");
        assert_eq!(export_job.kind, "question_export");
        let finished_export = runtime
            .worker
            .run_once()
            .await
            .expect("worker")
            .expect("export finished");
        assert_eq!(finished_export.status, aqb_domain::JobStatus::Succeeded);
        let result = finished_export.result.expect("export result");
        let export_id = result["export_id"].as_str().expect("export id").to_owned();
        let filename = result["filename"].as_str().expect("filename").to_owned();

        let listed = list_exports_for(&runtime.application, ExportFileFilter::default())
            .await
            .expect("list exports");
        assert_eq!(listed.total, 1);
        assert_eq!(listed.items[0].id, export_id);
        assert_eq!(listed.items[0].filename, filename);
        assert!(listed.items[0].job_id.as_deref() == Some(export_job.id.as_str()));
        let listed_json = serde_json::to_string(&listed).expect("list json");
        assert!(!listed_json.contains("relative_path"));
        assert!(!listed_json.contains("data/exports"));

        let fetched = get_export_for(&runtime.application, &export_id)
            .await
            .expect("get export");
        assert_eq!(fetched.id, export_id);
        assert_eq!(fetched.sha256.len(), 64);

        let downloaded = download_export_for(&runtime.application, &export_id)
            .await
            .expect("download export");
        assert_eq!(downloaded.filename, filename);
        assert_eq!(downloaded.mime_type, "application/json");
        let bytes = STANDARD
            .decode(downloaded.content_base64)
            .expect("download bytes");
        let wrapper: Value = serde_json::from_slice(&bytes).expect("export json");
        assert_eq!(wrapper["format"], "aqb-questions");
        assert_eq!(wrapper["questions"][0]["stem"], "Desktop Import");

        assert!(delete_export_for(&runtime.application, &export_id)
            .await
            .expect("delete"));
        assert!(!delete_export_for(&runtime.application, &export_id)
            .await
            .expect("delete again"));
        let error = get_export_for(&runtime.application, &export_id)
            .await
            .expect_err("missing export");
        assert_eq!(error.code, aqb_common::ErrorCode::NotFound.as_i32());
    });
}

#[test]
fn import_command_rejects_missing_bank_before_queueing() {
    let temp = tempdir().expect("tempdir");
    let runtime =
        initialize_desktop_runtime(&temp.path().join("com.aqb.next")).expect("desktop runtime");
    tauri::async_runtime::block_on(async {
        let error = create_import_job_for(
            &runtime.application,
            ImportQuestions {
                bank_id: "missing".to_owned(),
                filename: "questions.json".to_owned(),
                content_base64: STANDARD.encode("[]"),
            },
        )
        .await
        .expect_err("missing bank");
        assert_eq!(error.code, aqb_common::ErrorCode::NotFound.as_i32());
    });
}
