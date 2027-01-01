use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use aqb_common::now_ms;
use aqb_domain::content::{
    normalize_name, normalize_optional_text, Difficulty, KnowledgePoint, KnowledgeStatus,
    QuestionDraft, QuestionOption, QuestionSource, QuestionType, ReviewAction, ReviewStatus,
    ScoringPoint,
};
use aqb_domain::{
    AiPurpose, DocumentChunk, DocumentPageStatus, Generation, GenerationStatus, GenerationTaskType,
    Job, JobKind, JobLogLevel, NewJob,
};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::ai::{
    AiChatRequest, AiClient, AiConnection, AiPromptBuilder, AiService, GenerationPromptInput,
    KnowledgeChunk, KnowledgeExtractionPrompt,
};
use crate::content::{ContentError, ContentService, NewQuestionRecord, Page, ReviewQuestion};
use crate::document::DocumentRepository;
use crate::jobs::{JobContext, JobFailure, JobFence, JobOutcome};
use crate::repositories::{RepositoryError, SettingsRepository};

use super::dto::{
    CreateGeneration, CreateGenerationResult, CreateKnowledgeExtraction, GenerationConfig,
    GenerationDetail, GenerationFilter, GenerationItemView, GenerationReviewResult,
    GenerationReviewSkipped, GenerationView, PreparedKnowledgePoint,
};
use super::error::GenerationError;
use super::repository::{CreateGenerationOutcome, GenerationRepository, NewGeneration};

const DEFAULT_MAX_ATTEMPTS: i32 = 3;
const MAX_INSTRUCTIONS_CHARS: usize = 2_000;
const MAX_POINT_DESCRIPTION_CHARS: usize = 10_000;
const MAX_POINT_EXCERPT_CHARS: usize = 50_000;

#[derive(Clone)]
pub struct GenerationService {
    generation_repo: Arc<dyn GenerationRepository>,
    content: Arc<ContentService>,
    document_repo: Arc<dyn DocumentRepository>,
    ai_service: Arc<AiService>,
    prompt_builder: Arc<dyn AiPromptBuilder>,
    ai_client: Arc<dyn AiClient>,
    config: GenerationConfig,
    settings: Option<Arc<dyn SettingsRepository>>,
}

