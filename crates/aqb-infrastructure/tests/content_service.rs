use std::collections::HashSet;
use std::sync::Arc;

use aqb_application::content::{
    ContentError, ContentService, CreateBank, CreateCategory, CreateKnowledgePoint, CreateQuestion,
    CreateTag, ExportFormat, ExportQuestions, ImportQuestions, MergeKnowledgePoints, QuestionCodec,
    QuestionFilter, ReviewFilter, ReviewQuestion, UpdateBank, UpdateCategory, UpdateQuestion,
    UpdateTag,
};
use aqb_application::Application;
use aqb_domain::content::{
    BankStatus, ChangeType, Difficulty, KnowledgeStatus, Question, QuestionOption, QuestionOrigin,
    QuestionType, ReviewAction, ReviewStatus,
};
use aqb_infrastructure::content::{SpreadsheetQuestionCodec, SqliteContentRepository};
use aqb_infrastructure::{DataPaths, Database};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::json;
use tempfile::tempdir;

async fn setup() -> (tempfile::TempDir, Database, Arc<ContentService>) {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("ensure");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    let repository = Arc::new(SqliteContentRepository::new(database.clone()));
    let codec = Arc::new(SpreadsheetQuestionCodec);
    let service = Arc::new(ContentService::new(repository.clone(), repository, codec));
    (temp, database, service)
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
        stem: "Stem".to_owned(),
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
    }
}

fn update_from_question(question: &Question, expected_revision: i64) -> UpdateQuestion {
    UpdateQuestion {
        expected_revision,
        category_id: question.category_id.clone(),
        question_type: question.question_type,
        stem: question.stem.clone(),
        options: question.options.clone(),
        answer_json: question.answer_json.clone(),
        reference_answer: question.reference_answer.clone(),
        explanation: question.explanation.clone(),
        difficulty: question.difficulty,
        default_score: question.default_score,
        scoring_rubric: question.scoring_rubric.clone(),
        knowledge_point_ids: question
            .knowledge_points
            .iter()
            .map(|kp| kp.id.clone())
            .collect(),
        primary_knowledge_point_id: question
            .knowledge_points
            .iter()
            .find(|kp| kp.is_primary)
            .map(|kp| kp.id.clone()),
        tag_ids: question.tags.iter().map(|tag| tag.id.clone()).collect(),
        change_note: None,
    }
}

fn is_validation<T>(result: Result<T, ContentError>) -> bool {
    matches!(result, Err(ContentError::Validation(_)))
}

fn is_conflict<T>(result: Result<T, ContentError>) -> bool {
    matches!(result, Err(ContentError::Conflict(_)))
}

fn is_not_found<T>(result: Result<T, ContentError>) -> bool {
    matches!(result, Err(ContentError::NotFound(_)))
}

