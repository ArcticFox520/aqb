use aqb_application::content::{CategoryFilter, KnowledgePointFilter, TaxonomyRepository};
use aqb_application::repositories::RepositoryError;
use aqb_domain::content::{BankStatus, KnowledgeStatus};
use aqb_infrastructure::content::SqliteContentRepository;
use aqb_infrastructure::{DataPaths, Database};
use sqlx::Row;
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

async fn link_question_kp(
    database: &Database,
    id: &str,
    question_id: &str,
    knowledge_point_id: &str,
    is_primary: i64,
) {
    sqlx::query(
        "INSERT INTO question_knowledge_points \
         (id, question_id, knowledge_point_id, is_primary, created_at) \
         VALUES (?, ?, ?, ?, 1)",
    )
    .bind(id)
    .bind(question_id)
    .bind(knowledge_point_id)
    .bind(is_primary)
    .execute(database.pool())
    .await
    .expect("link question knowledge point");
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

#[tokio::test]
async fn banks_enforce_unique_names_revisions_status_and_delete_guards() {
    let (_temp, _database, repository) = setup().await;
    assert!(repository.list_banks(None).await.expect("list").is_empty());

    let bank = repository
        .create_bank("Bank 1", Some("first"), 0, 100)
        .await
        .expect("create bank");
    assert_eq!(bank.revision, 1);
    assert_eq!(bank.status, BankStatus::Active);
    assert!(is_conflict(
        repository.create_bank("Bank 1", None, 0, 101).await
    ));
    let second = repository
        .create_bank("Bank 2", None, 0, 102)
        .await
        .expect("second bank");

    let updated = repository
        .update_bank(
            &bank.id,
            1,
            "Bank One",
            Some("changed"),
            5,
            BankStatus::Archived,
            200,
        )
        .await
        .expect("update");
    assert_eq!(updated.revision, 2);
    assert_eq!(updated.name, "Bank One");
    assert_eq!(updated.status, BankStatus::Archived);
    assert!(is_conflict(
        repository
            .update_bank(&bank.id, 1, "Again", None, 0, BankStatus::Active, 201,)
            .await
    ));

    let archived = repository
        .list_banks(Some(BankStatus::Archived))
        .await
        .expect("archived");
    assert_eq!(archived.len(), 1);
    let active = repository
        .list_banks(Some(BankStatus::Active))
        .await
        .expect("active");
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].id, second.id);

    let category = repository
        .create_category(&bank.id, None, "Root", None, 0, 300)
        .await
        .expect("category");
    assert!(is_conflict(repository.delete_bank(&bank.id, 2, 400).await));
    repository
        .delete_category(&category.id, 1, 401)
        .await
        .expect("delete category");
    repository
        .delete_bank(&bank.id, 2, 402)
        .await
        .expect("delete bank");
    assert!(repository.get_bank(&bank.id).await.expect("get").is_none());
    assert!(is_not_found(repository.delete_bank(&bank.id, 2, 403).await));
}