impl GenerationService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        generation_repo: Arc<dyn GenerationRepository>,
        content: Arc<ContentService>,
        document_repo: Arc<dyn DocumentRepository>,
        ai_service: Arc<AiService>,
        prompt_builder: Arc<dyn AiPromptBuilder>,
        ai_client: Arc<dyn AiClient>,
        config: GenerationConfig,
    ) -> Self {
        Self {
            generation_repo,
            content,
            document_repo,
            ai_service,
            prompt_builder,
            ai_client,
            config,
            settings: None,
        }
    }

    pub fn with_settings(mut self, settings: Arc<dyn SettingsRepository>) -> Self {
        self.settings = Some(settings);
        self
    }

    /// Read live `generation.default_*` settings, falling back to bootstrap
    /// configuration for missing/invalid values.
    async fn effective_generation_config(&self) -> Result<GenerationConfig, GenerationError> {
        let Some(settings) = self.settings.as_ref() else {
            return Ok(self.config.clone());
        };
        let mut config = self.config.clone();
        if let Some(setting) = settings.get("generation.default_count").await? {
            if let Some(count) = setting
                .value
                .as_i64()
                .filter(|value| (1..=50).contains(value))
            {
                config.default_count = count;
            }
        }
        if let Some(setting) = settings.get("generation.default_types").await? {
            if let Some(items) = setting.value.as_array() {
                let parsed: Vec<QuestionType> = items
                    .iter()
                    .filter_map(Value::as_str)
                    .filter_map(|raw| QuestionType::parse(raw.trim()))
                    .collect();
                if !parsed.is_empty() {
                    config.default_types = parsed;
                }
            }
        }
        if let Some(setting) = settings.get("generation.default_difficulty").await? {
            if let Some(raw) = setting.value.as_str() {
                if let Some(difficulty) = Difficulty::parse(raw.trim()) {
                    config.default_difficulty = difficulty;
                }
            }
        }
        Ok(config)
    }

    pub async fn create_knowledge_extraction(
        &self,
        request: CreateKnowledgeExtraction,
    ) -> Result<CreateGenerationResult, GenerationError> {
        let idempotency_key = normalize_idempotency_key(request.idempotency_key.as_deref())?;
        if let Some(key) = idempotency_key.as_deref() {
            if let Some(existing) = self
                .generation_repo
                .get_generation_by_idempotency(key)
                .await?
            {
                if extraction_request_matches(&existing.params, &request) {
                    return Ok(CreateGenerationResult {
                        generation_id: existing.id,
                        job_id: existing.job_id.unwrap_or_default(),
                        created: false,
                    });
                }
                return Err(GenerationError::Conflict(
                    "幂等键已用于不同的请求参数".to_owned(),
                ));
            }
        }
        let bank_id = required_id(request.bank_id.as_str(), "题库 ID")?;
        let document_id = required_id(request.document_id.as_str(), "资料 ID")?;
        if !self.document_repo.bank_exists(&bank_id).await? {
            return Err(GenerationError::NotFound("题库不存在".to_owned()));
        }
        let document = self
            .document_repo
            .get_document(&document_id, false)
            .await?
            .ok_or_else(|| GenerationError::NotFound("资料不存在".to_owned()))?;
        if document.parsed_page_count <= 0 {
            return Err(GenerationError::Validation("资料尚未成功解析".to_owned()));
        }
        let chunks = self.document_repo.list_chunks(&document_id).await?;
        let max_page = document.page_count.max(
            chunks
                .iter()
                .flat_map(|chunk| chunk.page_numbers.iter().copied())
                .max()
                .unwrap_or(0),
        );
        let (page_from, page_to) = validate_page_range(
            chunks.as_slice(),
            max_page,
            request.page_from,
            request.page_to,
        )?;
        let instructions = normalize_optional_text(
            request.instructions.as_deref(),
            "提取要求",
            MAX_INSTRUCTIONS_CHARS,
        )?;
        let model_id = normalize_optional_id(request.model_id.as_deref(), "模型 ID")?;
        let connection = self
            .ai_service
            .resolve_connection(AiPurpose::KnowledgeExtraction, model_id.as_deref())
            .await?;
        let canonical_params = json!({
            "task_type": GenerationTaskType::KnowledgeExtraction.as_str(),
            "bank_id": &bank_id,
            "document_id": &document_id,
            "page_from": page_from,
            "page_to": page_to,
            "requested_page_from": request.page_from,
            "requested_page_to": request.page_to,
            "model_id": &model_id,
            "instructions": &instructions,
        });
        let generation_id = Uuid::new_v4().to_string();
        let new_generation = NewGeneration {
            id: generation_id.clone(),
            task_type: GenerationTaskType::KnowledgeExtraction,
            provider_id: connection.provider_id.clone(),
            model_id: connection.model_id.clone(),
            provider_name: Some(connection.provider_name.clone()),
            model_name: Some(connection.model_name.clone()),
            bank_id: Some(bank_id),
            document_id: Some(document_id),
            params: canonical_params.clone(),
        };
        let mut job = NewJob::new(
            JobKind::KnowledgeExtraction,
            json!({"generation_id": &generation_id}),
        );
        job.related_entity_type = Some("generation".to_owned());
        job.related_entity_id = Some(generation_id.clone());
        job.max_attempts = DEFAULT_MAX_ATTEMPTS;
        let outcome = self
            .generation_repo
            .create_generation_with_job(
                &new_generation,
                &job,
                idempotency_key.as_deref(),
                &canonical_params,
                now_ms(),
            )
            .await?;
        match outcome {
            CreateGenerationOutcome::Created { generation, job_id } => Ok(CreateGenerationResult {
                generation_id: generation.id,
                job_id,
                created: true,
            }),
            CreateGenerationOutcome::Existing { generation, job_id } => {
                Ok(CreateGenerationResult {
                    generation_id: generation.id,
                    job_id,
                    created: false,
                })
            }
            CreateGenerationOutcome::IdempotencyConflict => Err(GenerationError::Conflict(
                "幂等键已用于不同的请求参数".to_owned(),
            )),
        }
    }

    pub async fn run_knowledge_extraction(
        &self,
        job: &Job,
        ctx: &JobContext,
    ) -> Result<JobOutcome, JobFailure> {
        if job.kind != JobKind::KnowledgeExtraction {
            return Err(JobFailure::permanent("invalid_job", "任务类型不匹配"));
        }
        let generation_id = job_generation_id(job)?;
        let Some(generation) = self
            .generation_repo
            .get_generation(&generation_id)
            .await
            .map_err(storage_failure)?
        else {
            return Err(JobFailure::permanent(
                "generation_not_found",
                "生成记录不存在",
            ));
        };
        if generation.job_id.as_deref() != Some(job.id.as_str()) {
            return Ok(JobOutcome::cancelled());
        }
        if generation.status.is_terminal() {
            return terminal_generation_outcome(generation);
        }
        let fence = ctx.fence();
        let marked = self
            .generation_repo
            .mark_generation_running(&fence, &generation_id, now_ms())
            .await
            .map_err(storage_failure)?;
        if !marked {
            if ctx.is_cancelled() {
                let _ = self
                    .generation_repo
                    .finalize_knowledge_extraction(
                        &fence,
                        &generation_id,
                        &job.id,
                        GenerationStatus::Cancelled,
                        &json!({"chunks_total": 0, "chunks_succeeded": 0, "chunks_failed": 0, "errors": []}),
                        &[],
                        now_ms(),
                    )
                    .await;
            }
            return Ok(JobOutcome::cancelled());
        }
        let _ = ctx
            .log(
                JobLogLevel::Info,
                "开始提取知识点",
                Some(json!({"generation_id": generation_id})),
            )
            .await;
        let _ = ctx.progress(5).await;

        let Some(document_id) = generation.document_id.clone() else {
            return self
                .fail_extraction(
                    ctx,
                    &fence,
                    &generation_id,
                    &job.id,
                    "生成记录缺少资料",
                    json!({"chunks_total": 0, "chunks_succeeded": 0, "chunks_failed": 0, "errors": [{"message": "生成记录缺少资料"}]}),
                )
                .await;
        };
        let chunks = match self.document_repo.list_chunks(&document_id).await {
            Ok(chunks) => chunks,
            Err(_) => return Err(JobFailure::retryable("storage_error", "读取资料分块失败")),
        };
        let (page_from, page_to, instructions) = extraction_params(&generation.params);
        let eligible = eligible_chunks(&chunks, page_from, page_to, self.config.chunk_max_chars);
        let chunks_total = eligible.len();
        if chunks_total == 0 {
            return self
                .fail_extraction(
                    ctx,
                    &fence,
                    &generation_id,
                    &job.id,
                    "指定页范围没有可用文本",
                    json!({"chunks_total": 0, "chunks_succeeded": 0, "chunks_failed": 0, "errors": [{"message": "指定页范围没有可用文本"}]}),
                )
                .await;
        }
        let connection = match self
            .ai_service
            .resolve_connection(
                AiPurpose::KnowledgeExtraction,
                generation.model_id.as_deref(),
            )
            .await
        {
            Ok(connection) => connection,
            Err(error) => {
                let message = error.to_string();
                let _ = ctx.log(JobLogLevel::Error, &message, None).await;
                return self
                    .fail_extraction(
                        ctx,
                        &fence,
                        &generation_id,
                        &job.id,
                        &message,
                        json!({"chunks_total": chunks_total, "chunks_succeeded": 0, "chunks_failed": 0, "errors": [{"message": message}]}),
                    )
                    .await;
            }
        };

        let mut chunks_succeeded = 0_i64;
        let mut chunks_failed = 0_i64;
        let mut valid_points = Vec::new();
        let mut errors: Vec<Value> = Vec::new();
        for (position, chunk) in eligible.iter().enumerate() {
            if ctx.is_cancelled() {
                let _ = self
                    .finalize_cancelled(
                        ctx,
                        &fence,
                        &generation_id,
                        &job.id,
                        json!({
                            "chunks_total": chunks_total,
                            "chunks_succeeded": chunks_succeeded,
                            "chunks_failed": chunks_failed,
                            "errors": errors,
                        }),
                    )
                    .await;
                return Ok(JobOutcome::cancelled());
            }
            let prompt = KnowledgeExtractionPrompt {
                chunk: KnowledgeChunk {
                    chunk_index: chunk.chunk_index,
                    page_numbers: chunk.page_numbers.clone(),
                    text: chunk.text.clone(),
                },
                instructions: instructions.clone(),
            };
            let messages = self.prompt_builder.knowledge_extraction_messages(&prompt);
            let request = AiChatRequest {
                messages,
                json_mode: true,
                temperature: None,
                max_tokens: None,
            };
            match self.ai_client.chat(&connection, request).await {
                Ok(result) => {
                    if self
                        .ai_service
                        .persist_generation_usage(
                            &connection,
                            &generation_id,
                            "knowledge_extraction",
                            &result.usage,
                        )
                        .await
                        .is_err()
                    {
                        let _ = ctx.log(JobLogLevel::Error, "记录 AI 用量失败", None).await;
                        return Err(JobFailure::retryable(
                            "usage_persist_failed",
                            "记录 AI 用量失败",
                        ));
                    }
                    match self.prompt_builder.parse_json_object(&result.content) {
                        Ok(value) => {
                            let Some(items) =
                                value.get("knowledge_points").and_then(Value::as_array)
                            else {
                                chunks_failed += 1;
                                errors.push(json!({
                                    "chunk_index": chunk.chunk_index,
                                    "message": "响应缺少 knowledge_points 数组"
                                }));
                                continue;
                            };
                            if items.is_empty() {
                                chunks_succeeded += 1;
                            } else {
                                let mut chunk_points = Vec::new();
                                for (item_index, item) in items.iter().enumerate() {
                                    match validate_knowledge_point(item, &chunk.page_numbers) {
                                        Ok(point) => chunk_points.push(point),
                                        Err(reason) => errors.push(json!({
                                            "chunk_index": chunk.chunk_index,
                                            "item_index": item_index,
                                            "message": reason
                                        })),
                                    }
                                }
                                if chunk_points.is_empty() {
                                    chunks_failed += 1;
                                } else {
                                    chunks_succeeded += 1;
                                    valid_points.extend(chunk_points);
                                }
                            }
                        }
                        Err(reason) => {
                            chunks_failed += 1;
                            errors.push(json!({
                                "chunk_index": chunk.chunk_index,
                                "message": format!("AI 返回不是有效 JSON: {reason}")
                            }));
                        }
                    }
                }
                Err(error) => {
                    if self
                        .ai_service
                        .persist_generation_usage(
                            &connection,
                            &generation_id,
                            "knowledge_extraction",
                            &error.usage,
                        )
                        .await
                        .is_err()
                    {
                        let _ = ctx.log(JobLogLevel::Error, "记录 AI 用量失败", None).await;
                        return Err(JobFailure::retryable(
                            "usage_persist_failed",
                            "记录 AI 用量失败",
                        ));
                    }
                    chunks_failed += 1;
                    errors.push(json!({
                        "chunk_index": chunk.chunk_index,
                        "message": error.message
                    }));
                }
            }
            let _ = ctx
                .progress(10 + ((position as i64 + 1) * 80 / chunks_total as i64) as i32)
                .await;
        }
        if ctx.is_cancelled() {
            let _ = self
                .finalize_cancelled(
                    ctx,
                    &fence,
                    &generation_id,
                    &job.id,
                    json!({
                        "chunks_total": chunks_total,
                        "chunks_succeeded": chunks_succeeded,
                        "chunks_failed": chunks_failed,
                        "errors": errors,
                    }),
                )
                .await;
            return Ok(JobOutcome::cancelled());
        }
        let points = dedupe_points(valid_points);
        let status = if chunks_failed >= chunks_total as i64 {
            GenerationStatus::Failed
        } else if chunks_failed > 0 {
            GenerationStatus::Partial
        } else {
            GenerationStatus::Succeeded
        };
        let result = json!({
            "chunks_total": chunks_total,
            "chunks_succeeded": chunks_succeeded,
            "chunks_failed": chunks_failed,
            "errors": errors.clone(),
        });
        self.log_errors(ctx, &errors).await;
        let finalized = match self
            .generation_repo
            .finalize_knowledge_extraction(
                &fence,
                &generation_id,
                &job.id,
                status,
                &result,
                &points,
                now_ms(),
            )
            .await
        {
            Ok(Some(generation)) => generation,
            Ok(None) => return Ok(JobOutcome::cancelled()),
            Err(_) => {
                return Err(JobFailure::retryable(
                    "storage_error",
                    "保存知识点提取结果失败",
                ))
            }
        };
        let result = finalized.result.clone().unwrap_or(result);
        let _ = ctx
            .log(JobLogLevel::Info, "知识点提取完成", Some(result.clone()))
            .await;
        match status {
            GenerationStatus::Succeeded => Ok(JobOutcome::succeeded(Some(result))),
            GenerationStatus::Partial => Ok(JobOutcome::partial(Some(result))),
            _ => Err(JobFailure::permanent("extraction_failed", "知识点提取失败")),
        }
    }

    pub async fn create_generation(
        &self,
        request: CreateGeneration,
    ) -> Result<CreateGenerationResult, GenerationError> {
        let idempotency_key = normalize_idempotency_key(request.idempotency_key.as_deref())?;
        let defaults = self.effective_generation_config().await?;
        if let Some(key) = idempotency_key.as_deref() {
            if let Some(existing) = self
                .generation_repo
                .get_generation_by_idempotency(key)
                .await?
            {
                if generation_request_matches(&existing.params, &request, &defaults) {
                    return Ok(CreateGenerationResult {
                        generation_id: existing.id,
                        job_id: existing.job_id.unwrap_or_default(),
                        created: false,
                    });
                }
                return Err(GenerationError::Conflict(
                    "幂等键已用于不同的请求参数".to_owned(),
                ));
            }
        }
        let CreateGeneration {
            bank_id: raw_bank_id,
            document_id: raw_document_id,
            knowledge_point_ids: raw_knowledge_point_ids,
            category_id: raw_category_id,
            count: raw_count,
            question_types: raw_question_types,
            difficulty: raw_difficulty,
            model_id: raw_model_id,
            instructions: raw_instructions,
            auto_extract_knowledge,
            idempotency_key: _,
        } = request;
        let bank_id = required_id(raw_bank_id.as_str(), "题库 ID")?;
        if !self.document_repo.bank_exists(&bank_id).await? {
            return Err(GenerationError::NotFound("题库不存在".to_owned()));
        }
        let document_id = normalize_optional_id(raw_document_id.as_deref(), "资料 ID")?;
        let knowledge_point_ids = normalize_string_ids(raw_knowledge_point_ids, "知识点 ID")?;
        if document_id.is_none() && knowledge_point_ids.is_empty() {
            return Err(GenerationError::Validation(
                "至少需要提供资料或知识点".to_owned(),
            ));
        }
        if let Some(document_id) = document_id.as_deref() {
            let document = self
                .document_repo
                .get_document(document_id, false)
                .await?
                .ok_or_else(|| GenerationError::NotFound("资料不存在".to_owned()))?;
            if document.parsed_page_count <= 0 {
                return Err(GenerationError::Validation("资料尚未成功解析".to_owned()));
            }
        }
        for point_id in &knowledge_point_ids {
            let point = self.content.get_knowledge_point(point_id).await?;
            if point.bank_id != bank_id {
                return Err(GenerationError::Validation(
                    "知识点不属于当前题库".to_owned(),
                ));
            }
            if point.status != KnowledgeStatus::Active || point.deleted_at.is_some() {
                return Err(GenerationError::Validation(
                    "知识点已停用或不可用".to_owned(),
                ));
            }
        }
        let category_id = normalize_optional_id(raw_category_id.as_deref(), "分类 ID")?;
        if let Some(category_id) = category_id.as_deref() {
            let category = self.content.get_category(category_id).await?;
            if category.bank_id != bank_id {
                return Err(GenerationError::Validation("分类不属于当前题库".to_owned()));
            }
            if category.deleted_at.is_some() {
                return Err(GenerationError::Validation("分类不存在或已删除".to_owned()));
            }
        }
        let count = raw_count.unwrap_or(defaults.default_count);
        if !(1..=50).contains(&count) {
            return Err(GenerationError::Validation(
                "生成数量必须在 1 到 50 之间".to_owned(),
            ));
        }
        let question_types = normalize_question_types(raw_question_types, &defaults.default_types)?;
        let difficulty = raw_difficulty.unwrap_or(defaults.default_difficulty);
        let instructions = normalize_optional_text(
            raw_instructions.as_deref(),
            "生成要求",
            MAX_INSTRUCTIONS_CHARS,
        )
        .map_err(|error| GenerationError::Validation(error.message))?;
        let model_id = normalize_optional_id(raw_model_id.as_deref(), "模型 ID")?;
        let connection = self
            .ai_service
            .resolve_connection(AiPurpose::QuestionGeneration, model_id.as_deref())
            .await?;
        let question_type_names: Vec<&str> =
            question_types.iter().map(|kind| kind.as_str()).collect();
        let canonical_params = json!({
            "task_type": GenerationTaskType::QuestionGeneration.as_str(),
            "bank_id": &bank_id,
            "document_id": &document_id,
            "knowledge_point_ids": &knowledge_point_ids,
            "category_id": &category_id,
            "count": count,
            "question_types": question_type_names,
            "difficulty": difficulty.as_str(),
            "model_id": &model_id,
            "instructions": &instructions,
            "auto_extract_knowledge": auto_extract_knowledge,
        });
        let generation_id = Uuid::new_v4().to_string();
        let new_generation = NewGeneration {
            id: generation_id.clone(),
            task_type: GenerationTaskType::QuestionGeneration,
            provider_id: connection.provider_id.clone(),
            model_id: connection.model_id.clone(),
            provider_name: Some(connection.provider_name.clone()),
            model_name: Some(connection.model_name.clone()),
            bank_id: Some(bank_id.to_owned()),
            document_id: document_id.clone(),
            params: canonical_params.clone(),
        };
        let mut job = NewJob::new(
            JobKind::QuestionGeneration,
            json!({"generation_id": &generation_id}),
        );
        job.related_entity_type = Some("generation".to_owned());
        job.related_entity_id = Some(generation_id.clone());
        job.max_attempts = DEFAULT_MAX_ATTEMPTS;
        let outcome = self
            .generation_repo
            .create_generation_with_job(
                &new_generation,
                &job,
                idempotency_key.as_deref(),
                &canonical_params,
                now_ms(),
            )
            .await?;
        match outcome {
            CreateGenerationOutcome::Created { generation, job_id } => Ok(CreateGenerationResult {
                generation_id: generation.id,
                job_id,
                created: true,
            }),
            CreateGenerationOutcome::Existing { generation, job_id } => {
                Ok(CreateGenerationResult {
                    generation_id: generation.id,
                    job_id,
                    created: false,
                })
            }
            CreateGenerationOutcome::IdempotencyConflict => Err(GenerationError::Conflict(
                "幂等键已用于不同的请求参数".to_owned(),
            )),
        }
    }

    pub async fn run_question_generation(
        &self,
        job: &Job,
        ctx: &JobContext,
    ) -> Result<JobOutcome, JobFailure> {
        if job.kind != JobKind::QuestionGeneration {
            return Err(JobFailure::permanent("invalid_job", "任务类型不匹配"));
        }
        let generation_id = job_generation_id(job)?;
        let Some(generation) = self
            .generation_repo
            .get_generation(&generation_id)
            .await
            .map_err(storage_failure)?
        else {
            return Err(JobFailure::permanent(
                "generation_not_found",
                "生成记录不存在",
            ));
        };
        if generation.job_id.as_deref() != Some(job.id.as_str()) {
            return Ok(JobOutcome::cancelled());
        }
        if generation.status.is_terminal() {
            return terminal_generation_outcome(generation);
        }
        let params = match parse_question_generation_params(&generation.params) {
            Ok(params) => params,
            Err(message) => {
                let fence = ctx.fence();
                let result = json!({
                    "requested": 0,
                    "generated": 0,
                    "skipped": [],
                    "auto_extracted": false,
                    "truncated_source": false,
                });
                return self
                    .fail_question_generation(
                        ctx,
                        &fence,
                        &generation_id,
                        &job.id,
                        &result,
                        &message,
                    )
                    .await;
            }
        };
        let fence = ctx.fence();
        let marked = self
            .generation_repo
            .mark_generation_running(&fence, &generation_id, now_ms())
            .await
            .map_err(storage_failure)?;
        if !marked {
            if ctx.is_cancelled() {
                let result = question_result(&params, &[], false, false);
                let _ = self
                    .generation_repo
                    .finalize_question_generation(
                        &fence,
                        &generation_id,
                        &job.id,
                        GenerationStatus::Cancelled,
                        &result,
                        &[],
                        now_ms(),
                    )
                    .await;
            }
            return Ok(JobOutcome::cancelled());
        }
        let _ = ctx
            .log(
                JobLogLevel::Info,
                "开始生成题目",
                Some(json!({"generation_id": generation_id})),
            )
            .await;
        let _ = ctx.progress(5).await;

        let bank_id = match generation.bank_id.as_deref() {
            Some(bank_id)
                if !bank_id.trim().is_empty() && bank_id.trim() == params.bank_id.as_str() =>
            {
                bank_id.trim().to_owned()
            }
            _ => {
                let result = question_result(&params, &[], false, false);
                return self
                    .fail_question_generation(
                        ctx,
                        &fence,
                        &generation_id,
                        &job.id,
                        &result,
                        "生成记录缺少题库",
                    )
                    .await;
            }
        };
        let connection = match self
            .ai_service
            .resolve_connection(
                AiPurpose::QuestionGeneration,
                generation.model_id.as_deref(),
            )
            .await
        {
            Ok(connection) => connection,
            Err(error) => {
                let result = question_result(&params, &[], false, false);
                return self
                    .fail_question_generation(
                        ctx,
                        &fence,
                        &generation_id,
                        &job.id,
                        &result,
                        &error.to_string(),
                    )
                    .await;
            }
        };
        let requested_document_id = params
            .document_id
            .clone()
            .or_else(|| generation.document_id.clone());
        let mut auto_extracted = false;
        let mut truncated_source = false;
        let skipped: Vec<Value> = Vec::new();
        let mut effective_points: Vec<KnowledgePoint> = Vec::new();
        if !params.knowledge_point_ids.is_empty() {
            for point_id in &params.knowledge_point_ids {
                let point = match self.content.get_knowledge_point(point_id).await {
                    Ok(point) => point,
                    Err(ContentError::Repository(error)) => {
                        return Err(storage_failure(error));
                    }
                    Err(ContentError::Internal(_)) | Err(ContentError::Unavailable) => {
                        return Err(JobFailure::retryable(
                            "storage_error",
                            "读取知识点失败，请稍后重试",
                        ));
                    }
                    Err(_) => {
                        let result =
                            question_result(&params, &skipped, auto_extracted, truncated_source);
                        return self
                            .fail_question_generation(
                                ctx,
                                &fence,
                                &generation_id,
                                &job.id,
                                &result,
                                "知识点不存在或已不可用",
                            )
                            .await;
                    }
                };
                if point.bank_id != bank_id
                    || point.status != KnowledgeStatus::Active
                    || point.deleted_at.is_some()
                {
                    let result =
                        question_result(&params, &skipped, auto_extracted, truncated_source);
                    return self
                        .fail_question_generation(
                            ctx,
                            &fence,
                            &generation_id,
                            &job.id,
                            &result,
                            "知识点已停用或不可用",
                        )
                        .await;
                }
                effective_points.push(point);
            }
        } else {
            let Some(document_id) = requested_document_id.clone() else {
                let result = question_result(&params, &skipped, auto_extracted, truncated_source);
                return self
                    .fail_question_generation(
                        ctx,
                        &fence,
                        &generation_id,
                        &job.id,
                        &result,
                        "生成记录缺少资料或知识点",
                    )
                    .await;
            };
            let document = match self.document_repo.get_document(&document_id, false).await {
                Ok(Some(document)) => document,
                Ok(None) => {
                    let result =
                        question_result(&params, &skipped, auto_extracted, truncated_source);
                    return self
                        .fail_question_generation(
                            ctx,
                            &fence,
                            &generation_id,
                            &job.id,
                            &result,
                            "资料不存在或已删除",
                        )
                        .await;
                }
                Err(error) => return Err(storage_failure(error)),
            };
            if document.deleted_at.is_some() {
                let result = question_result(&params, &skipped, auto_extracted, truncated_source);
                return self
                    .fail_question_generation(
                        ctx,
                        &fence,
                        &generation_id,
                        &job.id,
                        &result,
                        "资料不存在或已删除",
                    )
                    .await;
            }
            if params.auto_extract_knowledge {
                match self
                    .auto_extract_question_points(
                        ctx,
                        &fence,
                        &generation_id,
                        &job.id,
                        &bank_id,
                        &document_id,
                        &connection,
                        &params,
                        &skipped,
                    )
                    .await
                {
                    AutoExtractionOutcome::Points(points) => {
                        auto_extracted = true;
                        effective_points = points;
                    }
                    AutoExtractionOutcome::Fallback => {}
                    AutoExtractionOutcome::Cancelled => return Ok(JobOutcome::cancelled()),
                    AutoExtractionOutcome::Retry(failure) => return Err(failure),
                }
            }
            if effective_points.is_empty() {
                let (pages, source_text) = match self.load_document_source(&document_id).await {
                    Ok(Some(source)) => source,
                    Ok(None) => {
                        let result =
                            question_result(&params, &skipped, auto_extracted, truncated_source);
                        return self
                            .fail_question_generation(
                                ctx,
                                &fence,
                                &generation_id,
                                &job.id,
                                &result,
                                "资料没有可用的成功解析页",
                            )
                            .await;
                    }
                    Err(failure) => return Err(failure),
                };
                let (source_text, truncated) =
                    limit_source(source_text, self.config.chunk_max_chars);
                truncated_source = truncated;
                let allowed_pages_set: BTreeSet<i64> = pages.iter().copied().collect();
                let allowed_knowledge_point_ids_set: BTreeSet<String> = BTreeSet::new();
                let prompt = GenerationPromptInput {
                    count: params.requested,
                    question_types: params
                        .question_types
                        .iter()
                        .map(|kind| kind.as_str().to_owned())
                        .collect(),
                    difficulty: params.difficulty.as_str().to_owned(),
                    instructions: params.instructions.clone(),
                    allowed_pages: pages,
                    allowed_knowledge_point_ids: Vec::new(),
                    source_text,
                    truncated,
                };
                return self
                    .execute_question_prompt(
                        ctx,
                        &fence,
                        &generation_id,
                        &job.id,
                        &bank_id,
                        &connection,
                        &params,
                        &prompt,
                        Some(document_id),
                        &allowed_pages_set,
                        &allowed_knowledge_point_ids_set,
                        auto_extracted,
                        truncated_source,
                        skipped,
                    )
                    .await;
            }
        }
        let shared_document = match self.shared_source_document(&effective_points).await {
            Ok(document) => document,
            Err(failure) => return Err(failure),
        };
        let (allowed_pages, source_text) = build_knowledge_source(&effective_points);
        let (source_text, truncated_source) =
            limit_source(source_text, self.config.chunk_max_chars);
        let allowed_knowledge_point_ids: Vec<String> = effective_points
            .iter()
            .map(|point| point.id.clone())
            .collect();
        let allowed_pages_set: BTreeSet<i64> = allowed_pages.iter().copied().collect();
        let allowed_knowledge_point_set: BTreeSet<String> =
            allowed_knowledge_point_ids.iter().cloned().collect();
        let prompt = GenerationPromptInput {
            count: params.requested,
            question_types: params
                .question_types
                .iter()
                .map(|kind| kind.as_str().to_owned())
                .collect(),
            difficulty: params.difficulty.as_str().to_owned(),
            instructions: params.instructions.clone(),
            allowed_pages: allowed_pages.clone(),
            allowed_knowledge_point_ids,
            source_text,
            truncated: truncated_source,
        };
        self.execute_question_prompt(
            ctx,
            &fence,
            &generation_id,
            &job.id,
            &bank_id,
            &connection,
            &params,
            &prompt,
            shared_document,
            &allowed_pages_set,
            &allowed_knowledge_point_set,
            auto_extracted,
            truncated_source,
            skipped,
        )
        .await
    }

    pub async fn list_generations(
        &self,
        filter: GenerationFilter,
    ) -> Result<Page<GenerationView>, GenerationError> {
        let page = self.generation_repo.list_generations(&filter).await?;
        Ok(Page {
            items: page.items.into_iter().map(GenerationView::from).collect(),
            total: page.total,
            page: page.page,
            page_size: page.page_size,
        })
    }

    pub async fn get_generation(&self, id: &str) -> Result<GenerationDetail, GenerationError> {
        let generation = self
            .generation_repo
            .get_generation(id)
            .await?
            .ok_or_else(|| GenerationError::NotFound("生成记录不存在".to_owned()))?;
        let items = self.generation_repo.list_items(id).await?;
        let counts = self.generation_repo.generation_counts(id).await?;
        Ok(GenerationDetail {
            generation: GenerationView::from(generation),
            items: items.into_iter().map(GenerationItemView::from).collect(),
            counts,
        })
    }

    pub async fn review_generation(
        &self,
        generation_id: &str,
        action: ReviewAction,
        question_ids: Option<Vec<String>>,
        all: bool,
        reason: Option<String>,
    ) -> Result<GenerationReviewResult, GenerationError> {
        let generation = self
            .generation_repo
            .get_generation(generation_id)
            .await?
            .ok_or_else(|| GenerationError::NotFound("生成记录不存在".to_owned()))?;
        if generation.task_type != GenerationTaskType::QuestionGeneration {
            return Err(GenerationError::Validation(
                "只有题目生成记录可以审核".to_owned(),
            ));
        }
        let reason = action
            .normalize_reason(reason.as_deref())
            .map_err(|error| GenerationError::Validation(error.message))?;
        let ids: Vec<String> = match question_ids {
            Some(values) => {
                let mut normalized: Vec<String> = Vec::new();
                for value in values {
                    let trimmed = value.trim();
                    if trimmed.is_empty() {
                        return Err(GenerationError::Validation("题目 ID不能为空".to_owned()));
                    }
                    if !normalized.iter().any(|existing| existing == trimmed) {
                        normalized.push(trimmed.to_owned());
                    }
                }
                normalized
            }
            None => Vec::new(),
        };
        if all && !ids.is_empty() {
            return Err(GenerationError::Validation(
                "不能同时指定全部题目和题目 ID".to_owned(),
            ));
        }
        if !all && ids.is_empty() {
            return Err(GenerationError::Validation("请选择要审核的题目".to_owned()));
        }
        let items = self.generation_repo.list_items(generation_id).await?;
        let item_ids: HashSet<String> = items
            .iter()
            .filter_map(|item| item.question_id.clone())
            .collect();
        let targets: Vec<String> = if all {
            items
                .iter()
                .filter_map(|item| item.question_id.clone())
                .collect()
        } else {
            ids
        };
        if targets.is_empty() {
            return Err(GenerationError::Validation(
                "该生成记录没有可审核的题目".to_owned(),
            ));
        }
        let mut approved = 0_i64;
        let mut rejected = 0_i64;
        let mut skipped = Vec::new();
        for question_id in targets {
            if !item_ids.contains(&question_id) {
                skipped.push(GenerationReviewSkipped {
                    question_id,
                    reason: "题目不属于该生成记录".to_owned(),
                });
                continue;
            }
            let current = match self.content.get_question(&question_id).await {
                Ok(current) => current,
                Err(error) => {
                    skipped.push(GenerationReviewSkipped {
                        question_id,
                        reason: candidate_skip_reason(error),
                    });
                    continue;
                }
            };
            if current.review_status != ReviewStatus::PendingReview {
                skipped.push(GenerationReviewSkipped {
                    question_id,
                    reason: "题目已审核".to_owned(),
                });
                continue;
            }
            let request = ReviewQuestion {
                expected_revision: current.revision,
                action,
                reason: reason.clone(),
            };
            match self.content.review_question(&question_id, request).await {
                Ok(_) => match action {
                    ReviewAction::Confirm => approved += 1,
                    ReviewAction::Reject => rejected += 1,
                },
                Err(error) => skipped.push(GenerationReviewSkipped {
                    question_id,
                    reason: candidate_skip_reason(error),
                }),
            }
        }
        let counts = self
            .generation_repo
            .generation_counts(generation_id)
            .await?;
        Ok(GenerationReviewResult {
            approved,
            rejected,
            skipped,
            counts,
        })
    }

    #[allow(clippy::too_many_arguments)]
    async fn auto_extract_question_points(
        &self,
        ctx: &JobContext,
        fence: &JobFence,
        generation_id: &str,
        job_id: &str,
        bank_id: &str,
        document_id: &str,
        connection: &AiConnection,
        params: &ParsedQuestionParams,
        skipped: &[Value],
    ) -> AutoExtractionOutcome {
        let chunks = match self.document_repo.list_chunks(document_id).await {
            Ok(chunks) => chunks,
            Err(_) => {
                return AutoExtractionOutcome::Retry(JobFailure::retryable(
                    "storage_error",
                    "读取资料分块失败",
                ))
            }
        };
        let eligible = eligible_chunks(&chunks, 1, i64::MAX, self.config.chunk_max_chars);
        let total = eligible.len();
        if total == 0 {
            let _ = ctx
                .log(
                    JobLogLevel::Warning,
                    "资料没有可用分块，跳过自动提取知识点",
                    None,
                )
                .await;
            return AutoExtractionOutcome::Fallback;
        }
        let mut valid_points = Vec::new();
        let mut invalid_count = 0_usize;
        for (position, chunk) in eligible.iter().enumerate() {
            if ctx.is_cancelled() {
                let result = question_result(params, skipped, false, false);
                let _ = self
                    .generation_repo
                    .finalize_question_generation(
                        fence,
                        generation_id,
                        job_id,
                        GenerationStatus::Cancelled,
                        &result,
                        &[],
                        now_ms(),
                    )
                    .await;
                let _ = ctx.log(JobLogLevel::Warning, "题目生成已取消", None).await;
                return AutoExtractionOutcome::Cancelled;
            }
            let prompt = KnowledgeExtractionPrompt {
                chunk: KnowledgeChunk {
                    chunk_index: chunk.chunk_index,
                    page_numbers: chunk.page_numbers.clone(),
                    text: chunk.text.clone(),
                },
                instructions: None,
            };
            let messages = self.prompt_builder.knowledge_extraction_messages(&prompt);
            let request = AiChatRequest {
                messages,
                json_mode: true,
                temperature: None,
                max_tokens: None,
            };
            match self.ai_client.chat(connection, request).await {
                Ok(result) => {
                    if self
                        .ai_service
                        .persist_generation_usage(
                            connection,
                            generation_id,
                            "knowledge_extraction",
                            &result.usage,
                        )
                        .await
                        .is_err()
                    {
                        let _ = ctx.log(JobLogLevel::Error, "记录 AI 用量失败", None).await;
                        return AutoExtractionOutcome::Retry(JobFailure::retryable(
                            "usage_persist_failed",
                            "记录 AI 用量失败",
                        ));
                    }
                    match self.prompt_builder.parse_json_object(&result.content) {
                        Ok(value) => {
                            let Some(items) =
                                value.get("knowledge_points").and_then(Value::as_array)
                            else {
                                invalid_count += 1;
                                let _ = ctx
                                    .log(
                                        JobLogLevel::Warning,
                                        "自动提取响应缺少 knowledge_points 数组",
                                        Some(json!({"chunk_index": chunk.chunk_index})),
                                    )
                                    .await;
                                continue;
                            };
                            for (item_index, item) in items.iter().enumerate() {
                                match validate_knowledge_point(item, &chunk.page_numbers) {
                                    Ok(point) => valid_points.push(point),
                                    Err(reason) => {
                                        invalid_count += 1;
                                        let _ = ctx
                                            .log(
                                                JobLogLevel::Warning,
                                                &format!("自动提取知识点被跳过: {reason}"),
                                                Some(json!({
                                                    "chunk_index": chunk.chunk_index,
                                                    "item_index": item_index
                                                })),
                                            )
                                            .await;
                                    }
                                }
                            }
                        }
                        Err(reason) => {
                            invalid_count += 1;
                            let _ = ctx
                                .log(
                                    JobLogLevel::Warning,
                                    &format!("自动提取响应不是有效 JSON: {reason}"),
                                    Some(json!({"chunk_index": chunk.chunk_index})),
                                )
                                .await;
                        }
                    }
                }
                Err(error) => {
                    if self
                        .ai_service
                        .persist_generation_usage(
                            connection,
                            generation_id,
                            "knowledge_extraction",
                            &error.usage,
                        )
                        .await
                        .is_err()
                    {
                        let _ = ctx.log(JobLogLevel::Error, "记录 AI 用量失败", None).await;
                        return AutoExtractionOutcome::Retry(JobFailure::retryable(
                            "usage_persist_failed",
                            "记录 AI 用量失败",
                        ));
                    }
                    invalid_count += 1;
                    let _ = ctx
                        .log(
                            JobLogLevel::Warning,
                            &format!("自动提取 AI 调用失败: {}", error.message),
                            Some(json!({"chunk_index": chunk.chunk_index})),
                        )
                        .await;
                }
            }
            let _ = ctx
                .progress(10 + ((position as i64 + 1) * 30 / total as i64) as i32)
                .await;
        }
        if ctx.is_cancelled() {
            let result = question_result(params, skipped, false, false);
            let _ = self
                .generation_repo
                .finalize_question_generation(
                    fence,
                    generation_id,
                    job_id,
                    GenerationStatus::Cancelled,
                    &result,
                    &[],
                    now_ms(),
                )
                .await;
            let _ = ctx.log(JobLogLevel::Warning, "题目生成已取消", None).await;
            return AutoExtractionOutcome::Cancelled;
        }
        if invalid_count > 0 {
            let _ = ctx
                .log(
                    JobLogLevel::Warning,
                    &format!("自动提取有 {invalid_count} 条结果被跳过"),
                    None,
                )
                .await;
        }
        let points = dedupe_points(valid_points);
        if points.is_empty() {
            let _ = ctx
                .log(
                    JobLogLevel::Warning,
                    "自动提取未获得有效知识点，回退资料页",
                    None,
                )
                .await;
            return AutoExtractionOutcome::Fallback;
        }
        match self
            .generation_repo
            .upsert_auto_extraction_points(
                fence,
                generation_id,
                bank_id,
                document_id,
                &points,
                now_ms(),
            )
            .await
        {
            Ok(Some(summary)) => {
                let mut loaded = Vec::with_capacity(summary.points.len());
                for summary_point in &summary.points {
                    match self.content.get_knowledge_point(&summary_point.id).await {
                        Ok(point)
                            if point.bank_id == bank_id
                                && point.status == KnowledgeStatus::Active
                                && point.deleted_at.is_none() =>
                        {
                            loaded.push(point);
                        }
                        Ok(_) | Err(_) => {
                            let _ = ctx
                                .log(JobLogLevel::Error, "读取自动提取知识点失败", None)
                                .await;
                            return AutoExtractionOutcome::Retry(JobFailure::retryable(
                                "storage_error",
                                "读取自动提取知识点失败",
                            ));
                        }
                    }
                }
                if loaded.is_empty() {
                    return AutoExtractionOutcome::Retry(JobFailure::retryable(
                        "storage_error",
                        "自动提取知识点为空",
                    ));
                }
                AutoExtractionOutcome::Points(loaded)
            }
            Ok(None) => {
                if ctx.is_cancelled() {
                    let result = question_result(params, skipped, false, false);
                    let _ = self
                        .generation_repo
                        .finalize_question_generation(
                            fence,
                            generation_id,
                            job_id,
                            GenerationStatus::Cancelled,
                            &result,
                            &[],
                            now_ms(),
                        )
                        .await;
                }
                AutoExtractionOutcome::Cancelled
            }
            Err(_) => AutoExtractionOutcome::Retry(JobFailure::retryable(
                "storage_error",
                "保存自动提取知识点失败",
            )),
        }
    }

    async fn load_document_source(
        &self,
        document_id: &str,
    ) -> Result<Option<(Vec<i64>, String)>, JobFailure> {
        let pages = self
            .document_repo
            .list_all_pages(document_id)
            .await
            .map_err(storage_failure)?;
        let succeeded: Vec<_> = pages
            .iter()
            .filter(|page| page.status == DocumentPageStatus::Succeeded)
            .collect();
        if succeeded.is_empty() {
            return Ok(None);
        }
        let allowed_pages: Vec<i64> = succeeded.iter().map(|page| page.page_no).collect();
        let allowed_set: BTreeSet<i64> = allowed_pages.iter().copied().collect();
        let chunks = self
            .document_repo
            .list_chunks(document_id)
            .await
            .map_err(storage_failure)?;
        let mut blocks = Vec::new();
        for chunk in &chunks {
            let chunk_pages: Vec<i64> = chunk
                .page_numbers
                .iter()
                .copied()
                .filter(|page| allowed_set.contains(page))
                .collect();
            let text = chunk.content_text.trim();
            if chunk_pages.is_empty() || text.is_empty() {
                continue;
            }
            let labels = chunk_pages
                .iter()
                .map(|page| page.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            blocks.push(format!("[pages {labels}]\n{text}"));
        }
        if blocks.is_empty() {
            for page in &succeeded {
                let Some(text) = page
                    .content_text
                    .as_deref()
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                else {
                    continue;
                };
                blocks.push(format!("[page {}]\n{text}", page.page_no));
            }
        }
        if blocks.is_empty() {
            return Ok(None);
        }
        Ok(Some((allowed_pages, blocks.join("\n\n"))))
    }

    async fn shared_source_document(
        &self,
        points: &[KnowledgePoint],
    ) -> Result<Option<String>, JobFailure> {
        let mut documents = BTreeSet::new();
        for point in points {
            let Some(document_id) = point.source_document_id.as_deref() else {
                return Ok(None);
            };
            documents.insert(document_id.to_owned());
        }
        if documents.len() != 1 {
            return Ok(None);
        }
        let Some(document_id) = documents.into_iter().next() else {
            return Ok(None);
        };
        let document = self
            .document_repo
            .get_document(&document_id, false)
            .await
            .map_err(storage_failure)?;
        Ok(document
            .filter(|document| document.deleted_at.is_none())
            .map(|_| document_id))
    }

    #[allow(clippy::too_many_arguments)]
    async fn execute_question_prompt(
        &self,
        ctx: &JobContext,
        fence: &JobFence,
        generation_id: &str,
        job_id: &str,
        bank_id: &str,
        connection: &AiConnection,
        params: &ParsedQuestionParams,
        prompt: &GenerationPromptInput,
        source_document_id: Option<String>,
        allowed_pages: &BTreeSet<i64>,
        allowed_knowledge_point_ids: &BTreeSet<String>,
        auto_extracted: bool,
        truncated_source: bool,
        initial_skipped: Vec<Value>,
    ) -> Result<JobOutcome, JobFailure> {
        if ctx.is_cancelled() {
            let result =
                question_result(params, &initial_skipped, auto_extracted, truncated_source);
            let _ = self
                .generation_repo
                .finalize_question_generation(
                    fence,
                    generation_id,
                    job_id,
                    GenerationStatus::Cancelled,
                    &result,
                    &[],
                    now_ms(),
                )
                .await;
            let _ = ctx.log(JobLogLevel::Warning, "题目生成已取消", None).await;
            return Ok(JobOutcome::cancelled());
        }
        let _ = ctx.progress(50).await;
        let messages = self.prompt_builder.generation_messages(prompt);
        let request = AiChatRequest {
            messages,
            json_mode: true,
            temperature: None,
            max_tokens: None,
        };
        let result = match self.ai_client.chat(connection, request).await {
            Ok(result) => {
                if self
                    .ai_service
                    .persist_generation_usage(
                        connection,
                        generation_id,
                        "question_generation",
                        &result.usage,
                    )
                    .await
                    .is_err()
                {
                    let _ = ctx.log(JobLogLevel::Error, "记录 AI 用量失败", None).await;
                    return Err(JobFailure::retryable(
                        "usage_persist_failed",
                        "记录 AI 用量失败",
                    ));
                }
                result
            }
            Err(error) => {
                if self
                    .ai_service
                    .persist_generation_usage(
                        connection,
                        generation_id,
                        "question_generation",
                        &error.usage,
                    )
                    .await
                    .is_err()
                {
                    let _ = ctx.log(JobLogLevel::Error, "记录 AI 用量失败", None).await;
                    return Err(JobFailure::retryable(
                        "usage_persist_failed",
                        "记录 AI 用量失败",
                    ));
                }
                let failure_result =
                    question_result(params, &initial_skipped, auto_extracted, truncated_source);
                let message = format!("AI 调用失败: {}", error.message);
                return self
                    .fail_question_generation(
                        ctx,
                        fence,
                        generation_id,
                        job_id,
                        &failure_result,
                        &message,
                    )
                    .await;
            }
        };
        let _ = ctx.progress(70).await;
        let parsed = match self.prompt_builder.parse_json_object(&result.content) {
            Ok(value) => value,
            Err(reason) => {
                let failure_result =
                    question_result(params, &initial_skipped, auto_extracted, truncated_source);
                let message = format!("AI 返回不是有效 JSON: {reason}");
                return self
                    .fail_question_generation(
                        ctx,
                        fence,
                        generation_id,
                        job_id,
                        &failure_result,
                        &message,
                    )
                    .await;
            }
        };
        let Some(items) = parsed.get("questions").and_then(Value::as_array) else {
            let failure_result =
                question_result(params, &initial_skipped, auto_extracted, truncated_source);
            return self
                .fail_question_generation(
                    ctx,
                    fence,
                    generation_id,
                    job_id,
                    &failure_result,
                    "AI 响应缺少 questions 数组",
                )
                .await;
        };
        let mut skipped = initial_skipped;
        let mut records: Vec<NewQuestionRecord> = Vec::new();
        let mut seen_stems: BTreeSet<String> = BTreeSet::new();
        let prepared_at = now_ms();
        for (index, item) in items.iter().enumerate() {
            if records.len() >= params.requested {
                break;
            }
            if ctx.is_cancelled() {
                let result = question_result(params, &skipped, auto_extracted, truncated_source);
                let _ = self
                    .generation_repo
                    .finalize_question_generation(
                        fence,
                        generation_id,
                        job_id,
                        GenerationStatus::Cancelled,
                        &result,
                        &[],
                        now_ms(),
                    )
                    .await;
                let _ = ctx.log(JobLogLevel::Warning, "题目生成已取消", None).await;
                return Ok(JobOutcome::cancelled());
            }
            match self
                .prepare_question_candidate(
                    item,
                    bank_id,
                    generation_id,
                    params,
                    allowed_pages,
                    allowed_knowledge_point_ids,
                    source_document_id.as_deref(),
                    &mut seen_stems,
                    prepared_at,
                )
                .await
            {
                Ok(record) => records.push(record),
                Err(reason) => skipped.push(json!({"index": index, "reason": reason})),
            }
            let _ = ctx
                .progress(
                    70 + ((records.len().min(params.requested) * 20 / params.requested.max(1))
                        as i32),
                )
                .await;
        }
        if ctx.is_cancelled() {
            let result = question_result(params, &skipped, auto_extracted, truncated_source);
            let _ = self
                .generation_repo
                .finalize_question_generation(
                    fence,
                    generation_id,
                    job_id,
                    GenerationStatus::Cancelled,
                    &result,
                    &[],
                    now_ms(),
                )
                .await;
            let _ = ctx.log(JobLogLevel::Warning, "题目生成已取消", None).await;
            return Ok(JobOutcome::cancelled());
        }
        let generated = records.len();
        let status = if generated >= params.requested {
            GenerationStatus::Succeeded
        } else if generated == 0 {
            GenerationStatus::Failed
        } else {
            GenerationStatus::Partial
        };
        let result = question_result(params, &skipped, auto_extracted, truncated_source);
        let finalized = match self
            .generation_repo
            .finalize_question_generation(
                fence,
                generation_id,
                job_id,
                status,
                &result,
                &records,
                now_ms(),
            )
            .await
        {
            Ok(Some(generation)) => generation,
            Ok(None) => return Ok(JobOutcome::cancelled()),
            Err(_) => {
                return Err(JobFailure::retryable(
                    "storage_error",
                    "保存题目生成结果失败",
                ))
            }
        };
        let result = finalized.result.clone().unwrap_or(result);
        for entry in skipped.iter().take(20) {
            if let Some(reason) = entry.get("reason").and_then(Value::as_str) {
                let _ = ctx
                    .log(
                        JobLogLevel::Warning,
                        reason,
                        Some(json!({"index": entry.get("index")})),
                    )
                    .await;
            }
        }
        match status {
            GenerationStatus::Succeeded => {
                let _ = ctx
                    .log(JobLogLevel::Info, "题目生成完成", Some(result.clone()))
                    .await;
                Ok(JobOutcome::succeeded(Some(result)))
            }
            GenerationStatus::Partial => {
                let _ = ctx
                    .log(
                        JobLogLevel::Warning,
                        "题目生成部分成功",
                        Some(result.clone()),
                    )
                    .await;
                Ok(JobOutcome::partial(Some(result)))
            }
            _ => {
                let message = if items.is_empty() {
                    "AI 未返回任何题目候选"
                } else {
                    "没有生成有效的题目"
                };
                let _ = ctx.log(JobLogLevel::Error, message, Some(result)).await;
                Err(JobFailure::permanent("generation_failed", message))
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn prepare_question_candidate(
        &self,
        item: &Value,
        bank_id: &str,
        generation_id: &str,
        params: &ParsedQuestionParams,
        allowed_pages: &BTreeSet<i64>,
        allowed_knowledge_point_ids: &BTreeSet<String>,
        source_document_id: Option<&str>,
        seen_stems: &mut BTreeSet<String>,
        now_ms: i64,
    ) -> Result<NewQuestionRecord, String> {
        if !item.is_object() {
            return Err("候选题目必须是对象".to_owned());
        }
        let type_raw = item
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| "缺少题型".to_owned())?;
        let question_type = QuestionType::parse(type_raw.trim())
            .ok_or_else(|| format!("未知题型: {}", type_raw.trim()))?;
        if !params.question_types.contains(&question_type) {
            return Err("题型不在请求范围内".to_owned());
        }
        let stem_raw = item
            .get("stem")
            .and_then(Value::as_str)
            .ok_or_else(|| "缺少题干".to_owned())?;
        let stem = stem_raw.trim();
        if stem.is_empty() {
            return Err("题干不能为空".to_owned());
        }
        let stem_key = stem
            .chars()
            .filter(|character| !character.is_whitespace())
            .collect::<String>()
            .to_lowercase();
        if !seen_stems.insert(stem_key) {
            return Err("题干与批内其他候选重复".to_owned());
        }
        let mut knowledge_point_set = BTreeSet::new();
        match item.get("knowledge_point_ids") {
            None | Some(Value::Null) => {}
            Some(Value::Array(values)) => {
                for value in values {
                    let raw = value
                        .as_str()
                        .ok_or_else(|| "知识点 ID 必须是字符串".to_owned())?;
                    let point_id = raw.trim();
                    if point_id.is_empty() {
                        return Err("知识点 ID 不能为空".to_owned());
                    }
                    if !allowed_knowledge_point_ids.contains(point_id) {
                        return Err(format!("知识点 ID 不在允许范围内: {point_id}"));
                    }
                    knowledge_point_set.insert(point_id.to_owned());
                }
            }
            Some(_) => return Err("知识点 ID 必须是数组".to_owned()),
        }
        let knowledge_point_ids: Vec<String> = knowledge_point_set.into_iter().collect();
        let page_value = item
            .get("page_numbers")
            .filter(|value| !value.is_null())
            .or_else(|| {
                item.get("source_page_numbers")
                    .filter(|value| !value.is_null())
            });
        let page_numbers = match page_value {
            None => Vec::new(),
            Some(Value::Array(values)) => {
                let mut pages = BTreeSet::new();
                for value in values {
                    let page = value
                        .as_i64()
                        .ok_or_else(|| "来源页码必须是整数".to_owned())?;
                    if !allowed_pages.contains(&page) {
                        return Err(format!("来源页码不在允许范围内: {page}"));
                    }
                    pages.insert(page);
                }
                pages.into_iter().collect()
            }
            Some(_) => return Err("来源页码必须是整数数组".to_owned()),
        };
        let options: Vec<QuestionOption> =
            parse_candidate_optional(item, "options")?.unwrap_or_default();
        let answer_json = match item.get("answer_json") {
            None | Some(Value::Null) => None,
            Some(value) => Some(value.clone()),
        };
        let reference_answer: Option<String> = parse_candidate_optional(item, "reference_answer")?;
        let explanation: Option<String> = parse_candidate_optional(item, "explanation")?;
        let difficulty: Option<Difficulty> = parse_candidate_optional(item, "difficulty")?;
        let default_score_value: Option<f64> = parse_candidate_optional(item, "default_score")?;
        let scoring_rubric: Vec<ScoringPoint> =
            parse_candidate_optional(item, "scoring_rubric")?.unwrap_or_default();
        let source_excerpt: Option<String> = parse_candidate_optional(item, "source_excerpt")?;
        let primary_knowledge_point_id = knowledge_point_ids.first().cloned();
        let draft = QuestionDraft {
            question_type,
            stem: stem.to_owned(),
            options,
            answer_json,
            reference_answer,
            explanation,
            difficulty: difficulty.unwrap_or(params.difficulty),
            default_score: default_score_value.unwrap_or(1.0),
            scoring_rubric,
            category_id: params.category_id.clone(),
            knowledge_point_ids,
            primary_knowledge_point_id,
            tag_ids: Vec::new(),
            source: QuestionSource {
                document_id: source_document_id.map(str::to_owned),
                page_numbers,
                snapshot: None,
                excerpt: source_excerpt,
            },
        };
        self.content
            .prepare_ai_question(bank_id, draft, generation_id, now_ms)
            .await
            .map_err(candidate_skip_reason)
    }

    async fn fail_question_generation(
        &self,
        ctx: &JobContext,
        fence: &JobFence,
        generation_id: &str,
        job_id: &str,
        result: &Value,
        message: &str,
    ) -> Result<JobOutcome, JobFailure> {
        match self
            .generation_repo
            .finalize_question_generation(
                fence,
                generation_id,
                job_id,
                GenerationStatus::Failed,
                result,
                &[],
                now_ms(),
            )
            .await
        {
            Ok(Some(_)) => {
                let _ = ctx.log(JobLogLevel::Error, message, None).await;
                Err(JobFailure::permanent("generation_failed", message))
            }
            Ok(None) => Ok(JobOutcome::cancelled()),
            Err(_) => Err(JobFailure::retryable(
                "storage_error",
                "保存题目生成失败状态失败",
            )),
        }
    }

    async fn finalize_cancelled(
        &self,
        ctx: &JobContext,
        fence: &crate::jobs::JobFence,
        generation_id: &str,
        job_id: &str,
        result: Value,
    ) -> Result<(), JobFailure> {
        let _ = self
            .generation_repo
            .finalize_knowledge_extraction(
                fence,
                generation_id,
                job_id,
                GenerationStatus::Cancelled,
                &result,
                &[],
                now_ms(),
            )
            .await;
        let _ = ctx
            .log(JobLogLevel::Warning, "知识点提取已取消", None)
            .await;
        Ok(())
    }

    async fn fail_extraction(
        &self,
        ctx: &JobContext,
        fence: &crate::jobs::JobFence,
        generation_id: &str,
        job_id: &str,
        message: &str,
        result: Value,
    ) -> Result<JobOutcome, JobFailure> {
        let _ = self
            .generation_repo
            .finalize_knowledge_extraction(
                fence,
                generation_id,
                job_id,
                GenerationStatus::Failed,
                &result,
                &[],
                now_ms(),
            )
            .await;
        let _ = ctx.log(JobLogLevel::Error, message, None).await;
        Err(JobFailure::permanent("extraction_failed", message))
    }

    async fn log_errors(&self, ctx: &JobContext, errors: &[Value]) {
        for error in errors.iter().take(20) {
            if let Some(message) = error.get("message").and_then(Value::as_str) {
                let _ = ctx.log(JobLogLevel::Warning, message, None).await;
            }
        }
        if errors.len() > 20 {
            let _ = ctx
                .log(
                    JobLogLevel::Warning,
                    &format!("其余 {} 条提取错误已省略", errors.len() - 20),
                    None,
                )
                .await;
        }
    }
}

#[derive(Debug, Clone)]
struct EligibleChunk {
    chunk_index: i64,
    page_numbers: Vec<i64>,
    text: String,
}

#[derive(Debug, Clone, Deserialize)]
struct RawQuestionGenerationParams {
    bank_id: String,
    #[serde(default)]
    document_id: Option<String>,
    #[serde(default)]
    knowledge_point_ids: Vec<String>,
    #[serde(default)]
    category_id: Option<String>,
    count: i64,
    question_types: Vec<String>,
    difficulty: String,
    #[serde(default)]
    instructions: Option<String>,
    #[serde(default)]
    auto_extract_knowledge: Option<bool>,
}

#[derive(Debug, Clone)]
struct ParsedQuestionParams {
    bank_id: String,
    document_id: Option<String>,
    knowledge_point_ids: Vec<String>,
    category_id: Option<String>,
    requested: usize,
    question_types: Vec<QuestionType>,
    difficulty: Difficulty,
    instructions: Option<String>,
    auto_extract_knowledge: bool,
}

enum AutoExtractionOutcome {
    Points(Vec<KnowledgePoint>),
    Fallback,
    Cancelled,
    Retry(JobFailure),
}

fn parse_question_generation_params(value: &Value) -> Result<ParsedQuestionParams, String> {
    let raw: RawQuestionGenerationParams =
        serde_json::from_value(value.clone()).map_err(|error| format!("生成参数无效: {error}"))?;
    let bank_id = raw.bank_id.trim().to_owned();
    if bank_id.is_empty() {
        return Err("生成参数缺少题库".to_owned());
    }
    let document_id = raw.document_id.and_then(|value| {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        }
    });
    let mut point_set = BTreeSet::new();
    for point_id in raw.knowledge_point_ids {
        let trimmed = point_id.trim();
        if trimmed.is_empty() {
            return Err("生成参数包含空知识点 ID".to_owned());
        }
        point_set.insert(trimmed.to_owned());
    }
    let knowledge_point_ids: Vec<String> = point_set.into_iter().collect();
    if document_id.is_none() && knowledge_point_ids.is_empty() {
        return Err("生成参数缺少资料或知识点".to_owned());
    }
    let category_id = raw.category_id.and_then(|value| {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        }
    });
    if !(1..=50).contains(&raw.count) {
        return Err("生成参数中的数量无效".to_owned());
    }
    let requested = raw.count as usize;
    if raw.question_types.is_empty() {
        return Err("生成参数缺少题型".to_owned());
    }
    let mut question_types = Vec::with_capacity(raw.question_types.len());
    for name in &raw.question_types {
        let question_type = QuestionType::parse(name.trim())
            .ok_or_else(|| format!("生成参数包含未知题型: {name}"))?;
        if !question_types.contains(&question_type) {
            question_types.push(question_type);
        }
    }
    let difficulty = Difficulty::parse(raw.difficulty.trim())
        .ok_or_else(|| "生成参数包含未知难度".to_owned())?;
    let instructions = raw.instructions.and_then(|value| {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        }
    });
    Ok(ParsedQuestionParams {
        bank_id,
        document_id,
        knowledge_point_ids,
        category_id,
        requested,
        question_types,
        difficulty,
        instructions,
        auto_extract_knowledge: raw.auto_extract_knowledge.unwrap_or(true),
    })
}