#[tokio::test]
async fn service_enforces_revision_conflicts_and_taxonomy_guards() {
    let (_temp, _database, service) = setup().await;
    let bank = service
        .create_bank(CreateBank {
            name: "  Bank  ".to_owned(),
            description: Some("  Description  ".to_owned()),
            sort_order: 0,
        })
        .await
        .expect("create bank");
    assert_eq!(bank.name, "Bank");
    assert_eq!(bank.description.as_deref(), Some("Description"));
    assert!(is_validation(
        service
            .create_bank(CreateBank {
                name: "   ".to_owned(),
                description: None,
                sort_order: 0,
            })
            .await
    ));
    assert!(is_conflict(service.create_bank(bank_request("Bank")).await));

    let renamed = service
        .update_bank(
            &bank.id,
            UpdateBank {
                expected_revision: 1,
                name: "Renamed".to_owned(),
                description: None,
                sort_order: 1,
                status: BankStatus::Archived,
            },
        )
        .await
        .expect("update bank");
    assert_eq!(renamed.revision, 2);
    assert_eq!(renamed.status, BankStatus::Archived);
    assert!(is_conflict(
        service
            .update_bank(
                &bank.id,
                UpdateBank {
                    expected_revision: 1,
                    name: "Stale".to_owned(),
                    description: None,
                    sort_order: 0,
                    status: BankStatus::Active,
                },
            )
            .await
    ));

    let root = service
        .create_category(CreateCategory {
            bank_id: bank.id.clone(),
            parent_id: None,
            name: "Root".to_owned(),
            description: None,
            sort_order: 0,
        })
        .await
        .expect("root");
    let child = service
        .create_category(CreateCategory {
            bank_id: bank.id.clone(),
            parent_id: Some(root.id.clone()),
            name: "Child".to_owned(),
            description: None,
            sort_order: 0,
        })
        .await
        .expect("child");
    assert!(is_conflict(
        service
            .update_category(
                &root.id,
                UpdateCategory {
                    expected_revision: 1,
                    name: "Root".to_owned(),
                    description: None,
                    sort_order: 0,
                    parent_id: Some(child.id.clone()),
                },
            )
            .await
    ));
    assert!(is_conflict(service.delete_bank(&bank.id, 2).await));

    let tag = service
        .create_tag(CreateTag {
            name: "Tag".to_owned(),
        })
        .await
        .expect("tag");
    assert!(is_conflict(
        service
            .create_tag(CreateTag {
                name: "tag".to_owned(),
            })
            .await
    ));
    let other_tag = service
        .create_tag(CreateTag {
            name: "Other".to_owned(),
        })
        .await
        .expect("other tag");
    assert!(is_conflict(
        service
            .update_tag(
                &other_tag.id,
                UpdateTag {
                    expected_revision: 1,
                    name: "TAG".to_owned(),
                },
            )
            .await
    ));
    assert!(is_conflict(service.delete_tag(&tag.id, 99).await));

    let point = service
        .create_knowledge_point(CreateKnowledgePoint {
            bank_id: bank.id.clone(),
            parent_id: None,
            name: "Point".to_owned(),
            description: None,
            sort_order: 0,
        })
        .await
        .expect("point");
    assert!(is_conflict(
        service
            .create_knowledge_point(CreateKnowledgePoint {
                bank_id: bank.id.clone(),
                parent_id: None,
                name: "Point".to_owned(),
                description: None,
                sort_order: 0,
            })
            .await
    ));
    assert!(is_not_found(service.get_knowledge_point("missing").await));

    let app = Application::new().with_content(service.clone());
    assert!(app.content().is_ok());
    let missing = Application::new();
    let error = match missing.content() {
        Err(error) => error,
        Ok(_) => panic!("missing content service must fail"),
    };
    assert_eq!(error.code, aqb_common::ErrorCode::Unavailable);
    assert_eq!(point.bank_id, bank.id);
}

#[tokio::test]
async fn question_updates_create_versions_only_on_content_change() {
    let (_temp, _database, service) = setup().await;
    let bank = service
        .create_bank(bank_request("Bank"))
        .await
        .expect("bank");
    let tag = service
        .create_tag(CreateTag {
            name: "Tag".to_owned(),
        })
        .await
        .expect("tag");
    let mut request = question_request(&bank.id);
    request.tag_ids = vec![tag.id.clone()];
    let question = service
        .create_question(request)
        .await
        .expect("create question");
    assert_eq!(question.revision, 1);
    assert_eq!(question.current_version_no, 1);
    assert_eq!(
        service
            .list_question_versions(&question.id)
            .await
            .expect("versions")
            .items
            .len(),
        1
    );

    service
        .update_tag(
            &tag.id,
            UpdateTag {
                expected_revision: 1,
                name: "Renamed".to_owned(),
            },
        )
        .await
        .expect("rename tag");
    let current = service.get_question(&question.id).await.expect("get");
    assert_eq!(current.tags[0].name, "Renamed");
    let same = service
        .update_question(
            &question.id,
            update_from_question(&current, current.revision),
        )
        .await
        .expect("no-op update");
    assert_eq!(same.revision, current.revision);
    assert_eq!(same.current_version_no, 1);
    assert_eq!(
        service
            .list_question_versions(&question.id)
            .await
            .expect("versions")
            .items
            .len(),
        1
    );

    let mut changed_request = update_from_question(&same, same.revision);
    changed_request.stem = "Changed".to_owned();
    let changed = service
        .update_question(&question.id, changed_request)
        .await
        .expect("changed update");
    assert_eq!(changed.revision, same.revision + 1);
    assert_eq!(changed.current_version_no, 2);
    assert_eq!(changed.stem, "Changed");
    let versions = service
        .list_question_versions(&question.id)
        .await
        .expect("versions");
    assert_eq!(versions.items.len(), 2);
    assert_eq!(versions.items[0].version_no, 2);
    assert_eq!(versions.items[0].change_type, ChangeType::Edit);
    assert_eq!(versions.items[1].version_no, 1);
    assert_eq!(versions.items[1].snapshot.stem, "Stem");

    assert!(is_conflict(
        service
            .update_question(&question.id, update_from_question(&changed, same.revision),)
            .await
    ));
}

