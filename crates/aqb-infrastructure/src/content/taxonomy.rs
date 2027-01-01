// Repository implementations mirror the explicit taxonomy port signatures.
#![allow(clippy::too_many_arguments)]

use aqb_application::content::{CategoryFilter, KnowledgePointFilter, TaxonomyRepository};
use aqb_application::generation::{
    KnowledgePointSummary, KnowledgePointUpsertSummary, PreparedKnowledgePoint,
};
use aqb_application::repositories::RepositoryError;
use aqb_domain::content::{
    BankStatus, Category, KnowledgeOrigin, KnowledgePoint, KnowledgeStatus, QuestionBank,
    QuestionTag,
};
use async_trait::async_trait;
use sqlx::FromRow;
use uuid::Uuid;

use crate::repositories::database_error;

use super::repository::{content_db_error, SqliteContentRepository};

#[derive(FromRow)]
struct BankRow {
    id: String,
    name: String,
    description: Option<String>,
    sort_order: i32,
    status: String,
    revision: i64,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

impl BankRow {
    fn into_domain(self) -> Result<QuestionBank, RepositoryError> {
        Ok(QuestionBank {
            id: self.id,
            name: self.name,
            description: self.description,
            sort_order: self.sort_order,
            status: BankStatus::parse(&self.status)
                .ok_or_else(|| RepositoryError::InvalidData("未知题库状态".to_owned()))?,
            revision: self.revision,
            created_at: self.created_at,
            updated_at: self.updated_at,
            deleted_at: self.deleted_at,
        })
    }
}

#[derive(FromRow)]
struct CategoryRow {
    id: String,
    bank_id: String,
    parent_id: Option<String>,
    name: String,
    description: Option<String>,
    sort_order: i32,
    revision: i64,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

impl CategoryRow {
    fn into_domain(self) -> Category {
        Category {
            id: self.id,
            bank_id: self.bank_id,
            parent_id: self.parent_id,
            name: self.name,
            description: self.description,
            sort_order: self.sort_order,
            revision: self.revision,
            created_at: self.created_at,
            updated_at: self.updated_at,
            deleted_at: self.deleted_at,
        }
    }
}

#[derive(FromRow)]
struct KnowledgePointRow {
    id: String,
    bank_id: String,
    parent_id: Option<String>,
    name: String,
    description: Option<String>,
    origin: String,
    source_ai_job_id: Option<String>,
    source_document_id: Option<String>,
    source_page_numbers_json: Option<String>,
    source_snapshot_json: Option<String>,
    source_excerpt: Option<String>,
    status: String,
    merged_into_id: Option<String>,
    sort_order: i32,
    revision: i64,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

impl KnowledgePointRow {
    fn into_domain(self) -> Result<KnowledgePoint, RepositoryError> {
        let source_page_numbers = match self.source_page_numbers_json.as_deref() {
            None => Vec::new(),
            Some(raw) => serde_json::from_str(raw)
                .map_err(|error| RepositoryError::InvalidData(error.to_string()))?,
        };
        let source_snapshot = match self.source_snapshot_json.as_deref() {
            None => None,
            Some(raw) => Some(
                serde_json::from_str(raw)
                    .map_err(|error| RepositoryError::InvalidData(error.to_string()))?,
            ),
        };
        Ok(KnowledgePoint {
            id: self.id,
            bank_id: self.bank_id,
            parent_id: self.parent_id,
            name: self.name,
            description: self.description,
            origin: KnowledgeOrigin::parse(&self.origin)
                .ok_or_else(|| RepositoryError::InvalidData("未知知识点来源".to_owned()))?,
            source_ai_job_id: self.source_ai_job_id,
            source_document_id: self.source_document_id,
            source_page_numbers,
            source_snapshot,
            source_excerpt: self.source_excerpt,
            status: KnowledgeStatus::parse(&self.status)
                .ok_or_else(|| RepositoryError::InvalidData("未知知识点状态".to_owned()))?,
            merged_into_id: self.merged_into_id,
            sort_order: self.sort_order,
            revision: self.revision,
            created_at: self.created_at,
            updated_at: self.updated_at,
            deleted_at: self.deleted_at,
        })
    }
}

#[derive(FromRow)]
struct TagRow {
    id: String,
    name: String,
    revision: i64,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

impl TagRow {
    fn into_domain(self) -> QuestionTag {
        QuestionTag {
            id: self.id,
            name: self.name,
            revision: self.revision,
            created_at: self.created_at,
            updated_at: self.updated_at,
            deleted_at: self.deleted_at,
        }
    }
}

#[derive(FromRow)]
struct QuestionLinkRow {
    question_id: String,
    is_primary: i64,
}

#[derive(FromRow)]
struct TargetLinkRow {
    id: String,
    is_primary: i64,
}

fn like_pattern(query: &str) -> String {
    let mut pattern = String::with_capacity(query.len() + 4);
    pattern.push('%');
    for character in query.chars() {
        match character {
            '!' => pattern.push_str("!!"),
            '%' => pattern.push_str("!%"),
            '_' => pattern.push_str("!_"),
            _ => pattern.push(character),
        }
    }
    pattern.push('%');
    pattern
}

async fn ensure_bank(
    connection: &mut sqlx::SqliteConnection,
    bank_id: &str,
) -> Result<(), RepositoryError> {
    let exists: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM question_banks WHERE id = ? AND deleted_at IS NULL")
            .bind(bank_id)
            .fetch_optional(connection)
            .await
            .map_err(database_error)?;
    if exists.is_none() {
        return Err(RepositoryError::InvalidData("题库不存在".to_owned()));
    }
    Ok(())
}

pub(crate) async fn upsert_ai_root_knowledge_points(
    connection: &mut sqlx::SqliteConnection,
    bank_id: &str,
    generation_id: &str,
    document_id: &str,
    points: &[PreparedKnowledgePoint],
    now_ms: i64,
) -> Result<KnowledgePointUpsertSummary, RepositoryError> {
    let mut summary = KnowledgePointUpsertSummary {
        created: 0,
        existing: 0,
        points: Vec::with_capacity(points.len()),
    };
    for point in points {
        let existing = find_active_root_point(connection, bank_id, &point.name).await?;
        if let Some(existing) = existing {
            let summary_point = merge_existing_point(
                connection,
                existing,
                point,
                generation_id,
                document_id,
                now_ms,
            )
            .await?;
            summary.existing += 1;
            summary.points.push(summary_point);
            continue;
        }
        let id = Uuid::new_v4().to_string();
        let pages_json = optional_pages_json(&point.page_numbers)?;
        let inserted = sqlx::query(
            "INSERT INTO knowledge_points \
             (id, bank_id, parent_id, name, description, origin, source_ai_job_id, \
              source_document_id, source_page_numbers_json, source_excerpt, status, \
              sort_order, revision, created_at, updated_at) \
             VALUES (?, ?, NULL, ?, ?, 'ai', ?, ?, ?, ?, 'active', 0, 1, ?, ?) \
             ON CONFLICT(bank_id, name) \
             WHERE parent_id IS NULL AND deleted_at IS NULL AND status = 'active' \
             DO NOTHING",
        )
        .bind(&id)
        .bind(bank_id)
        .bind(&point.name)
        .bind(point.description.as_deref())
        .bind(generation_id)
        .bind(document_id)
        .bind(pages_json)
        .bind(point.source_excerpt.as_deref())
        .bind(now_ms)
        .bind(now_ms)
        .execute(&mut *connection)
        .await
        .map_err(database_error)?;
        if inserted.rows_affected() == 1 {
            summary.created += 1;
            summary.points.push(KnowledgePointSummary {
                id,
                name: point.name.clone(),
                created: true,
            });
        } else {
            let existing = find_active_root_point(connection, bank_id, &point.name)
                .await?
                .ok_or_else(|| RepositoryError::Conflict("知识点名称冲突".to_owned()))?;
            let summary_point = merge_existing_point(
                connection,
                existing,
                point,
                generation_id,
                document_id,
                now_ms,
            )
            .await?;
            summary.existing += 1;
            summary.points.push(summary_point);
        }
    }
    Ok(summary)
}

async fn find_active_root_point(
    connection: &mut sqlx::SqliteConnection,
    bank_id: &str,
    name: &str,
) -> Result<Option<KnowledgePointRow>, RepositoryError> {
    sqlx::query_as::<_, KnowledgePointRow>(
        "SELECT * FROM knowledge_points \
         WHERE bank_id = ? AND parent_id IS NULL AND name = ? \
           AND status = 'active' AND deleted_at IS NULL",
    )
    .bind(bank_id)
    .bind(name)
    .fetch_optional(&mut *connection)
    .await
    .map_err(database_error)
}

async fn merge_existing_point(
    connection: &mut sqlx::SqliteConnection,
    existing: KnowledgePointRow,
    point: &PreparedKnowledgePoint,
    generation_id: &str,
    document_id: &str,
    now_ms: i64,
) -> Result<KnowledgePointSummary, RepositoryError> {
    let mut description = existing.description.clone();
    let mut source_ai_job_id = existing.source_ai_job_id.clone();
    let mut source_document_id = existing.source_document_id.clone();
    let mut source_page_numbers: Vec<i64> = existing
        .source_page_numbers_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))?
        .unwrap_or_default();
    let mut source_excerpt = existing.source_excerpt.clone();
    let mut changed = false;