fn normalize_question_types(
    raw: Option<Vec<QuestionType>>,
    defaults: &[QuestionType],
) -> Result<Vec<QuestionType>, GenerationError> {
    let types = match raw {
        Some(types) => types,
        None => defaults.to_vec(),
    };
    if types.is_empty() {
        return Err(GenerationError::Validation(
            "至少需要选择一个题型".to_owned(),
        ));
    }
    let mut normalized = Vec::with_capacity(types.len());
    for question_type in types {
        if !normalized.contains(&question_type) {
            normalized.push(question_type);
        }
    }
    Ok(normalized)
}

fn normalize_string_ids(values: Vec<String>, field: &str) -> Result<Vec<String>, GenerationError> {
    let mut unique = BTreeSet::new();
    for value in values {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(GenerationError::Validation(format!("{field}不能为空")));
        }
        unique.insert(trimmed.to_owned());
    }
    Ok(unique.into_iter().collect())
}

fn parse_candidate_optional<T: DeserializeOwned>(
    item: &Value,
    field: &str,
) -> Result<Option<T>, String> {
    match item.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => serde_json::from_value(value.clone())
            .map(Some)
            .map_err(|error| format!("{field} 无效: {error}")),
    }
}

fn candidate_skip_reason(error: ContentError) -> String {
    match error {
        ContentError::Validation(message)
        | ContentError::NotFound(message)
        | ContentError::Conflict(message) => message,
        ContentError::Unavailable => "题目服务暂时不可用".to_owned(),
        ContentError::Repository(_) | ContentError::Internal(_) => "题目校验失败".to_owned(),
    }
}

