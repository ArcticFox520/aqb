use std::fs;

use aqb_application::content::{
    CreateBank, CreateCategory, CreateQuestion, ExportFormat, ExportQuestions, ImportQuestions,
    QuestionFilter,
};
use aqb_application::Application;
use aqb_common::ErrorCode;
use aqb_desktop_lib::commands_content::{
    create_category_for, create_question_bank_for, create_question_for, delete_question_bank_for,
    delete_question_for, export_questions_for, get_question_bank_for, import_questions_for,
    list_question_banks_for, list_questions_for, save_export_to_dir,
};
use aqb_desktop_lib::initialize_desktop_state;
use aqb_domain::content::{Difficulty, QuestionOption, QuestionType};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use tempfile::{tempdir, TempDir};

fn setup() -> (TempDir, Application) {
    let temp = tempdir().expect("tempdir");
    let state =
        initialize_desktop_state(&temp.path().join("com.aqb.next")).expect("desktop bootstrap");
    (temp, state.application().clone())
}

fn bank_request(name: &str) -> CreateBank {
    CreateBank {
        name: name.to_owned(),
        description: None,
        sort_order: 0,
    }
}

fn question_request(bank_id: &str) -> CreateQuestion {
    CreateQuestion {
        bank_id: bank_id.to_owned(),
        category_id: None,
        question_type: QuestionType::SingleChoice,
        stem: "Desktop question".to_owned(),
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
        answer_json: Some(serde_json::json!("A")),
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
    }
}

#[test]
fn content_commands_map_conflicts_not_found_and_validation() {
    let missing_content = Application::new();
    let unavailable =
        tauri::async_runtime::block_on(list_question_banks_for(&missing_content, None))
            .expect_err("missing content service");
    assert_eq!(unavailable.code, ErrorCode::Unavailable.as_i32());

    let (_temp, app) = setup();
    let bank = tauri::async_runtime::block_on(create_question_bank_for(&app, bank_request("Bank")))
        .expect("create bank");
    let duplicate =
        tauri::async_runtime::block_on(create_question_bank_for(&app, bank_request("Bank")))
            .expect_err("duplicate bank");
    assert_eq!(duplicate.code, ErrorCode::Conflict.as_i32());
    assert!(!duplicate.message.is_empty());
    let invalid =
        tauri::async_runtime::block_on(create_question_bank_for(&app, bank_request("   ")))
            .expect_err("blank bank name");
    assert_eq!(invalid.code, ErrorCode::Validation.as_i32());
    let missing = tauri::async_runtime::block_on(get_question_bank_for(&app, "missing"))
        .expect_err("missing bank");
    assert_eq!(missing.code, ErrorCode::NotFound.as_i32());

    let listed =
        tauri::async_runtime::block_on(list_question_banks_for(&app, None)).expect("list banks");
    assert_eq!(listed.total, 1);

    tauri::async_runtime::block_on(create_category_for(
        &app,
        CreateCategory {
            bank_id: bank.id.clone(),
            parent_id: None,
            name: "Category".to_owned(),
            description: None,
            sort_order: 0,
        },
    ))
    .expect("create category");
    let blocked = tauri::async_runtime::block_on(delete_question_bank_for(&app, &bank.id, 1))
        .expect_err("delete guard");
    assert_eq!(blocked.code, ErrorCode::Conflict.as_i32());

    let question =
        tauri::async_runtime::block_on(create_question_for(&app, question_request(&bank.id)))
            .expect("create question");
    let page = tauri::async_runtime::block_on(list_questions_for(
        &app,
        QuestionFilter {
            bank_id: Some(bank.id.clone()),
            ..QuestionFilter::default()
        },
    ))
    .expect("list questions");
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].id, question.id);

    let stale = tauri::async_runtime::block_on(delete_question_for(&app, &question.id, 99))
        .expect_err("stale delete");
    assert_eq!(stale.code, ErrorCode::Conflict.as_i32());
    let deleted = tauri::async_runtime::block_on(delete_question_for(&app, &question.id, 1))
        .expect("delete question");
    assert!(deleted.deleted);
    let already_deleted =
        tauri::async_runtime::block_on(delete_question_for(&app, &question.id, 2))
            .expect_err("delete missing question");
    assert_eq!(already_deleted.code, ErrorCode::NotFound.as_i32());

    let mut bad_question = question_request(&bank.id);
    bad_question.options.truncate(1);
    let validation = tauri::async_runtime::block_on(create_question_for(&app, bad_question))
        .expect_err("invalid question");
    assert_eq!(validation.code, ErrorCode::Validation.as_i32());
}

