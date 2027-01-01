use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use aqb_common::now_ms;
use aqb_domain::content::{normalize_name, normalize_optional_text};
use aqb_domain::{
    AiPurpose, DocumentChunk, Generation, GenerationStatus, GenerationTaskType, Job, JobKind,
    JobLogLevel, NewJob,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::ai::{
    AiChatRequest, AiClient, AiPromptBuilder, AiService, KnowledgeChunk, KnowledgeExtractionPrompt,
};
use crate::content::ContentService;
use crate::document::DocumentRepository;
use crate::jobs::{JobContext, JobFailure, JobOutcome};
use crate::repositories::RepositoryError;

use super::dto::{
    CreateGenerationResult, CreateKnowledgeExtraction, GenerationConfig, PreparedKnowledgePoint,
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
    #[allow(dead_code)]
    content: Arc<ContentService>,
    document_repo: Arc<dyn DocumentRepository>,
    ai_service: Arc<AiService>,
    prompt_builder: Arc<dyn AiPromptBuilder>,
    ai_client: Arc<dyn AiClient>,
    config: GenerationConfig,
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
        }
    }

    pub async fn create_knowledge_extraction(
        &self,
        request: CreateKnowledgeExtraction,
    ) -> Result<CreateGenerationResult, GenerationError> {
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
        let idempotency_key = normalize_idempotency_key(request.idempotency_key.as_deref())?;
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
        GenerationStatus::Failed => Err(JobFailure::permanent(
            "extraction_failed",
            generation
                .error_message
                .unwrap_or_else(|| "知识点提取失败".to_owned()),
        )),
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