fn build_knowledge_source(points: &[KnowledgePoint]) -> (Vec<i64>, String) {
    let mut pages = BTreeSet::new();
    let mut text = String::new();
    for point in points {
        pages.extend(point.source_page_numbers.iter().copied());
        text.push_str(&format!(
            "knowledge_point id={} name={}",
            point.id, point.name
        ));
        if !point.source_page_numbers.is_empty() {
            let labels = point
                .source_page_numbers
                .iter()
                .map(|page| page.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            text.push_str(&format!(" pages=[{labels}]"));
        }
        text.push('\n');
        if let Some(description) = point
            .description
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            text.push_str(&format!("description: {description}\n"));
        }
        if let Some(excerpt) = point
            .source_excerpt
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            text.push_str(&format!("source_excerpt: {excerpt}\n"));
        }
        text.push('\n');
    }
    (pages.into_iter().collect(), text)
}

fn limit_source(text: String, max_chars: usize) -> (String, bool) {
    let limit = max_chars.max(1);
    if text.chars().count() > limit {
        (text.chars().take(limit).collect(), true)
    } else {
        (text, false)
    }
}

fn question_result(
    params: &ParsedQuestionParams,
    skipped: &[Value],
    auto_extracted: bool,
    truncated_source: bool,
) -> Value {
    json!({
        "requested": params.requested as i64,
        "generated": 0,
        "skipped": skipped,
        "auto_extracted": auto_extracted,
        "truncated_source": truncated_source,
    })
}