#[test]
fn content_commands_proxy_import_and_export() {
    let (_temp, app) = setup();
    let bank =
        tauri::async_runtime::block_on(create_question_bank_for(&app, bank_request("Import Bank")))
            .expect("create bank");

    let payload = br#"[{"type":"true_false","stem":"Desktop import","answer_json":true}]"#;
    let report = tauri::async_runtime::block_on(import_questions_for(
        &app,
        ImportQuestions {
            bank_id: bank.id.clone(),
            filename: "questions.json".to_owned(),
            content_base64: STANDARD.encode(payload),
        },
    ))
    .expect("import");
    assert_eq!(report.imported, 1);
    assert_eq!(report.failed, 0);

    let page = tauri::async_runtime::block_on(list_questions_for(
        &app,
        QuestionFilter {
            bank_id: Some(bank.id.clone()),
            ..QuestionFilter::default()
        },
    ))
    .expect("list questions");
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].stem, "Desktop import");

    let filtered = QuestionFilter {
        bank_id: Some(bank.id.clone()),
        ..QuestionFilter::default()
    };
    let json = tauri::async_runtime::block_on(export_questions_for(
        &app,
        ExportQuestions {
            format: ExportFormat::Json,
            filter: filtered.clone(),
        },
    ))
    .expect("export json");
    assert_eq!(json.mime_type, "application/json");
    assert!(json.filename.ends_with(".json"));
    assert!(!json.content_base64.is_empty());

    let xlsx = tauri::async_runtime::block_on(export_questions_for(
        &app,
        ExportQuestions {
            format: ExportFormat::Xlsx,
            filter: filtered,
        },
    ))
    .expect("export xlsx");
    assert_eq!(
        xlsx.mime_type,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    );
    assert!(xlsx.filename.ends_with(".xlsx"));

    let invalid = tauri::async_runtime::block_on(import_questions_for(
        &app,
        ImportQuestions {
            bank_id: bank.id,
            filename: "questions.txt".to_owned(),
            content_base64: STANDARD.encode(payload),
        },
    ))
    .expect_err("unsupported extension");
    assert_eq!(invalid.code, ErrorCode::Validation.as_i32());
}

#[test]
fn save_export_validates_names_avoids_overwrite_and_decodes_base64() {
    let temp = tempdir().expect("tempdir");
    let directory = temp.path().join("downloads");
    fs::create_dir_all(&directory).expect("downloads dir");

    let first = save_export_to_dir(
        &directory,
        "questions-export-1.json",
        &STANDARD.encode(b"first"),
    )
    .expect("save first");
    assert_eq!(first.filename, "questions-export-1.json");
    assert_eq!(
        fs::read(directory.join("questions-export-1.json")).expect("read first"),
        b"first"
    );

    let second = save_export_to_dir(
        &directory,
        "questions-export-1.json",
        &STANDARD.encode(b"second"),
    )
    .expect("save second");
    assert_eq!(second.filename, "questions-export-1-1.json");
    assert_eq!(
        fs::read(directory.join("questions-export-1-1.json")).expect("read second"),
        b"second"
    );
    assert_eq!(
        fs::read(directory.join("questions-export-1.json")).expect("read original"),
        b"first"
    );

    let third = save_export_to_dir(
        &directory,
        "questions-export-1.json",
        &STANDARD.encode(b"third"),
    )
    .expect("save third");
    assert_eq!(third.filename, "questions-export-1-2.json");

    let without_extension =
        save_export_to_dir(&directory, "export", &STANDARD.encode(b"plain")).expect("save plain");
    assert_eq!(without_extension.filename, "export");
    let duplicate_without_extension =
        save_export_to_dir(&directory, "export", &STANDARD.encode(b"plain again"))
            .expect("save plain again");
    assert_eq!(duplicate_without_extension.filename, "export-1");

    for invalid in [
        "",
        ".",
        "..",
        "../escape.json",
        "a/b.json",
        "a\\b.json",
        "bad\nname.json",
    ] {
        let error = save_export_to_dir(&directory, invalid, &STANDARD.encode(b"x"))
            .expect_err("invalid filename");
        assert_eq!(
            error.code,
            ErrorCode::Validation.as_i32(),
            "filename {invalid:?}"
        );
    }
    assert!(!directory
        .parent()
        .expect("parent")
        .join("escape.json")
        .exists());

    let invalid_base64 =
        save_export_to_dir(&directory, "valid.json", "not base64!!").expect_err("invalid base64");
    assert_eq!(invalid_base64.code, ErrorCode::Validation.as_i32());
}