#[tokio::test]
async fn version_restore_maps_merged_kps_and_rejects_deleted_tags() {
    let (_temp, _database, service) = setup().await;
    let bank = service
        .create_bank(bank_request("Bank"))
        .await
        .expect("bank");
    let source = service
        .create_knowledge_point(CreateKnowledgePoint {
            bank_id: bank.id.clone(),
            parent_id: None,
            name: "Source".to_owned(),
            description: None,
            sort_order: 0,
        })
        .await
        .expect("source");
    let target = service
        .create_knowledge_point(CreateKnowledgePoint {
            bank_id: bank.id.clone(),
            parent_id: None,
            name: "Target".to_owned(),
            description: None,
            sort_order: 0,
        })
        .await
        .expect("target");
    let tag = service
        .create_tag(CreateTag {
            name: "Tag".to_owned(),
        })
        .await
        .expect("tag");
    let mut request = question_request(&bank.id);
    request.knowledge_point_ids = vec![source.id.clone()];
    request.primary_knowledge_point_id = Some(source.id.clone());
    request.tag_ids = vec![tag.id.clone()];
    let question = service.create_question(request).await.expect("question");
    assert_eq!(question.knowledge_points[0].id, source.id);

    let merged = service
        .merge_knowledge_points(
            &source.id,
            MergeKnowledgePoints {
                target_id: target.id.clone(),
                source_expected_revision: 1,
                target_expected_revision: 1,
            },
        )
        .await
        .expect("merge");
    assert_eq!(merged.status, KnowledgeStatus::Merged);
    let current = service.get_question(&question.id).await.expect("get");
    assert_eq!(current.knowledge_points[0].id, target.id);

    let restored = service
        .restore_question_version(&question.id, 1, current.revision)
        .await
        .expect("restore version");
    assert_eq!(restored.knowledge_points.len(), 1);
    assert_eq!(restored.knowledge_points[0].id, target.id);
    assert_eq!(restored.current_version_no, 2);
    let versions = service
        .list_question_versions(&question.id)
        .await
        .expect("versions");
    assert_eq!(versions.items.len(), 2);
    assert_eq!(versions.items[0].change_type, ChangeType::Restore);
    assert_eq!(versions.items[0].snapshot.knowledge_points[0].id, target.id);

    service.delete_tag(&tag.id, 1).await.expect("delete tag");
    assert!(is_validation(
        service
            .restore_question_version(&question.id, 1, restored.revision)
            .await
    ));
}

#[tokio::test]
async fn soft_restore_revalidates_current_references() {
    let (_temp, _database, service) = setup().await;
    let bank = service
        .create_bank(bank_request("Bank"))
        .await
        .expect("bank");
    let category = service
        .create_category(CreateCategory {
            bank_id: bank.id.clone(),
            parent_id: None,
            name: "Category".to_owned(),
            description: None,
            sort_order: 0,
        })
        .await
        .expect("category");
    let mut request = question_request(&bank.id);
    request.category_id = Some(category.id.clone());
    let question = service.create_question(request).await.expect("question");
    service
        .delete_question(&question.id, 1)
        .await
        .expect("delete question");
    service
        .delete_category(&category.id, 1)
        .await
        .expect("delete category");
    assert!(is_validation(
        service.restore_question(&question.id, 2).await
    ));
}