#[tokio::test]
async fn categories_enforce_tree_rules_uniqueness_and_delete_guards() {
    let (_temp, database, repository) = setup().await;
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
    assert!(is_conflict(
        repository
            .create_category(&bank.id, None, "Root", None, 0, 103)
            .await
    ));
    assert!(is_conflict(
        repository
            .create_category(&bank.id, Some(&root.id), "Child", None, 0, 104)
            .await
    ));

    let other_bank = repository
        .create_bank("Other", None, 0, 105)
        .await
        .expect("other bank");
    assert!(is_invalid(
        repository
            .create_category(&other_bank.id, Some(&root.id), "Cross", None, 0, 106)
            .await
    ));
    assert!(is_conflict(
        repository
            .update_category(&root.id, 1, "Root", None, 0, Some(&child.id), 107)
            .await
    ));
    let moved = repository
        .update_category(&child.id, 1, "Renamed Child", None, 1, Some(&root.id), 108)
        .await
        .expect("rename child");
    assert_eq!(moved.revision, 2);
    assert_eq!(moved.name, "Renamed Child");

    let in_bank = repository
        .list_categories(&CategoryFilter {
            bank_id: Some(bank.id.clone()),
            parent_id: None,
        })
        .await
        .expect("list bank categories");
    assert_eq!(in_bank.len(), 2);
    let children = repository
        .list_categories(&CategoryFilter {
            bank_id: Some(bank.id.clone()),
            parent_id: Some(root.id.clone()),
        })
        .await
        .expect("list children");
    assert_eq!(children.len(), 1);

    assert!(is_conflict(
        repository.delete_category(&root.id, 1, 200).await
    ));
    insert_question(&database, "q1", &bank.id, Some(&child.id)).await;
    assert!(is_conflict(
        repository.delete_category(&child.id, 2, 201).await
    ));
    sqlx::query("UPDATE questions SET status = 'archived', deleted_at = 1 WHERE id = 'q1'")
        .execute(database.pool())
        .await
        .expect("soft delete question");
    repository
        .delete_category(&child.id, 2, 202)
        .await
        .expect("delete child");
    repository
        .delete_category(&root.id, 1, 203)
        .await
        .expect("delete root");
    assert!(repository
        .get_category(&child.id)
        .await
        .expect("get")
        .is_none());
}