fn required_id(raw: &str, field: &str) -> Result<String, GenerationError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(GenerationError::Validation(format!("{field}不能为空")));
    }
    Ok(trimmed.to_owned())
}

fn normalize_optional_id(
    raw: Option<&str>,
    field: &str,
) -> Result<Option<String>, GenerationError> {
    match raw {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Err(GenerationError::Validation(format!("{field}不能为空")))
            } else {
                Ok(Some(trimmed.to_owned()))
            }
        }
        None => Ok(None),
    }
}

fn normalize_idempotency_key(raw: Option<&str>) -> Result<Option<String>, GenerationError> {
    match raw {
        None => Ok(None),
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.chars().count() > 200 {
                return Err(GenerationError::Validation(
                    "幂等键必须为 1 到 200 个字符".to_owned(),
                ));
            }
            Ok(Some(trimmed.to_owned()))
        }
    }
}

fn option_i64_value(value: Option<i64>) -> Value {
    value.map(Value::from).unwrap_or(Value::Null)
}

fn request_signature_optional_id(value: Option<&str>) -> Value {
    match value {
        Some(raw) => Value::String(raw.trim().to_owned()),
        None => Value::Null,
    }
}

fn request_signature_instructions(value: Option<&str>) -> Value {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| Value::String(value.to_owned()))
        .unwrap_or(Value::Null)
}