#[tokio::test]
async fn ai_questions_stay_pending_until_reviewed() {
    let (_temp, database, service) = setup().await;
    sqlx::query(
        "INSERT INTO ai_generation_jobs \
         (id, task_type, status, params_json, created_at, updated_at) \
         VALUES ('job-1', 'question_generation', 'succeeded', '{}', 1, 1)",
    )
    .execute(database.pool())
    .await
    .expect("insert ai generation job");
    let bank = service
        .create_bank(bank_request("Bank"))
        .await
        .expect("bank");
    let ai = service
        .create_ai_question(question_request(&bank.id), Some("job-1".to_owned()))
        .await
        .expect("ai question");
    assert_eq!(ai.review_status, ReviewStatus::PendingReview);
    assert_eq!(ai.created_via, QuestionOrigin::Ai);
    assert!(ai.ai_generated);
    assert_eq!(ai.ai_generation_job_id.as_deref(), Some("job-1"));
    let default_list = service
        .list_questions(&QuestionFilter {
            bank_id: Some(bank.id.clone()),
            ..QuestionFilter::default()
        })
        .await
        .expect("default list");
    assert_eq!(default_list.total, 0);
    let all_list = service
        .list_questions(&QuestionFilter {
            bank_id: Some(bank.id.clone()),
            review_status: Some(ReviewFilter::All),
            ..QuestionFilter::default()
        })
        .await
        .expect("all list");
    assert_eq!(all_list.total, 1);

    assert!(is_validation(
        service
            .review_question(
                &ai.id,
                ReviewQuestion {
                    expected_revision: 1,
                    action: ReviewAction::Reject,
                    reason: None,
                },
            )
            .await
    ));
    let rejected = service
        .review_question(
            &ai.id,
            ReviewQuestion {
                expected_revision: 1,
                action: ReviewAction::Reject,
                reason: Some("  bad  ".to_owned()),
            },
        )
        .await
        .expect("reject");
    assert_eq!(rejected.review_status, ReviewStatus::Rejected);
    assert_eq!(rejected.rejected_reason.as_deref(), Some("bad"));
    assert_eq!(rejected.revision, 2);
    assert_eq!(rejected.current_version_no, 1);
    let events: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM question_review_events WHERE question_id = ?")
            .bind(&ai.id)
            .fetch_one(database.pool())
            .await
            .expect("event count");
    assert_eq!(events, 1);
    assert!(is_conflict(
        service
            .review_question(
                &ai.id,
                ReviewQuestion {
                    expected_revision: 2,
                    action: ReviewAction::Confirm,
                    reason: None,
                },
            )
            .await
    ));

    let manual = service
        .create_question(question_request(&bank.id))
        .await
        .expect("manual");
    assert_eq!(manual.review_status, ReviewStatus::Approved);
    assert!(is_conflict(
        service
            .review_question(
                &manual.id,
                ReviewQuestion {
                    expected_revision: 1,
                    action: ReviewAction::Confirm,
                    reason: None,
                },
            )
            .await
    ));

    let second_ai = service
        .create_ai_question(question_request(&bank.id), None)
        .await
        .expect("second ai");
    let confirmed = service
        .review_question(
            &second_ai.id,
            ReviewQuestion {
                expected_revision: 1,
                action: ReviewAction::Confirm,
                reason: None,
            },
        )
        .await
        .expect("confirm");
    assert_eq!(confirmed.review_status, ReviewStatus::Approved);
    assert!(confirmed.reviewed_at.is_some());
    let default_list = service
        .list_questions(&QuestionFilter {
            bank_id: Some(bank.id.clone()),
            ..QuestionFilter::default()
        })
        .await
        .expect("default list after review");
    assert_eq!(default_list.total, 2);
}

