use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use aqb_common::now_ms;
use aqb_domain::content::{
    normalize_name, normalize_optional_text, normalize_tag_name, validate_description, BankStatus,
    Category, ChangeType, KnowledgePoint, KnowledgeStatus, NamedRef, Question, QuestionBank,
    QuestionContent, QuestionDraft, QuestionKnowledgePoint, QuestionOrigin, QuestionReviewEvent,
    QuestionSource, QuestionTag, QuestionVersion, QuestionVersionSnapshot, ReviewAction,
    ReviewStatus,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};

use super::codec::{
    ExportFile, ExportQuestions, ImportQuestion, ImportQuestions, ImportReport, ImportRowError,
    QuestionCodec, MAX_EXPORT_ROWS, MAX_IMPORT_BYTES, MAX_IMPORT_ROWS,
};
use super::dto::{
    CategoryFilter, CreateBank, CreateCategory, CreateKnowledgePoint, CreateQuestion, CreateTag,
    KnowledgePointFilter, List, MergeKnowledgePoints, NewQuestionRecord, Page, QuestionFilter,
    ReviewQuestion, UpdateBank, UpdateCategory, UpdateKnowledgePoint, UpdateQuestion,
    UpdateQuestionRecord, UpdateTag,
};
use super::error::ContentError;
use super::repository::{QuestionRepository, TaxonomyRepository};

const SNAPSHOT_VERSION: i64 = 1;
const CHANGE_NOTE_MAX_CHARS: usize = 2_000;

#[derive(Clone)]
pub struct ContentService {
    taxonomy: Arc<dyn TaxonomyRepository>,
    questions: Arc<dyn QuestionRepository>,
    codec: Arc<dyn QuestionCodec>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SourceMode {
    ResolveDocument,
    Preserve,
}

struct PreparedQuestion {
    content: QuestionContent,
    snapshot: QuestionVersionSnapshot,
}

/// Raw export payload produced by the content service before persistence.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportedQuestionFile {
    pub filename: String,
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

impl ContentService {
    pub fn new(
        taxonomy: Arc<dyn TaxonomyRepository>,
        questions: Arc<dyn QuestionRepository>,
        codec: Arc<dyn QuestionCodec>,
    ) -> Self {
        Self {
            taxonomy,
            questions,
            codec,
        }
    }

    pub async fn list_banks(
        &self,
        status: Option<BankStatus>,
    ) -> Result<List<QuestionBank>, ContentError> {
        let items = self.taxonomy.list_banks(status).await?;
        Ok(List {
            total: items.len() as i64,
            items,
        })
    }

    pub async fn get_bank(&self, id: &str) -> Result<QuestionBank, ContentError> {
        self.taxonomy
            .get_bank(id)
            .await?
            .ok_or_else(|| ContentError::NotFound("题库不存在".to_owned()))
    }

    pub async fn create_bank(&self, request: CreateBank) -> Result<QuestionBank, ContentError> {
        let name = normalize_name(&request.name, "题库名称")?;
        let description = validate_description(request.description.as_deref())?;
        Ok(self
            .taxonomy
            .create_bank(&name, description.as_deref(), request.sort_order, now_ms())
            .await?)
    }

    pub async fn update_bank(
        &self,
        id: &str,
        request: UpdateBank,
    ) -> Result<QuestionBank, ContentError> {
        let name = normalize_name(&request.name, "题库名称")?;
        let description = validate_description(request.description.as_deref())?;
        Ok(self
            .taxonomy
            .update_bank(
                id,
                request.expected_revision,
                &name,
                description.as_deref(),
                request.sort_order,
                request.status,
                now_ms(),
            )
            .await?)
    }

    pub async fn delete_bank(&self, id: &str, expected_revision: i64) -> Result<(), ContentError> {
        Ok(self
            .taxonomy
            .delete_bank(id, expected_revision, now_ms())
            .await?)
    }

    pub async fn list_categories(
        &self,
        filter: CategoryFilter,
    ) -> Result<List<Category>, ContentError> {
        let items = self.taxonomy.list_categories(&filter).await?;
        Ok(List {
            total: items.len() as i64,
            items,
        })
    }

    pub async fn get_category(&self, id: &str) -> Result<Category, ContentError> {
        self.taxonomy
            .get_category(id)
            .await?
            .ok_or_else(|| ContentError::NotFound("分类不存在".to_owned()))
    }

    pub async fn create_category(&self, request: CreateCategory) -> Result<Category, ContentError> {
        let name = normalize_name(&request.name, "分类名称")?;
        let description = validate_description(request.description.as_deref())?;
        let bank_id = required_id(&request.bank_id, "题库 ID")?;
        let parent_id = optional_id(request.parent_id.as_deref());
        Ok(self
            .taxonomy
            .create_category(
                bank_id,
                parent_id,
                &name,
                description.as_deref(),
                request.sort_order,
                now_ms(),
            )
            .await?)
    }