fn extraction_request_matches(stored: &Value, request: &CreateKnowledgeExtraction) -> bool {
    let Some(stored) = stored.as_object() else {
        return false;
    };
    if stored.get("task_type").and_then(Value::as_str) != Some("knowledge_extraction")
        || stored.get("bank_id").and_then(Value::as_str) != Some(request.bank_id.trim())
        || stored.get("document_id").and_then(Value::as_str) != Some(request.document_id.trim())
    {
        return false;
    }
    let expected_model = request_signature_optional_id(request.model_id.as_deref());
    if stored.get("model_id") != Some(&expected_model) {
        return false;
    }
    let expected_instructions = request_signature_instructions(request.instructions.as_deref());
    if stored.get("instructions") != Some(&expected_instructions) {
        return false;
    }
    if stored.contains_key("requested_page_from") || stored.contains_key("requested_page_to") {
        let expected_from = option_i64_value(request.page_from);
        let expected_to = option_i64_value(request.page_to);
        stored.get("requested_page_from") == Some(&expected_from)
            && stored.get("requested_page_to") == Some(&expected_to)
    } else {
        let from_matches = request.page_from.is_none()
            || stored.get("page_from").and_then(Value::as_i64) == request.page_from;
        let to_matches = request.page_to.is_none()
            || stored.get("page_to").and_then(Value::as_i64) == request.page_to;
        from_matches && to_matches
    }
}

