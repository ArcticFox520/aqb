use aqb_application::content::{
    NewQuestionRecord, QuestionFilter, QuestionRepository, QuestionSort, QuestionStatusFilter,
    ReviewFilter, SortOrder, TaxonomyRepository, UpdateQuestionRecord,
};
use aqb_application::repositories::RepositoryError;
use aqb_domain::content::{
    ChangeType, Difficulty, NamedRef, QuestionContent, QuestionKnowledgePoint, QuestionOption,
    QuestionOrigin, QuestionSource, QuestionStatus, QuestionType, QuestionVersionSnapshot,
    ReviewAction, ReviewStatus,
};
use aqb_infrastructure::content::SqliteContentRepository;
use aqb_infrastructure::{DataPaths, Database};
use serde_json::json;
use sqlx::FromRow;
use tempfile::tempdir;

async fn setup() -> (tempfile::TempDir, Database, SqliteContentRepository) {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("ensure");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    let repository = SqliteContentRepository::new(database.clone());
    (temp, database, repository)
}

fn options() -> Vec<QuestionOption> {
    vec![
        QuestionOption {
            key: "A".to_owned(),
            text: "Alpha".to_owned(),
        },
        QuestionOption {
            key: "B".to_owned(),
            text: "Beta".to_owned(),
        },
    ]
}

fn content(
    category_id: Option<&str>,
    knowledge_points: &[(&str, bool)],
    tags: &[&str],
) -> QuestionContent {
    let primary = knowledge_points
        .iter()
        .find(|(_, primary)| *primary)
        .map(|(id, _)| (*id).to_owned());
    QuestionContent {
        question_type: QuestionType::SingleChoice,
        stem: "Stem".to_owned(),
        options: options(),
        answer_json: Some(json!("A")),
        reference_answer: None,
        explanation: None,
        difficulty: Difficulty::Medium,
        default_score: 1.0,
        scoring_rubric: Vec::new(),
        category_id: category_id.map(str::to_owned),
        knowledge_point_ids: knowledge_points
            .iter()
            .map(|(id, _)| (*id).to_owned())
            .collect(),
        primary_knowledge_point_id: primary,
        tag_ids: tags.iter().map(|id| (*id).to_owned()).collect(),
        source: QuestionSource::default(),
    }
}

fn snapshot_for(content: &QuestionContent, bank_id: &str) -> QuestionVersionSnapshot {
    QuestionVersionSnapshot {
        snapshot_version: 1,
        bank_id: bank_id.to_owned(),
        category_id: content.category_id.clone(),
        question_type: content.question_type,
        stem: content.stem.clone(),
        options: content.options.clone(),
        answer_json: content.answer_json.clone(),
        reference_answer: content.reference_answer.clone(),
        explanation: content.explanation.clone(),
        difficulty: content.difficulty,
        default_score: content.default_score,
        scoring_rubric: content.scoring_rubric.clone(),
        knowledge_points: content
            .knowledge_point_ids
            .iter()
            .map(|id| QuestionKnowledgePoint {
                id: id.clone(),
                name: id.clone(),
                is_primary: content.primary_knowledge_point_id.as_deref() == Some(id.as_str()),
            })
            .collect(),
        tags: content
            .tag_ids
            .iter()
            .map(|id| NamedRef {
                id: id.clone(),
                name: id.clone(),
            })
            .collect(),
        source: content.source.clone(),
    }
}

fn new_record(
    bank_id: &str,
    content: QuestionContent,
    origin: QuestionOrigin,
    now_ms: i64,
) -> NewQuestionRecord {
    let snapshot = snapshot_for(&content, bank_id);
    NewQuestionRecord {
        bank_id: bank_id.to_owned(),
        content,
        snapshot,
        origin,
        review_status: origin.initial_review_status(),
        ai_generation_job_id: None,
        change_note: None,
        now_ms,
    }
}