    pub async fn update_category(
        &self,
        id: &str,
        request: UpdateCategory,
    ) -> Result<Category, ContentError> {
        let name = normalize_name(&request.name, "分类名称")?;
        let description = validate_description(request.description.as_deref())?;
        let parent_id = optional_id(request.parent_id.as_deref());
        Ok(self
            .taxonomy
            .update_category(
                id,
                request.expected_revision,
                &name,
                description.as_deref(),
                request.sort_order,
                parent_id,
                now_ms(),
            )
            .await?)
    }

    pub async fn delete_category(
        &self,
        id: &str,
        expected_revision: i64,
    ) -> Result<(), ContentError> {
        Ok(self
            .taxonomy
            .delete_category(id, expected_revision, now_ms())
            .await?)
    }

    pub async fn list_knowledge_points(
        &self,
        filter: KnowledgePointFilter,
    ) -> Result<List<KnowledgePoint>, ContentError> {
        let items = self.taxonomy.list_knowledge_points(&filter).await?;
        Ok(List {
            total: items.len() as i64,
            items,
        })
    }

    pub async fn get_knowledge_point(&self, id: &str) -> Result<KnowledgePoint, ContentError> {
        self.taxonomy
            .get_knowledge_point(id)
            .await?
            .ok_or_else(|| ContentError::NotFound("知识点不存在".to_owned()))
    }

    pub async fn create_knowledge_point(
        &self,
        request: CreateKnowledgePoint,
    ) -> Result<KnowledgePoint, ContentError> {
        let name = normalize_name(&request.name, "知识点名称")?;
        let description = validate_description(request.description.as_deref())?;
        let bank_id = required_id(&request.bank_id, "题库 ID")?;
        let parent_id = optional_id(request.parent_id.as_deref());
        Ok(self
            .taxonomy
            .create_knowledge_point(
                bank_id,
                parent_id,
                &name,
                description.as_deref(),
                request.sort_order,
                now_ms(),
            )
            .await?)
    }

    pub async fn update_knowledge_point(
        &self,
        id: &str,
        request: UpdateKnowledgePoint,
    ) -> Result<KnowledgePoint, ContentError> {
        let name = normalize_name(&request.name, "知识点名称")?;
        let description = validate_description(request.description.as_deref())?;
        let parent_id = optional_id(request.parent_id.as_deref());
        Ok(self
            .taxonomy
            .update_knowledge_point(
                id,
                request.expected_revision,
                &name,
                description.as_deref(),
                request.sort_order,
                parent_id,
                now_ms(),
            )
            .await?)
    }

    pub async fn delete_knowledge_point(
        &self,
        id: &str,
        expected_revision: i64,
    ) -> Result<(), ContentError> {
        Ok(self
            .taxonomy
            .delete_knowledge_point(id, expected_revision, now_ms())
            .await?)
    }

    pub async fn merge_knowledge_points(
        &self,
        source_id: &str,
        request: MergeKnowledgePoints,
    ) -> Result<KnowledgePoint, ContentError> {
        let source_id = required_id(source_id, "源知识点 ID")?;
        let target_id = required_id(&request.target_id, "目标知识点 ID")?;
        Ok(self
            .taxonomy
            .merge_knowledge_points(
                source_id,
                target_id,
                request.source_expected_revision,
                request.target_expected_revision,
                now_ms(),
            )
            .await?)
    }

    pub async fn list_tags(&self) -> Result<List<QuestionTag>, ContentError> {
        let items = self.taxonomy.list_tags().await?;
        Ok(List {
            total: items.len() as i64,
            items,
        })
    }

    pub async fn get_tag(&self, id: &str) -> Result<QuestionTag, ContentError> {
        self.taxonomy
            .get_tag(id)
            .await?
            .ok_or_else(|| ContentError::NotFound("标签不存在".to_owned()))
    }

    pub async fn create_tag(&self, request: CreateTag) -> Result<QuestionTag, ContentError> {
        let name = normalize_tag_name(&request.name)?;
        Ok(self.taxonomy.create_tag(&name, now_ms()).await?)
    }

    pub async fn update_tag(
        &self,
        id: &str,
        request: UpdateTag,
    ) -> Result<QuestionTag, ContentError> {
        let name = normalize_tag_name(&request.name)?;
        Ok(self
            .taxonomy
            .update_tag(id, request.expected_revision, &name, now_ms())
            .await?)
    }

    pub async fn delete_tag(&self, id: &str, expected_revision: i64) -> Result<(), ContentError> {
        Ok(self
            .taxonomy
            .delete_tag(id, expected_revision, now_ms())
            .await?)
    }