#[tokio::test]
async fn source_document_snapshot_is_generated_and_immutable_on_edit() {
    let (_temp, database, service) = setup().await;
    sqlx::query(
        "INSERT INTO documents \
         (id, title, original_filename, stored_filename, relative_path, file_ext, mime_type, \
          size_bytes, sha256, status, page_count, parsed_page_count, ocr_page_count, \
          created_at, updated_at) \
         VALUES ('doc-1', 'Title', 'original.pdf', 'stored.pdf', 'uploads/stored.pdf', 'pdf', \
                 'application/pdf', 10, 'abc', 'uploaded', 3, 0, 0, 1, 1)",
    )
    .execute(database.pool())
    .await
    .expect("insert document");
    let bank = service
        .create_bank(bank_request("Bank"))
        .await
        .expect("bank");
    let mut request = question_request(&bank.id);
    request.source_document_id = Some("doc-1".to_owned());
    request.source_page_numbers = vec![2, 1, 2];
    request.source_excerpt = Some("  excerpt  ".to_owned());
    let question = service.create_question(request).await.expect("question");
    let source_snapshot = question.source.snapshot.as_ref().expect("source snapshot");
    assert_eq!(source_snapshot.document_id, "doc-1");
    assert_eq!(source_snapshot.title, "Title");
    assert_eq!(source_snapshot.original_filename, "original.pdf");
    assert_eq!(source_snapshot.page_numbers, vec![1, 2]);
    assert_eq!(question.source.excerpt.as_deref(), Some("excerpt"));

    let mut update = update_from_question(&question, 1);
    update.stem = "Changed".to_owned();
    let updated = service
        .update_question(&question.id, update)
        .await
        .expect("update");
    assert_eq!(updated.source, question.source);

    sqlx::query("UPDATE documents SET deleted_at = 1 WHERE id = 'doc-1'")
        .execute(database.pool())
        .await
        .expect("soft delete document");
    let mut second = question_request(&bank.id);
    second.source_document_id = Some("doc-1".to_owned());
    assert!(is_validation(service.create_question(second).await));
}

fn import_request(bank_id: &str, filename: &str, content_base64: String) -> ImportQuestions {
    ImportQuestions {
        bank_id: bank_id.to_owned(),
        filename: filename.to_owned(),
        content_base64,
    }
}

fn base64_json(value: &serde_json::Value) -> String {
    STANDARD.encode(serde_json::to_vec(value).expect("json bytes"))
}

#[tokio::test]
async fn import_forces_target_bank_approved_import_and_preserves_row_errors() {
    let (_temp, _database, service) = setup().await;
    let target = service
        .create_bank(bank_request("Target"))
        .await
        .expect("target bank");
    let other = service
        .create_bank(bank_request("Other"))
        .await
        .expect("other bank");
    let payload = json!([
        {
            "id": "input-id",
            "bank_id": other.id,
            "review_status": "rejected",
            "current_version_no": 99,
            "type": "single_choice",
            "stem": "Imported",
            "options": [
                {"key": "A", "text": "Alpha"},
                {"key": "B", "text": "Beta"}
            ],
            "answer_json": "A"
        },
        {
            "type": "single_choice",
            "stem": "Broken",
            "options": [{"key": "A", "text": "Alpha"}],
            "answer_json": "A"
        }
    ]);
    let report = service
        .import_questions(import_request(
            &target.id,
            "questions.json",
            base64_json(&payload),
        ))
        .await
        .expect("import report");
    assert_eq!(report.imported, 1);
    assert_eq!(report.failed, 1);
    assert_eq!(report.errors.len(), 1);
    assert_eq!(report.errors[0].row, 2);
    assert!(!report.errors[0].message.is_empty());

    let target_questions = service
        .list_questions(&QuestionFilter {
            bank_id: Some(target.id.clone()),
            ..QuestionFilter::default()
        })
        .await
        .expect("target questions");
    assert_eq!(target_questions.total, 1);
    let question = &target_questions.items[0];
    assert_eq!(question.bank_id, target.id);
    assert_eq!(question.review_status, ReviewStatus::Approved);
    assert_eq!(question.created_via, QuestionOrigin::Import);
    assert_eq!(question.current_version_no, 1);
    let versions = service
        .list_question_versions(&question.id)
        .await
        .expect("versions");
    assert_eq!(versions.total, 1);
    assert_eq!(versions.items[0].change_type, ChangeType::Import);

    let other_questions = service
        .list_questions(&QuestionFilter {
            bank_id: Some(other.id.clone()),
            ..QuestionFilter::default()
        })
        .await
        .expect("other questions");
    assert_eq!(other_questions.total, 0);
}