fn update_record(
    bank_id: &str,
    content: QuestionContent,
    expected_revision: i64,
    change_type: ChangeType,
    now_ms: i64,
) -> UpdateQuestionRecord {
    let snapshot = snapshot_for(&content, bank_id);
    UpdateQuestionRecord {
        expected_revision,
        content,
        snapshot,
        change_type,
        change_note: Some("changed".to_owned()),
        now_ms,
    }
}

fn is_conflict<T>(result: Result<T, RepositoryError>) -> bool {
    matches!(result, Err(RepositoryError::Conflict(_)))
}

fn is_invalid<T>(result: Result<T, RepositoryError>) -> bool {
    matches!(result, Err(RepositoryError::InvalidData(_)))
}

fn is_not_found<T>(result: Result<T, RepositoryError>) -> bool {
    matches!(result, Err(RepositoryError::NotFound(_)))
}

#[derive(FromRow)]
struct ReviewEventRow {
    action: String,
    from_status: String,
    to_status: String,
    reason: Option<String>,
    created_at: i64,
}

#[tokio::test]
async fn question_crud_creates_version_and_relations() {
    let (_temp, _database, repository) = setup().await;
    let bank = repository
        .create_bank("Bank", None, 0, 100)
        .await
        .expect("bank");
    let root = repository
        .create_category(&bank.id, None, "Root", None, 0, 101)
        .await
        .expect("category");
    let kp_one = repository
        .create_knowledge_point(&bank.id, None, "KP One", None, 0, 102)
        .await
        .expect("kp one");
    let kp_two = repository
        .create_knowledge_point(&bank.id, None, "KP Two", None, 0, 103)
        .await
        .expect("kp two");
    let tag_one = repository.create_tag("Tag One", 104).await.expect("tag");
    let tag_two = repository.create_tag("Tag Two", 105).await.expect("tag");

    let content = content(
        Some(&root.id),
        &[(&kp_one.id, true), (&kp_two.id, false)],
        &[&tag_one.id, &tag_two.id],
    );
    let record = new_record(&bank.id, content, QuestionOrigin::Manual, 200);
    let question = repository.create_question(&record).await.expect("create");

    assert_eq!(question.bank_id, bank.id);
    assert_eq!(question.category_id.as_deref(), Some(root.id.as_str()));
    assert_eq!(question.revision, 1);
    assert_eq!(question.current_version_no, 1);
    assert_eq!(question.review_status, ReviewStatus::Approved);
    assert_eq!(question.status, QuestionStatus::Active);
    assert_eq!(question.knowledge_points.len(), 2);
    assert!(question
        .knowledge_points
        .iter()
        .any(|point| point.id == kp_one.id && point.name == "KP One" && point.is_primary));
    assert!(question
        .knowledge_points
        .iter()
        .any(|point| point.id == kp_two.id && point.name == "KP Two" && !point.is_primary));
    assert_eq!(question.tags.len(), 2);
    assert!(question
        .tags
        .iter()
        .any(|tag| tag.id == tag_one.id && tag.name == "Tag One"));
    assert_eq!(
        repository
            .get_question(&question.id)
            .await
            .expect("get")
            .expect("exists"),
        question
    );

    let versions = repository
        .list_versions(&question.id)
        .await
        .expect("versions");
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].version_no, 1);
    assert_eq!(versions[0].change_type, ChangeType::Create);
    assert_eq!(versions[0].snapshot_version, 1);
    assert_eq!(versions[0].snapshot.stem, "Stem");
    assert_eq!(versions[0].snapshot.knowledge_points.len(), 2);
    assert_eq!(versions[0].snapshot.tags.len(), 2);
    assert_eq!(
        repository
            .get_version(&question.id, 1)
            .await
            .expect("get version")
            .expect("version exists"),
        versions[0]
    );
    assert!(repository
        .get_version(&question.id, 99)
        .await
        .expect("missing version")
        .is_none());
}