    /// Validate a queued import request before the intake file is persisted.
    pub async fn validate_import_upload(
        &self,
        bank_id: &str,
        filename: &str,
        bytes: &[u8],
    ) -> Result<(), ContentError> {
        let bank_id = required_id(bank_id, "题库 ID")?;
        if self.taxonomy.get_bank(bank_id).await?.is_none() {
            return Err(ContentError::NotFound("题库不存在".to_owned()));
        }
        let filename = filename.trim();
        if filename.is_empty() {
            return Err(ContentError::Validation("导入文件名不能为空".to_owned()));
        }
        if bytes.is_empty() {
            return Err(ContentError::Validation("导入文件为空".to_owned()));
        }
        if bytes.len() > MAX_IMPORT_BYTES {
            return Err(ContentError::Validation(
                "导入文件不能超过 10 MB".to_owned(),
            ));
        }
        let extension = std::path::Path::new(filename)
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase);
        if !matches!(extension.as_deref(), Some("json") | Some("xlsx")) {
            return Err(ContentError::Validation(
                "导入仅支持 .json 或 .xlsx 文件".to_owned(),
            ));
        }
        Ok(())
    }

    pub async fn import_questions(
        &self,
        request: ImportQuestions,
    ) -> Result<ImportReport, ContentError> {
        let bytes = STANDARD
            .decode(request.content_base64.trim())
            .map_err(|_| ContentError::Validation("导入文件内容不是有效 Base64".to_owned()))?;
        self.import_questions_bytes(&request.bank_id, &request.filename, &bytes)
            .await
    }

    pub async fn import_questions_bytes(
        &self,
        bank_id: &str,
        filename: &str,
        bytes: &[u8],
    ) -> Result<ImportReport, ContentError> {
        self.validate_import_upload(bank_id, filename, bytes)
            .await?;
        let bank_id = required_id(bank_id, "题库 ID")?.to_owned();
        let filename = filename.trim();
        let rows = self.codec.decode(filename, bytes)?;
        if rows.is_empty() {
            return Err(ContentError::Validation("导入文件中没有题目".to_owned()));
        }
        if rows.len() > MAX_IMPORT_ROWS {
            return Err(ContentError::Validation(format!(
                "导入题目不能超过 {MAX_IMPORT_ROWS} 行"
            )));
        }

        let mut imported = 0i64;
        let mut failed = 0i64;
        let mut errors = Vec::new();
        for row in rows {
            match row.payload {
                Err(message) => {
                    failed += 1;
                    errors.push(ImportRowError {
                        row: row.row,
                        message,
                    });
                }
                Ok(question) => match self.import_question(&bank_id, question).await {
                    Ok(_) => imported += 1,
                    Err(error) => {
                        failed += 1;
                        errors.push(ImportRowError {
                            row: row.row,
                            message: content_error_message(&error),
                        });
                    }
                },
            }
        }
        Ok(ImportReport {
            imported,
            failed,
            errors,
        })
    }

    pub async fn export_questions(
        &self,
        request: ExportQuestions,
    ) -> Result<ExportFile, ContentError> {
        let exported = self.export_questions_bytes(request).await?;
        Ok(ExportFile {
            filename: exported.filename,
            mime_type: exported.mime_type,
            content_base64: STANDARD.encode(exported.bytes),
        })
    }

    pub async fn export_questions_bytes(
        &self,
        request: ExportQuestions,
    ) -> Result<ExportedQuestionFile, ContentError> {
        let ExportQuestions { format, mut filter } = request;
        filter.q = normalize_query(filter.q.as_deref())?;
        let rows = self.questions.list_questions_for_export(&filter).await?;
        if rows.len() > MAX_EXPORT_ROWS {
            return Err(ContentError::Validation(format!(
                "导出题目不能超过 {MAX_EXPORT_ROWS} 行"
            )));
        }
        let bytes = self.codec.encode(format, &rows)?;
        let filename = format!("questions-export-{}.{}", now_ms(), format.extension());
        Ok(ExportedQuestionFile {
            filename,
            mime_type: format.mime_type().to_owned(),
            bytes,
        })
    }

    pub async fn list_questions(
        &self,
        filter: &QuestionFilter,
    ) -> Result<Page<Question>, ContentError> {
        let mut filter = filter.clone();
        filter.page = filter.page.max(1);
        filter.page_size = filter.page_size.clamp(1, 200);
        filter.q = normalize_query(filter.q.as_deref())?;
        Ok(self.questions.list_questions(&filter).await?)
    }

    pub async fn get_question(&self, id: &str) -> Result<Question, ContentError> {
        self.require_question(id).await
    }

    pub async fn create_question(&self, request: CreateQuestion) -> Result<Question, ContentError> {
        self.create_question_with_origin(request, QuestionOrigin::Manual, None)
            .await
    }

    pub async fn create_ai_question(
        &self,
        request: CreateQuestion,
        ai_generation_job_id: Option<String>,
    ) -> Result<Question, ContentError> {
        self.create_question_with_origin(request, QuestionOrigin::Ai, ai_generation_job_id)
            .await
    }