fn generation_request_signature(request: &CreateGeneration, config: &GenerationConfig) -> Value {
    let knowledge_point_ids: Vec<String> = request
        .knowledge_point_ids
        .iter()
        .map(|value| value.trim().to_owned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let question_types: Vec<QuestionType> = match request.question_types.as_ref() {
        Some(types) => {
            let mut normalized = Vec::with_capacity(types.len());
            for question_type in types {
                if !normalized.contains(question_type) {
                    normalized.push(*question_type);
                }
            }
            normalized
        }
        None => config.default_types.clone(),
    };
    let question_type_names: Vec<&str> = question_types.iter().map(|kind| kind.as_str()).collect();
    let count = request.count.unwrap_or(config.default_count);
    let difficulty = request
        .difficulty
        .unwrap_or(config.default_difficulty)
        .as_str();
    json!({
        "task_type": "question_generation",
        "bank_id": request.bank_id.trim(),
        "document_id": request_signature_optional_id(request.document_id.as_deref()),
        "knowledge_point_ids": knowledge_point_ids,
        "category_id": request_signature_optional_id(request.category_id.as_deref()),
        "count": count,
        "question_types": question_type_names,
        "difficulty": difficulty,
        "model_id": request_signature_optional_id(request.model_id.as_deref()),
        "instructions": request_signature_instructions(request.instructions.as_deref()),
        "auto_extract_knowledge": request.auto_extract_knowledge,
    })
}

fn generation_request_matches(
    stored: &Value,
    request: &CreateGeneration,
    config: &GenerationConfig,
) -> bool {
    let Some(stored) = stored.as_object() else {
        return false;
    };
    let expected = generation_request_signature(request, config);
    let Some(expected) = expected.as_object() else {
        return false;
    };
    expected
        .iter()
        .all(|(key, value)| stored.get(key) == Some(value))
}

fn validate_page_range(
    chunks: &[DocumentChunk],
    max_page: i64,
    page_from: Option<i64>,
    page_to: Option<i64>,
) -> Result<(i64, i64), GenerationError> {
    let max_page = max_page.max(1);
    let page_from = page_from.unwrap_or(1);
    let page_to = page_to.unwrap_or(max_page);
    if page_from < 1 || page_to < page_from || page_to > max_page {
        return Err(GenerationError::Validation("页范围无效".to_owned()));
    }
    let has_text = chunks.iter().any(|chunk| {
        !chunk.content_text.trim().is_empty()
            && chunk
                .page_numbers
                .iter()
                .any(|page| *page >= page_from && *page <= page_to)
    });
    if !has_text {
        return Err(GenerationError::Validation(
            "指定页范围没有可用文本".to_owned(),
        ));
    }
    Ok((page_from, page_to))
}

fn job_generation_id(job: &Job) -> Result<String, JobFailure> {
    job.payload
        .get("generation_id")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| JobFailure::permanent("invalid_payload", "任务缺少生成记录标识"))
}