#[tokio::test]
async fn knowledge_points_tree_merge_links_children_and_primary_flag() {
    let (_temp, database, repository) = setup().await;
    let bank = repository
        .create_bank("Bank", None, 0, 100)
        .await
        .expect("bank");
    let other_bank = repository
        .create_bank("Other", None, 0, 101)
        .await
        .expect("other bank");
    let source = repository
        .create_knowledge_point(&bank.id, None, "Source", None, 0, 102)
        .await
        .expect("source");
    let source_child = repository
        .create_knowledge_point(&bank.id, Some(&source.id), "Source Child", None, 0, 103)
        .await
        .expect("source child");
    let target = repository
        .create_knowledge_point(&bank.id, None, "Target", None, 0, 104)
        .await
        .expect("target");
    let target_child = repository
        .create_knowledge_point(&bank.id, Some(&target.id), "Target Child", None, 0, 105)
        .await
        .expect("target child");
    let other = repository
        .create_knowledge_point(&other_bank.id, None, "Other KP", None, 0, 106)
        .await
        .expect("other kp");

    assert!(is_conflict(
        repository
            .create_knowledge_point(&bank.id, None, "Source", None, 0, 107)
            .await
    ));
    assert!(is_conflict(
        repository
            .create_knowledge_point(&bank.id, Some(&source.id), "Source Child", None, 0, 108)
            .await
    ));
    assert!(is_invalid(
        repository
            .create_knowledge_point(&other_bank.id, Some(&source.id), "Cross", None, 0, 109)
            .await
    ));
    assert!(is_conflict(
        repository
            .update_knowledge_point(
                &source.id,
                1,
                "Source",
                None,
                0,
                Some(&source_child.id),
                110,
            )
            .await
    ));

    insert_question(&database, "q1", &bank.id, None).await;
    insert_question(&database, "q2", &bank.id, None).await;
    link_question_kp(&database, "qkp1", "q1", &source.id, 1).await;
    link_question_kp(&database, "qkp2", "q2", &source.id, 0).await;
    link_question_kp(&database, "qkp3", "q2", &target.id, 1).await;

    assert!(is_conflict(
        repository
            .merge_knowledge_points(&source.id, &source.id, 1, 1, 200)
            .await
    ));
    assert!(is_conflict(
        repository
            .merge_knowledge_points(&source.id, &source_child.id, 1, 1, 201)
            .await
    ));
    assert!(is_invalid(
        repository
            .merge_knowledge_points(&source.id, &other.id, 1, 1, 202)
            .await
    ));

    let merged = repository
        .merge_knowledge_points(&source.id, &target.id, 1, 1, 203)
        .await
        .expect("merge");
    assert_eq!(merged.status, KnowledgeStatus::Merged);
    assert_eq!(merged.merged_into_id.as_deref(), Some(target.id.as_str()));
    assert_eq!(merged.revision, 2);

    let target_after = repository
        .get_knowledge_point(&target.id)
        .await
        .expect("get target")
        .expect("target exists");
    assert_eq!(target_after.revision, 2);
    let source_child_after = repository
        .get_knowledge_point(&source_child.id)
        .await
        .expect("get child")
        .expect("child exists");
    assert_eq!(
        source_child_after.parent_id.as_deref(),
        Some(target.id.as_str())
    );
    let target_child_after = repository
        .get_knowledge_point(&target_child.id)
        .await
        .expect("get target child")
        .expect("target child exists");
    assert_eq!(
        target_child_after.parent_id.as_deref(),
        Some(target.id.as_str())
    );

    let q1_links: Vec<(String, i64)> = sqlx::query_as(
        "SELECT knowledge_point_id, is_primary FROM question_knowledge_points \
         WHERE question_id = 'q1'",
    )
    .fetch_all(database.pool())
    .await
    .expect("q1 links");
    assert_eq!(q1_links, vec![(target.id.clone(), 1)]);
    let q2_links: Vec<(String, i64)> = sqlx::query_as(
        "SELECT knowledge_point_id, is_primary FROM question_knowledge_points \
         WHERE question_id = 'q2' ORDER BY knowledge_point_id",
    )
    .fetch_all(database.pool())
    .await
    .expect("q2 links");
    assert_eq!(q2_links, vec![(target.id.clone(), 1)]);
    assert!(is_conflict(
        repository
            .update_knowledge_point(&source.id, 2, "Merged Edit", None, 0, None, 204)
            .await
    ));

    let active = repository
        .list_knowledge_points(&KnowledgePointFilter {
            bank_id: Some(bank.id.clone()),
            status: Some(KnowledgeStatus::Active),
            ..KnowledgePointFilter::default()
        })
        .await
        .expect("active points");
    assert!(active.iter().all(|point| point.id != source.id));
    let merged_points = repository
        .list_knowledge_points(&KnowledgePointFilter {
            bank_id: Some(bank.id.clone()),
            status: Some(KnowledgeStatus::Merged),
            ..KnowledgePointFilter::default()
        })
        .await
        .expect("merged points");
    assert_eq!(merged_points.len(), 1);

    let child_conflict_source = repository
        .create_knowledge_point(&bank.id, None, "Conflict Source", None, 0, 300)
        .await
        .expect("conflict source");
    let child_conflict_target = repository
        .create_knowledge_point(&bank.id, None, "Conflict Target", None, 0, 301)
        .await
        .expect("conflict target");
    repository
        .create_knowledge_point(
            &bank.id,
            Some(&child_conflict_source.id),
            "Duplicate",
            None,
            0,
            302,
        )
        .await
        .expect("source child dup");
    repository
        .create_knowledge_point(
            &bank.id,
            Some(&child_conflict_target.id),
            "Duplicate",
            None,
            0,
            303,
        )
        .await
        .expect("target child dup");
    assert!(is_conflict(
        repository
            .merge_knowledge_points(
                &child_conflict_source.id,
                &child_conflict_target.id,
                1,
                1,
                304,
            )
            .await
    ));
    let source_still_active = repository
        .get_knowledge_point(&child_conflict_source.id)
        .await
        .expect("get source")
        .expect("source exists");
    assert_eq!(source_still_active.status, KnowledgeStatus::Active);

    let guarded = repository
        .create_knowledge_point(&bank.id, None, "Guarded", None, 0, 400)
        .await
        .expect("guarded");
    insert_question(&database, "q3", &bank.id, None).await;
    link_question_kp(&database, "qkp3-link", "q3", &guarded.id, 0).await;
    assert!(is_conflict(
        repository.delete_knowledge_point(&guarded.id, 1, 401).await
    ));
    sqlx::query("DELETE FROM question_knowledge_points WHERE id = 'qkp3-link'")
        .execute(database.pool())
        .await
        .expect("unlink");
    repository
        .delete_knowledge_point(&guarded.id, 1, 402)
        .await
        .expect("delete guarded");
    assert!(repository
        .get_knowledge_point(&guarded.id)
        .await
        .expect("get")
        .is_none());
    let all = repository
        .list_knowledge_points(&KnowledgePointFilter {
            bank_id: Some(bank.id.clone()),
            include_deleted: true,
            ..KnowledgePointFilter::default()
        })
        .await
        .expect("all points");
    assert!(all.iter().any(|point| point.id == guarded.id));
}