    pub async fn prepare_ai_question(
        &self,
        bank_id: &str,
        draft: aqb_domain::content::QuestionDraft,
        ai_generation_job_id: &str,
        now_ms: i64,
    ) -> Result<NewQuestionRecord, ContentError> {
        let bank_id = required_id(bank_id, "题库 ID")?.to_owned();
        let prepared = self
            .prepare_question(&bank_id, draft, SourceMode::ResolveDocument)
            .await?;
        Ok(NewQuestionRecord {
            bank_id,
            content: prepared.content,
            snapshot: prepared.snapshot,
            origin: QuestionOrigin::Ai,
            review_status: ReviewStatus::PendingReview,
            ai_generation_job_id: Some(ai_generation_job_id.to_owned()),
            change_note: None,
            now_ms,
        })
    }

    async fn create_question_with_origin(
        &self,
        request: CreateQuestion,
        origin: QuestionOrigin,
        ai_generation_job_id: Option<String>,
    ) -> Result<Question, ContentError> {
        let bank_id = required_id(&request.bank_id, "题库 ID")?.to_owned();
        let draft = QuestionDraft {
            question_type: request.question_type,
            stem: request.stem,
            options: request.options,
            answer_json: request.answer_json,
            reference_answer: request.reference_answer,
            explanation: request.explanation,
            difficulty: request.difficulty,
            default_score: request.default_score,
            scoring_rubric: request.scoring_rubric,
            category_id: request.category_id,
            knowledge_point_ids: request.knowledge_point_ids,
            primary_knowledge_point_id: request.primary_knowledge_point_id,
            tag_ids: request.tag_ids,
            source: QuestionSource {
                document_id: request.source_document_id,
                page_numbers: request.source_page_numbers,
                snapshot: None,
                excerpt: request.source_excerpt,
            },
        };
        let prepared = self
            .prepare_question(&bank_id, draft, SourceMode::ResolveDocument)
            .await?;
        self.persist_created_question(&bank_id, prepared, origin, ai_generation_job_id, None)
            .await
    }

    async fn persist_created_question(
        &self,
        bank_id: &str,
        prepared: PreparedQuestion,
        origin: QuestionOrigin,
        ai_generation_job_id: Option<String>,
        change_note: Option<String>,
    ) -> Result<Question, ContentError> {
        let record = NewQuestionRecord {
            bank_id: bank_id.to_owned(),
            content: prepared.content,
            snapshot: prepared.snapshot,
            origin,
            review_status: origin.initial_review_status(),
            ai_generation_job_id: if origin == QuestionOrigin::Ai {
                ai_generation_job_id
            } else {
                None
            },
            change_note,
            now_ms: now_ms(),
        };
        Ok(self.questions.create_question(&record).await?)
    }

    async fn import_question(
        &self,
        bank_id: &str,
        imported: ImportQuestion,
    ) -> Result<Question, ContentError> {
        let ImportQuestion {
            category_path,
            question_type,
            stem,
            options,
            answer_json,
            reference_answer,
            explanation,
            difficulty,
            default_score,
            scoring_rubric,
            knowledge_point_paths,
            tag_names,
            source_document_id,
            source_page_numbers,
            source_excerpt,
        } = imported;
        let category_id = self
            .resolve_category_path(bank_id, category_path.as_deref())
            .await?;
        let knowledge_point_ids = self
            .resolve_import_knowledge_points(bank_id, &knowledge_point_paths)
            .await?;
        let tag_names = normalize_import_tag_names(&tag_names)?;
        let draft = QuestionDraft {
            question_type,
            stem,
            options,
            answer_json,
            reference_answer,
            explanation,
            difficulty,
            default_score,
            scoring_rubric,
            category_id,
            knowledge_point_ids,
            primary_knowledge_point_id: None,
            tag_ids: Vec::new(),
            source: QuestionSource {
                document_id: source_document_id,
                page_numbers: source_page_numbers,
                snapshot: None,
                excerpt: source_excerpt,
            },
        };
        let preliminary = self
            .prepare_question(bank_id, draft, SourceMode::ResolveDocument)
            .await?;
        let tag_ids = self.resolve_or_create_tags(&tag_names).await?;
        let PreparedQuestion { content, .. } = preliminary;
        let draft = QuestionDraft {
            question_type: content.question_type,
            stem: content.stem,
            options: content.options,
            answer_json: content.answer_json,
            reference_answer: content.reference_answer,
            explanation: content.explanation,
            difficulty: content.difficulty,
            default_score: content.default_score,
            scoring_rubric: content.scoring_rubric,
            category_id: content.category_id,
            knowledge_point_ids: content.knowledge_point_ids,
            primary_knowledge_point_id: content.primary_knowledge_point_id,
            tag_ids,
            source: content.source,
        };
        let prepared = self
            .prepare_question(bank_id, draft, SourceMode::Preserve)
            .await?;
        self.persist_created_question(bank_id, prepared, QuestionOrigin::Import, None, None)
            .await
    }