fn terminal_generation_outcome(generation: Generation) -> Result<JobOutcome, JobFailure> {
    match generation.status {
        GenerationStatus::Succeeded => Ok(JobOutcome::succeeded(generation.result)),
        GenerationStatus::Partial => Ok(JobOutcome::partial(generation.result)),
        GenerationStatus::Cancelled => Ok(JobOutcome::cancelled()),
        GenerationStatus::Failed => {
            let (code, default_message) = match generation.task_type {
                GenerationTaskType::KnowledgeExtraction => ("extraction_failed", "知识点提取失败"),
                GenerationTaskType::QuestionGeneration => ("generation_failed", "题目生成失败"),
            };
            Err(JobFailure::permanent(
                code,
                generation
                    .error_message
                    .unwrap_or_else(|| default_message.to_owned()),
            ))
        }
        _ => Err(JobFailure::retryable(
            "generation_state_invalid",
            "生成记录状态无效",
        )),
    }
}

fn extraction_params(params: &Value) -> (i64, i64, Option<String>) {
    let page_from = params.get("page_from").and_then(Value::as_i64).unwrap_or(1);
    let page_to = params
        .get("page_to")
        .and_then(Value::as_i64)
        .unwrap_or(i64::MAX);
    let instructions = params
        .get("instructions")
        .and_then(Value::as_str)
        .map(str::to_owned);
    (page_from, page_to, instructions)
}

fn eligible_chunks(
    chunks: &[DocumentChunk],
    page_from: i64,
    page_to: i64,
    chunk_max_chars: usize,
) -> Vec<EligibleChunk> {
    let max_chars = chunk_max_chars.max(1);
    chunks
        .iter()
        .filter_map(|chunk| {
            let pages: Vec<i64> = chunk
                .page_numbers
                .iter()
                .copied()
                .filter(|page| *page >= page_from && *page <= page_to)
                .collect();
            if pages.is_empty() {
                return None;
            }
            let text: String = chunk.content_text.chars().take(max_chars).collect();
            if text.trim().is_empty() {
                return None;
            }
            Some(EligibleChunk {
                chunk_index: chunk.chunk_index,
                page_numbers: pages,
                text,
            })
        })
        .collect()
}

fn validate_knowledge_point(
    value: &Value,
    allowed_pages: &[i64],
) -> Result<PreparedKnowledgePoint, String> {
    if !value.is_object() {
        return Err("知识点必须是对象".to_owned());
    }
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| "缺少知识点名称".to_owned())?;
    let name = normalize_name(name, "知识点名称").map_err(|error| error.message)?;
    let description = match value.get("description") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.as_str()),
        Some(_) => return Err("知识点描述必须是字符串".to_owned()),
    };
    let description =
        normalize_optional_text(description, "知识点描述", MAX_POINT_DESCRIPTION_CHARS)
            .map_err(|error| error.message)?;
    let pages = value
        .get("page_numbers")
        .and_then(Value::as_array)
        .ok_or_else(|| "缺少知识点页码数组".to_owned())?;
    let mut page_numbers = BTreeSet::new();
    for page in pages {
        let page = page
            .as_i64()
            .ok_or_else(|| "知识点页码必须是整数".to_owned())?;
        if !allowed_pages.contains(&page) {
            return Err("知识点页码不在当前分块范围内".to_owned());
        }
        page_numbers.insert(page);
    }
    let source_excerpt = match value.get("source_excerpt") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.as_str()),
        Some(_) => return Err("来源摘录必须是字符串".to_owned()),
    };
    let source_excerpt =
        normalize_optional_text(source_excerpt, "来源摘录", MAX_POINT_EXCERPT_CHARS)
            .map_err(|error| error.message)?;
    Ok(PreparedKnowledgePoint {
        name,
        description,
        page_numbers: page_numbers.into_iter().collect(),
        source_excerpt,
    })
}

fn dedupe_points(points: Vec<PreparedKnowledgePoint>) -> Vec<PreparedKnowledgePoint> {
    let mut by_name: BTreeMap<String, PreparedKnowledgePoint> = BTreeMap::new();
    for point in points {
        if let Some(existing) = by_name.get_mut(&point.name) {
            let mut pages: BTreeSet<i64> = existing.page_numbers.iter().copied().collect();
            pages.extend(point.page_numbers);
            existing.page_numbers = pages.into_iter().collect();
            if existing.description.is_none() {
                existing.description = point.description;
            }
            if existing.source_excerpt.is_none() {
                existing.source_excerpt = point.source_excerpt;
            }
        } else {
            by_name.insert(point.name.clone(), point);
        }
    }
    by_name.into_values().collect()
}

fn storage_failure(_error: RepositoryError) -> JobFailure {
    JobFailure::retryable("storage_error", "存储访问失败，请稍后重试")
}