#[tokio::test]
async fn tags_are_nocase_unique_soft_deleted_and_clean_relations() {
    let (_temp, database, repository) = setup().await;
    let tag = repository.create_tag("Tag", 100).await.expect("tag");
    assert!(is_conflict(repository.create_tag("tag", 101).await));
    let other = repository
        .create_tag("Other", 102)
        .await
        .expect("other tag");
    assert!(is_conflict(
        repository.update_tag(&other.id, 1, "TAG", 103).await
    ));
    let renamed = repository
        .update_tag(&other.id, 1, "other", 104)
        .await
        .expect("case-only rename");
    assert_eq!(renamed.revision, 2);
    assert!(is_conflict(
        repository.update_tag(&tag.id, 1, "other", 105).await
    ));

    let bank = repository
        .create_bank("Bank", None, 0, 106)
        .await
        .expect("bank");
    insert_question(&database, "q1", &bank.id, None).await;
    sqlx::query(
        "INSERT INTO question_tag_relations (id, question_id, tag_id, created_at) \
         VALUES ('qtr1', 'q1', ?, 1)",
    )
    .bind(&tag.id)
    .execute(database.pool())
    .await
    .expect("tag relation");

    repository
        .delete_tag(&tag.id, 1, 200)
        .await
        .expect("delete tag");
    assert!(repository.get_tag(&tag.id).await.expect("get").is_none());
    assert!(repository
        .list_tags()
        .await
        .expect("list")
        .iter()
        .all(|item| item.id != tag.id));
    let relation_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM question_tag_relations WHERE tag_id = ?")
            .bind(&tag.id)
            .fetch_one(database.pool())
            .await
            .expect("relation count");
    assert_eq!(relation_count, 0);
    assert!(is_not_found(repository.delete_tag(&tag.id, 1, 201).await));
    let recreated = repository
        .create_tag("TAG", 202)
        .await
        .expect("recreate after soft delete");
    assert_ne!(recreated.id, tag.id);
    let rows = sqlx::query("SELECT id, name FROM question_tags ORDER BY id")
        .fetch_all(database.pool())
        .await
        .expect("tag rows");
    assert!(rows.iter().any(|row| row.get::<String, _>("id") == tag.id));
}

#[tokio::test]
async fn knowledge_point_search_and_filters_are_stable() {
    let (_temp, _database, repository) = setup().await;
    let bank = repository
        .create_bank("Bank", None, 0, 100)
        .await
        .expect("bank");
    repository
        .create_knowledge_point(&bank.id, None, "Alpha", Some("first"), 0, 101)
        .await
        .expect("alpha");
    repository
        .create_knowledge_point(&bank.id, None, "Beta", Some("second"), 1, 102)
        .await
        .expect("beta");
    let matching = repository
        .list_knowledge_points(&KnowledgePointFilter {
            bank_id: Some(bank.id.clone()),
            q: Some("alp".to_owned()),
            ..KnowledgePointFilter::default()
        })
        .await
        .expect("search");
    assert_eq!(matching.len(), 1);
    assert_eq!(matching[0].name, "Alpha");
    let ordered = repository
        .list_knowledge_points(&KnowledgePointFilter {
            bank_id: Some(bank.id.clone()),
            ..KnowledgePointFilter::default()
        })
        .await
        .expect("ordered");
    assert_eq!(
        ordered
            .iter()
            .map(|point| point.name.as_str())
            .collect::<Vec<_>>(),
        vec!["Alpha", "Beta"]
    );
}