#[tokio::test]
async fn import_resolves_category_kp_paths_and_creates_tags() {
    let (_temp, _database, service) = setup().await;
    let bank = service
        .create_bank(bank_request("Bank"))
        .await
        .expect("bank");
    let root_category = service
        .create_category(CreateCategory {
            bank_id: bank.id.clone(),
            parent_id: None,
            name: "Algebra".to_owned(),
            description: None,
            sort_order: 0,
        })
        .await
        .expect("root category");
    let child_category = service
        .create_category(CreateCategory {
            bank_id: bank.id.clone(),
            parent_id: Some(root_category.id.clone()),
            name: "Matrix".to_owned(),
            description: None,
            sort_order: 0,
        })
        .await
        .expect("child category");
    let root_point = service
        .create_knowledge_point(CreateKnowledgePoint {
            bank_id: bank.id.clone(),
            parent_id: None,
            name: "Math".to_owned(),
            description: None,
            sort_order: 0,
        })
        .await
        .expect("root point");
    let child_point = service
        .create_knowledge_point(CreateKnowledgePoint {
            bank_id: bank.id.clone(),
            parent_id: Some(root_point.id.clone()),
            name: "Matrix".to_owned(),
            description: None,
            sort_order: 0,
        })
        .await
        .expect("child point");
    let payload = json!([
        {
            "type": "single_choice",
            "stem": "By paths",
            "options": [
                {"key": "A", "text": "Alpha"},
                {"key": "B", "text": "Beta"}
            ],
            "answer_json": "A",
            "category_path": "Algebra/Matrix",
            "knowledge_point_paths": ["Math/Matrix"],
            "tag_names": ["重点", "考试"]
        },
        {
            "type": "true_false",
            "stem": "Legacy id",
            "answer_json": true,
            "knowledge_point_paths": [format!("旧名({})", child_point.id)],
            "tag_names": ["重点"]
        },
        {
            "type": "true_false",
            "stem": "Bad references",
            "answer_json": true,
            "knowledge_point_paths": ["Missing"],
            "tag_names": ["不应创建"]
        }
    ]);
    let report = service
        .import_questions(import_request(
            &bank.id,
            "questions.json",
            base64_json(&payload),
        ))
        .await
        .expect("import report");
    assert_eq!(report.imported, 2);
    assert_eq!(report.failed, 1);
    assert_eq!(report.errors.len(), 1);
    assert_eq!(report.errors[0].row, 3);

    let questions = service
        .list_questions(&QuestionFilter {
            bank_id: Some(bank.id.clone()),
            ..QuestionFilter::default()
        })
        .await
        .expect("questions");
    assert_eq!(questions.total, 2);
    let by_paths = questions
        .items
        .iter()
        .find(|question| question.stem == "By paths")
        .expect("path question");
    assert_eq!(
        by_paths.category_id.as_deref(),
        Some(child_category.id.as_str())
    );
    assert_eq!(by_paths.knowledge_points.len(), 1);
    assert_eq!(by_paths.knowledge_points[0].id, child_point.id);
    let names: HashSet<&str> = by_paths.tags.iter().map(|tag| tag.name.as_str()).collect();
    assert_eq!(names, HashSet::from(["重点", "考试"]));

    let legacy = questions
        .items
        .iter()
        .find(|question| question.stem == "Legacy id")
        .expect("legacy question");
    assert_eq!(legacy.knowledge_points.len(), 1);
    assert_eq!(legacy.knowledge_points[0].id, child_point.id);

    let tags = service.list_tags().await.expect("tags");
    assert_eq!(tags.total, 2);
    assert!(tags.items.iter().any(|tag| tag.name == "重点"));
    assert!(tags.items.iter().any(|tag| tag.name == "考试"));
    assert!(!tags.items.iter().any(|tag| tag.name == "不应创建"));
}