    async fn resolve_category_path(
        &self,
        bank_id: &str,
        path: Option<&str>,
    ) -> Result<Option<String>, ContentError> {
        let Some(raw) = path.map(str::trim).filter(|path| !path.is_empty()) else {
            return Ok(None);
        };
        let segments: Vec<&str> = raw
            .split('/')
            .map(str::trim)
            .filter(|segment| !segment.is_empty())
            .collect();
        if segments.is_empty() {
            return Err(ContentError::Validation(format!("分类不存在: {raw}")));
        }
        let categories = self
            .taxonomy
            .list_categories(&CategoryFilter {
                bank_id: Some(bank_id.to_owned()),
                parent_id: None,
            })
            .await?;
        let mut parent_id: Option<String> = None;
        let mut resolved = None;
        for segment in segments {
            let Some(category) = categories
                .iter()
                .find(|category| category.parent_id == parent_id && category.name == segment)
            else {
                return Err(ContentError::Validation(format!("分类不存在: {raw}")));
            };
            parent_id = Some(category.id.clone());
            resolved = Some(category.id.clone());
        }
        Ok(resolved)
    }

    async fn resolve_import_knowledge_points(
        &self,
        bank_id: &str,
        references: &[String],
    ) -> Result<Vec<String>, ContentError> {
        if references.is_empty() {
            return Ok(Vec::new());
        }
        let points = self
            .taxonomy
            .list_knowledge_points(&KnowledgePointFilter {
                bank_id: Some(bank_id.to_owned()),
                status: Some(KnowledgeStatus::Active),
                include_deleted: false,
                ..KnowledgePointFilter::default()
            })
            .await?;
        let mut ids = Vec::new();
        for reference in references {
            let raw = reference.trim();
            if raw.is_empty() {
                continue;
            }
            let point = if raw.contains('/') {
                let segments: Vec<&str> = raw
                    .split('/')
                    .map(str::trim)
                    .filter(|segment| !segment.is_empty())
                    .collect();
                if segments.is_empty() {
                    return Err(ContentError::Validation(format!("知识点不存在: {raw}")));
                }
                let mut parent_id: Option<String> = None;
                let mut resolved = None;
                for segment in segments {
                    let Some(found) = points
                        .iter()
                        .find(|point| point.parent_id == parent_id && point.name == segment)
                    else {
                        return Err(ContentError::Validation(format!("知识点不存在: {raw}")));
                    };
                    parent_id = Some(found.id.clone());
                    resolved = Some(found);
                }
                resolved.ok_or_else(|| ContentError::Validation(format!("知识点不存在: {raw}")))?
            } else if let Some(id) = parse_legacy_knowledge_reference(raw) {
                points
                    .iter()
                    .find(|point| point.id == id)
                    .ok_or_else(|| ContentError::Validation(format!("知识点不存在: {raw}")))?
            } else {
                points
                    .iter()
                    .find(|point| point.parent_id.is_none() && point.name == raw)
                    .ok_or_else(|| ContentError::Validation(format!("知识点不存在: {raw}")))?
            };
            if !ids.contains(&point.id) {
                ids.push(point.id.clone());
            }
        }
        Ok(ids)
    }

    async fn resolve_or_create_tags(&self, names: &[String]) -> Result<Vec<String>, ContentError> {
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let existing = self.taxonomy.list_tags().await?;
        let mut by_name: HashMap<String, String> = existing
            .into_iter()
            .map(|tag| (tag.name.to_lowercase(), tag.id))
            .collect();
        let mut ids = Vec::with_capacity(names.len());
        for name in names {
            let key = name.to_lowercase();
            if let Some(id) = by_name.get(&key) {
                ids.push(id.clone());
                continue;
            }
            let tag = self.taxonomy.create_tag(name, now_ms()).await?;
            by_name.insert(tag.name.to_lowercase(), tag.id.clone());
            ids.push(tag.id);
        }
        Ok(ids)
    }

    pub async fn update_question(
        &self,
        id: &str,
        request: UpdateQuestion,
    ) -> Result<Question, ContentError> {
        let current = self.load_active_question(id).await?;
        ensure_revision(current.revision, request.expected_revision)?;
        let change_note = normalize_optional_text(
            request.change_note.as_deref(),
            "变更说明",
            CHANGE_NOTE_MAX_CHARS,
        )?;
        let draft = QuestionDraft {
            question_type: request.question_type,
            stem: request.stem,
            options: request.options,
            answer_json: request.answer_json,
            reference_answer: request.reference_answer,
            explanation: request.explanation,
            difficulty: request.difficulty,
            default_score: request.default_score,
            scoring_rubric: request.scoring_rubric,
            category_id: request.category_id,
            knowledge_point_ids: request.knowledge_point_ids,
            primary_knowledge_point_id: request.primary_knowledge_point_id,
            tag_ids: request.tag_ids,
            source: current.source.clone(),
        };
        let prepared = self
            .prepare_question(&current.bank_id, draft, SourceMode::Preserve)
            .await?;
        let current_version = self
            .questions
            .get_version(&current.id, current.current_version_no)
            .await?
            .ok_or_else(|| ContentError::Internal("当前版本快照缺失".to_owned()))?;
        if prepared.snapshot.content_matches(&current_version.snapshot) {
            return Ok(current);
        }
        let now = now_ms();
        Ok(self
            .questions
            .update_question(
                id,
                &UpdateQuestionRecord {
                    expected_revision: request.expected_revision,
                    content: prepared.content,
                    snapshot: prepared.snapshot,
                    change_type: ChangeType::Edit,
                    change_note,
                    now_ms: now,
                },
            )
            .await?)
    }

