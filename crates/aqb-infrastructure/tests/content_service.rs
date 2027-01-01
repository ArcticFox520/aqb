use std::sync::Arc;

use aqb_application::content::{
    ContentError, ContentService, CreateBank, CreateCategory, CreateKnowledgePoint, CreateQuestion,
    CreateTag, MergeKnowledgePoints, QuestionFilter, ReviewFilter, ReviewQuestion, UpdateBank,
    UpdateCategory, UpdateQuestion, UpdateTag,
};
use aqb_application::Application;
use aqb_domain::content::{
    BankStatus, ChangeType, Difficulty, KnowledgeStatus, Question, QuestionOption, QuestionOrigin,
    QuestionType, ReviewAction, ReviewStatus,
};
use aqb_infrastructure::content::SqliteContentRepository;
use aqb_infrastructure::{DataPaths, Database};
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
    let service = Arc::new(ContentService::new(repository.clone(), repository));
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