#[tokio::test]
async fn import_rejects_empty_unsupported_oversized_inputs() {
    let (_temp, _database, service) = setup().await;
    let bank = service
        .create_bank(bank_request("Bank"))
        .await
        .expect("bank");

    let missing_bank = service
        .import_questions(import_request(
            "missing-bank",
            "questions.json",
            STANDARD.encode("[]"),
        ))
        .await;
    assert!(is_not_found(missing_bank));

    for (filename, content_base64) in [
        ("questions.json", String::new()),
        ("questions.txt", STANDARD.encode("[]")),
        ("questions.json", STANDARD.encode("[]")),
        ("questions.json", STANDARD.encode("not json")),
        (
            "questions.json",
            base64_json(&json!({"format": "aqb-questions"})),
        ),
    ] {
        let result = service
            .import_questions(import_request(&bank.id, filename, content_base64))
            .await;
        assert!(
            is_validation(result),
            "{filename} should fail import validation"
        );
    }

    let rows: Vec<serde_json::Value> = (0..5001)
        .map(|index| {
            json!({
                "type": "true_false",
                "stem": format!("row {index}"),
                "answer_json": true
            })
        })
        .collect();
    let too_many = service
        .import_questions(import_request(
            &bank.id,
            "too-many.json",
            base64_json(&serde_json::Value::Array(rows)),
        ))
        .await;
    assert!(is_validation(too_many));

    let oversized = vec![b' '; 10 * 1024 * 1024 + 1];
    let too_large = service
        .import_questions(import_request(
            &bank.id,
            "oversized.json",
            STANDARD.encode(oversized),
        ))
        .await;
    assert!(is_validation(too_large));
}