    if is_blank(description.as_deref()) {
        if let Some(value) = point
            .description
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            description = Some(value.to_owned());
            changed = true;
        }
    }
    if source_ai_job_id.is_none() {
        source_ai_job_id = Some(generation_id.to_owned());
        changed = true;
    }
    if source_document_id.is_none() {
        source_document_id = Some(document_id.to_owned());
        changed = true;
    }
    if source_page_numbers.is_empty() && !point.page_numbers.is_empty() {
        source_page_numbers = point.page_numbers.clone();
        changed = true;
    }
    if is_blank(source_excerpt.as_deref()) {
        if let Some(value) = point
            .source_excerpt
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            source_excerpt = Some(value.to_owned());
            changed = true;
        }
    }
    if changed {
        let pages_json = optional_pages_json(&source_page_numbers)?;
        sqlx::query(
            "UPDATE knowledge_points \
             SET description = ?, source_ai_job_id = ?, source_document_id = ?, \
                 source_page_numbers_json = ?, source_excerpt = ?, \
                 revision = revision + 1, updated_at = ? \
             WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(description)
        .bind(source_ai_job_id)
        .bind(source_document_id)
        .bind(pages_json)
        .bind(source_excerpt)
        .bind(now_ms)
        .bind(&existing.id)
        .execute(&mut *connection)
        .await
        .map_err(database_error)?;
    }
    Ok(KnowledgePointSummary {
        id: existing.id,
        name: existing.name,
        created: false,
    })
}

fn is_blank(value: Option<&str>) -> bool {
    value.map(str::trim).unwrap_or("").is_empty()
}

fn optional_pages_json(pages: &[i64]) -> Result<Option<String>, RepositoryError> {
    if pages.is_empty() {
        Ok(None)
    } else {
        serde_json::to_string(pages)
            .map(Some)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))
    }
}