    pub async fn delete_question(
        &self,
        id: &str,
        expected_revision: i64,
    ) -> Result<(), ContentError> {
        Ok(self
            .questions
            .delete_question(id, expected_revision, now_ms())
            .await?)
    }

    pub async fn restore_question(
        &self,
        id: &str,
        expected_revision: i64,
    ) -> Result<Question, ContentError> {
        let current = self.require_question(id).await?;
        if current.deleted_at.is_none() {
            return Err(ContentError::Conflict("题目未删除".to_owned()));
        }
        ensure_revision(current.revision, expected_revision)?;
        let draft = draft_from_question(&current);
        let _ = self
            .prepare_question(&current.bank_id, draft, SourceMode::Preserve)
            .await?;
        Ok(self
            .questions
            .restore_question(id, expected_revision, now_ms())
            .await?)
    }

    pub async fn list_question_versions(
        &self,
        question_id: &str,
    ) -> Result<List<QuestionVersion>, ContentError> {
        let _ = self.require_question(question_id).await?;
        let items = self.questions.list_versions(question_id).await?;
        Ok(List {
            total: items.len() as i64,
            items,
        })
    }

    pub async fn list_review_events(
        &self,
        question_id: &str,
    ) -> Result<Vec<QuestionReviewEvent>, ContentError> {
        let _ = self.require_question(question_id).await?;
        Ok(self.questions.list_review_events(question_id).await?)
    }

    pub async fn get_question_version(
        &self,
        question_id: &str,
        version_no: i64,
    ) -> Result<QuestionVersion, ContentError> {
        let _ = self.require_question(question_id).await?;
        self.questions
            .get_version(question_id, version_no)
            .await?
            .ok_or_else(|| ContentError::NotFound("题目版本不存在".to_owned()))
    }

    pub async fn restore_question_version(
        &self,
        question_id: &str,
        version_no: i64,
        expected_revision: i64,
    ) -> Result<Question, ContentError> {
        let current = self.load_active_question(question_id).await?;
        ensure_revision(current.revision, expected_revision)?;
        let version = self
            .questions
            .get_version(question_id, version_no)
            .await?
            .ok_or_else(|| ContentError::NotFound("题目版本不存在".to_owned()))?;
        if version.snapshot.bank_id != current.bank_id {
            return Err(ContentError::Validation(
                "题目版本不属于当前题库".to_owned(),
            ));
        }
        let (knowledge_point_ids, primary_knowledge_point_id) = self
            .restore_knowledge_point_ids(&current.bank_id, &version.snapshot)
            .await?;
        let draft = draft_from_version(
            &version.snapshot,
            knowledge_point_ids,
            primary_knowledge_point_id,
        );
        let prepared = self
            .prepare_question(&current.bank_id, draft, SourceMode::Preserve)
            .await?;
        Ok(self
            .questions
            .update_question(
                question_id,
                &UpdateQuestionRecord {
                    expected_revision,
                    content: prepared.content,
                    snapshot: prepared.snapshot,
                    change_type: ChangeType::Restore,
                    change_note: Some(format!("恢复至版本 {version_no}")),
                    now_ms: now_ms(),
                },
            )
            .await?)
    }

    pub async fn review_question(
        &self,
        id: &str,
        request: ReviewQuestion,
    ) -> Result<Question, ContentError> {
        let current = self.load_active_question(id).await?;
        ensure_revision(current.revision, request.expected_revision)?;
        if current.review_status != ReviewStatus::PendingReview {
            return Err(ContentError::Conflict("只有待审核题目可以审核".to_owned()));
        }
        let reason = request.action.normalize_reason(request.reason.as_deref())?;
        if request.action == ReviewAction::Confirm {
            let draft = draft_from_question(&current);
            let _ = self
                .prepare_question(&current.bank_id, draft, SourceMode::Preserve)
                .await?;
        }
        Ok(self
            .questions
            .review_question(
                id,
                request.expected_revision,
                request.action,
                reason.as_deref(),
                now_ms(),
            )
            .await?)
    }

    async fn require_question(&self, id: &str) -> Result<Question, ContentError> {
        self.questions
            .get_question(id)
            .await?
            .ok_or_else(|| ContentError::NotFound("题目不存在".to_owned()))
    }

    async fn load_active_question(&self, id: &str) -> Result<Question, ContentError> {
        let question = self.require_question(id).await?;
        if question.deleted_at.is_some() {
            return Err(ContentError::NotFound("题目不存在".to_owned()));
        }
        Ok(question)
    }