#[tokio::test]
async fn export_roundtrips_json_and_xlsx_and_enforces_row_limit() {
    let (_temp, database, service) = setup().await;
    let bank = service
        .create_bank(bank_request("Export Bank"))
        .await
        .expect("bank");
    let root_category = service
        .create_category(CreateCategory {
            bank_id: bank.id.clone(),
            parent_id: None,
            name: "Cat".to_owned(),
            description: None,
            sort_order: 0,
        })
        .await
        .expect("root category");
    let child_category = service
        .create_category(CreateCategory {
            bank_id: bank.id.clone(),
            parent_id: Some(root_category.id.clone()),
            name: "Child".to_owned(),
            description: None,
            sort_order: 0,
        })
        .await
        .expect("child category");
    let point = service
        .create_knowledge_point(CreateKnowledgePoint {
            bank_id: bank.id.clone(),
            parent_id: None,
            name: "Point".to_owned(),
            description: None,
            sort_order: 0,
        })
        .await
        .expect("point");
    let tag = service
        .create_tag(CreateTag {
            name: "Tag".to_owned(),
        })
        .await
        .expect("tag");

    let mut request = question_request(&bank.id);
    request.stem = "Exportable".to_owned();
    request.options = vec![
        QuestionOption {
            key: "X".to_owned(),
            text: "First".to_owned(),
        },
        QuestionOption {
            key: "Y".to_owned(),
            text: "Second".to_owned(),
        },
    ];
    request.answer_json = Some(json!("X"));
    request.reference_answer = Some("Ref".to_owned());
    request.category_id = Some(child_category.id.clone());
    request.knowledge_point_ids = vec![point.id.clone()];
    request.primary_knowledge_point_id = Some(point.id.clone());
    request.tag_ids = vec![tag.id.clone()];
    request.source_page_numbers = vec![2, 4];
    request.source_excerpt = Some("Excerpt".to_owned());
    service
        .create_question(request)
        .await
        .expect("exportable question");

    let mut ai_request = question_request(&bank.id);
    ai_request.stem = "Pending AI".to_owned();
    service
        .create_ai_question(ai_request, None)
        .await
        .expect("pending ai question");

    let default_filter = QuestionFilter {
        bank_id: Some(bank.id.clone()),
        ..QuestionFilter::default()
    };
    let exported = service
        .export_questions(ExportQuestions {
            format: ExportFormat::Json,
            filter: default_filter.clone(),
        })
        .await
        .expect("export json");
    assert_eq!(exported.mime_type, "application/json");
    assert!(exported.filename.starts_with("questions-export-"));
    assert!(exported.filename.ends_with(".json"));
    let bytes = STANDARD
        .decode(&exported.content_base64)
        .expect("decode base64");
    let wrapper: serde_json::Value = serde_json::from_slice(&bytes).expect("export json");
    assert_eq!(wrapper["format"], "aqb-questions");
    assert_eq!(wrapper["format_version"], 2);
    let exported_questions = wrapper["questions"].as_array().expect("questions");
    assert_eq!(exported_questions.len(), 1);
    assert_eq!(exported_questions[0]["stem"], "Exportable");
    assert_eq!(exported_questions[0]["options"][0]["key"], "X");
    assert_eq!(exported_questions[0]["category_path"], "Cat/Child");
    assert_eq!(exported_questions[0]["knowledge_point_paths"][0], "Point");
    assert_eq!(exported_questions[0]["tag_names"][0], "Tag");

    let all_filter = QuestionFilter {
        bank_id: Some(bank.id.clone()),
        review_status: Some(ReviewFilter::All),
        ..QuestionFilter::default()
    };
    let exported_all = service
        .export_questions(ExportQuestions {
            format: ExportFormat::Json,
            filter: all_filter.clone(),
        })
        .await
        .expect("export all json");
    let all_bytes = STANDARD
        .decode(&exported_all.content_base64)
        .expect("decode all base64");
    let all_wrapper: serde_json::Value =
        serde_json::from_slice(&all_bytes).expect("all export json");
    assert_eq!(
        all_wrapper["questions"]
            .as_array()
            .expect("all questions")
            .len(),
        2
    );

    let xlsx = service
        .export_questions(ExportQuestions {
            format: ExportFormat::Xlsx,
            filter: all_filter,
        })
        .await
        .expect("export xlsx");
    assert_eq!(
        xlsx.mime_type,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    );
    assert!(xlsx.filename.ends_with(".xlsx"));
    let xlsx_bytes = STANDARD
        .decode(&xlsx.content_base64)
        .expect("decode xlsx base64");
    let codec = SpreadsheetQuestionCodec;
    let rows = codec
        .decode("questions.xlsx", &xlsx_bytes)
        .expect("decode exported xlsx");
    assert_eq!(rows.len(), 2);
    let exported_question = rows
        .iter()
        .find_map(|row| match &row.payload {
            Ok(payload) if payload.stem == "Exportable" => Some(payload),
            _ => None,
        })
        .expect("exported xlsx question");
    assert_eq!(exported_question.options[0].key, "X");
    assert_eq!(exported_question.answer_json, Some(json!("X")));
    assert_eq!(exported_question.reference_answer.as_deref(), Some("Ref"));
    assert_eq!(
        exported_question.category_path.as_deref(),
        Some("Cat/Child")
    );
    assert_eq!(exported_question.knowledge_point_paths, vec!["Point"]);
    assert_eq!(exported_question.tag_names, vec!["Tag"]);
    assert_eq!(exported_question.source_page_numbers, vec![2, 4]);
    assert_eq!(exported_question.source_excerpt.as_deref(), Some("Excerpt"));

    let big_bank = service
        .create_bank(bank_request("Big Bank"))
        .await
        .expect("big bank");
    sqlx::query(
        "WITH RECURSIVE seq(n) AS ( \
             SELECT 1 UNION ALL SELECT n + 1 FROM seq WHERE n < 5001 \
         ) \
         INSERT INTO questions \
         (id, bank_id, type, stem, difficulty, default_score, review_status, status, \
          created_via, ai_generated, current_version_no, created_at, updated_at) \
         SELECT 'bulk-' || n, ?, 'true_false', 'Bulk ' || n, 'medium', 1.0, \
                'approved', 'active', 'manual', 0, 1, 100 + n, 100 + n \
         FROM seq",
    )
    .bind(&big_bank.id)
    .execute(database.pool())
    .await
    .expect("bulk insert questions");
    let too_many = service
        .export_questions(ExportQuestions {
            format: ExportFormat::Json,
            filter: QuestionFilter {
                bank_id: Some(big_bank.id.clone()),
                ..QuestionFilter::default()
            },
        })
        .await;
    assert!(is_validation(too_many));
}