async fn ensure_category_parent(
    connection: &mut sqlx::SqliteConnection,
    bank_id: &str,
    parent_id: Option<&str>,
    moving_id: Option<&str>,
) -> Result<(), RepositoryError> {
    let Some(parent_id) = parent_id else {
        return Ok(());
    };
    let parent_bank: Option<String> =
        sqlx::query_scalar("SELECT bank_id FROM categories WHERE id = ? AND deleted_at IS NULL")
            .bind(parent_id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(database_error)?;
    let Some(parent_bank) = parent_bank else {
        return Err(RepositoryError::InvalidData(
            "父分类不存在或已删除".to_owned(),
        ));
    };
    if parent_bank != bank_id {
        return Err(RepositoryError::InvalidData(
            "父分类必须属于同一题库".to_owned(),
        ));
    }
    let Some(moving_id) = moving_id else {
        return Ok(());
    };
    if moving_id == parent_id {
        return Err(RepositoryError::Conflict(
            "不能将分类移动到自身或其后代下".to_owned(),
        ));
    }
    let descendants: i64 = sqlx::query_scalar(
        "WITH RECURSIVE descendants(id) AS ( \
             SELECT id FROM categories WHERE parent_id = ? \
             UNION ALL \
             SELECT c.id FROM categories c JOIN descendants d ON c.parent_id = d.id \
         ) SELECT COUNT(*) FROM descendants WHERE id = ?",
    )
    .bind(moving_id)
    .bind(parent_id)
    .fetch_one(&mut *connection)
    .await
    .map_err(database_error)?;
    if descendants > 0 {
        return Err(RepositoryError::Conflict(
            "不能将分类移动到自身或其后代下".to_owned(),
        ));
    }
    Ok(())
}

async fn ensure_knowledge_parent(
    connection: &mut sqlx::SqliteConnection,
    bank_id: &str,
    parent_id: Option<&str>,
    moving_id: Option<&str>,
) -> Result<(), RepositoryError> {
    let Some(parent_id) = parent_id else {
        return Ok(());
    };
    let parent_bank: Option<String> = sqlx::query_scalar(
        "SELECT bank_id FROM knowledge_points \
         WHERE id = ? AND status = 'active' AND deleted_at IS NULL",
    )
    .bind(parent_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(database_error)?;
    let Some(parent_bank) = parent_bank else {
        return Err(RepositoryError::InvalidData(
            "父知识点不存在或不可用".to_owned(),
        ));
    };
    if parent_bank != bank_id {
        return Err(RepositoryError::InvalidData(
            "父知识点必须属于同一题库".to_owned(),
        ));
    }
    let Some(moving_id) = moving_id else {
        return Ok(());
    };
    if moving_id == parent_id {
        return Err(RepositoryError::Conflict(
            "不能将知识点移动到自身或其后代下".to_owned(),
        ));
    }
    let descendants: i64 = sqlx::query_scalar(
        "WITH RECURSIVE descendants(id) AS ( \
             SELECT id FROM knowledge_points WHERE parent_id = ? \
             UNION ALL \
             SELECT k.id FROM knowledge_points k JOIN descendants d ON k.parent_id = d.id \
         ) SELECT COUNT(*) FROM descendants WHERE id = ?",
    )
    .bind(moving_id)
    .bind(parent_id)
    .fetch_one(&mut *connection)
    .await
    .map_err(database_error)?;
    if descendants > 0 {
        return Err(RepositoryError::Conflict(
            "不能将知识点移动到自身或其后代下".to_owned(),
        ));
    }
    Ok(())
}

fn revision_conflict() -> RepositoryError {
    RepositoryError::Conflict("记录已被更新，请刷新后重试".to_owned())
}

#[async_trait]
impl TaxonomyRepository for SqliteContentRepository {
    async fn list_banks(
        &self,
        status: Option<BankStatus>,
    ) -> Result<Vec<QuestionBank>, RepositoryError> {
        let rows = if let Some(status) = status {
            sqlx::query_as::<_, BankRow>(
                "SELECT * FROM question_banks \
                 WHERE deleted_at IS NULL AND status = ? \
                 ORDER BY sort_order, name, id",
            )
            .bind(status.as_str())
            .fetch_all(self.database.pool())
            .await
            .map_err(database_error)?
        } else {
            sqlx::query_as::<_, BankRow>(
                "SELECT * FROM question_banks \
                 WHERE deleted_at IS NULL \
                 ORDER BY sort_order, name, id",
            )
            .fetch_all(self.database.pool())
            .await
            .map_err(database_error)?
        };
        rows.into_iter().map(BankRow::into_domain).collect()
    }

    async fn get_bank(&self, id: &str) -> Result<Option<QuestionBank>, RepositoryError> {
        let row = sqlx::query_as::<_, BankRow>(
            "SELECT * FROM question_banks WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(self.database.pool())
        .await
        .map_err(database_error)?;
        row.map(BankRow::into_domain).transpose()
    }

    async fn create_bank(
        &self,
        name: &str,
        description: Option<&str>,
        sort_order: i32,
        now_ms: i64,
    ) -> Result<QuestionBank, RepositoryError> {
        let row = sqlx::query_as::<_, BankRow>(
            "INSERT INTO question_banks \
             (id, name, description, sort_order, status, created_at, updated_at) \
             VALUES (?, ?, ?, ?, 'active', ?, ?) RETURNING *",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(name)
        .bind(description)
        .bind(sort_order)
        .bind(now_ms)
        .bind(now_ms)
        .fetch_one(self.database.pool())
        .await
        .map_err(|error| content_db_error(error, "题库名称已存在", "题库数据无效"))?;
        row.into_domain()
    }

    async fn update_bank(
        &self,
        id: &str,
        expected_revision: i64,
        name: &str,
        description: Option<&str>,
        sort_order: i32,
        status: BankStatus,
        now_ms: i64,
    ) -> Result<QuestionBank, RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let existing = sqlx::query_as::<_, BankRow>(
            "SELECT * FROM question_banks WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?
        .ok_or_else(|| RepositoryError::NotFound("题库不存在".to_owned()))?;
        if existing.revision != expected_revision {
            return Err(revision_conflict());
        }
        let row = sqlx::query_as::<_, BankRow>(
            "UPDATE question_banks \
             SET name = ?, description = ?, sort_order = ?, status = ?, \
                 revision = revision + 1, updated_at = ? \
             WHERE id = ? AND revision = ? AND deleted_at IS NULL RETURNING *",
        )
        .bind(name)
        .bind(description)
        .bind(sort_order)
        .bind(status.as_str())
        .bind(now_ms)
        .bind(id)
        .bind(expected_revision)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| content_db_error(error, "题库名称已存在", "题库数据无效"))?
        .ok_or_else(revision_conflict)?;
        tx.commit().await.map_err(database_error)?;
        row.into_domain()
    }

    async fn delete_bank(
        &self,
        id: &str,
        expected_revision: i64,
        now_ms: i64,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let existing = sqlx::query_as::<_, BankRow>(
            "SELECT * FROM question_banks WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?
        .ok_or_else(|| RepositoryError::NotFound("题库不存在".to_owned()))?;
        if existing.revision != expected_revision {
            return Err(revision_conflict());
        }
        let categories: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM categories WHERE bank_id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        if categories > 0 {
            return Err(RepositoryError::Conflict(
                "题库仍有分类，不能删除".to_owned(),
            ));
        }
        let questions: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM questions WHERE bank_id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        if questions > 0 {
            return Err(RepositoryError::Conflict(
                "题库仍有题目，不能删除".to_owned(),
            ));
        }
        let updated = sqlx::query(
            "UPDATE question_banks \
             SET deleted_at = ?, status = 'archived', revision = revision + 1, updated_at = ? \
             WHERE id = ? AND revision = ? AND deleted_at IS NULL",
        )
        .bind(now_ms)
        .bind(now_ms)
        .bind(id)
        .bind(expected_revision)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        if updated.rows_affected() != 1 {
            return Err(revision_conflict());
        }
        tx.commit().await.map_err(database_error)?;
        Ok(())
    }

    async fn list_categories(
        &self,
        filter: &CategoryFilter,
    ) -> Result<Vec<Category>, RepositoryError> {
        let rows = sqlx::query_as::<_, CategoryRow>(
            "SELECT * FROM categories \
             WHERE (? IS NULL OR bank_id = ?) \
               AND (? IS NULL OR parent_id = ?) \
               AND deleted_at IS NULL \
             ORDER BY sort_order, name, id",
        )
        .bind(filter.bank_id.as_deref())
        .bind(filter.bank_id.as_deref())
        .bind(filter.parent_id.as_deref())
        .bind(filter.parent_id.as_deref())
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(rows.into_iter().map(CategoryRow::into_domain).collect())
    }

    async fn get_category(&self, id: &str) -> Result<Option<Category>, RepositoryError> {
        let row = sqlx::query_as::<_, CategoryRow>(
            "SELECT * FROM categories WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(row.map(CategoryRow::into_domain))
    }

    async fn create_category(
        &self,
        bank_id: &str,
        parent_id: Option<&str>,
        name: &str,
        description: Option<&str>,
        sort_order: i32,
        now_ms: i64,
    ) -> Result<Category, RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        ensure_bank(&mut tx, bank_id).await?;
        ensure_category_parent(&mut tx, bank_id, parent_id, None).await?;
        let row = sqlx::query_as::<_, CategoryRow>(
            "INSERT INTO categories \
             (id, bank_id, parent_id, name, description, sort_order, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING *",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(bank_id)
        .bind(parent_id)
        .bind(name)
        .bind(description)
        .bind(sort_order)
        .bind(now_ms)
        .bind(now_ms)
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| content_db_error(error, "同一层级已存在同名分类", "分类数据无效"))?;
        tx.commit().await.map_err(database_error)?;
        Ok(row.into_domain())
    }

    async fn update_category(
        &self,
        id: &str,
        expected_revision: i64,
        name: &str,
        description: Option<&str>,
        sort_order: i32,
        parent_id: Option<&str>,
        now_ms: i64,
    ) -> Result<Category, RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let existing = sqlx::query_as::<_, CategoryRow>(
            "SELECT * FROM categories WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?
        .ok_or_else(|| RepositoryError::NotFound("分类不存在".to_owned()))?;
        if existing.revision != expected_revision {
            return Err(revision_conflict());
        }
        ensure_category_parent(&mut tx, &existing.bank_id, parent_id, Some(id)).await?;
        let row = sqlx::query_as::<_, CategoryRow>(
            "UPDATE categories \
             SET name = ?, description = ?, parent_id = ?, sort_order = ?, \
                 revision = revision + 1, updated_at = ? \
             WHERE id = ? AND revision = ? AND deleted_at IS NULL RETURNING *",
        )
        .bind(name)
        .bind(description)
        .bind(parent_id)
        .bind(sort_order)
        .bind(now_ms)
        .bind(id)
        .bind(expected_revision)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| content_db_error(error, "同一层级已存在同名分类", "分类数据无效"))?
        .ok_or_else(revision_conflict)?;
        tx.commit().await.map_err(database_error)?;
        Ok(row.into_domain())
    }

    async fn delete_category(
        &self,
        id: &str,
        expected_revision: i64,
        now_ms: i64,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let existing = sqlx::query_as::<_, CategoryRow>(
            "SELECT * FROM categories WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?
        .ok_or_else(|| RepositoryError::NotFound("分类不存在".to_owned()))?;
        if existing.revision != expected_revision {
            return Err(revision_conflict());
        }
        let children: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM categories WHERE parent_id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        if children > 0 {
            return Err(RepositoryError::Conflict(
                "分类仍有子分类，不能删除".to_owned(),
            ));
        }
        let questions: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM questions WHERE category_id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        if questions > 0 {
            return Err(RepositoryError::Conflict(
                "分类仍有题目，不能删除".to_owned(),
            ));
        }
        let updated = sqlx::query(
            "UPDATE categories \
             SET deleted_at = ?, revision = revision + 1, updated_at = ? \
             WHERE id = ? AND revision = ? AND deleted_at IS NULL",
        )
        .bind(now_ms)
        .bind(now_ms)
        .bind(id)
        .bind(expected_revision)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        if updated.rows_affected() != 1 {
            return Err(revision_conflict());
        }
        tx.commit().await.map_err(database_error)?;
        Ok(())
    }

    async fn list_knowledge_points(
        &self,
        filter: &KnowledgePointFilter,
    ) -> Result<Vec<KnowledgePoint>, RepositoryError> {
        let query = filter.q.as_deref();
        let pattern = query.map(like_pattern);
        let status = filter.status.map(KnowledgeStatus::as_str);
        let include_deleted = i64::from(filter.include_deleted);
        let rows = sqlx::query_as::<_, KnowledgePointRow>(
            "SELECT * FROM knowledge_points \
             WHERE (? IS NULL OR bank_id = ?) \
               AND (? IS NULL OR parent_id = ?) \
               AND (? IS NULL OR status = ?) \
               AND (? IS NULL OR source_document_id = ?) \
               AND (? IS NULL OR name LIKE ? ESCAPE '!' \
                    OR COALESCE(description, '') LIKE ? ESCAPE '!' \
                    OR COALESCE(source_excerpt, '') LIKE ? ESCAPE '!') \
               AND (? = 1 OR deleted_at IS NULL) \
             ORDER BY sort_order, name, id",
        )
        .bind(filter.bank_id.as_deref())
        .bind(filter.bank_id.as_deref())
        .bind(filter.parent_id.as_deref())
        .bind(filter.parent_id.as_deref())
        .bind(status)
        .bind(status)
        .bind(filter.document_id.as_deref())
        .bind(filter.document_id.as_deref())
        .bind(query)
        .bind(pattern.as_deref())
        .bind(pattern.as_deref())
        .bind(pattern.as_deref())
        .bind(include_deleted)
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        rows.into_iter()
            .map(KnowledgePointRow::into_domain)
            .collect()
    }

    async fn get_knowledge_point(
        &self,
        id: &str,
    ) -> Result<Option<KnowledgePoint>, RepositoryError> {
        let row = sqlx::query_as::<_, KnowledgePointRow>(
            "SELECT * FROM knowledge_points WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(self.database.pool())
        .await
        .map_err(database_error)?;
        row.map(KnowledgePointRow::into_domain).transpose()
    }

    async fn create_knowledge_point(
        &self,
        bank_id: &str,
        parent_id: Option<&str>,
        name: &str,
        description: Option<&str>,
        sort_order: i32,
        now_ms: i64,
    ) -> Result<KnowledgePoint, RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        ensure_bank(&mut tx, bank_id).await?;
        ensure_knowledge_parent(&mut tx, bank_id, parent_id, None).await?;
        let row = sqlx::query_as::<_, KnowledgePointRow>(
            "INSERT INTO knowledge_points \
             (id, bank_id, parent_id, name, description, origin, status, sort_order, \
              created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, 'manual', 'active', ?, ?, ?) RETURNING *",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(bank_id)
        .bind(parent_id)
        .bind(name)
        .bind(description)
        .bind(sort_order)
        .bind(now_ms)
        .bind(now_ms)
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| content_db_error(error, "同一层级已存在同名知识点", "知识点数据无效"))?;
        tx.commit().await.map_err(database_error)?;
        row.into_domain()
    }

    async fn update_knowledge_point(
        &self,
        id: &str,
        expected_revision: i64,
        name: &str,
        description: Option<&str>,
        sort_order: i32,
        parent_id: Option<&str>,
        now_ms: i64,
    ) -> Result<KnowledgePoint, RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let existing = sqlx::query_as::<_, KnowledgePointRow>(
            "SELECT * FROM knowledge_points WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?
        .ok_or_else(|| RepositoryError::NotFound("知识点不存在".to_owned()))?;
        if existing.status != "active" {
            return Err(RepositoryError::Conflict(
                "只有启用知识点可以编辑".to_owned(),
            ));
        }
        if existing.revision != expected_revision {
            return Err(revision_conflict());
        }
        ensure_knowledge_parent(&mut tx, &existing.bank_id, parent_id, Some(id)).await?;
        let row = sqlx::query_as::<_, KnowledgePointRow>(
            "UPDATE knowledge_points \
             SET name = ?, description = ?, parent_id = ?, sort_order = ?, \
                 revision = revision + 1, updated_at = ? \
             WHERE id = ? AND revision = ? AND deleted_at IS NULL RETURNING *",
        )
        .bind(name)
        .bind(description)
        .bind(parent_id)
        .bind(sort_order)
        .bind(now_ms)
        .bind(id)
        .bind(expected_revision)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| content_db_error(error, "同一层级已存在同名知识点", "知识点数据无效"))?
        .ok_or_else(revision_conflict)?;
        tx.commit().await.map_err(database_error)?;
        row.into_domain()
    }

    async fn delete_knowledge_point(
        &self,
        id: &str,
        expected_revision: i64,
        now_ms: i64,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let existing = sqlx::query_as::<_, KnowledgePointRow>(
            "SELECT * FROM knowledge_points WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?
        .ok_or_else(|| RepositoryError::NotFound("知识点不存在".to_owned()))?;
        if existing.status != "active" {
            return Err(RepositoryError::Conflict(
                "只有启用知识点可以删除".to_owned(),
            ));
        }
        if existing.revision != expected_revision {
            return Err(revision_conflict());
        }
        let children: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM knowledge_points \
             WHERE parent_id = ? AND status = 'active' AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        if children > 0 {
            return Err(RepositoryError::Conflict(
                "知识点仍有子知识点，不能删除".to_owned(),
            ));
        }
        let links: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM question_knowledge_points WHERE knowledge_point_id = ?",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        if links > 0 {
            return Err(RepositoryError::Conflict(
                "知识点已被题目引用，不能删除".to_owned(),
            ));
        }
        let updated = sqlx::query(
            "UPDATE knowledge_points \
             SET status = 'archived', deleted_at = ?, revision = revision + 1, updated_at = ? \
             WHERE id = ? AND revision = ? AND deleted_at IS NULL",
        )
        .bind(now_ms)
        .bind(now_ms)
        .bind(id)
        .bind(expected_revision)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        if updated.rows_affected() != 1 {
            return Err(revision_conflict());
        }
        tx.commit().await.map_err(database_error)?;
        Ok(())
    }

    async fn merge_knowledge_points(
        &self,
        source_id: &str,
        target_id: &str,
        source_expected_revision: i64,
        target_expected_revision: i64,
        now_ms: i64,
    ) -> Result<KnowledgePoint, RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let source = sqlx::query_as::<_, KnowledgePointRow>(
            "SELECT * FROM knowledge_points WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(source_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?
        .ok_or_else(|| RepositoryError::NotFound("源知识点不存在".to_owned()))?;
        let target = sqlx::query_as::<_, KnowledgePointRow>(
            "SELECT * FROM knowledge_points WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(target_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?
        .ok_or_else(|| RepositoryError::NotFound("目标知识点不存在".to_owned()))?;
        if source.status != "active" || target.status != "active" {
            return Err(RepositoryError::Conflict(
                "只有启用知识点可以合并".to_owned(),
            ));
        }
        if source.bank_id != target.bank_id {
            return Err(RepositoryError::InvalidData(
                "源和目标知识点必须属于同一题库".to_owned(),
            ));
        }
        if source.id == target.id {
            return Err(RepositoryError::Conflict(
                "不能将知识点合并到自身或其后代下".to_owned(),
            ));
        }
        if source.revision != source_expected_revision
            || target.revision != target_expected_revision
        {
            return Err(revision_conflict());
        }
        let descendants: i64 = sqlx::query_scalar(
            "WITH RECURSIVE descendants(id) AS ( \
                 SELECT id FROM knowledge_points WHERE parent_id = ? AND deleted_at IS NULL \
                 UNION ALL \
                 SELECT k.id FROM knowledge_points k \
                 JOIN descendants d ON k.parent_id = d.id WHERE k.deleted_at IS NULL \
             ) SELECT COUNT(*) FROM descendants WHERE id = ?",
        )
        .bind(source_id)
        .bind(target_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        if descendants > 0 {
            return Err(RepositoryError::Conflict(
                "不能将知识点合并到自身或其后代下".to_owned(),
            ));
        }
        let child_conflicts: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM knowledge_points s \
             JOIN knowledge_points t \
               ON t.bank_id = s.bank_id AND t.parent_id = ? \
             WHERE s.parent_id = ? AND s.status = 'active' AND s.deleted_at IS NULL \
               AND t.status = 'active' AND t.deleted_at IS NULL AND t.name = s.name",
        )
        .bind(target_id)
        .bind(source_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        if child_conflicts > 0 {
            return Err(RepositoryError::Conflict(
                "目标知识点下存在同名子知识点".to_owned(),
            ));
        }

        let links = sqlx::query_as::<_, QuestionLinkRow>(
            "SELECT question_id, is_primary FROM question_knowledge_points \
             WHERE knowledge_point_id = ? ORDER BY question_id",
        )
        .bind(source_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(database_error)?;
        for link in links {
            let target_link = sqlx::query_as::<_, TargetLinkRow>(
                "SELECT id, is_primary FROM question_knowledge_points \
                 WHERE question_id = ? AND knowledge_point_id = ?",
            )
            .bind(&link.question_id)
            .bind(target_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(database_error)?;
            match target_link {
                Some(target_link) => {
                    sqlx::query(
                        "DELETE FROM question_knowledge_points \
                         WHERE question_id = ? AND knowledge_point_id = ?",
                    )
                    .bind(&link.question_id)
                    .bind(source_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(database_error)?;
                    if link.is_primary != 0 && target_link.is_primary == 0 {
                        sqlx::query(
                            "UPDATE question_knowledge_points SET is_primary = 1 WHERE id = ?",
                        )
                        .bind(&target_link.id)
                        .execute(&mut *tx)
                        .await
                        .map_err(database_error)?;
                    }
                }
                None => {
                    sqlx::query(
                        "UPDATE question_knowledge_points SET knowledge_point_id = ? \
                         WHERE question_id = ? AND knowledge_point_id = ?",
                    )
                    .bind(target_id)
                    .bind(&link.question_id)
                    .bind(source_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(database_error)?;
                }
            }
        }

        sqlx::query(
            "UPDATE knowledge_points SET parent_id = ?, updated_at = ? \
             WHERE parent_id = ? AND status = 'active' AND deleted_at IS NULL",
        )
        .bind(target_id)
        .bind(now_ms)
        .bind(source_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;

        let target_updated = sqlx::query(
            "UPDATE knowledge_points SET revision = revision + 1, updated_at = ? \
             WHERE id = ? AND revision = ? AND deleted_at IS NULL",
        )
        .bind(now_ms)
        .bind(target_id)
        .bind(target_expected_revision)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        if target_updated.rows_affected() != 1 {
            return Err(revision_conflict());
        }

        let merged = sqlx::query_as::<_, KnowledgePointRow>(
            "UPDATE knowledge_points \
             SET status = 'merged', merged_into_id = ?, revision = revision + 1, updated_at = ? \
             WHERE id = ? AND revision = ? AND deleted_at IS NULL RETURNING *",
        )
        .bind(target_id)
        .bind(now_ms)
        .bind(source_id)
        .bind(source_expected_revision)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| content_db_error(error, "知识点合并冲突", "知识点合并数据无效"))?
        .ok_or_else(revision_conflict)?;
        tx.commit().await.map_err(database_error)?;
        merged.into_domain()
    }

    async fn list_tags(&self) -> Result<Vec<QuestionTag>, RepositoryError> {
        let rows = sqlx::query_as::<_, TagRow>(
            "SELECT * FROM question_tags WHERE deleted_at IS NULL \
             ORDER BY name COLLATE NOCASE, id",
        )
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(rows.into_iter().map(TagRow::into_domain).collect())
    }

    async fn get_tag(&self, id: &str) -> Result<Option<QuestionTag>, RepositoryError> {
        let row = sqlx::query_as::<_, TagRow>(
            "SELECT * FROM question_tags WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(row.map(TagRow::into_domain))
    }

    async fn create_tag(&self, name: &str, now_ms: i64) -> Result<QuestionTag, RepositoryError> {
        let row = sqlx::query_as::<_, TagRow>(
            "INSERT INTO question_tags (id, name, created_at, updated_at) \
             VALUES (?, ?, ?, ?) RETURNING *",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(name)
        .bind(now_ms)
        .bind(now_ms)
        .fetch_one(self.database.pool())
        .await
        .map_err(|error| content_db_error(error, "标签名称已存在", "标签数据无效"))?;
        Ok(row.into_domain())
    }

    async fn update_tag(
        &self,
        id: &str,
        expected_revision: i64,
        name: &str,
        now_ms: i64,
    ) -> Result<QuestionTag, RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let existing = sqlx::query_as::<_, TagRow>(
            "SELECT * FROM question_tags WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?
        .ok_or_else(|| RepositoryError::NotFound("标签不存在".to_owned()))?;
        if existing.revision != expected_revision {
            return Err(revision_conflict());
        }
        let row = sqlx::query_as::<_, TagRow>(
            "UPDATE question_tags SET name = ?, revision = revision + 1, updated_at = ? \
             WHERE id = ? AND revision = ? AND deleted_at IS NULL RETURNING *",
        )
        .bind(name)
        .bind(now_ms)
        .bind(id)
        .bind(expected_revision)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| content_db_error(error, "标签名称已存在", "标签数据无效"))?
        .ok_or_else(revision_conflict)?;
        tx.commit().await.map_err(database_error)?;
        Ok(row.into_domain())
    }

    async fn delete_tag(
        &self,
        id: &str,
        expected_revision: i64,
        now_ms: i64,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let existing = sqlx::query_as::<_, TagRow>(
            "SELECT * FROM question_tags WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?
        .ok_or_else(|| RepositoryError::NotFound("标签不存在".to_owned()))?;
        if existing.revision != expected_revision {
            return Err(revision_conflict());
        }
        let updated = sqlx::query(
            "UPDATE question_tags \
             SET deleted_at = ?, revision = revision + 1, updated_at = ? \
             WHERE id = ? AND revision = ? AND deleted_at IS NULL",
        )
        .bind(now_ms)
        .bind(now_ms)
        .bind(id)
        .bind(expected_revision)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        if updated.rows_affected() != 1 {
            return Err(revision_conflict());
        }
        sqlx::query("DELETE FROM question_tag_relations WHERE tag_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        Ok(())
    }
}