#[tokio::test]
async fn updates_require_revision_and_append_versions_with_relations() {
    let (_temp, _database, repository) = setup().await;
    let bank = repository
        .create_bank("Bank", None, 0, 100)
        .await
        .expect("bank");
    let first_category = repository
        .create_category(&bank.id, None, "First", None, 0, 101)
        .await
        .expect("first category");
    let second_category = repository
        .create_category(&bank.id, None, "Second", None, 0, 102)
        .await
        .expect("second category");
    let kp_one = repository
        .create_knowledge_point(&bank.id, None, "KP One", None, 0, 103)
        .await
        .expect("kp one");
    let kp_two = repository
        .create_knowledge_point(&bank.id, None, "KP Two", None, 0, 104)
        .await
        .expect("kp two");
    let tag_one = repository.create_tag("Tag One", 105).await.expect("tag");
    let tag_two = repository.create_tag("Tag Two", 106).await.expect("tag");

    let initial = content(
        Some(&first_category.id),
        &[(&kp_one.id, true)],
        &[&tag_one.id],
    );
    let question = repository
        .create_question(&new_record(&bank.id, initial, QuestionOrigin::Manual, 200))
        .await
        .expect("create");

    let mut next = content(
        Some(&second_category.id),
        &[(&kp_two.id, true)],
        &[&tag_two.id],
    );
    next.stem = "Updated".to_owned();
    next.answer_json = Some(json!("B"));
    next.default_score = 2.0;
    let updated = repository
        .update_question(
            &question.id,
            &update_record(&bank.id, next, 1, ChangeType::Edit, 300),
        )
        .await
        .expect("update");
    assert_eq!(updated.revision, 2);
    assert_eq!(updated.current_version_no, 2);
    assert_eq!(updated.stem, "Updated");
    assert_eq!(updated.default_score, 2.0);
    assert_eq!(
        updated.category_id.as_deref(),
        Some(second_category.id.as_str())
    );
    assert_eq!(updated.knowledge_points.len(), 1);
    assert_eq!(updated.knowledge_points[0].id, kp_two.id);
    assert_eq!(updated.tags.len(), 1);
    assert_eq!(updated.tags[0].id, tag_two.id);

    let versions = repository
        .list_versions(&question.id)
        .await
        .expect("versions");
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0].version_no, 2);
    assert_eq!(versions[0].change_type, ChangeType::Edit);
    assert_eq!(versions[0].snapshot.stem, "Updated");
    assert_eq!(versions[1].version_no, 1);
    assert_eq!(versions[1].snapshot.stem, "Stem");
    assert_eq!(versions[1].snapshot.knowledge_points[0].id, kp_one.id);

    let stale = update_record(&bank.id, content(None, &[], &[]), 1, ChangeType::Edit, 301);
    assert!(is_conflict(
        repository.update_question(&question.id, &stale).await
    ));
}

#[tokio::test]
async fn soft_delete_restore_and_mutations_follow_status() {
    let (_temp, _database, repository) = setup().await;
    let bank = repository
        .create_bank("Bank", None, 0, 100)
        .await
        .expect("bank");
    let question = repository
        .create_question(&new_record(
            &bank.id,
            content(None, &[], &[]),
            QuestionOrigin::Manual,
            200,
        ))
        .await
        .expect("create");

    repository
        .delete_question(&question.id, 1, 300)
        .await
        .expect("delete");
    let deleted = repository
        .get_question(&question.id)
        .await
        .expect("get")
        .expect("deleted row is still readable");
    assert_eq!(deleted.status, QuestionStatus::Archived);
    assert_eq!(deleted.deleted_at, Some(300));
    assert_eq!(deleted.revision, 2);
    let default_list = repository
        .list_questions(&QuestionFilter::default())
        .await
        .expect("list");
    assert_eq!(default_list.total, 0);
    let all = repository
        .list_questions(&QuestionFilter {
            include_deleted: true,
            status: Some(QuestionStatusFilter::All),
            ..QuestionFilter::default()
        })
        .await
        .expect("list all");
    assert_eq!(all.total, 1);

    let update = update_record(&bank.id, content(None, &[], &[]), 2, ChangeType::Edit, 301);
    assert!(is_not_found(
        repository.update_question(&question.id, &update).await
    ));
    assert!(is_not_found(
        repository.delete_question(&question.id, 2, 302).await
    ));

    let restored = repository
        .restore_question(&question.id, 2, 303)
        .await
        .expect("restore");
    assert_eq!(restored.status, QuestionStatus::Active);
    assert_eq!(restored.deleted_at, None);
    assert_eq!(restored.revision, 3);
    assert!(is_conflict(
        repository.restore_question(&question.id, 3, 304).await
    ));
}