    async fn prepare_question(
        &self,
        bank_id: &str,
        draft: QuestionDraft,
        source_mode: SourceMode,
    ) -> Result<PreparedQuestion, ContentError> {
        let mut content = QuestionContent::validate(draft)?;
        if self.taxonomy.get_bank(bank_id).await?.is_none() {
            return Err(ContentError::NotFound("题库不存在".to_owned()));
        }
        self.validate_category(bank_id, content.category_id.as_deref())
            .await?;
        if let Some(document_id) = content.source.document_id.clone() {
            let Some(source) = self.questions.lookup_document_source(&document_id).await? else {
                return Err(ContentError::Validation(
                    "来源资料不存在或已删除".to_owned(),
                ));
            };
            if content
                .source
                .page_numbers
                .iter()
                .any(|page| *page < 1 || *page > source.page_count)
            {
                return Err(ContentError::Validation(
                    "来源页码必须在来源资料的页数范围内".to_owned(),
                ));
            }
            if source_mode == SourceMode::ResolveDocument {
                let mut snapshot = source.snapshot;
                snapshot.page_numbers = content.source.page_numbers.clone();
                content.source.snapshot = Some(snapshot);
            }
        } else if source_mode == SourceMode::ResolveDocument {
            content.source.snapshot = None;
        }
        let knowledge_points = self
            .resolve_active_knowledge_points(bank_id, &content)
            .await?;
        let tags = self.resolve_tags(&content).await?;
        let snapshot = build_snapshot(bank_id, &content, knowledge_points, tags);
        Ok(PreparedQuestion { content, snapshot })
    }

    async fn validate_category(
        &self,
        bank_id: &str,
        category_id: Option<&str>,
    ) -> Result<(), ContentError> {
        let Some(category_id) = category_id else {
            return Ok(());
        };
        let category = self
            .taxonomy
            .get_category(category_id)
            .await?
            .ok_or_else(|| ContentError::Validation("分类不存在或已删除".to_owned()))?;
        if category.bank_id != bank_id {
            return Err(ContentError::Validation("分类不属于当前题库".to_owned()));
        }
        Ok(())
    }

    async fn resolve_active_knowledge_points(
        &self,
        bank_id: &str,
        content: &QuestionContent,
    ) -> Result<Vec<QuestionKnowledgePoint>, ContentError> {
        let mut resolved = Vec::with_capacity(content.knowledge_point_ids.len());
        for id in &content.knowledge_point_ids {
            let point = self
                .taxonomy
                .get_knowledge_point(id)
                .await?
                .ok_or_else(|| ContentError::Validation("知识点不存在或已删除".to_owned()))?;
            if point.bank_id != bank_id {
                return Err(ContentError::Validation("知识点不属于当前题库".to_owned()));
            }
            if point.status != KnowledgeStatus::Active || point.deleted_at.is_some() {
                return Err(ContentError::Validation("知识点已停用或不可用".to_owned()));
            }
            resolved.push(QuestionKnowledgePoint {
                id: point.id.clone(),
                name: point.name,
                is_primary: content.primary_knowledge_point_id.as_deref() == Some(id.as_str()),
            });
        }
        Ok(resolved)
    }

    async fn resolve_tags(&self, content: &QuestionContent) -> Result<Vec<NamedRef>, ContentError> {
        let mut resolved = Vec::with_capacity(content.tag_ids.len());
        for id in &content.tag_ids {
            let tag = self
                .taxonomy
                .get_tag(id)
                .await?
                .ok_or_else(|| ContentError::Validation("标签不存在或已删除".to_owned()))?;
            resolved.push(NamedRef {
                id: tag.id,
                name: tag.name,
            });
        }
        Ok(resolved)
    }

    async fn restore_knowledge_point_ids(
        &self,
        bank_id: &str,
        snapshot: &QuestionVersionSnapshot,
    ) -> Result<(Vec<String>, Option<String>), ContentError> {
        if snapshot.knowledge_points.is_empty() {
            return Ok((Vec::new(), None));
        }
        let points = self
            .taxonomy
            .list_knowledge_points(&KnowledgePointFilter {
                bank_id: Some(bank_id.to_owned()),
                include_deleted: true,
                ..KnowledgePointFilter::default()
            })
            .await?;
        let by_id: HashMap<String, KnowledgePoint> = points
            .into_iter()
            .map(|point| (point.id.clone(), point))
            .collect();
        let mut resolved: Vec<(String, bool)> = Vec::new();
        for reference in &snapshot.knowledge_points {
            let mut current = by_id
                .get(&reference.id)
                .ok_or_else(|| ContentError::Validation("知识点不存在".to_owned()))?;
            let mut visited = HashSet::new();
            while current.status == KnowledgeStatus::Merged {
                if !visited.insert(current.id.clone()) {
                    return Err(ContentError::Validation(
                        "知识点合并关系存在循环".to_owned(),
                    ));
                }
                let target_id = current
                    .merged_into_id
                    .as_deref()
                    .ok_or_else(|| ContentError::Validation("知识点合并信息无效".to_owned()))?;
                current = by_id
                    .get(target_id)
                    .ok_or_else(|| ContentError::Validation("知识点不存在".to_owned()))?;
            }
            if current.bank_id != bank_id
                || current.status != KnowledgeStatus::Active
                || current.deleted_at.is_some()
            {
                return Err(ContentError::Validation("知识点不存在或已停用".to_owned()));
            }
            if let Some(index) = resolved.iter().position(|(id, _)| id == &current.id) {
                if reference.is_primary {
                    resolved[index].1 = true;
                }
            } else {
                resolved.push((current.id.clone(), reference.is_primary));
            }
        }
        let primary = resolved
            .iter()
            .find(|(_, is_primary)| *is_primary)
            .map(|(id, _)| id.clone());
        let ids = resolved.into_iter().map(|(id, _)| id).collect();
        Ok((ids, primary))
    }
}

