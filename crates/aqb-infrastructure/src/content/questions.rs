use std::collections::{HashMap, HashSet};

use aqb_application::content::{
    DocumentSourceInfo, ExportQuestion, NewQuestionRecord, Page, QuestionFilter,
    QuestionRepository, QuestionSort, QuestionStatusFilter, ReviewFilter, SortOrder,
    UpdateQuestionRecord, MAX_EXPORT_ROWS,
};
use aqb_application::repositories::RepositoryError;
use aqb_domain::content::{
    ChangeType, Difficulty, NamedRef, Question, QuestionKnowledgePoint, QuestionOption,
    QuestionOrigin, QuestionReviewEvent, QuestionSource, QuestionSourceSnapshot, QuestionStatus,
    QuestionType, QuestionVersion, QuestionVersionSnapshot, ReviewAction, ReviewStatus,
    ScoringPoint,
};
use async_trait::async_trait;
use serde::de::DeserializeOwned;
use serde::Serialize;
use sqlx::{FromRow, QueryBuilder, Sqlite};
use uuid::Uuid;

use crate::repositories::database_error;

use super::repository::{content_db_error, SqliteContentRepository};

#[derive(FromRow)]
struct QuestionRow {
    id: String,
    bank_id: String,
    category_id: Option<String>,
    #[sqlx(rename = "type")]
    question_type: String,
    stem: String,
    options_json: Option<String>,
    answer_json: Option<String>,
    reference_answer: Option<String>,
    explanation: Option<String>,
    difficulty: String,
    default_score: f64,
    scoring_rubric_json: Option<String>,
    review_status: String,
    status: String,
    created_via: String,
    ai_generated: i64,
    ai_generation_job_id: Option<String>,
    source_document_id: Option<String>,
    source_page_numbers_json: Option<String>,
    source_snapshot_json: Option<String>,
    source_excerpt: Option<String>,
    current_version_no: i64,
    revision: i64,
    reviewed_at: Option<i64>,
    rejected_reason: Option<String>,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

impl QuestionRow {
    fn into_question(
        self,
        knowledge_points: Vec<QuestionKnowledgePoint>,
        tags: Vec<NamedRef>,
    ) -> Result<Question, RepositoryError> {
        let options = parse_json_vec::<QuestionOption>(self.options_json, "options_json")?;
        let answer_json = parse_optional_json(self.answer_json, "answer_json")?;
        let scoring_rubric =
            parse_json_vec::<ScoringPoint>(self.scoring_rubric_json, "scoring_rubric_json")?;
        let source_page_numbers =
            parse_json_vec::<i64>(self.source_page_numbers_json, "source_page_numbers_json")?;
        let source_snapshot = parse_optional_json::<QuestionSourceSnapshot>(
            self.source_snapshot_json,
            "source_snapshot_json",
        )?;
        Ok(Question {
            id: self.id,
            bank_id: self.bank_id,
            category_id: self.category_id,
            question_type: QuestionType::parse(&self.question_type)
                .ok_or_else(|| RepositoryError::InvalidData("未知题型".to_owned()))?,
            stem: self.stem,
            options,
            answer_json,
            reference_answer: self.reference_answer,
            explanation: self.explanation,
            difficulty: Difficulty::parse(&self.difficulty)
                .ok_or_else(|| RepositoryError::InvalidData("未知难度".to_owned()))?,
            default_score: self.default_score,
            scoring_rubric,
            review_status: ReviewStatus::parse(&self.review_status)
                .ok_or_else(|| RepositoryError::InvalidData("未知审核状态".to_owned()))?,
            status: QuestionStatus::parse(&self.status)
                .ok_or_else(|| RepositoryError::InvalidData("未知题目状态".to_owned()))?,
            created_via: QuestionOrigin::parse(&self.created_via)
                .ok_or_else(|| RepositoryError::InvalidData("未知题目来源".to_owned()))?,
            ai_generated: self.ai_generated != 0,
            ai_generation_job_id: self.ai_generation_job_id,
            source: QuestionSource {
                document_id: self.source_document_id,
                page_numbers: source_page_numbers,
                snapshot: source_snapshot,
                excerpt: self.source_excerpt,
            },
            knowledge_points,
            tags,
            current_version_no: self.current_version_no,
            revision: self.revision,
            reviewed_at: self.reviewed_at,
            rejected_reason: self.rejected_reason,
            created_at: self.created_at,
            updated_at: self.updated_at,
            deleted_at: self.deleted_at,
        })
    }
}

#[derive(FromRow)]
struct QuestionVersionRow {
    id: String,
    question_id: String,
    version_no: i64,
    snapshot_json: String,
    snapshot_version: i64,
    change_type: String,
    change_note: Option<String>,
    created_at: i64,
}

impl QuestionVersionRow {
    fn into_version(self) -> Result<QuestionVersion, RepositoryError> {
        let snapshot: QuestionVersionSnapshot = serde_json::from_str(&self.snapshot_json)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        if snapshot.snapshot_version != self.snapshot_version {
            return Err(RepositoryError::InvalidData(
                "版本快照版本号不一致".to_owned(),
            ));
        }
        Ok(QuestionVersion {
            id: self.id,
            question_id: self.question_id,
            version_no: self.version_no,
            snapshot,
            snapshot_version: self.snapshot_version,
            change_type: ChangeType::parse(&self.change_type)
                .ok_or_else(|| RepositoryError::InvalidData("未知版本变更类型".to_owned()))?,
            change_note: self.change_note,
            created_at: self.created_at,
        })
    }
}

#[derive(FromRow)]
struct QuestionKpRow {
    question_id: String,
    id: String,
    name: String,
    is_primary: i64,
}

#[derive(FromRow)]
struct QuestionTagRow {
    question_id: String,
    id: String,
    name: String,
}

#[derive(FromRow)]
struct DocumentSourceRow {
    title: String,
    original_filename: String,
    page_count: i64,
}

#[derive(FromRow)]
struct ReviewEventRow {
    id: String,
    question_id: String,
    action: String,
    from_status: String,
    to_status: String,
    reason: Option<String>,
    created_at: i64,
}

impl ReviewEventRow {
    fn into_domain(self) -> Result<QuestionReviewEvent, RepositoryError> {
        let action = ReviewAction::parse(&self.action)
            .ok_or_else(|| RepositoryError::InvalidData("未知审核动作".to_owned()))?;
        let from_status = ReviewStatus::parse(&self.from_status)
            .ok_or_else(|| RepositoryError::InvalidData("未知审核状态".to_owned()))?;
        let to_status = ReviewStatus::parse(&self.to_status)
            .ok_or_else(|| RepositoryError::InvalidData("未知审核状态".to_owned()))?;
        Ok(QuestionReviewEvent {
            id: self.id,
            question_id: self.question_id,
            action,
            from_status,
            to_status,
            reason: self.reason,
            created_at: self.created_at,
        })
    }
}

fn map_json_error(field: &str, error: serde_json::Error) -> RepositoryError {
    RepositoryError::InvalidData(format!("{field}: {error}"))
}

fn parse_optional_json<T: DeserializeOwned>(
    raw: Option<String>,
    field: &str,
) -> Result<Option<T>, RepositoryError> {
    raw.map(|raw| serde_json::from_str(&raw).map_err(|error| map_json_error(field, error)))
        .transpose()
}

fn parse_json_vec<T: DeserializeOwned>(
    raw: Option<String>,
    field: &str,
) -> Result<Vec<T>, RepositoryError> {
    match raw {
        None => Ok(Vec::new()),
        Some(raw) => serde_json::from_str(&raw).map_err(|error| map_json_error(field, error)),
    }
}

fn serialize_json<T: Serialize>(value: &T) -> Result<String, RepositoryError> {
    serde_json::to_string(value).map_err(|error| RepositoryError::InvalidData(error.to_string()))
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

fn build_path(id: &str, nodes: &HashMap<String, (String, Option<String>)>) -> Option<String> {
    let mut names = Vec::new();
    let mut seen = HashSet::new();
    let mut current = id.to_owned();
    loop {
        if !seen.insert(current.clone()) {
            return None;
        }
        let (name, parent) = nodes.get(&current)?;
        names.push(name.clone());
        match parent {
            Some(parent) => current = parent.clone(),
            None => break,
        }
    }
    names.reverse();
    Some(names.join("/"))
}

fn push_question_filters(builder: &mut QueryBuilder<Sqlite>, filter: &QuestionFilter) {
    let review = match filter.review_status {
        None => Some("approved"),
        Some(ReviewFilter::Approved) => Some("approved"),
        Some(ReviewFilter::PendingReview) => Some("pending_review"),
        Some(ReviewFilter::Rejected) => Some("rejected"),
        Some(ReviewFilter::All) => None,
    };
    if let Some(review) = review {
        builder.push(" AND review_status = ").push_bind(review);
    }
    let status = match filter.status {
        None => Some("active"),
        Some(QuestionStatusFilter::Active) => Some("active"),
        Some(QuestionStatusFilter::Archived) => Some("archived"),
        Some(QuestionStatusFilter::All) => None,
    };
    if let Some(status) = status {
        builder.push(" AND status = ").push_bind(status);
    }
    if !filter.include_deleted {
        builder.push(" AND deleted_at IS NULL");
    }
    if let Some(bank_id) = filter.bank_id.as_deref() {
        builder.push(" AND bank_id = ").push_bind(bank_id);
    }
    if let Some(category_id) = filter.category_id.as_deref() {
        builder
            .push(
                " AND category_id IN (WITH RECURSIVE subtree(id) AS ( \
                 SELECT id FROM categories WHERE id = ",
            )
            .push_bind(category_id)
            .push(
                " AND deleted_at IS NULL \
                 UNION ALL \
                 SELECT c.id FROM categories c JOIN subtree s ON c.parent_id = s.id \
                 WHERE c.deleted_at IS NULL AND ",
            )
            .push_bind(i64::from(filter.include_subcategories))
            .push(" = 1) SELECT id FROM subtree)");
    }
    if let Some(point_id) = filter.knowledge_point_id.as_deref() {
        builder
            .push(
                " AND id IN (SELECT question_id FROM question_knowledge_points \
                 WHERE knowledge_point_id = ",
            )
            .push_bind(point_id)
            .push(")");
    }
    if let Some(tag_id) = filter.tag_id.as_deref() {
        builder
            .push(
                " AND id IN (SELECT question_id FROM question_tag_relations \
                 WHERE tag_id = ",
            )
            .push_bind(tag_id)
            .push(")");
    }
    if let Some(question_type) = filter.question_type {
        builder
            .push(" AND type = ")
            .push_bind(question_type.as_str());
    }
    if let Some(difficulty) = filter.difficulty {
        builder
            .push(" AND difficulty = ")
            .push_bind(difficulty.as_str());
    }
    if let Some(origin) = filter.created_via {
        builder
            .push(" AND created_via = ")
            .push_bind(origin.as_str());
    }
    if let Some(ai_generated) = filter.ai_generated {
        builder
            .push(" AND ai_generated = ")
            .push_bind(i64::from(ai_generated));
    }
    if let Some(document_id) = filter.source_document_id.as_deref() {
        builder
            .push(" AND source_document_id = ")
            .push_bind(document_id);
    }
    if let Some(query) = filter.q.as_deref() {
        let pattern = like_pattern(query);
        builder
            .push(" AND (stem LIKE ")
            .push_bind(pattern.as_str())
            .push(" ESCAPE '!' OR COALESCE(explanation, '') LIKE ")
            .push_bind(pattern.as_str())
            .push(" ESCAPE '!' OR COALESCE(reference_answer, '') LIKE ")
            .push_bind(pattern.as_str())
            .push(" ESCAPE '!' OR COALESCE(source_excerpt, '') LIKE ")
            .push_bind(pattern.as_str())
            .push(" ESCAPE '!')");
    }
    if let Some(from_ms) = filter.from_ms {
        builder.push(" AND created_at >= ").push_bind(from_ms);
    }
    if let Some(to_ms) = filter.to_ms {
        builder.push(" AND created_at <= ").push_bind(to_ms);
    }
}

#[async_trait]
impl QuestionRepository for SqliteContentRepository {
    async fn list_questions(
        &self,
        filter: &QuestionFilter,
    ) -> Result<Page<Question>, RepositoryError> {
        let page = filter.page.max(1);
        let page_size = filter.page_size.clamp(1, 200);

        let mut count_builder =
            QueryBuilder::<Sqlite>::new("SELECT COUNT(*) FROM questions WHERE 1 = 1");
        push_question_filters(&mut count_builder, filter);
        let total: i64 = count_builder
            .build_query_scalar::<i64>()
            .fetch_one(self.database.pool())
            .await
            .map_err(database_error)?;

        let mut builder = QueryBuilder::<Sqlite>::new("SELECT * FROM questions WHERE 1 = 1");
        push_question_filters(&mut builder, filter);
        let sort = match filter.sort {
            QuestionSort::CreatedAt => "created_at",
            QuestionSort::UpdatedAt => "updated_at",
            QuestionSort::Difficulty => {
                "CASE difficulty WHEN 'easy' THEN 1 WHEN 'medium' THEN 2 ELSE 3 END"
            }
            QuestionSort::DefaultScore => "default_score",
        };
        let direction = match filter.order {
            SortOrder::Asc => " ASC",
            SortOrder::Desc => " DESC",
        };
        builder
            .push(" ORDER BY ")
            .push(sort)
            .push(direction)
            .push(", id")
            .push(direction)
            .push(" LIMIT ")
            .push_bind(page_size)
            .push(" OFFSET ")
            .push_bind((page - 1) * page_size);
        let rows = builder
            .build_query_as::<QuestionRow>()
            .fetch_all(self.database.pool())
            .await
            .map_err(database_error)?;
        let items = self.rows_to_questions(rows).await?;
        Ok(Page {
            items,
            total,
            page,
            page_size,
        })
    }

    async fn list_questions_for_export(
        &self,
        filter: &QuestionFilter,
    ) -> Result<Vec<ExportQuestion>, RepositoryError> {
        let mut builder = QueryBuilder::<Sqlite>::new("SELECT * FROM questions WHERE 1 = 1");
        push_question_filters(&mut builder, filter);
        builder
            .push(" ORDER BY created_at DESC, id DESC LIMIT ")
            .push_bind(i64::try_from(MAX_EXPORT_ROWS + 1).unwrap_or(i64::MAX));
        let rows = builder
            .build_query_as::<QuestionRow>()
            .fetch_all(self.database.pool())
            .await
            .map_err(database_error)?;
        let questions = self.rows_to_questions(rows).await?;
        if questions.is_empty() {
            return Ok(Vec::new());
        }

        let banks: HashMap<String, String> =
            sqlx::query_as::<_, (String, String)>("SELECT id, name FROM question_banks")
                .fetch_all(self.database.pool())
                .await
                .map_err(database_error)?
                .into_iter()
                .collect();
        let categories: HashMap<String, (String, Option<String>)> =
            sqlx::query_as::<_, (String, String, Option<String>)>(
                "SELECT id, name, parent_id FROM categories",
            )
            .fetch_all(self.database.pool())
            .await
            .map_err(database_error)?
            .into_iter()
            .map(|(id, name, parent_id)| (id, (name, parent_id)))
            .collect();
        let knowledge_points: HashMap<String, (String, Option<String>)> =
            sqlx::query_as::<_, (String, String, Option<String>)>(
                "SELECT id, name, parent_id FROM knowledge_points",
            )
            .fetch_all(self.database.pool())
            .await
            .map_err(database_error)?
            .into_iter()
            .map(|(id, name, parent_id)| (id, (name, parent_id)))
            .collect();

        Ok(questions
            .into_iter()
            .map(|question| ExportQuestion {
                id: question.id.clone(),
                bank_id: question.bank_id.clone(),
                bank_name: banks
                    .get(&question.bank_id)
                    .cloned()
                    .unwrap_or_else(|| question.bank_id.clone()),
                category_path: question
                    .category_id
                    .as_deref()
                    .and_then(|id| build_path(id, &categories)),
                question_type: question.question_type,
                stem: question.stem.clone(),
                options: question.options.clone(),
                answer_json: question.answer_json.clone(),
                reference_answer: question.reference_answer.clone(),
                explanation: question.explanation.clone(),
                difficulty: question.difficulty,
                default_score: question.default_score,
                scoring_rubric: question.scoring_rubric.clone(),
                knowledge_point_paths: question
                    .knowledge_points
                    .iter()
                    .map(|point| {
                        build_path(&point.id, &knowledge_points)
                            .unwrap_or_else(|| point.name.clone())
                    })
                    .collect(),
                tag_names: question.tags.iter().map(|tag| tag.name.clone()).collect(),
                source_document_id: question.source.document_id.clone(),
                source_page_numbers: question.source.page_numbers.clone(),
                source_excerpt: question.source.excerpt.clone(),
                review_status: question.review_status,
                current_version_no: question.current_version_no,
                created_at: question.created_at,
            })
            .collect())
    }

    async fn get_question(&self, id: &str) -> Result<Option<Question>, RepositoryError> {
        let row = sqlx::query_as::<_, QuestionRow>("SELECT * FROM questions WHERE id = ?")
            .bind(id)
            .fetch_optional(self.database.pool())
            .await
            .map_err(database_error)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let id = row.id.clone();
        let (mut knowledge_points, mut tags) =
            self.load_relations(std::slice::from_ref(&id)).await?;
        let question = row.into_question(
            knowledge_points.remove(&id).unwrap_or_default(),
            tags.remove(&id).unwrap_or_default(),
        )?;
        Ok(Some(question))
    }

    async fn create_question(
        &self,
        record: &NewQuestionRecord,
    ) -> Result<Question, RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let question_id = insert_question_record(&mut tx, record).await?;
        tx.commit().await.map_err(database_error)?;
        self.get_question(&question_id)
            .await?
            .ok_or_else(|| RepositoryError::Backend("question disappeared after create".to_owned()))
    }

    async fn update_question(
        &self,
        id: &str,
        record: &UpdateQuestionRecord,
    ) -> Result<Question, RepositoryError> {
        let options_json = serialize_json(&record.content.options)?;
        let answer_json = record
            .content
            .answer_json
            .as_ref()
            .map(serialize_json)
            .transpose()?;
        let rubric_json = serialize_json(&record.content.scoring_rubric)?;
        let pages_json = serialize_json(&record.content.source.page_numbers)?;
        let source_snapshot_json = record
            .content
            .source
            .snapshot
            .as_ref()
            .map(serialize_json)
            .transpose()?;
        let snapshot_json = serialize_json(&record.snapshot)?;

        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let current = sqlx::query_as::<_, QuestionRow>(
            "SELECT * FROM questions WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?
        .ok_or_else(|| RepositoryError::NotFound("题目不存在".to_owned()))?;
        if current.revision != record.expected_revision {
            return Err(RepositoryError::Conflict(
                "记录已被更新，请刷新后重试".to_owned(),
            ));
        }
        let next_version = current.current_version_no + 1;
        let updated = sqlx::query(
            "UPDATE questions \
             SET category_id = ?, type = ?, stem = ?, options_json = ?, answer_json = ?, \
                 reference_answer = ?, explanation = ?, difficulty = ?, default_score = ?, \
                 scoring_rubric_json = ?, source_document_id = ?, source_page_numbers_json = ?, \
                 source_snapshot_json = ?, source_excerpt = ?, current_version_no = ?, \
                 revision = revision + 1, updated_at = ? \
             WHERE id = ? AND revision = ? AND deleted_at IS NULL",
        )
        .bind(record.content.category_id.as_deref())
        .bind(record.content.question_type.as_str())
        .bind(&record.content.stem)
        .bind(options_json)
        .bind(answer_json)
        .bind(record.content.reference_answer.as_deref())
        .bind(record.content.explanation.as_deref())
        .bind(record.content.difficulty.as_str())
        .bind(record.content.default_score)
        .bind(rubric_json)
        .bind(record.content.source.document_id.as_deref())
        .bind(pages_json)
        .bind(source_snapshot_json)
        .bind(record.content.source.excerpt.as_deref())
        .bind(next_version)
        .bind(record.now_ms)
        .bind(id)
        .bind(record.expected_revision)
        .execute(&mut *tx)
        .await
        .map_err(|error| content_db_error(error, "题目数据冲突", "题目数据无效"))?;
        if updated.rows_affected() != 1 {
            return Err(RepositoryError::Conflict(
                "记录已被更新，请刷新后重试".to_owned(),
            ));
        }
        sqlx::query(
            "INSERT INTO question_versions \
             (id, question_id, version_no, snapshot_json, snapshot_version, change_type, \
              change_note, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(id)
        .bind(next_version)
        .bind(snapshot_json)
        .bind(record.snapshot.snapshot_version)
        .bind(record.change_type.as_str())
        .bind(record.change_note.as_deref())
        .bind(record.now_ms)
        .execute(&mut *tx)
        .await
        .map_err(|error| content_db_error(error, "版本数据冲突", "版本数据无效"))?;
        sqlx::query("DELETE FROM question_knowledge_points WHERE question_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        sqlx::query("DELETE FROM question_tag_relations WHERE question_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        insert_relations(&mut tx, id, &record.content, record.now_ms).await?;
        tx.commit().await.map_err(database_error)?;

        self.get_question(id)
            .await?
            .ok_or_else(|| RepositoryError::Backend("question disappeared after update".to_owned()))
    }

    async fn delete_question(
        &self,
        id: &str,
        expected_revision: i64,
        now_ms: i64,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let current = sqlx::query_as::<_, QuestionRow>("SELECT * FROM questions WHERE id = ?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(database_error)?
            .ok_or_else(|| RepositoryError::NotFound("题目不存在".to_owned()))?;
        if current.deleted_at.is_some() {
            return Err(RepositoryError::NotFound("题目不存在".to_owned()));
        }
        if current.revision != expected_revision {
            return Err(RepositoryError::Conflict(
                "记录已被更新，请刷新后重试".to_owned(),
            ));
        }
        let updated = sqlx::query(
            "UPDATE questions \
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
            return Err(RepositoryError::Conflict(
                "记录已被更新，请刷新后重试".to_owned(),
            ));
        }
        tx.commit().await.map_err(database_error)?;
        Ok(())
    }

    async fn restore_question(
        &self,
        id: &str,
        expected_revision: i64,
        now_ms: i64,
    ) -> Result<Question, RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let current = sqlx::query_as::<_, QuestionRow>("SELECT * FROM questions WHERE id = ?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(database_error)?
            .ok_or_else(|| RepositoryError::NotFound("题目不存在".to_owned()))?;
        if current.deleted_at.is_none() {
            return Err(RepositoryError::Conflict("题目未删除".to_owned()));
        }
        if current.revision != expected_revision {
            return Err(RepositoryError::Conflict(
                "记录已被更新，请刷新后重试".to_owned(),
            ));
        }
        let updated = sqlx::query(
            "UPDATE questions \
             SET status = 'active', deleted_at = NULL, revision = revision + 1, updated_at = ? \
             WHERE id = ? AND revision = ? AND deleted_at IS NOT NULL",
        )
        .bind(now_ms)
        .bind(id)
        .bind(expected_revision)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        if updated.rows_affected() != 1 {
            return Err(RepositoryError::Conflict(
                "记录已被更新，请刷新后重试".to_owned(),
            ));
        }
        tx.commit().await.map_err(database_error)?;
        self.get_question(id).await?.ok_or_else(|| {
            RepositoryError::Backend("question disappeared after restore".to_owned())
        })
    }

    async fn list_versions(
        &self,
        question_id: &str,
    ) -> Result<Vec<QuestionVersion>, RepositoryError> {
        let rows = sqlx::query_as::<_, QuestionVersionRow>(
            "SELECT * FROM question_versions WHERE question_id = ? \
             ORDER BY version_no DESC",
        )
        .bind(question_id)
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        rows.into_iter()
            .map(QuestionVersionRow::into_version)
            .collect()
    }

    async fn get_version(
        &self,
        question_id: &str,
        version_no: i64,
    ) -> Result<Option<QuestionVersion>, RepositoryError> {
        let row = sqlx::query_as::<_, QuestionVersionRow>(
            "SELECT * FROM question_versions WHERE question_id = ? AND version_no = ?",
        )
        .bind(question_id)
        .bind(version_no)
        .fetch_optional(self.database.pool())
        .await
        .map_err(database_error)?;
        row.map(QuestionVersionRow::into_version).transpose()
    }

    async fn review_question(
        &self,
        id: &str,
        expected_revision: i64,
        action: ReviewAction,
        reason: Option<&str>,
        now_ms: i64,
    ) -> Result<Question, RepositoryError> {
        let normalized_reason = action
            .normalize_reason(reason)
            .map_err(|error| RepositoryError::InvalidData(error.message))?;
        let next_status = match action {
            ReviewAction::Confirm => ReviewStatus::Approved,
            ReviewAction::Reject => ReviewStatus::Rejected,
        };
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let current = sqlx::query_as::<_, QuestionRow>(
            "SELECT * FROM questions WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?
        .ok_or_else(|| RepositoryError::NotFound("题目不存在".to_owned()))?;
        if current.revision != expected_revision {
            return Err(RepositoryError::Conflict(
                "记录已被更新，请刷新后重试".to_owned(),
            ));
        }
        if current.review_status != "pending_review" {
            return Err(RepositoryError::Conflict(
                "只有待审核题目可以审核".to_owned(),
            ));
        }
        let updated = sqlx::query(
            "UPDATE questions \
             SET review_status = ?, reviewed_at = ?, rejected_reason = ?, \
                 revision = revision + 1, updated_at = ? \
             WHERE id = ? AND revision = ? AND review_status = 'pending_review' \
               AND deleted_at IS NULL",
        )
        .bind(next_status.as_str())
        .bind(now_ms)
        .bind(normalized_reason.as_deref())
        .bind(now_ms)
        .bind(id)
        .bind(expected_revision)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        if updated.rows_affected() != 1 {
            return Err(RepositoryError::Conflict(
                "记录已被更新，请刷新后重试".to_owned(),
            ));
        }
        sqlx::query(
            "INSERT INTO question_review_events \
             (id, question_id, action, from_status, to_status, reason, created_at) \
             VALUES (?, ?, ?, 'pending_review', ?, ?, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(id)
        .bind(action.as_str())
        .bind(next_status.as_str())
        .bind(normalized_reason.as_deref())
        .bind(now_ms)
        .execute(&mut *tx)
        .await
        .map_err(|error| content_db_error(error, "审核事件冲突", "审核事件无效"))?;
        sqlx::query(
            "UPDATE ai_generation_items \
             SET review_status = ?, reviewed_at = ?, rejected_reason = ? \
             WHERE question_id = ?",
        )
        .bind(next_status.as_str())
        .bind(now_ms)
        .bind(normalized_reason.as_deref())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|error| content_db_error(error, "生成项状态冲突", "生成项状态无效"))?;
        tx.commit().await.map_err(database_error)?;
        self.get_question(id)
            .await?
            .ok_or_else(|| RepositoryError::Backend("question disappeared after review".to_owned()))
    }

    async fn list_review_events(
        &self,
        question_id: &str,
    ) -> Result<Vec<QuestionReviewEvent>, RepositoryError> {
        let rows = sqlx::query_as::<_, ReviewEventRow>(
            "SELECT id, question_id, action, from_status, to_status, reason, created_at \
             FROM question_review_events WHERE question_id = ? \
             ORDER BY created_at DESC, id DESC",
        )
        .bind(question_id)
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        rows.into_iter().map(ReviewEventRow::into_domain).collect()
    }

    async fn lookup_document_source(
        &self,
        document_id: &str,
    ) -> Result<Option<DocumentSourceInfo>, RepositoryError> {
        let row = sqlx::query_as::<_, DocumentSourceRow>(
            "SELECT title, original_filename, page_count FROM documents \
             WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(document_id)
        .fetch_optional(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(row.map(|row| DocumentSourceInfo {
            snapshot: QuestionSourceSnapshot {
                document_id: document_id.to_owned(),
                title: row.title,
                original_filename: row.original_filename,
                page_numbers: Vec::new(),
            },
            page_count: row.page_count,
        }))
    }
}

impl SqliteContentRepository {
    async fn rows_to_questions(
        &self,
        rows: Vec<QuestionRow>,
    ) -> Result<Vec<Question>, RepositoryError> {
        let ids: Vec<String> = rows.iter().map(|row| row.id.clone()).collect();
        let (mut knowledge_points, mut tags) = self.load_relations(&ids).await?;
        rows.into_iter()
            .map(|row| {
                let id = row.id.clone();
                row.into_question(
                    knowledge_points.remove(&id).unwrap_or_default(),
                    tags.remove(&id).unwrap_or_default(),
                )
            })
            .collect()
    }

    async fn load_relations(
        &self,
        question_ids: &[String],
    ) -> Result<
        (
            HashMap<String, Vec<QuestionKnowledgePoint>>,
            HashMap<String, Vec<NamedRef>>,
        ),
        RepositoryError,
    > {
        if question_ids.is_empty() {
            return Ok((HashMap::new(), HashMap::new()));
        }
        let mut point_builder = QueryBuilder::<Sqlite>::new(
            "SELECT qkp.question_id, kp.id, kp.name, qkp.is_primary \
             FROM question_knowledge_points qkp \
             JOIN knowledge_points kp ON kp.id = qkp.knowledge_point_id \
             WHERE qkp.question_id IN (",
        );
        {
            let mut separated = point_builder.separated(", ");
            for id in question_ids {
                separated.push_bind(id);
            }
        }
        point_builder.push(") ORDER BY qkp.question_id, kp.id");
        let point_rows = point_builder
            .build_query_as::<QuestionKpRow>()
            .fetch_all(self.database.pool())
            .await
            .map_err(database_error)?;
        let mut points: HashMap<String, Vec<QuestionKnowledgePoint>> = HashMap::new();
        for row in point_rows {
            points
                .entry(row.question_id)
                .or_default()
                .push(QuestionKnowledgePoint {
                    id: row.id,
                    name: row.name,
                    is_primary: row.is_primary != 0,
                });
        }

        let mut tag_builder = QueryBuilder::<Sqlite>::new(
            "SELECT qtr.question_id, qt.id, qt.name \
             FROM question_tag_relations qtr \
             JOIN question_tags qt ON qt.id = qtr.tag_id \
             WHERE qtr.question_id IN (",
        );
        {
            let mut separated = tag_builder.separated(", ");
            for id in question_ids {
                separated.push_bind(id);
            }
        }
        tag_builder.push(") AND qt.deleted_at IS NULL ORDER BY qtr.question_id, qt.id");
        let tag_rows = tag_builder
            .build_query_as::<QuestionTagRow>()
            .fetch_all(self.database.pool())
            .await
            .map_err(database_error)?;
        let mut tags: HashMap<String, Vec<NamedRef>> = HashMap::new();
        for row in tag_rows {
            tags.entry(row.question_id).or_default().push(NamedRef {
                id: row.id,
                name: row.name,
            });
        }
        Ok((points, tags))
    }
}

pub(crate) async fn insert_question_record(
    tx: &mut sqlx::Transaction<'_, Sqlite>,
    record: &NewQuestionRecord,
) -> Result<String, RepositoryError> {
    let options_json = serialize_json(&record.content.options)?;
    let answer_json = record
        .content
        .answer_json
        .as_ref()
        .map(serialize_json)
        .transpose()?;
    let rubric_json = serialize_json(&record.content.scoring_rubric)?;
    let pages_json = serialize_json(&record.content.source.page_numbers)?;
    let source_snapshot_json = record
        .content
        .source
        .snapshot
        .as_ref()
        .map(serialize_json)
        .transpose()?;
    let snapshot_json = serialize_json(&record.snapshot)?;
    let question_id = Uuid::new_v4().to_string();
    let change_type = match record.origin {
        QuestionOrigin::Manual => ChangeType::Create,
        QuestionOrigin::Import => ChangeType::Import,
        QuestionOrigin::Ai => ChangeType::AiGenerate,
    };
    sqlx::query(
        "INSERT INTO questions \
         (id, bank_id, category_id, type, stem, options_json, answer_json, \
          reference_answer, explanation, difficulty, default_score, scoring_rubric_json, \
          review_status, status, created_via, ai_generated, ai_generation_job_id, \
          source_document_id, source_page_numbers_json, source_snapshot_json, \
          source_excerpt, current_version_no, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'active', ?, ?, ?, ?, ?, ?, ?, 1, ?, ?)",
    )
    .bind(&question_id)
    .bind(&record.bank_id)
    .bind(record.content.category_id.as_deref())
    .bind(record.content.question_type.as_str())
    .bind(&record.content.stem)
    .bind(options_json)
    .bind(answer_json)
    .bind(record.content.reference_answer.as_deref())
    .bind(record.content.explanation.as_deref())
    .bind(record.content.difficulty.as_str())
    .bind(record.content.default_score)
    .bind(rubric_json)
    .bind(record.review_status.as_str())
    .bind(record.origin.as_str())
    .bind(i64::from(record.origin == QuestionOrigin::Ai))
    .bind(record.ai_generation_job_id.as_deref())
    .bind(record.content.source.document_id.as_deref())
    .bind(pages_json)
    .bind(source_snapshot_json)
    .bind(record.content.source.excerpt.as_deref())
    .bind(record.now_ms)
    .bind(record.now_ms)
    .execute(&mut **tx)
    .await
    .map_err(|error| content_db_error(error, "题目数据冲突", "题目数据无效"))?;
    sqlx::query(
        "INSERT INTO question_versions \
         (id, question_id, version_no, snapshot_json, snapshot_version, change_type, \
          change_note, created_at) \
         VALUES (?, ?, 1, ?, ?, ?, ?, ?)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(&question_id)
    .bind(snapshot_json)
    .bind(record.snapshot.snapshot_version)
    .bind(change_type.as_str())
    .bind(record.change_note.as_deref())
    .bind(record.now_ms)
    .execute(&mut **tx)
    .await
    .map_err(|error| content_db_error(error, "版本数据冲突", "版本数据无效"))?;
    insert_relations(tx, &question_id, &record.content, record.now_ms).await?;
    Ok(question_id)
}

async fn insert_relations(
    tx: &mut sqlx::Transaction<'_, Sqlite>,
    question_id: &str,
    content: &aqb_domain::content::QuestionContent,
    now_ms: i64,
) -> Result<(), RepositoryError> {
    for point_id in &content.knowledge_point_ids {
        let is_primary =
            i64::from(content.primary_knowledge_point_id.as_deref() == Some(point_id.as_str()));
        sqlx::query(
            "INSERT INTO question_knowledge_points \
             (id, question_id, knowledge_point_id, is_primary, created_at) \
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(question_id)
        .bind(point_id)
        .bind(is_primary)
        .bind(now_ms)
        .execute(&mut **tx)
        .await
        .map_err(|error| content_db_error(error, "知识点关系冲突", "知识点关系无效"))?;
    }
    for tag_id in &content.tag_ids {
        sqlx::query(
            "INSERT INTO question_tag_relations \
             (id, question_id, tag_id, created_at) VALUES (?, ?, ?, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(question_id)
        .bind(tag_id)
        .bind(now_ms)
        .execute(&mut **tx)
        .await
        .map_err(|error| content_db_error(error, "标签关系冲突", "标签关系无效"))?;
    }
    Ok(())
}