#[tokio::test]
async fn list_filters_pagination_search_and_default_review() {
    let (_temp, _database, repository) = setup().await;
    let bank = repository
        .create_bank("Bank", None, 0, 100)
        .await
        .expect("bank");
    let root = repository
        .create_category(&bank.id, None, "Root", None, 0, 101)
        .await
        .expect("root");
    let child = repository
        .create_category(&bank.id, Some(&root.id), "Child", None, 0, 102)
        .await
        .expect("child");
    let kp = repository
        .create_knowledge_point(&bank.id, None, "KP", None, 0, 103)
        .await
        .expect("kp");
    let tag = repository.create_tag("Tag", 104).await.expect("tag");

    let mut first = content(Some(&child.id), &[(&kp.id, true)], &[&tag.id]);
    first.stem = "100% done".to_owned();
    first.difficulty = Difficulty::Easy;
    let q1 = repository
        .create_question(&new_record(&bank.id, first, QuestionOrigin::Manual, 200))
        .await
        .expect("q1");

    let mut pending = content(Some(&root.id), &[], &[]);
    pending.question_type = QuestionType::TrueFalse;
    pending.options = Vec::new();
    pending.answer_json = Some(json!(true));
    pending.stem = "1000 done".to_owned();
    pending.difficulty = Difficulty::Hard;
    let q2 = repository
        .create_question(&new_record(&bank.id, pending, QuestionOrigin::Ai, 201))
        .await
        .expect("q2");
    assert_eq!(q2.review_status, ReviewStatus::PendingReview);

    let mut third = content(None, &[], &[]);
    third.question_type = QuestionType::TrueFalse;
    third.options = Vec::new();
    third.answer_json = Some(json!(true));
    third.stem = "Third".to_owned();
    third.difficulty = Difficulty::Hard;
    let q3 = repository
        .create_question(&new_record(&bank.id, third, QuestionOrigin::Manual, 202))
        .await
        .expect("q3");

    let default_list = repository
        .list_questions(&QuestionFilter::default())
        .await
        .expect("default list");
    assert_eq!(default_list.total, 2);
    assert!(default_list.items.iter().all(|q| q.id != q2.id));

    let all_reviews = repository
        .list_questions(&QuestionFilter {
            review_status: Some(ReviewFilter::All),
            ..QuestionFilter::default()
        })
        .await
        .expect("all reviews");
    assert_eq!(all_reviews.total, 3);

    let pending_only = repository
        .list_questions(&QuestionFilter {
            review_status: Some(ReviewFilter::PendingReview),
            ..QuestionFilter::default()
        })
        .await
        .expect("pending");
    assert_eq!(pending_only.total, 1);
    assert_eq!(pending_only.items[0].id, q2.id);

    let root_subtree = repository
        .list_questions(&QuestionFilter {
            bank_id: Some(bank.id.clone()),
            category_id: Some(root.id.clone()),
            include_subcategories: true,
            review_status: Some(ReviewFilter::All),
            ..QuestionFilter::default()
        })
        .await
        .expect("root subtree");
    assert_eq!(root_subtree.total, 2);
    let root_only = repository
        .list_questions(&QuestionFilter {
            bank_id: Some(bank.id.clone()),
            category_id: Some(root.id.clone()),
            include_subcategories: false,
            review_status: Some(ReviewFilter::All),
            ..QuestionFilter::default()
        })
        .await
        .expect("root only");
    assert_eq!(root_only.total, 1);
    assert_eq!(root_only.items[0].id, q2.id);

    for filter in [
        QuestionFilter {
            bank_id: Some(bank.id.clone()),
            knowledge_point_id: Some(kp.id.clone()),
            ..QuestionFilter::default()
        },
        QuestionFilter {
            bank_id: Some(bank.id.clone()),
            tag_id: Some(tag.id.clone()),
            ..QuestionFilter::default()
        },
        QuestionFilter {
            bank_id: Some(bank.id.clone()),
            difficulty: Some(Difficulty::Easy),
            ..QuestionFilter::default()
        },
        QuestionFilter {
            bank_id: Some(bank.id.clone()),
            question_type: Some(QuestionType::SingleChoice),
            ..QuestionFilter::default()
        },
    ] {
        let result = repository.list_questions(&filter).await.expect("filtered");
        assert_eq!(result.total, 1);
        assert_eq!(result.items[0].id, q1.id);
    }

    let keyword_literal = repository
        .list_questions(&QuestionFilter {
            bank_id: Some(bank.id.clone()),
            q: Some("100%".to_owned()),
            review_status: Some(ReviewFilter::All),
            ..QuestionFilter::default()
        })
        .await
        .expect("literal percent search");
    assert_eq!(keyword_literal.total, 1);
    assert_eq!(keyword_literal.items[0].id, q1.id);

    let ai_filtered = repository
        .list_questions(&QuestionFilter {
            bank_id: Some(bank.id.clone()),
            created_via: Some(QuestionOrigin::Ai),
            review_status: Some(ReviewFilter::All),
            ..QuestionFilter::default()
        })
        .await
        .expect("ai filter");
    assert_eq!(ai_filtered.total, 1);
    assert_eq!(ai_filtered.items[0].id, q2.id);

    let sorted = repository
        .list_questions(&QuestionFilter {
            bank_id: Some(bank.id.clone()),
            sort: QuestionSort::Difficulty,
            order: SortOrder::Asc,
            ..QuestionFilter::default()
        })
        .await
        .expect("sorted");
    assert_eq!(sorted.items[0].id, q1.id);
    assert_eq!(sorted.items[1].id, q3.id);

    let page_one = repository
        .list_questions(&QuestionFilter {
            bank_id: Some(bank.id.clone()),
            page: 1,
            page_size: 1,
            ..QuestionFilter::default()
        })
        .await
        .expect("page one");
    assert_eq!(page_one.total, 2);
    assert_eq!(page_one.items.len(), 1);
    assert_eq!(page_one.items[0].id, q3.id);
    let page_two = repository
        .list_questions(&QuestionFilter {
            bank_id: Some(bank.id.clone()),
            page: 2,
            page_size: 1,
            ..QuestionFilter::default()
        })
        .await
        .expect("page two");
    assert_eq!(page_two.items.len(), 1);
    assert_eq!(page_two.items[0].id, q1.id);
}