fn build_snapshot(
    bank_id: &str,
    content: &QuestionContent,
    knowledge_points: Vec<QuestionKnowledgePoint>,
    tags: Vec<NamedRef>,
) -> QuestionVersionSnapshot {
    QuestionVersionSnapshot {
        snapshot_version: SNAPSHOT_VERSION,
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
        knowledge_points,
        tags,
        source: content.source.clone(),
    }
}

fn draft_from_question(question: &Question) -> QuestionDraft {
    QuestionDraft {
        question_type: question.question_type,
        stem: question.stem.clone(),
        options: question.options.clone(),
        answer_json: question.answer_json.clone(),
        reference_answer: question.reference_answer.clone(),
        explanation: question.explanation.clone(),
        difficulty: question.difficulty,
        default_score: question.default_score,
        scoring_rubric: question.scoring_rubric.clone(),
        category_id: question.category_id.clone(),
        knowledge_point_ids: question
            .knowledge_points
            .iter()
            .map(|point| point.id.clone())
            .collect(),
        primary_knowledge_point_id: question
            .knowledge_points
            .iter()
            .find(|point| point.is_primary)
            .map(|point| point.id.clone()),
        tag_ids: question.tags.iter().map(|tag| tag.id.clone()).collect(),
        source: question.source.clone(),
    }
}

fn draft_from_version(
    snapshot: &QuestionVersionSnapshot,
    knowledge_point_ids: Vec<String>,
    primary_knowledge_point_id: Option<String>,
) -> QuestionDraft {
    QuestionDraft {
        question_type: snapshot.question_type,
        stem: snapshot.stem.clone(),
        options: snapshot.options.clone(),
        answer_json: snapshot.answer_json.clone(),
        reference_answer: snapshot.reference_answer.clone(),
        explanation: snapshot.explanation.clone(),
        difficulty: snapshot.difficulty,
        default_score: snapshot.default_score,
        scoring_rubric: snapshot.scoring_rubric.clone(),
        category_id: snapshot.category_id.clone(),
        knowledge_point_ids,
        primary_knowledge_point_id,
        tag_ids: snapshot.tags.iter().map(|tag| tag.id.clone()).collect(),
        source: snapshot.source.clone(),
    }
}

fn ensure_revision(actual: i64, expected: i64) -> Result<(), ContentError> {
    if actual != expected {
        return Err(ContentError::Conflict(
            "记录已被更新，请刷新后重试".to_owned(),
        ));
    }
    Ok(())
}

fn required_id<'a>(value: &'a str, field: &str) -> Result<&'a str, ContentError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(ContentError::Validation(format!("{field}不能为空")));
    }
    Ok(value)
}

fn optional_id(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

fn normalize_query(value: Option<&str>) -> Result<Option<String>, ContentError> {
    let Some(value) = value else {
        return Ok(None);
    };
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    if value.chars().count() > 200 {
        return Err(ContentError::Validation(
            "搜索关键词不能超过 200 个字符".to_owned(),
        ));
    }
    Ok(Some(value.to_owned()))
}

fn normalize_import_tag_names(names: &[String]) -> Result<Vec<String>, ContentError> {
    let mut normalized = Vec::new();
    let mut seen = HashSet::new();
    for name in names {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            continue;
        }
        let name = normalize_tag_name(trimmed)?;
        if seen.insert(name.to_lowercase()) {
            normalized.push(name);
        }
    }
    Ok(normalized)
}

fn parse_legacy_knowledge_reference(value: &str) -> Option<&str> {
    let value = value.trim();
    let open = value.rfind('(')?;
    if open == 0 || !value.ends_with(')') {
        return None;
    }
    let id = value[open + 1..value.len() - 1].trim();
    if id.is_empty() {
        None
    } else {
        Some(id)
    }
}

fn content_error_message(error: &ContentError) -> String {
    match error {
        ContentError::Validation(message)
        | ContentError::NotFound(message)
        | ContentError::Conflict(message)
        | ContentError::Internal(message) => message.clone(),
        ContentError::Unavailable => "内容服务不可用".to_owned(),
        ContentError::Repository(error) => error.to_string(),
    }
}