#[tokio::test]
async fn review_gate_writes_event_and_requires_pending() {
    let (_temp, _database, repository) = setup().await;
    let bank = repository
        .create_bank("Bank", None, 0, 100)
        .await
        .expect("bank");
    let ai = repository
        .create_question(&new_record(
            &bank.id,
            content(None, &[], &[]),
            QuestionOrigin::Ai,
            200,
        ))
        .await
        .expect("ai question");
    assert_eq!(ai.review_status, ReviewStatus::PendingReview);
    assert!(ai.ai_generated);
    let hidden = repository
        .list_questions(&QuestionFilter {
            bank_id: Some(bank.id.clone()),
            ..QuestionFilter::default()
        })
        .await
        .expect("default list");
    assert_eq!(hidden.total, 0);

    let approved = repository
        .review_question(&ai.id, 1, ReviewAction::Confirm, None, 300)
        .await
        .expect("confirm");
    assert_eq!(approved.review_status, ReviewStatus::Approved);
    assert_eq!(approved.reviewed_at, Some(300));
    assert_eq!(approved.rejected_reason, None);
    assert_eq!(approved.revision, 2);
    assert_eq!(approved.current_version_no, 1);
    assert_eq!(
        repository
            .list_versions(&ai.id)
            .await
            .expect("versions")
            .len(),
        1
    );
    let events = sqlx::query_as::<_, ReviewEventRow>(
        "SELECT action, from_status, to_status, reason, created_at \
         FROM question_review_events WHERE question_id = ? ORDER BY created_at",
    )
    .bind(&ai.id)
    .fetch_all(_database.pool())
    .await
    .expect("events");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].action, "confirm");
    assert_eq!(events[0].from_status, "pending_review");
    assert_eq!(events[0].to_status, "approved");
    assert_eq!(events[0].reason, None);
    assert_eq!(events[0].created_at, 300);
    assert!(is_conflict(
        repository
            .review_question(&ai.id, 2, ReviewAction::Confirm, None, 301)
            .await
    ));

    let second = repository
        .create_question(&new_record(
            &bank.id,
            content(None, &[], &[]),
            QuestionOrigin::Ai,
            302,
        ))
        .await
        .expect("second ai");
    assert!(is_invalid(
        repository
            .review_question(&second.id, 1, ReviewAction::Reject, None, 303)
            .await
    ));
    let rejected = repository
        .review_question(
            &second.id,
            1,
            ReviewAction::Reject,
            Some("  not good  "),
            304,
        )
        .await
        .expect("reject");
    assert_eq!(rejected.review_status, ReviewStatus::Rejected);
    assert_eq!(rejected.rejected_reason.as_deref(), Some("not good"));
    let event = sqlx::query_as::<_, ReviewEventRow>(
        "SELECT action, from_status, to_status, reason, created_at \
         FROM question_review_events WHERE question_id = ? ORDER BY created_at",
    )
    .bind(&second.id)
    .fetch_one(_database.pool())
    .await
    .expect("reject event");
    assert_eq!(event.action, "reject");
    assert_eq!(event.to_status, "rejected");
    assert_eq!(event.reason.as_deref(), Some("not good"));

    let manual = repository
        .create_question(&new_record(
            &bank.id,
            content(None, &[], &[]),
            QuestionOrigin::Manual,
            305,
        ))
        .await
        .expect("manual");
    assert!(is_conflict(
        repository
            .review_question(&manual.id, 1, ReviewAction::Confirm, None, 306)
            .await
    ));

    let mut invalid_ai = new_record(&bank.id, content(None, &[], &[]), QuestionOrigin::Ai, 307);
    invalid_ai.review_status = ReviewStatus::Approved;
    assert!(repository.create_question(&invalid_ai).await.is_err());
}

#[tokio::test]
async fn version_rows_and_document_source_lookup() {
    let (_temp, database, repository) = setup().await;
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
    let source = repository
        .lookup_document_source("doc-1")
        .await
        .expect("lookup")
        .expect("document");
    assert_eq!(source.snapshot.document_id, "doc-1");
    assert_eq!(source.snapshot.title, "Title");
    assert_eq!(source.snapshot.original_filename, "original.pdf");
    assert!(source.snapshot.page_numbers.is_empty());
    assert_eq!(source.page_count, 3);
    sqlx::query("UPDATE documents SET deleted_at = 1 WHERE id = 'doc-1'")
        .execute(database.pool())
        .await
        .expect("soft delete document");
    assert!(repository
        .lookup_document_source("doc-1")
        .await
        .expect("lookup deleted")
        .is_none());

    let bank = repository
        .create_bank("Bank", None, 0, 100)
        .await
        .expect("bank");
    let question = repository
        .create_question(&new_record(
            &bank.id,
            content(None, &[], &[]),
            QuestionOrigin::Manual,
            200,
        ))
        .await
        .expect("question");
    sqlx::query(
        "INSERT INTO question_versions \
         (id, question_id, version_no, snapshot_json, snapshot_version, change_type, created_at) \
         VALUES ('bad-version', ?, 2, '{}', 1, 'edit', 1)",
    )
    .bind(&question.id)
    .execute(database.pool())
    .await
    .expect("insert malformed version");
    assert!(is_invalid(repository.list_versions(&question.id).await));
}
