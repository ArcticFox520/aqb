use std::collections::HashSet;
use std::sync::Arc;

use aqb_domain::content::{normalize_optional_text, Difficulty, QuestionType};
use aqb_domain::{
    is_empty_answer, rule_grade, select_questions, validate_draft, validate_submission,
    AiCapabilityKind, AiPurpose, AnswerMode, Job, JobLogLevel, PracticeMode, QuestionCandidate,
    QuestionRef, SeededRng, SelectionError, SelectionOutcome, SelectionRequest,
};
use base64::Engine;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::ai::{
    AiChatRequest, AiClient, AiConnection, AiImagePart, AiPromptBuilder, AiService,
    ImageGradingPrompt, ImageRecognitionPrompt, TextGradingPrompt,
};
use crate::content::Page;
use crate::jobs::{JobContext, JobFailure, JobOutcome};

use super::clock::Clock;
use super::dto::{
    AdjustGradingRequest, AnswerAttachmentsResult, AttachmentContent, AttachmentView,
    BatchConfirmFailure, BatchConfirmRequest, BatchConfirmResult, ConfirmRecognitionRequest,
    CreateExamRequest, CreateExamResult, CreateFavoriteRequest, CreatePracticeRequest,
    CreatePracticeResult, CreateReviewSessionRequest, ExamAttemptDetail, ExamAttemptFilter,
    ExamAttemptSummary, ExamDetail, ExamFilter, ExamGroupInput, ExamSummary, FavoriteFilter,
    FavoriteItem, FinishPracticeRequest, GradingActionResult, GradingDetail, GradingFilter,
    GradingListItem, MistakeFilter, MistakeItem, PracticePreview, PracticePreviewQuestion,
    PracticeSelectionRequest, PracticeSessionDetail, PracticeSessionFilter, PracticeSessionSummary,
    ProcessAttachmentRequest, RecognitionCapabilities, RecognitionConfirmResult,
    RegradeGradingResult, RejectGradingRequest, ReorderAttachmentsRequest, ReviewDetail,
    ReviewEventFilter, ReviewEventView, ReviewFilter, ReviewItem, ReviewSessionResult,
    ReviewSummary, SaveAnswerRequest, StartExamRequest, StartExamResult, SubmitExamResult,
    SubmitPracticeRequest, SubmitPracticeResult, SweepExpiredExamsResult,
    TriggerRecognitionRequest, TriggerRecognitionResult, UpdateExamRequest, UpdateFavoriteRequest,
    UpdateMistakeRequest, UploadAttachmentsRequest,
};
use super::dto::{
    LearningSettings, LearningSettingsView, Sm2Policy, StatsKnowledgePoints,
    StatsMistakeDistribution, StatsOverview, StatsQuery, StatsRebuildResult, StatsTrends,
    StatsTrendsQuery, UpdateLearningSettingsRequest,
};
use super::error::LearningError;
use super::images::{AnswerFileStore, AnswerImageProcessor, ImageOcr, ProcessImageSpec};
use super::repository::{
    AddAttachmentsPlan, AiGradingProposal, AnswerSubmissionPlan, AttachmentActionContext,
    AttachmentRecognitionOutcome, AttachmentRecord, ConfirmRecognitionPlan, CreateExamPlan,
    CreatePracticePlan, ExamMissingAnswer, ExamQuestionPlan, ExamSubmitPlan, FinishPracticePlan,
    GradingAction, GradingActionPlan, GradingOutcome, IdempotencyRequest, LearningRepository,
    NewAttachment, PracticeAnswerRecord, PracticeContext, RecognitionProposal,
    RecognitionTriggerPlan, RegradeGradingPlan, ReviewAction, ReviewActionPlan, ReviewEventQuery,
    SaveAnswerPlan, StartExamPlan, SubmitPracticePlan, UpdateAttachmentProcessingPlan,
    UpdateExamPlan,
};

#[derive(Clone)]
pub struct LearningService {
    repo: Arc<dyn LearningRepository>,
    clock: Arc<dyn Clock>,
    ai_service: Option<Arc<AiService>>,
    ai_client: Option<Arc<dyn AiClient>>,
    prompt_builder: Option<Arc<dyn AiPromptBuilder>>,
    file_store: Option<Arc<dyn AnswerFileStore>>,
    image_processor: Option<Arc<dyn AnswerImageProcessor>>,
    image_ocr: Option<Arc<dyn ImageOcr>>,
}

struct LoadedSelection {
    mode: PracticeMode,
    random_seed: Option<u64>,
    outcome: SelectionOutcome,
}

type MediaPorts = (
    Arc<dyn AnswerFileStore>,
    Arc<dyn AnswerImageProcessor>,
    Option<Arc<dyn ImageOcr>>,
);

impl LearningService {
    pub fn new(repo: Arc<dyn LearningRepository>, clock: Arc<dyn Clock>) -> Self {
        Self {
            repo,
            clock,
            ai_service: None,
            ai_client: None,
            prompt_builder: None,
            file_store: None,
            image_processor: None,
            image_ocr: None,
        }
    }

    pub async fn preview_practice(
        &self,
        request: PracticeSelectionRequest,
    ) -> Result<PracticePreview, LearningError> {
        let loaded = self.load_selection(&request).await?;
        Ok(PracticePreview {
            valid: loaded.outcome.valid,
            mode: loaded.mode.as_str().to_owned(),
            available: loaded.outcome.available,
            requested: loaded.outcome.requested,
            selected_count: loaded.outcome.selected.len(),
            missing_question_ids: loaded.outcome.missing_question_ids.clone(),
            shortage: loaded.outcome.shortage,
            random_seed: loaded.random_seed,
            questions: loaded
                .outcome
                .selected
                .iter()
                .map(preview_question)
                .collect(),
        })
    }

    pub async fn create_practice(
        &self,
        request: CreatePracticeRequest,
        idempotency_key: Option<&str>,
    ) -> Result<CreatePracticeResult, LearningError> {
        let key = normalize_idempotency_key(idempotency_key)?;
        let hash = hash_request(&request)?;
        if let Some(key) = key.as_deref() {
            if let Some(session) = self
                .find_replay::<PracticeSessionDetail>("practice.create", key, &hash)
                .await?
            {
                return Ok(CreatePracticeResult {
                    session,
                    created: false,
                });
            }
        }
        let loaded = self.load_selection(&request.selection).await?;
        if !loaded.outcome.valid {
            let data = if loaded.mode == PracticeMode::Custom {
                json!({"missing_question_ids": loaded.outcome.missing_question_ids})
            } else {
                json!({
                    "available": loaded.outcome.available,
                    "requested": loaded.outcome.requested,
                })
            };
            return if loaded.mode == PracticeMode::Custom {
                Err(LearningError::validation_with_data(
                    "custom 包含不存在或不可用的题目",
                    data,
                ))
            } else {
                Err(LearningError::conflict_with_data("可用题目不足", data))
            };
        }
        let title = normalize_optional_text(request.title.as_deref(), "标题", 200)
            .map_err(|error| LearningError::validation(error.message))?;
        let selected_ids = loaded
            .outcome
            .selected
            .iter()
            .map(|candidate| candidate.id.clone())
            .collect::<Vec<_>>();
        let config = json!({
            "mode": loaded.mode.as_str(),
            "bank_id": request.selection.bank_id,
            "category_ids": request.selection.category_ids,
            "knowledge_point_ids": request.selection.knowledge_point_ids,
            "types": request.selection.types,
            "difficulties": request.selection.difficulties,
            "count": request.selection.count,
            "question_ids": request.selection.question_ids,
            "random_seed": loaded.random_seed,
        });
        let plan = CreatePracticePlan {
            session_type: "practice".to_owned(),
            title,
            mode: loaded.mode.as_str().to_owned(),
            bank_id: request.selection.bank_id,
            config,
            question_ids: selected_ids,
            now: self.clock.now_ms(),
            idempotency: key.map(|key| IdempotencyRequest {
                scope: "practice.create".to_owned(),
                key,
                request_hash: hash,
            }),
        };
        let outcome = self.repo.create_practice_session(plan).await?;
        Ok(CreatePracticeResult {
            session: outcome.session,
            created: outcome.created,
        })
    }

    pub async fn list_practice_sessions(
        &self,
        filter: PracticeSessionFilter,
    ) -> Result<Page<PracticeSessionSummary>, LearningError> {
        Ok(self.repo.list_practice_sessions(&filter).await?)
    }

    pub async fn get_practice_session(
        &self,
        session_id: &str,
    ) -> Result<PracticeSessionDetail, LearningError> {
        self.repo
            .get_practice_session(session_id)
            .await?
            .ok_or_else(|| LearningError::not_found("练习会话不存在"))
    }

    pub async fn save_answer(
        &self,
        session_id: &str,
        request: SaveAnswerRequest,
    ) -> Result<PracticeSessionDetail, LearningError> {
        let context = self.load_context(session_id).await?;
        let now = self.clock.now_ms();
        ensure_answerable(&context, now)?;
        let question_ref = context
            .session
            .question_refs
            .iter()
            .find(|reference| reference.question_id == request.question_id)
            .ok_or_else(|| LearningError::not_found("题目不在本会话中"))?;
        let snapshot = context
            .snapshots
            .get(&question_ref.question_version_id)
            .ok_or_else(|| LearningError::internal("题目版本快照缺失"))?;
        let mode = AnswerMode::parse(&request.answer_mode)
            .ok_or_else(|| LearningError::validation("answer_mode 不合法"))?;
        validate_draft(
            snapshot,
            mode,
            request.answer_text.as_deref(),
            request.answer_json.as_ref(),
        )
        .map_err(|error| LearningError::validation(error.message))?;
        let plan = SaveAnswerPlan {
            session_id: session_id.to_owned(),
            question_id: request.question_id,
            answer_mode: request.answer_mode,
            answer_text: request.answer_text,
            answer_json: request.answer_json,
            time_spent_ms: request.time_spent_ms,
            now,
        };
        Ok(self.repo.save_practice_answer(plan).await?)
    }

    pub async fn submit_practice(
        &self,
        session_id: &str,
        request: SubmitPracticeRequest,
        idempotency_key: Option<&str>,
    ) -> Result<SubmitPracticeResult, LearningError> {
        let key = normalize_idempotency_key(idempotency_key)?;
        let hash = hash_request(&request)?;
        let scope = format!("practice.submit:{session_id}");
        if let Some(key) = key.as_deref() {
            if let Some(result) = self
                .find_replay::<SubmitPracticeResult>(&scope, key, &hash)
                .await?
            {
                return Ok(result);
            }
        }
        let context = self.load_context(session_id).await?;
        if context.session.session_type == "exam" {
            return Err(LearningError::conflict("考试由考试接口提交"));
        }
        if !matches!(context.session.status.as_str(), "in_progress" | "paused") {
            return Err(LearningError::conflict("当前会话不可提交"));
        }
        let now = self.clock.now_ms();
        let answers =
            build_submission_plans(self, &context, Some(&request.question_ids), now).await?;
        let plan = SubmitPracticePlan {
            session_id: session_id.to_owned(),
            answers,
            now,
            idempotency: key.map(|key| IdempotencyRequest {
                scope,
                key,
                request_hash: hash,
            }),
        };
        let outcome = self.repo.submit_practice_answers(plan).await?;
        Ok(outcome.result)
    }

    pub async fn pause_session(
        &self,
        session_id: &str,
    ) -> Result<PracticeSessionDetail, LearningError> {
        let now = self.clock.now_ms();
        Ok(self.repo.pause_practice_session(session_id, now).await?)
    }

    pub async fn resume_session(
        &self,
        session_id: &str,
    ) -> Result<PracticeSessionDetail, LearningError> {
        let now = self.clock.now_ms();
        Ok(self.repo.resume_practice_session(session_id, now).await?)
    }

    pub async fn finish_session(
        &self,
        session_id: &str,
        request: FinishPracticeRequest,
    ) -> Result<PracticeSessionDetail, LearningError> {
        let context = self.load_context(session_id).await?;
        if context.session.session_type == "exam" {
            return Err(LearningError::conflict("考试由考试接口结束"));
        }
        if !matches!(context.session.status.as_str(), "in_progress" | "paused") {
            return Err(LearningError::conflict("当前会话已结束"));
        }
        let now = self.clock.now_ms();
        let draft_ids = non_empty_draft_question_ids(&context);
        if !request.auto_submit && !draft_ids.is_empty() {
            return Err(LearningError::conflict_with_data(
                "存在未提交草稿，请提交或选择自动提交",
                json!({"draft_question_ids": draft_ids}),
            ));
        }
        let answers = if request.auto_submit {
            build_submission_plans(self, &context, None, now).await?
        } else {
            Vec::new()
        };
        let plan = FinishPracticePlan {
            session_id: session_id.to_owned(),
            answers,
            now,
        };
        Ok(self.repo.finish_practice_session(plan).await?)
    }

    async fn load_context(&self, session_id: &str) -> Result<PracticeContext, LearningError> {
        self.repo
            .load_practice_context(session_id)
            .await?
            .ok_or_else(|| LearningError::not_found("练习会话不存在"))
    }

    async fn find_replay<T: DeserializeOwned>(
        &self,
        scope: &str,
        key: &str,
        request_hash: &str,
    ) -> Result<Option<T>, LearningError> {
        let Some(record) = self.repo.get_idempotency(scope, key).await? else {
            return Ok(None);
        };
        if record.request_hash != request_hash {
            return Err(LearningError::conflict("幂等键已用于不同的请求参数"));
        }
        serde_json::from_str(&record.response_json)
            .map(Some)
            .map_err(|error| LearningError::internal(format!("幂等响应无法解析: {error}")))
    }

    async fn load_selection(
        &self,
        request: &PracticeSelectionRequest,
    ) -> Result<LoadedSelection, LearningError> {
        let mode = PracticeMode::parse(&request.mode)
            .ok_or_else(|| LearningError::validation("不支持的练习模式"))?;
        let types = request
            .types
            .iter()
            .map(|value| {
                QuestionType::parse(value)
                    .ok_or_else(|| LearningError::validation("types 包含非法题型"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let difficulties = request
            .difficulties
            .iter()
            .map(|value| {
                Difficulty::parse(value)
                    .ok_or_else(|| LearningError::validation("difficulties 包含非法难度"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if let Some(bank_id) = request.bank_id.as_deref() {
            if !self.repo.bank_exists(bank_id).await? {
                return Err(LearningError::not_found("题库不存在"));
            }
        }
        let expanded_categories = if request.category_ids.is_empty() {
            Vec::new()
        } else {
            self.repo
                .expand_category_subtree(&request.category_ids)
                .await?
        };
        let random_seed = if mode == PracticeMode::Random {
            Some(request.random_seed.unwrap_or_else(generate_seed))
        } else {
            request.random_seed
        };
        let candidate_request = SelectionRequest {
            mode,
            bank_id: request.bank_id.clone(),
            category_ids: expanded_categories,
            knowledge_point_ids: request.knowledge_point_ids.clone(),
            types,
            difficulties,
            count: request.count,
            question_ids: request.question_ids.clone(),
            random_seed,
        };
        let candidates = self.repo.list_question_candidates().await?;
        let outcome = select_questions(&candidate_request, &candidates)
            .map_err(|error| LearningError::validation(selection_error_message(error)))?;
        Ok(LoadedSelection {
            mode,
            random_seed,
            outcome,
        })
    }
}

fn preview_question(candidate: &QuestionCandidate) -> PracticePreviewQuestion {
    PracticePreviewQuestion {
        question_id: candidate.id.clone(),
        question_type: candidate.question_type.as_str().to_owned(),
        difficulty: candidate.difficulty.as_str().to_owned(),
        bank_id: candidate.bank_id.clone(),
        score: candidate.default_score,
    }
}

fn selection_error_message(error: SelectionError) -> &'static str {
    match error {
        SelectionError::InvalidCount => "count 必须在 1 到 500 之间",
        SelectionError::MissingKnowledgePoints => "knowledge 模式必须提供知识点",
        SelectionError::MissingDifficulties => "difficulty 模式必须提供难度",
        SelectionError::MissingTypes => "type 模式必须提供题型",
        SelectionError::MissingQuestionIds => "custom 模式必须提供 question_ids",
    }
}

fn ensure_answerable(context: &PracticeContext, now: i64) -> Result<(), LearningError> {
    if context.session.session_type == "exam" {
        if context.exam_attempt_status.as_deref() != Some("in_progress") {
            return Err(LearningError::conflict("考试当前不可作答"));
        }
        if context
            .exam_deadline_at
            .is_some_and(|deadline| now >= deadline)
        {
            return Err(LearningError::conflict("考试已截止，不能继续作答"));
        }
        return Ok(());
    }
    if !matches!(context.session.status.as_str(), "in_progress" | "paused") {
        return Err(LearningError::conflict("会话已结束，不能继续作答"));
    }
    Ok(())
}

fn latest_answer<'a>(
    context: &'a PracticeContext,
    question_id: &str,
) -> Option<&'a PracticeAnswerRecord> {
    context
        .latest_answers
        .iter()
        .find(|answer| answer.question_id == question_id && answer.is_latest)
}

fn non_empty_draft_question_ids(context: &PracticeContext) -> Vec<String> {
    context
        .session
        .question_refs
        .iter()
        .filter_map(|reference| {
            let answer = latest_answer(context, &reference.question_id)?;
            if answer.submission_status != "draft" {
                return None;
            }
            let active = context
                .active_attachment_counts
                .get(&answer.id)
                .copied()
                .unwrap_or(0);
            if is_empty_answer(
                answer.answer_json.as_ref(),
                answer.answer_text.as_deref(),
                active,
            ) {
                None
            } else {
                Some(reference.question_id.clone())
            }
        })
        .collect()
}

impl LearningService {
    pub fn with_ai(
        repo: Arc<dyn LearningRepository>,
        clock: Arc<dyn Clock>,
        ai_service: Arc<AiService>,
        ai_client: Arc<dyn AiClient>,
        prompt_builder: Arc<dyn AiPromptBuilder>,
    ) -> Self {
        Self {
            repo,
            clock,
            ai_service: Some(ai_service),
            ai_client: Some(ai_client),
            prompt_builder: Some(prompt_builder),
            file_store: None,
            image_processor: None,
            image_ocr: None,
        }
    }

    pub fn with_media(
        mut self,
        file_store: Arc<dyn AnswerFileStore>,
        image_processor: Arc<dyn AnswerImageProcessor>,
        image_ocr: Arc<dyn ImageOcr>,
    ) -> Self {
        self.file_store = Some(file_store);
        self.image_processor = Some(image_processor);
        self.image_ocr = Some(image_ocr);
        self
    }

    async fn plan_ai_grading(
        &self,
        context: &PracticeContext,
        reference: &QuestionRef,
        answer: &PracticeAnswerRecord,
    ) -> GradingOutcome {
        let has_text = answer
            .answer_text
            .as_deref()
            .is_some_and(|text| !text.trim().is_empty());
        let has_images = !answer.attachments.is_empty();
        if has_images {
            if let Ok(Some(connection)) = self
                .vision_connection_for(AiPurpose::ImageGrading, None)
                .await
            {
                return GradingOutcome::AiQueued {
                    job_kind: "image_grading".to_owned(),
                    job_payload: json!({
                        "answer_id": answer.id,
                        "question_id": reference.question_id,
                        "question_version_id": reference.question_version_id,
                        "session_id": context.session.id,
                        "attempt_no": answer.attempt_no,
                        "max_score": reference.score,
                        "model_id": connection.model_id,
                        "purpose": "image_grading",
                    }),
                };
            }
            if !has_text {
                return GradingOutcome::Failed {
                    method: "ai".to_owned(),
                    code: Some("vision_unavailable".to_owned()),
                    message: "图片评分模型不可用，请人工评分".to_owned(),
                };
            }
        }
        if !has_text {
            return GradingOutcome::Failed {
                method: "ai".to_owned(),
                code: Some("ai_text_missing".to_owned()),
                message: "主观题缺少可评分文本".to_owned(),
            };
        }
        let Some(ai_service) = self.ai_service.as_ref() else {
            return GradingOutcome::Failed {
                method: "ai".to_owned(),
                code: Some("ai_binding_unavailable".to_owned()),
                message: "AI 评分未配置，请人工评分".to_owned(),
            };
        };
        match ai_service
            .resolve_connection(AiPurpose::TextGrading, None)
            .await
        {
            Ok(connection) => GradingOutcome::AiQueued {
                job_kind: "text_grading".to_owned(),
                job_payload: json!({
                    "answer_id": answer.id,
                    "question_id": reference.question_id,
                    "question_version_id": reference.question_version_id,
                    "session_id": context.session.id,
                    "attempt_no": answer.attempt_no,
                    "max_score": reference.score,
                    "model_id": connection.model_id,
                    "purpose": "text_grading",
                }),
            },
            Err(error) => GradingOutcome::Failed {
                method: "ai".to_owned(),
                code: Some("ai_binding_unavailable".to_owned()),
                message: error.to_string(),
            },
        }
    }

    pub async fn run_text_grading(
        &self,
        job: &Job,
        ctx: &JobContext,
    ) -> Result<JobOutcome, JobFailure> {
        let answer_id = job
            .payload
            .get("answer_id")
            .and_then(Value::as_str)
            .ok_or_else(|| JobFailure::permanent("invalid_job", "评分任务缺少作答 ID"))?;
        let max_score = job
            .payload
            .get("max_score")
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite() && *value > 0.0)
            .ok_or_else(|| JobFailure::permanent("invalid_job", "评分任务缺少有效满分"))?;
        let model_id = job
            .payload
            .get("model_id")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let context = self
            .repo
            .load_answer_grading_context(answer_id)
            .await
            .map_err(|error| JobFailure::retryable("storage", error.to_string()))?
            .ok_or_else(|| JobFailure::permanent("answer_not_found", "作答不存在"))?;
        let (Some(ai_service), Some(ai_client), Some(prompt_builder)) = (
            self.ai_service.as_ref(),
            self.ai_client.as_ref(),
            self.prompt_builder.as_ref(),
        ) else {
            return Err(JobFailure::permanent(
                "ai_not_configured",
                "AI 评分服务未配置",
            ));
        };
        let connection = ai_service
            .resolve_connection(AiPurpose::TextGrading, model_id.as_deref())
            .await
            .map_err(|error| JobFailure::permanent("ai_model_unavailable", error.to_string()))?;
        let reference_answer = context.snapshot.reference_answer.clone();
        let prompt = TextGradingPrompt {
            question: context.snapshot,
            answer_text: context.answer.answer_text.clone().unwrap_or_default(),
            max_score,
        };
        let messages = prompt_builder.text_grading_messages(&prompt);
        let result = match ai_client
            .chat(
                &connection,
                AiChatRequest {
                    messages,
                    json_mode: true,
                    temperature: None,
                    max_tokens: None,
                },
            )
            .await
        {
            Ok(result) => result,
            Err(error) => {
                let _ = ai_service
                    .record_usage_for_entity(
                        &connection,
                        "text_grading",
                        "practice_answer",
                        answer_id,
                        &error.usage,
                    )
                    .await;
                return Err(JobFailure::retryable("ai_request_failed", error.message));
            }
        };
        ai_service
            .record_usage_for_entity(
                &connection,
                "text_grading",
                "practice_answer",
                answer_id,
                &result.usage,
            )
            .await
            .map_err(|error| JobFailure::retryable("usage_persist_failed", error.to_string()))?;
        if ctx.is_cancelled() {
            return Ok(JobOutcome::cancelled());
        }
        let value = prompt_builder
            .parse_json_object(&result.content)
            .map_err(|error| JobFailure::retryable("invalid_grading_response", error))?;
        let score = value
            .get("score")
            .and_then(Value::as_f64)
            .filter(|score| score.is_finite() && *score >= 0.0 && *score <= max_score)
            .ok_or_else(|| {
                JobFailure::retryable("invalid_grading_score", "AI 评分不在 0 到满分之间")
            })?;
        let reason = value
            .get("reason")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|reason| !reason.is_empty())
            .ok_or_else(|| JobFailure::retryable("invalid_grading_response", "AI 评分缺少理由"))?;
        let loss_reason = value
            .get("loss_reason")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let suggestions = value
            .get("suggestions")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let confidence = value
            .get("confidence")
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite() && (0.0..=1.0).contains(value));
        let scoring_points = value.get("scoring_points").cloned();
        let proposal = AiGradingProposal {
            fence: ctx.fence(),
            answer_id: answer_id.to_owned(),
            question_id: context.answer.question_id.clone(),
            raw_score: (score * 1_000_000.0).round() / 1_000_000.0,
            max_score,
            scoring_points,
            reason: Some(reason.to_owned()),
            loss_reason,
            reference_answer,
            suggestions,
            confidence,
            provider_id: connection.provider_id.clone(),
            model_id: connection.model_id.clone(),
            provider_name: Some(connection.provider_name.clone()),
            model_name: Some(connection.model_name.clone()),
        };
        if let Err(error) = self.repo.finalize_ai_grading(proposal).await {
            if ctx.is_cancelled() {
                return Ok(JobOutcome::cancelled());
            }
            let _ = ctx.log(JobLogLevel::Error, "评分结果写入失败", None).await;
            return Err(JobFailure::permanent(
                "grading_write_failed",
                error.to_string(),
            ));
        }
        Ok(JobOutcome::succeeded(Some(
            json!({"grading_status": "pending_confirmation"}),
        )))
    }

    fn media_ports(&self) -> Result<MediaPorts, LearningError> {
        let file_store = self
            .file_store
            .as_ref()
            .cloned()
            .ok_or_else(|| LearningError::Unavailable("附件存储未配置".to_owned()))?;
        let image_processor = self
            .image_processor
            .as_ref()
            .cloned()
            .ok_or_else(|| LearningError::Unavailable("图片处理未配置".to_owned()))?;
        Ok((
            file_store,
            image_processor,
            self.image_ocr.as_ref().cloned(),
        ))
    }

    async fn attachment_context(
        &self,
        answer_id: &str,
    ) -> Result<AttachmentActionContext, LearningError> {
        self.repo
            .load_attachment_action_context(answer_id)
            .await?
            .ok_or_else(|| LearningError::not_found("作答不存在"))
    }

    pub async fn upload_attachments(
        &self,
        answer_id: &str,
        request: UploadAttachmentsRequest,
    ) -> Result<AnswerAttachmentsResult, LearningError> {
        let (file_store, image_processor, _) = self.media_ports()?;
        let now = self.clock.now_ms();
        let context = self.attachment_context(answer_id).await?;
        ensure_attachment_mutable(&context, now)?;
        if request.attachments.is_empty() {
            return Err(LearningError::validation("至少上传一张图片"));
        }
        if context.answer.attachments.len() + request.attachments.len() > 5 {
            return Err(LearningError::validation_with_data(
                "每题最多上传 5 张图片",
                json!({"active": context.answer.attachments.len(), "limit": 5}),
            ));
        }
        let mut decoded = Vec::with_capacity(request.attachments.len());
        let mut total_bytes: i64 = context
            .answer
            .attachments
            .iter()
            .map(|attachment| attachment.size_bytes)
            .sum();
        for upload in request.attachments {
            let bytes = decode_attachment_base64(&upload.content_base64)?;
            if bytes.is_empty() {
                return Err(LearningError::validation("图片内容为空"));
            }
            if bytes.len() > 10 * 1024 * 1024 {
                return Err(LearningError::validation_with_data(
                    "单张图片不能超过 10 MiB",
                    json!({"limit_bytes": 10 * 1024 * 1024}),
                ));
            }
            total_bytes = total_bytes.saturating_add(bytes.len() as i64);
            if total_bytes > 25 * 1024 * 1024 {
                return Err(LearningError::validation_with_data(
                    "每题图片总大小不能超过 25 MiB",
                    json!({"limit_bytes": 25 * 1024 * 1024}),
                ));
            }
            let info = image_processor
                .validate(bytes.clone())
                .await
                .map_err(media_validation_error)?;
            let filename = sanitize_upload_filename(&upload.filename);
            decoded.push((filename, bytes, info));
        }
        let mut stored_files = Vec::new();
        let mut new_attachments = Vec::new();
        for (filename, bytes, info) in decoded {
            let stored = file_store
                .save_original(&filename, &bytes)
                .await
                .map_err(media_storage_error)?;
            stored_files.push(stored.relative_path.clone());
            new_attachments.push(NewAttachment {
                original_filename: filename,
                original_relative_path: stored.relative_path,
                mime_type: info.mime_type,
                size_bytes: stored.size_bytes as i64,
                sha256: stored.sha256,
                width: Some(info.width as i64),
                height: Some(info.height as i64),
            });
        }
        let result = self
            .repo
            .add_attachments(AddAttachmentsPlan {
                answer_id: answer_id.to_owned(),
                attachments: new_attachments,
                now,
            })
            .await;
        match result {
            Ok(answer) => Ok(answer_attachments_result(answer)),
            Err(error) => {
                for path in stored_files {
                    let _ = file_store.delete(&path).await;
                }
                Err(error.into())
            }
        }
    }

    pub async fn process_attachment(
        &self,
        answer_id: &str,
        attachment_id: &str,
        request: ProcessAttachmentRequest,
    ) -> Result<AnswerAttachmentsResult, LearningError> {
        let (file_store, image_processor, _) = self.media_ports()?;
        let now = self.clock.now_ms();
        let context = self.attachment_context(answer_id).await?;
        ensure_attachment_mutable(&context, now)?;
        let attachment = context
            .answer
            .attachments
            .iter()
            .find(|attachment| attachment.id == attachment_id)
            .ok_or_else(|| LearningError::not_found("附件不存在"))?
            .clone();
        let bytes = file_store
            .read(&attachment.original_relative_path)
            .await
            .map_err(media_storage_error)?;
        let spec = ProcessImageSpec {
            rotation_degrees: request.rotation_degrees,
            crop: request.crop.clone(),
            compress: request.compress.clone(),
        };
        let processed = image_processor
            .process(bytes, &spec)
            .await
            .map_err(media_validation_error)?;
        let stored = file_store
            .save_processed(&processed.bytes)
            .await
            .map_err(media_storage_error)?;
        let plan = UpdateAttachmentProcessingPlan {
            answer_id: answer_id.to_owned(),
            attachment_id: attachment_id.to_owned(),
            processed_relative_path: stored.relative_path.clone(),
            width: processed.width as i64,
            height: processed.height as i64,
            rotation_degrees: request.rotation_degrees,
            crop: request.crop,
            compress: request.compress,
            now,
        };
        match self.repo.update_attachment_processing(plan).await {
            Ok(answer) => {
                if let Some(old) = attachment.processed_relative_path {
                    if old != stored.relative_path {
                        let _ = file_store.delete(&old).await;
                    }
                }
                Ok(answer_attachments_result(answer))
            }
            Err(error) => {
                let _ = file_store.delete(&stored.relative_path).await;
                Err(error.into())
            }
        }
    }

    pub async fn reorder_attachments(
        &self,
        answer_id: &str,
        request: ReorderAttachmentsRequest,
    ) -> Result<AnswerAttachmentsResult, LearningError> {
        let now = self.clock.now_ms();
        let context = self.attachment_context(answer_id).await?;
        ensure_attachment_mutable(&context, now)?;
        let active_ids: Vec<&str> = context
            .answer
            .attachments
            .iter()
            .map(|attachment| attachment.id.as_str())
            .collect();
        let mut unique = HashSet::new();
        if request.attachment_ids.len() != active_ids.len()
            || request.attachment_ids.iter().any(|id| !unique.insert(id))
            || request
                .attachment_ids
                .iter()
                .any(|id| !active_ids.contains(&id.as_str()))
        {
            return Err(LearningError::validation(
                "排序必须覆盖全部活动附件且不能重复",
            ));
        }
        let answer = self
            .repo
            .reorder_attachments(answer_id, &request.attachment_ids, now)
            .await?;
        Ok(answer_attachments_result(answer))
    }

    pub async fn delete_attachment(
        &self,
        answer_id: &str,
        attachment_id: &str,
    ) -> Result<AnswerAttachmentsResult, LearningError> {
        let now = self.clock.now_ms();
        let answer = self
            .repo
            .delete_attachment(answer_id, attachment_id, now)
            .await?;
        Ok(answer_attachments_result(answer))
    }

    pub async fn get_attachment_content(
        &self,
        attachment_id: &str,
        variant: Option<&str>,
    ) -> Result<AttachmentContent, LearningError> {
        let (file_store, _, _) = self.media_ports()?;
        let attachment = self
            .repo
            .load_attachment(attachment_id)
            .await?
            .ok_or_else(|| LearningError::not_found("附件不存在"))?;
        let variant = variant.unwrap_or("original");
        let relative_path = match variant {
            "original" => attachment.original_relative_path.clone(),
            "processed" => attachment
                .processed_relative_path
                .clone()
                .unwrap_or_else(|| attachment.original_relative_path.clone()),
            _ => {
                return Err(LearningError::validation(
                    "variant 必须为 original 或 processed",
                ))
            }
        };
        let bytes = file_store
            .read(&relative_path)
            .await
            .map_err(|error| LearningError::not_found(error.message))?;
        Ok(AttachmentContent {
            mime_type: attachment.mime_type,
            content_base64: base64::engine::general_purpose::STANDARD.encode(bytes),
        })
    }

    pub async fn recognition_capabilities(&self) -> RecognitionCapabilities {
        let ocr_available = match self.image_ocr.as_ref() {
            Some(ocr) => ocr.available().await,
            None => false,
        };
        let (vision_available, vision_message) =
            match self.vision_connection(AiPurpose::ImageRecognition).await {
                Ok(Some(_)) => (true, None),
                Ok(None) => (false, Some("未配置支持视觉的识别模型".to_owned())),
                Err(message) => (false, Some(message)),
            };
        RecognitionCapabilities {
            ocr_available,
            ocr_message: if ocr_available {
                None
            } else {
                Some("本地 OCR 不可用".to_owned())
            },
            vision_available,
            vision_message,
        }
    }

    async fn vision_connection(&self, purpose: AiPurpose) -> Result<Option<AiConnection>, String> {
        self.vision_connection_for(purpose, None).await
    }

    async fn vision_connection_for(
        &self,
        purpose: AiPurpose,
        model_id: Option<&str>,
    ) -> Result<Option<AiConnection>, String> {
        let Some(ai_service) = self.ai_service.as_ref() else {
            return Ok(None);
        };
        let connection = ai_service
            .resolve_connection(purpose, model_id)
            .await
            .map_err(|error| error.to_string())?;
        let vision = connection
            .capabilities
            .get(&AiCapabilityKind::Vision)
            .and_then(|capability| capability.supported)
            == Some(true);
        Ok(vision.then_some(connection))
    }

    pub async fn trigger_recognition(
        &self,
        answer_id: &str,
        request: TriggerRecognitionRequest,
    ) -> Result<TriggerRecognitionResult, LearningError> {
        let now = self.clock.now_ms();
        let context = self.attachment_context(answer_id).await?;
        ensure_attachment_mutable(&context, now)?;
        if let Some(job_id) = &context.active_recognition_job_id {
            return Err(LearningError::conflict_with_data(
                "当前已有进行中的识别任务",
                json!({"job_id": job_id}),
            ));
        }
        let active_ids: Vec<String> = context
            .answer
            .attachments
            .iter()
            .map(|attachment| attachment.id.clone())
            .collect();
        if active_ids.is_empty() {
            return Err(LearningError::validation("作答没有活动图片"));
        }
        let selected = match request.attachment_ids {
            Some(ids) => {
                if ids.is_empty() {
                    return Err(LearningError::validation("至少选择一张图片"));
                }
                for id in &ids {
                    if !active_ids.contains(id) {
                        return Err(LearningError::validation("识别包含不属于当前作答的附件"));
                    }
                }
                ids
            }
            None => active_ids,
        };
        let method = request.method.unwrap_or_else(|| "auto".to_owned());
        if !matches!(method.as_str(), "auto" | "ocr" | "vision") {
            return Err(LearningError::validation("method 必须为 auto/ocr/vision"));
        }
        let ocr = self.image_ocr.as_ref();
        let ocr_available = match ocr {
            Some(ocr) => ocr.available().await,
            None => false,
        };
        let vision = self.vision_connection(AiPurpose::ImageRecognition).await;
        let vision_connection = match vision {
            Ok(connection) => connection,
            Err(message) => {
                if method == "vision" {
                    return Err(LearningError::conflict_with_data(
                        "视觉识别不可用",
                        json!({"reason": "vision_unavailable", "message": message}),
                    ));
                }
                None
            }
        };
        let vision_available = vision_connection.is_some();
        match method.as_str() {
            "ocr" if !ocr_available => {
                return Err(LearningError::conflict_with_data(
                    "本地 OCR 不可用",
                    json!({"reason": "ocr_unavailable"}),
                ));
            }
            "vision" if !vision_available => {
                return Err(LearningError::conflict_with_data(
                    "视觉识别不可用",
                    json!({"reason": "vision_unavailable"}),
                ));
            }
            "auto" if !ocr_available && !vision_available => {
                return Err(LearningError::conflict_with_data(
                    "本地 OCR 与视觉识别均不可用",
                    json!({"reason": "recognition_unavailable"}),
                ));
            }
            _ => {}
        }
        let model_id = vision_connection
            .as_ref()
            .and_then(|connection| connection.model_id.clone());
        let payload = json!({
            "answer_id": answer_id,
            "attachment_ids": selected,
            "method": method,
            "model_id": model_id,
            "purpose": "image_recognition",
        });
        let result = self
            .repo
            .trigger_recognition(RecognitionTriggerPlan {
                answer_id: answer_id.to_owned(),
                attachment_ids: selected,
                job_payload: payload,
                now,
            })
            .await?;
        Ok(result)
    }

    pub async fn confirm_recognition(
        &self,
        answer_id: &str,
        request: ConfirmRecognitionRequest,
    ) -> Result<RecognitionConfirmResult, LearningError> {
        let now = self.clock.now_ms();
        let context = self.attachment_context(answer_id).await?;
        ensure_attachment_mutable(&context, now)?;
        let text = request.text.trim();
        if text.is_empty() {
            return Err(LearningError::validation("确认文本不能为空"));
        }
        if text.chars().count() > 20_000 {
            return Err(LearningError::validation("确认文本过长"));
        }
        Ok(self
            .repo
            .confirm_recognition(ConfirmRecognitionPlan {
                answer_id: answer_id.to_owned(),
                text: text.to_owned(),
                now,
            })
            .await?)
    }

    pub async fn run_image_grading(
        &self,
        job: &Job,
        ctx: &JobContext,
    ) -> Result<JobOutcome, JobFailure> {
        let answer_id = job
            .payload
            .get("answer_id")
            .and_then(Value::as_str)
            .ok_or_else(|| JobFailure::permanent("invalid_job", "评分任务缺少作答 ID"))?;
        let max_score = job
            .payload
            .get("max_score")
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite() && *value > 0.0)
            .ok_or_else(|| JobFailure::permanent("invalid_job", "评分任务缺少有效满分"))?;
        let model_id = job
            .payload
            .get("model_id")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let context = self
            .repo
            .load_answer_grading_context(answer_id)
            .await
            .map_err(|error| JobFailure::retryable("storage", error.to_string()))?
            .ok_or_else(|| JobFailure::permanent("answer_not_found", "作答不存在"))?;
        if context.answer.attachments.is_empty() {
            return Err(JobFailure::permanent("image_missing", "答案没有可用图片"));
        }
        let (file_store, image_processor, _) = match self.media_ports() {
            Ok(ports) => ports,
            Err(_) => {
                return Err(JobFailure::permanent(
                    "media_not_configured",
                    "附件或图片处理服务未配置",
                ))
            }
        };
        let (Some(ai_service), Some(ai_client), Some(prompt_builder)) = (
            self.ai_service.as_ref(),
            self.ai_client.as_ref(),
            self.prompt_builder.as_ref(),
        ) else {
            return Err(JobFailure::permanent(
                "ai_not_configured",
                "AI 评分服务未配置",
            ));
        };
        let connection = ai_service
            .resolve_connection(AiPurpose::ImageGrading, model_id.as_deref())
            .await
            .map_err(|error| JobFailure::permanent("ai_model_unavailable", error.to_string()))?;
        let vision = connection
            .capabilities
            .get(&AiCapabilityKind::Vision)
            .and_then(|capability| capability.supported)
            == Some(true);
        if !vision {
            return Err(JobFailure::permanent(
                "vision_unavailable",
                "评分模型不支持视觉",
            ));
        }
        let mut images = Vec::new();
        for attachment in &context.answer.attachments {
            if ctx.is_cancelled() {
                return Ok(JobOutcome::cancelled());
            }
            let relative_path = attachment
                .processed_relative_path
                .as_deref()
                .unwrap_or(&attachment.original_relative_path);
            let bytes = file_store
                .read(relative_path)
                .await
                .map_err(|error| JobFailure::permanent("image_read_failed", error.message))?;
            let prepared = image_processor
                .prepare_ai_image(bytes)
                .await
                .map_err(|error| {
                    if error.retryable {
                        JobFailure::retryable("image_prepare_failed", error.message)
                    } else {
                        JobFailure::permanent("image_prepare_failed", error.message)
                    }
                })?;
            images.push(AiImagePart {
                media_type: prepared.media_type,
                data_base64: prepared.data_base64,
            });
        }
        let reference_answer = context.snapshot.reference_answer.clone();
        let answer_text = context.answer.answer_text.clone().unwrap_or_default();
        let prompt = ImageGradingPrompt {
            question: context.snapshot,
            answer_text,
            max_score,
            images,
        };
        let messages = prompt_builder.image_grading_messages(&prompt);
        let result = match ai_client
            .chat(
                &connection,
                AiChatRequest {
                    messages,
                    json_mode: true,
                    temperature: None,
                    max_tokens: None,
                },
            )
            .await
        {
            Ok(result) => result,
            Err(error) => {
                let _ = ai_service
                    .record_usage_for_entity(
                        &connection,
                        "image_grading",
                        "practice_answer",
                        answer_id,
                        &error.usage,
                    )
                    .await;
                return Err(JobFailure::retryable("ai_request_failed", error.message));
            }
        };
        ai_service
            .record_usage_for_entity(
                &connection,
                "image_grading",
                "practice_answer",
                answer_id,
                &result.usage,
            )
            .await
            .map_err(|error| JobFailure::retryable("usage_persist_failed", error.to_string()))?;
        if ctx.is_cancelled() {
            return Ok(JobOutcome::cancelled());
        }
        let value = prompt_builder
            .parse_json_object(&result.content)
            .map_err(|error| JobFailure::retryable("invalid_grading_response", error))?;
        let score = value
            .get("score")
            .and_then(Value::as_f64)
            .filter(|score| score.is_finite() && *score >= 0.0 && *score <= max_score)
            .ok_or_else(|| {
                JobFailure::retryable("invalid_grading_score", "AI 评分不在 0 到满分之间")
            })?;
        let reason = value
            .get("reason")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|reason| !reason.is_empty())
            .ok_or_else(|| JobFailure::retryable("invalid_grading_response", "AI 评分缺少理由"))?;
        let loss_reason = value
            .get("loss_reason")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let suggestions = value
            .get("suggestions")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let confidence = value
            .get("confidence")
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite() && (0.0..=1.0).contains(value));
        let scoring_points = value.get("scoring_points").cloned();
        let proposal = AiGradingProposal {
            fence: ctx.fence(),
            answer_id: answer_id.to_owned(),
            question_id: context.answer.question_id.clone(),
            raw_score: (score * 1_000_000.0).round() / 1_000_000.0,
            max_score,
            scoring_points,
            reason: Some(reason.to_owned()),
            loss_reason,
            reference_answer,
            suggestions,
            confidence,
            provider_id: connection.provider_id.clone(),
            model_id: connection.model_id.clone(),
            provider_name: Some(connection.provider_name.clone()),
            model_name: Some(connection.model_name.clone()),
        };
        if let Err(error) = self.repo.finalize_ai_grading(proposal).await {
            if ctx.is_cancelled() {
                return Ok(JobOutcome::cancelled());
            }
            let _ = ctx.log(JobLogLevel::Error, "评分结果写入失败", None).await;
            return Err(JobFailure::permanent(
                "grading_write_failed",
                error.to_string(),
            ));
        }
        Ok(JobOutcome::succeeded(Some(
            json!({"grading_status": "pending_confirmation"}),
        )))
    }

    pub async fn run_image_recognition(
        &self,
        job: &Job,
        ctx: &JobContext,
    ) -> Result<JobOutcome, JobFailure> {
        let answer_id = job
            .payload
            .get("answer_id")
            .and_then(Value::as_str)
            .ok_or_else(|| JobFailure::permanent("invalid_job", "识别任务缺少作答 ID"))?;
        let attachment_ids: Vec<String> = job
            .payload
            .get("attachment_ids")
            .and_then(Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        if attachment_ids.is_empty() {
            return Err(JobFailure::permanent("invalid_job", "识别任务缺少附件 ID"));
        }
        let method = job
            .payload
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("auto")
            .to_owned();
        let model_id = job
            .payload
            .get("model_id")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let (file_store, image_processor, image_ocr) = match self.media_ports() {
            Ok(ports) => ports,
            Err(_) => {
                return Err(JobFailure::permanent(
                    "media_not_configured",
                    "附件或图片处理服务未配置",
                ))
            }
        };
        let context = self
            .repo
            .load_answer_grading_context(answer_id)
            .await
            .map_err(|error| JobFailure::retryable("storage", error.to_string()))?
            .ok_or_else(|| JobFailure::permanent("answer_not_found", "作答不存在"))?;
        if context.answer.submission_status != "draft"
            || !context.answer.is_latest
            || context.answer.recognition_job_id.as_deref() != Some(job.id.as_str())
        {
            return Ok(JobOutcome::succeeded(Some(json!({"skipped": true}))));
        }
        if ctx.is_cancelled() {
            return Ok(JobOutcome::cancelled());
        }
        let ocr_available = match image_ocr.as_ref() {
            Some(ocr) => ocr.available().await,
            None => false,
        };
        let vision_connection = match self
            .vision_connection_for(AiPurpose::ImageRecognition, model_id.as_deref())
            .await
        {
            Ok(connection) => connection,
            Err(message) => {
                if method == "vision" {
                    return Err(JobFailure::permanent("vision_unavailable", message));
                }
                None
            }
        };
        if method == "ocr" && !ocr_available {
            return Err(JobFailure::permanent("ocr_unavailable", "本地 OCR 不可用"));
        }
        if method == "vision" && vision_connection.is_none() {
            return Err(JobFailure::permanent(
                "vision_unavailable",
                "视觉识别模型不可用",
            ));
        }
        if method == "auto" && !ocr_available && vision_connection.is_none() {
            return Err(JobFailure::permanent(
                "recognition_unavailable",
                "本地 OCR 与视觉识别均不可用",
            ));
        }
        let mut results = Vec::with_capacity(attachment_ids.len());
        for attachment_id in &attachment_ids {
            if ctx.is_cancelled() {
                return Ok(JobOutcome::cancelled());
            }
            let Some(attachment) = context
                .answer
                .attachments
                .iter()
                .find(|attachment| attachment.id == *attachment_id)
            else {
                results.push(AttachmentRecognitionOutcome {
                    attachment_id: attachment_id.clone(),
                    text: None,
                    confidence: None,
                    source: None,
                    status: "failed".to_owned(),
                });
                continue;
            };
            let relative_path = attachment
                .processed_relative_path
                .as_deref()
                .unwrap_or(&attachment.original_relative_path);
            let mut recognized: Option<(String, Option<f64>, String)> = None;
            if method != "vision" && ocr_available && recognized.is_none() {
                if let Some(ocr) = image_ocr.as_ref() {
                    if let Ok(path) = file_store.resolve_path(relative_path).await {
                        if let Ok(result) = ocr.recognize(&path, ctx.cancellation_flag()).await {
                            let text = result.text.trim();
                            if !text.is_empty() {
                                recognized =
                                    Some((text.to_owned(), result.confidence, "ocr".to_owned()));
                            }
                        }
                    }
                }
            }
            if method != "ocr" && recognized.is_none() {
                if let Some(connection) = vision_connection.as_ref() {
                    let (Some(ai_service), Some(ai_client), Some(prompt_builder)) = (
                        self.ai_service.as_ref(),
                        self.ai_client.as_ref(),
                        self.prompt_builder.as_ref(),
                    ) else {
                        return Err(JobFailure::permanent(
                            "ai_not_configured",
                            "AI 识别服务未配置",
                        ));
                    };
                    let bytes = file_store.read(relative_path).await.map_err(|error| {
                        JobFailure::permanent("image_read_failed", error.message)
                    })?;
                    let prepared =
                        image_processor
                            .prepare_ai_image(bytes)
                            .await
                            .map_err(|error| {
                                JobFailure::permanent("image_prepare_failed", error.message)
                            })?;
                    let messages =
                        prompt_builder.image_recognition_messages(&ImageRecognitionPrompt {
                            images: vec![AiImagePart {
                                media_type: prepared.media_type,
                                data_base64: prepared.data_base64,
                            }],
                        });
                    match ai_client
                        .chat(
                            connection,
                            AiChatRequest {
                                messages,
                                json_mode: true,
                                temperature: None,
                                max_tokens: None,
                            },
                        )
                        .await
                    {
                        Ok(result) => {
                            ai_service
                                .record_usage_for_entity(
                                    connection,
                                    "image_recognition",
                                    "practice_answer",
                                    answer_id,
                                    &result.usage,
                                )
                                .await
                                .map_err(|error| {
                                    JobFailure::retryable("usage_persist_failed", error.to_string())
                                })?;
                            let value = prompt_builder.parse_json_object(&result.content).map_err(
                                |error| {
                                    JobFailure::retryable("invalid_recognition_response", error)
                                },
                            )?;
                            let text = value
                                .get("text")
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|text| !text.is_empty());
                            if let Some(text) = text {
                                recognized = Some((text.to_owned(), None, "vision_ai".to_owned()));
                            }
                        }
                        Err(error) => {
                            let _ = ai_service
                                .record_usage_for_entity(
                                    connection,
                                    "image_recognition",
                                    "practice_answer",
                                    answer_id,
                                    &error.usage,
                                )
                                .await;
                            return Err(JobFailure::retryable(
                                "vision_request_failed",
                                error.message,
                            ));
                        }
                    }
                }
            }
            if ctx.is_cancelled() {
                return Ok(JobOutcome::cancelled());
            }
            results.push(match recognized {
                Some((text, confidence, source)) => AttachmentRecognitionOutcome {
                    attachment_id: attachment_id.clone(),
                    text: Some(text),
                    confidence,
                    source: Some(source),
                    status: "recognized".to_owned(),
                },
                None => AttachmentRecognitionOutcome {
                    attachment_id: attachment_id.clone(),
                    text: None,
                    confidence: None,
                    source: None,
                    status: "failed".to_owned(),
                },
            });
        }
        if ctx.is_cancelled() {
            return Ok(JobOutcome::cancelled());
        }
        if let Err(error) = self
            .repo
            .finalize_recognition(RecognitionProposal {
                fence: ctx.fence(),
                answer_id: answer_id.to_owned(),
                results,
            })
            .await
        {
            if ctx.is_cancelled() {
                return Ok(JobOutcome::cancelled());
            }
            return Err(JobFailure::retryable(
                "recognition_write_failed",
                error.to_string(),
            ));
        }
        Ok(JobOutcome::succeeded(Some(
            json!({"recognition_status": "settled"}),
        )))
    }

    pub async fn get_learning_settings(&self) -> Result<LearningSettings, LearningError> {
        Ok(self.repo.get_learning_settings().await?)
    }

    pub async fn update_learning_settings(
        &self,
        request: UpdateLearningSettingsRequest,
    ) -> Result<LearningSettings, LearningError> {
        if !request.stats_subjective_correct_ratio.is_finite()
            || request.stats_subjective_correct_ratio <= 0.0
            || request.stats_subjective_correct_ratio > 1.0
        {
            return Err(LearningError::validation(
                "主观题正确率阈值必须大于 0 且不超过 1",
            ));
        }
        if !super::time::is_valid_timezone(&request.stats_timezone) {
            return Err(LearningError::validation("时区不可用"));
        }
        let settings = LearningSettings {
            review_include_exams: request.review_include_exams,
            exam_auto_submit_on_timeout: request.exam_auto_submit_on_timeout,
            stats_timezone: request.stats_timezone.trim().to_owned(),
            stats_subjective_correct_ratio: request.stats_subjective_correct_ratio,
        };
        let now = self.clock.now_ms();
        self.repo.save_learning_settings(&settings, now).await?;
        self.repo.rebuild_stats(now).await?;
        Ok(settings)
    }

    pub async fn learning_settings_view(&self) -> Result<LearningSettingsView, LearningError> {
        let settings = self.get_learning_settings().await?;
        let stats_state = self.repo.stats_state().await?;
        Ok(LearningSettingsView {
            settings,
            sm2_policy: Sm2Policy {
                initial_interval_days: 1.0,
                ease_default: 2.5,
                min_ease: 1.3,
                mastered_interval_days: 21.0,
            },
            stats_state,
        })
    }

    pub async fn stats_rebuild(&self) -> Result<StatsRebuildResult, LearningError> {
        Ok(self.repo.rebuild_stats(self.clock.now_ms()).await?)
    }

    pub async fn stats_overview(&self, query: StatsQuery) -> Result<StatsOverview, LearningError> {
        validate_stats_query(&query)?;
        Ok(self
            .repo
            .stats_overview(&query, self.clock.now_ms())
            .await?)
    }

    pub async fn stats_trends(
        &self,
        query: StatsTrendsQuery,
    ) -> Result<StatsTrends, LearningError> {
        let granularity = query
            .granularity
            .clone()
            .unwrap_or_else(|| "day".to_owned());
        if !matches!(granularity.as_str(), "day" | "week") {
            return Err(LearningError::validation("granularity 必须为 day 或 week"));
        }
        let (from, to) = self
            .stats_date_range(query.from_date.as_deref(), query.to_date.as_deref())
            .await?;
        let query = StatsTrendsQuery {
            from_date: Some(from),
            to_date: Some(to),
            granularity: Some(granularity),
            ..query
        };
        Ok(self.repo.stats_trends(&query, self.clock.now_ms()).await?)
    }

    pub async fn stats_knowledge_points(
        &self,
        query: StatsQuery,
    ) -> Result<StatsKnowledgePoints, LearningError> {
        validate_stats_query(&query)?;
        let (from, to) = self
            .stats_date_range(query.from_date.as_deref(), query.to_date.as_deref())
            .await?;
        let query = StatsQuery {
            from_date: Some(from),
            to_date: Some(to),
            ..query
        };
        Ok(self
            .repo
            .stats_knowledge_points(&query, self.clock.now_ms())
            .await?)
    }

    pub async fn stats_mistakes(
        &self,
        query: StatsQuery,
    ) -> Result<StatsMistakeDistribution, LearningError> {
        validate_stats_query(&query)?;
        Ok(self
            .repo
            .stats_mistakes(&query, self.clock.now_ms())
            .await?)
    }

    async fn stats_date_range(
        &self,
        from: Option<&str>,
        to: Option<&str>,
    ) -> Result<(String, String), LearningError> {
        if let Some(from) = from {
            validate_stats_date(from)?;
        }
        if let Some(to) = to {
            validate_stats_date(to)?;
        }
        let settings = self.repo.get_learning_settings().await?;
        let today = super::time::local_date_string(self.clock.now_ms(), &settings.stats_timezone);
        let to = to.map(str::to_owned).unwrap_or(today);
        let from = from
            .map(str::to_owned)
            .unwrap_or_else(|| super::time::add_days(&to, -29).unwrap_or_else(|| to.clone()));
        if from > to {
            return Err(LearningError::validation("开始日期不能晚于结束日期"));
        }
        Ok((from, to))
    }

    pub async fn list_exams(&self, filter: ExamFilter) -> Result<Page<ExamSummary>, LearningError> {
        Ok(self.repo.list_exams(&filter).await?)
    }

    pub async fn get_exam(&self, exam_id: &str) -> Result<ExamDetail, LearningError> {
        self.repo
            .get_exam_detail(exam_id)
            .await?
            .ok_or_else(|| LearningError::not_found("试卷不存在"))
    }

    pub async fn create_exam(
        &self,
        request: CreateExamRequest,
        idempotency_key: Option<&str>,
    ) -> Result<CreateExamResult, LearningError> {
        let key = normalize_idempotency_key(idempotency_key)?;
        let hash = hash_request(&request)?;
        let scope = "exam.create".to_owned();
        if let Some(key) = key.as_deref() {
            if let Some(exam) = self.find_replay::<ExamDetail>(&scope, key, &hash).await? {
                return Ok(CreateExamResult {
                    exam,
                    created: false,
                });
            }
        }
        let publish = request.publish.unwrap_or(false);
        let plan = self
            .prepare_exam_plan(
                request,
                publish,
                self.clock.now_ms(),
                key.map(|key| IdempotencyRequest {
                    scope,
                    key,
                    request_hash: hash,
                }),
            )
            .await?;
        Ok(self.repo.create_exam(plan).await?)
    }

    pub async fn update_exam(
        &self,
        exam_id: &str,
        request: UpdateExamRequest,
    ) -> Result<ExamDetail, LearningError> {
        let existing = self.get_exam(exam_id).await?;
        let publish = request.publish.unwrap_or(existing.status == "published");
        let plan = self
            .prepare_exam_plan(request, publish, self.clock.now_ms(), None)
            .await?;
        Ok(self
            .repo
            .update_exam(UpdateExamPlan {
                exam_id: exam_id.to_owned(),
                plan,
            })
            .await?)
    }

    pub async fn archive_exam(&self, exam_id: &str) -> Result<ExamSummary, LearningError> {
        Ok(self.repo.archive_exam(exam_id).await?)
    }

    pub async fn restore_exam(&self, exam_id: &str) -> Result<ExamSummary, LearningError> {
        Ok(self.repo.restore_exam(exam_id).await?)
    }

    pub async fn publish_exam(&self, exam_id: &str) -> Result<ExamSummary, LearningError> {
        Ok(self.repo.publish_exam(exam_id).await?)
    }

    pub async fn start_exam_attempt(
        &self,
        exam_id: &str,
        request: StartExamRequest,
        idempotency_key: Option<&str>,
    ) -> Result<StartExamResult, LearningError> {
        let key = normalize_idempotency_key(idempotency_key)?;
        let hash = hash_request(&request)?;
        let scope = format!("exam.start:{exam_id}");
        if let Some(key) = key.as_deref() {
            if let Some(mut result) = self
                .find_replay::<StartExamResult>(&scope, key, &hash)
                .await?
            {
                result.created = false;
                return Ok(result);
            }
        }
        let seed = if request.shuffle_questions {
            request.random_seed.or_else(|| Some(generate_seed()))
        } else {
            None
        };
        let plan = StartExamPlan {
            exam_id: exam_id.to_owned(),
            shuffle_questions: request.shuffle_questions,
            random_seed: seed,
            now: self.clock.now_ms(),
            idempotency: key.map(|key| IdempotencyRequest {
                scope,
                key,
                request_hash: hash,
            }),
        };
        Ok(self.repo.start_exam_attempt(plan).await?)
    }

    pub async fn list_exam_attempts(
        &self,
        filter: ExamAttemptFilter,
    ) -> Result<Page<ExamAttemptSummary>, LearningError> {
        Ok(self.repo.list_exam_attempts(&filter).await?)
    }

    pub async fn get_exam_attempt(
        &self,
        attempt_id: &str,
    ) -> Result<ExamAttemptDetail, LearningError> {
        self.repo
            .get_exam_attempt_detail(attempt_id)
            .await?
            .ok_or_else(|| LearningError::not_found("考试尝试不存在"))
    }

    pub async fn submit_exam_attempt(
        &self,
        attempt_id: &str,
        idempotency_key: Option<&str>,
    ) -> Result<SubmitExamResult, LearningError> {
        let key = normalize_idempotency_key(idempotency_key)?;
        let hash = hash_request(&json!({"action": "submit"}))?;
        let scope = format!("exam.submit:{attempt_id}");
        if let Some(key) = key.as_deref() {
            if let Some(result) = self
                .find_replay::<SubmitExamResult>(&scope, key, &hash)
                .await?
            {
                return Ok(result);
            }
        }
        let attempt = self
            .repo
            .get_exam_attempt(attempt_id)
            .await?
            .ok_or_else(|| LearningError::not_found("考试尝试不存在"))?;
        if attempt.status != "in_progress" {
            return Err(LearningError::conflict("考试已提交"));
        }
        let context = self.load_context(&attempt.session_id).await?;
        if context.session.session_type != "exam" {
            return Err(LearningError::conflict("会话不是考试"));
        }
        let now = self.clock.now_ms();
        let late = now >= attempt.deadline_at;
        let (answers, missing) = build_exam_submission_plans(self, &context, now, late).await?;
        Ok(self
            .repo
            .submit_exam_attempt(ExamSubmitPlan {
                attempt_id: attempt_id.to_owned(),
                session_id: attempt.session_id,
                answers,
                missing,
                submit_reason: if late { "timeout" } else { "manual" }.to_owned(),
                now,
                idempotency: key.map(|key| IdempotencyRequest {
                    scope,
                    key,
                    request_hash: hash,
                }),
            })
            .await?)
    }

    pub async fn sweep_expired_exams(&self) -> Result<SweepExpiredExamsResult, LearningError> {
        let enabled = self
            .repo
            .get_setting_json("exam.auto_submit_on_timeout")
            .await?
            .and_then(|value| value.as_bool())
            .unwrap_or(true);
        if !enabled {
            return Ok(SweepExpiredExamsResult::default());
        }
        let now = self.clock.now_ms();
        let expired = self.repo.list_expired_exam_attempts(now).await?;
        let mut processed = 0;
        let mut attempt_ids = Vec::new();
        for attempt in expired {
            let Ok(Some(context)) = self.repo.load_practice_context(&attempt.session_id).await
            else {
                continue;
            };
            if context.session.session_type != "exam" {
                continue;
            }
            let Ok((answers, missing)) =
                build_exam_submission_plans(self, &context, now, true).await
            else {
                continue;
            };
            let plan = ExamSubmitPlan {
                attempt_id: attempt.id.clone(),
                session_id: attempt.session_id.clone(),
                answers,
                missing,
                submit_reason: "timeout".to_owned(),
                now,
                idempotency: None,
            };
            if self.repo.submit_exam_attempt(plan).await.is_ok() {
                processed += 1;
                attempt_ids.push(attempt.id);
            }
        }
        Ok(SweepExpiredExamsResult {
            processed,
            attempt_ids,
            elapsed_ms: self.clock.now_ms().saturating_sub(now),
        })
    }

    async fn prepare_exam_plan(
        &self,
        request: CreateExamRequest,
        publish: bool,
        now: i64,
        idempotency: Option<IdempotencyRequest>,
    ) -> Result<CreateExamPlan, LearningError> {
        let title = request.title.trim();
        if title.is_empty() || title.chars().count() > 200 {
            return Err(LearningError::validation("试卷标题必须为 1 到 200 个字符"));
        }
        let description = request
            .description
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| value.to_owned());
        if description
            .as_deref()
            .is_some_and(|value| value.chars().count() > 2_000)
        {
            return Err(LearningError::validation("试卷描述过长"));
        }
        if !(1..=1440).contains(&request.duration_minutes) {
            return Err(LearningError::validation(
                "考试时长必须在 1 到 1440 分钟之间",
            ));
        }
        let has_questions = !request.questions.is_empty();
        let has_groups = !request.groups.is_empty();
        if has_questions == has_groups {
            return Err(LearningError::validation(
                "试卷必须且只能提供手工题目或随机分组之一",
            ));
        }
        let (assembly_mode, questions, assembly_config) = if has_questions {
            let mut seen = HashSet::new();
            let mut questions = Vec::with_capacity(request.questions.len());
            for question in &request.questions {
                if !seen.insert(question.question_id.clone()) {
                    return Err(LearningError::validation("试卷题目重复"));
                }
                if !question.score.is_finite() || question.score <= 0.0 {
                    return Err(LearningError::validation("题目分值必须大于 0"));
                }
                questions.push(ExamQuestionPlan {
                    question_id: question.question_id.clone(),
                    score: question.score,
                });
            }
            (
                "manual".to_owned(),
                questions,
                json!({"mode": "manual", "questions": request.questions}),
            )
        } else {
            let candidates = self.repo.list_question_candidates().await?;
            let mut category_ids = Vec::new();
            for group in &request.groups {
                for id in &group.category_ids {
                    if !category_ids.contains(id) {
                        category_ids.push(id.clone());
                    }
                }
            }
            let expanded_categories = self.repo.expand_category_subtree(&category_ids).await?;
            let seed = request.random_seed.unwrap_or_else(generate_seed);
            let mut rng = SeededRng::new(seed);
            let mut selected = HashSet::new();
            let mut questions = Vec::new();
            for (index, group) in request.groups.iter().enumerate() {
                validate_exam_group(group)?;
                let types = parse_exam_types(&group.types)?;
                let difficulties = parse_exam_difficulties(&group.difficulties)?;
                let bank_filter: HashSet<&str> =
                    group.bank_ids.iter().map(String::as_str).collect();
                let point_filter: HashSet<&str> = group
                    .knowledge_point_ids
                    .iter()
                    .map(String::as_str)
                    .collect();
                let mut filtered = candidates
                    .iter()
                    .filter(|candidate| {
                        !selected.contains(&candidate.id)
                            && (bank_filter.is_empty()
                                || bank_filter.contains(candidate.bank_id.as_str()))
                            && (group.category_ids.is_empty()
                                || candidate.category_id.as_ref().is_some_and(|category| {
                                    expanded_categories.iter().any(|id| id == category)
                                }))
                            && (point_filter.is_empty()
                                || candidate
                                    .knowledge_point_ids
                                    .iter()
                                    .any(|point| point_filter.contains(point.as_str())))
                            && (types.is_empty() || types.contains(&candidate.question_type))
                            && (difficulties.is_empty()
                                || difficulties.contains(&candidate.difficulty))
                    })
                    .collect::<Vec<_>>();
                filtered.sort_by(|left, right| {
                    (left.created_at, &left.id).cmp(&(right.created_at, &right.id))
                });
                if filtered.len() < group.count as usize {
                    return Err(LearningError::conflict_with_data(
                        "随机分组候选题目不足",
                        json!({
                            "group_index": index,
                            "available": filtered.len(),
                            "requested": group.count,
                            "seed": seed,
                        }),
                    ));
                }
                for position in (1..filtered.len()).rev() {
                    let swap = (rng.next_u64() % (position as u64 + 1)) as usize;
                    filtered.swap(position, swap);
                }
                for candidate in filtered.into_iter().take(group.count as usize) {
                    selected.insert(candidate.id.clone());
                    questions.push(ExamQuestionPlan {
                        question_id: candidate.id.clone(),
                        score: group.score_each,
                    });
                }
            }
            (
                "random".to_owned(),
                questions,
                json!({"mode": "random", "seed": seed, "groups": request.groups}),
            )
        };
        let total: f64 = questions.iter().map(|question| question.score).sum();
        let total = (total * 1_000_000.0).round() / 1_000_000.0;
        if let Some(requested) = request.total_score {
            if !requested.is_finite() || requested <= 0.0 {
                return Err(LearningError::validation("试卷总分必须大于 0"));
            }
            if (requested - total).abs() > 1e-6 {
                return Err(LearningError::validation_with_data(
                    "试卷总分与题目分值合计不一致",
                    json!({"expected": total, "provided": requested}),
                ));
            }
        }
        Ok(CreateExamPlan {
            title: title.to_owned(),
            description,
            duration_minutes: request.duration_minutes,
            total_score: total,
            publish,
            assembly_mode,
            assembly_config,
            bank_ids: request.bank_ids,
            questions,
            now,
            idempotency,
        })
    }

    pub async fn list_mistakes(
        &self,
        filter: MistakeFilter,
    ) -> Result<Page<MistakeItem>, LearningError> {
        Ok(self.repo.list_mistakes(&filter).await?)
    }

    pub async fn update_mistake(
        &self,
        mistake_id: &str,
        request: UpdateMistakeRequest,
    ) -> Result<MistakeItem, LearningError> {
        Ok(self
            .repo
            .update_mistake(
                mistake_id,
                request.mastered,
                request.note,
                self.clock.now_ms(),
            )
            .await?)
    }

    pub async fn list_favorites(
        &self,
        filter: FavoriteFilter,
    ) -> Result<Page<FavoriteItem>, LearningError> {
        Ok(self.repo.list_favorites(&filter).await?)
    }

    pub async fn create_favorite(
        &self,
        request: CreateFavoriteRequest,
    ) -> Result<FavoriteItem, LearningError> {
        Ok(self
            .repo
            .create_favorite(&request.question_id, request.note, self.clock.now_ms())
            .await?)
    }

    pub async fn update_favorite(
        &self,
        favorite_id: &str,
        request: UpdateFavoriteRequest,
    ) -> Result<FavoriteItem, LearningError> {
        Ok(self
            .repo
            .update_favorite(favorite_id, request.note, self.clock.now_ms())
            .await?)
    }

    pub async fn delete_favorite(&self, favorite_id: &str) -> Result<(), LearningError> {
        let deleted = self.repo.delete_favorite(favorite_id).await?;
        if !deleted {
            return Err(LearningError::not_found("收藏不存在"));
        }
        Ok(())
    }

    pub async fn list_reviews(
        &self,
        filter: ReviewFilter,
    ) -> Result<Page<ReviewItem>, LearningError> {
        Ok(self.repo.list_reviews(&filter).await?)
    }

    pub async fn review_summary(&self) -> Result<ReviewSummary, LearningError> {
        Ok(self.repo.review_summary(self.clock.now_ms()).await?)
    }

    pub async fn get_review(&self, schedule_id: &str) -> Result<ReviewDetail, LearningError> {
        let review = self
            .repo
            .get_review(schedule_id)
            .await?
            .ok_or_else(|| LearningError::not_found("复习记录不存在"))?;
        let events = self
            .repo
            .list_review_events(&ReviewEventQuery {
                schedules: vec![schedule_id.to_owned()],
                question_id: None,
                from_ms: None,
                to_ms: None,
                page: 1,
                page_size: 100,
            })
            .await?
            .items;
        Ok(ReviewDetail { review, events })
    }

    pub async fn list_review_events(
        &self,
        filter: ReviewEventFilter,
    ) -> Result<Page<ReviewEventView>, LearningError> {
        let timezone = self.timezone().await?;
        let from_ms = match filter.from_date.as_deref() {
            Some(date) => Some(
                super::time::parse_local_date_start_ms_tz(date, &timezone)
                    .ok_or_else(|| LearningError::validation("from_date 必须为 YYYY-MM-DD"))?,
            ),
            None => None,
        };
        let to_ms = match filter.to_date.as_deref() {
            Some(date) => Some(
                super::time::parse_local_date_end_ms_tz(date, &timezone)
                    .ok_or_else(|| LearningError::validation("to_date 必须为 YYYY-MM-DD"))?,
            ),
            None => None,
        };
        Ok(self
            .repo
            .list_review_events(&ReviewEventQuery {
                schedules: filter.schedules,
                question_id: filter.question_id,
                from_ms,
                to_ms,
                page: filter.page.max(1),
                page_size: filter.page_size.clamp(1, 100),
            })
            .await?)
    }

    pub async fn pause_review(&self, schedule_id: &str) -> Result<ReviewItem, LearningError> {
        self.apply_review_action(schedule_id, ReviewAction::Pause)
            .await
    }

    pub async fn resume_review(&self, schedule_id: &str) -> Result<ReviewItem, LearningError> {
        self.apply_review_action(schedule_id, ReviewAction::Resume)
            .await
    }

    pub async fn master_review(&self, schedule_id: &str) -> Result<ReviewItem, LearningError> {
        self.apply_review_action(schedule_id, ReviewAction::Master)
            .await
    }

    pub async fn reopen_review(&self, schedule_id: &str) -> Result<ReviewItem, LearningError> {
        self.apply_review_action(schedule_id, ReviewAction::Reopen)
            .await
    }

    async fn apply_review_action(
        &self,
        schedule_id: &str,
        action: ReviewAction,
    ) -> Result<ReviewItem, LearningError> {
        Ok(self
            .repo
            .apply_review_action(ReviewActionPlan {
                schedule_id: schedule_id.to_owned(),
                action,
                now: self.clock.now_ms(),
            })
            .await?)
    }

    async fn timezone(&self) -> Result<String, LearningError> {
        let value = self
            .repo
            .get_setting_json("stats.timezone")
            .await?
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_else(|| super::time::DEFAULT_TIMEZONE.to_owned());
        Ok(value)
    }

    pub async fn create_review_session(
        &self,
        request: CreateReviewSessionRequest,
        idempotency_key: Option<&str>,
    ) -> Result<ReviewSessionResult, LearningError> {
        let key = normalize_idempotency_key(idempotency_key)?;
        let hash = hash_request(&request)?;
        if let Some(key) = key.as_deref() {
            if let Some(session) = self
                .find_replay::<PracticeSessionDetail>("review.session.create", key, &hash)
                .await?
            {
                return Ok(ReviewSessionResult {
                    session,
                    created: false,
                });
            }
        }
        if !matches!(request.mode.as_str(), "due" | "manual") {
            return Err(LearningError::validation("mode 必须为 due 或 manual"));
        }
        if !(1..=100).contains(&request.limit) {
            return Err(LearningError::validation("limit 必须在 1 到 100 之间"));
        }
        if request.mode == "manual"
            && request.question_ids.is_empty()
            && request.knowledge_point_ids.is_empty()
        {
            return Err(LearningError::validation(
                "手动复习必须提供 question_ids 或 knowledge_point_ids",
            ));
        }
        let now = self.clock.now_ms();
        let timezone = self.timezone().await?;
        let (due_before, due_after) = if request.mode == "due" {
            let due_after = if request.include_overdue {
                None
            } else {
                Some(super::time::local_day_start_ms_tz(now, &timezone))
            };
            (Some(now), due_after)
        } else {
            (None, None)
        };
        let question_ids = self
            .repo
            .select_review_question_ids(
                &request.question_ids,
                &request.knowledge_point_ids,
                due_before,
                due_after,
                true,
                request.limit,
            )
            .await?;
        if question_ids.is_empty() {
            return Err(LearningError::conflict("没有可复习的题目"));
        }
        let title = if request.mode == "due" {
            "间隔复习"
        } else {
            "手动复习"
        };
        let config = json!({
            "mode": request.mode,
            "question_ids": request.question_ids,
            "knowledge_point_ids": request.knowledge_point_ids,
            "limit": request.limit,
            "include_overdue": request.include_overdue,
        });
        let plan = CreatePracticePlan {
            session_type: "review".to_owned(),
            title: Some(title.to_owned()),
            mode: request.mode.clone(),
            bank_id: None,
            config,
            question_ids,
            now,
            idempotency: key.map(|key| IdempotencyRequest {
                scope: "review.session.create".to_owned(),
                key,
                request_hash: hash,
            }),
        };
        let outcome = self.repo.create_practice_session(plan).await?;
        Ok(ReviewSessionResult {
            session: outcome.session,
            created: outcome.created,
        })
    }

    pub async fn list_gradings(
        &self,
        filter: GradingFilter,
    ) -> Result<Page<GradingListItem>, LearningError> {
        Ok(self.repo.list_gradings(&filter).await?)
    }

    pub async fn get_grading(&self, grading_id: &str) -> Result<GradingDetail, LearningError> {
        self.repo
            .get_grading_detail(grading_id)
            .await?
            .ok_or_else(|| LearningError::not_found("评分记录不存在"))
    }

    pub async fn confirm_grading(
        &self,
        grading_id: &str,
        idempotency_key: Option<&str>,
    ) -> Result<GradingActionResult, LearningError> {
        let key = normalize_idempotency_key(idempotency_key)?;
        let hash = hash_request(&json!({"action": "confirm"}))?;
        let scope = format!("grading.confirm:{grading_id}");
        let plan = GradingActionPlan {
            grading_id: grading_id.to_owned(),
            action: GradingAction::Confirm,
            now: self.clock.now_ms(),
            idempotency: key.map(|key| IdempotencyRequest {
                scope,
                key,
                request_hash: hash,
            }),
        };
        Ok(self.repo.apply_grading_action(plan).await?)
    }

    pub async fn adjust_grading(
        &self,
        grading_id: &str,
        request: AdjustGradingRequest,
        idempotency_key: Option<&str>,
    ) -> Result<GradingActionResult, LearningError> {
        let key = normalize_idempotency_key(idempotency_key)?;
        let hash = hash_request(&request)?;
        let scope = format!("grading.adjust:{grading_id}");
        let reason = normalize_grading_reason(&request.reason, "改分原因")?;
        if !request.score.is_finite() || request.score < 0.0 {
            return Err(LearningError::validation("改分必须在 0 到满分之间"));
        }
        let detail = self.get_grading(grading_id).await?;
        if request.score > detail.max_score {
            return Err(LearningError::validation_with_data(
                "改分必须在 0 到满分之间",
                json!({"max_score": detail.max_score, "score": request.score}),
            ));
        }
        let plan = GradingActionPlan {
            grading_id: grading_id.to_owned(),
            action: GradingAction::Adjust {
                score: request.score,
                reason,
            },
            now: self.clock.now_ms(),
            idempotency: key.map(|key| IdempotencyRequest {
                scope,
                key,
                request_hash: hash,
            }),
        };
        Ok(self.repo.apply_grading_action(plan).await?)
    }

    pub async fn reject_grading(
        &self,
        grading_id: &str,
        request: RejectGradingRequest,
        idempotency_key: Option<&str>,
    ) -> Result<GradingActionResult, LearningError> {
        let key = normalize_idempotency_key(idempotency_key)?;
        let hash = hash_request(&request)?;
        let scope = format!("grading.reject:{grading_id}");
        let reason = normalize_grading_reason(&request.reason, "驳回原因")?;
        let plan = GradingActionPlan {
            grading_id: grading_id.to_owned(),
            action: GradingAction::Reject { reason },
            now: self.clock.now_ms(),
            idempotency: key.map(|key| IdempotencyRequest {
                scope,
                key,
                request_hash: hash,
            }),
        };
        Ok(self.repo.apply_grading_action(plan).await?)
    }

    pub async fn regrade_grading(
        &self,
        grading_id: &str,
        idempotency_key: Option<&str>,
    ) -> Result<RegradeGradingResult, LearningError> {
        let key = normalize_idempotency_key(idempotency_key)?;
        let hash = hash_request(&json!({"action": "regrade"}))?;
        let scope = format!("grading.regrade:{grading_id}");
        if let Some(key) = key.as_deref() {
            if let Some(result) = self
                .find_replay::<RegradeGradingResult>(&scope, key, &hash)
                .await?
            {
                return Ok(result);
            }
        }
        let detail = self.get_grading(grading_id).await?;
        if !detail.is_current {
            return Err(LearningError::conflict("评分记录不是当前记录"));
        }
        if detail.method != "ai" {
            return Err(LearningError::conflict("规则评分不能重判"));
        }
        if !matches!(
            detail.status.as_str(),
            "pending_confirmation" | "rejected" | "failed"
        ) {
            return Err(LearningError::conflict("当前评分状态不能重判"));
        }
        let has_text = detail
            .answer
            .answer_text
            .as_deref()
            .is_some_and(|text| !text.trim().is_empty());
        let has_images = !detail.attachments.is_empty();
        let vision = if has_images {
            self.vision_connection_for(AiPurpose::ImageGrading, None)
                .await
                .ok()
                .flatten()
        } else {
            None
        };
        let (job_kind, connection) = if let Some(connection) = vision {
            ("image_grading", connection)
        } else if has_text {
            let ai_service = self
                .ai_service
                .as_ref()
                .ok_or_else(|| LearningError::conflict("AI 评分服务不可用"))?;
            let connection = ai_service
                .resolve_connection(AiPurpose::TextGrading, None)
                .await
                .map_err(|error| LearningError::conflict(format!("AI 评分不可用: {error}")))?;
            ("text_grading", connection)
        } else if has_images {
            return Err(LearningError::conflict(
                "图片评分模型不可用，无法重判图片作答",
            ));
        } else {
            return Err(LearningError::conflict("主观题缺少可评分文本"));
        };
        let payload = json!({
            "answer_id": detail.answer_id,
            "question_id": detail.question_id,
            "question_version_id": detail.question_version_id,
            "session_id": detail.session_id,
            "attempt_no": detail.attempt_no,
            "max_score": detail.max_score,
            "model_id": connection.model_id,
            "purpose": job_kind,
        });
        let plan = RegradeGradingPlan {
            grading_id: grading_id.to_owned(),
            job_kind: job_kind.to_owned(),
            job_payload: payload,
            now: self.clock.now_ms(),
            idempotency: key.map(|key| IdempotencyRequest {
                scope,
                key,
                request_hash: hash,
            }),
        };
        Ok(self.repo.regrade_grading(plan).await?)
    }

    pub async fn batch_confirm_gradings(
        &self,
        request: BatchConfirmRequest,
    ) -> Result<BatchConfirmResult, LearningError> {
        let mut seen = HashSet::new();
        let mut succeeded = Vec::new();
        let mut failed = Vec::new();
        for grading_id in request.grading_ids {
            if !seen.insert(grading_id.clone()) {
                continue;
            }
            match self.confirm_grading(&grading_id, None).await {
                Ok(_) => succeeded.push(grading_id),
                Err(error) => failed.push(BatchConfirmFailure {
                    grading_id,
                    message: error.to_string(),
                }),
            }
        }
        Ok(BatchConfirmResult { succeeded, failed })
    }
}

async fn build_submission_plans(
    service: &LearningService,
    context: &PracticeContext,
    requested_question_ids: Option<&[String]>,
    _now: i64,
) -> Result<Vec<AnswerSubmissionPlan>, LearningError> {
    let refs = &context.session.question_refs;
    let selected = if requested_question_ids.is_none_or(|ids| ids.is_empty()) {
        None
    } else {
        let requested: HashSet<&str> = requested_question_ids
            .unwrap_or(&[])
            .iter()
            .map(String::as_str)
            .collect();
        if let Some(unknown) = requested.iter().find(|id| {
            !refs
                .iter()
                .any(|reference| reference.question_id.as_str() == **id)
        }) {
            return Err(LearningError::validation(format!(
                "题目不在本会话中: {}",
                *unknown
            )));
        }
        Some(requested)
    };
    let mut invalid_questions = Vec::new();
    let mut plans = Vec::new();
    for reference in refs {
        if let Some(selected) = selected.as_ref() {
            if !selected.contains(reference.question_id.as_str()) {
                continue;
            }
        }
        let Some(answer) = latest_answer(context, &reference.question_id) else {
            continue;
        };
        if answer.submission_status != "draft" {
            continue;
        }
        let active = context
            .active_attachment_counts
            .get(&answer.id)
            .copied()
            .unwrap_or(0);
        if is_empty_answer(
            answer.answer_json.as_ref(),
            answer.answer_text.as_deref(),
            active,
        ) {
            continue;
        }
        let snapshot = context
            .snapshots
            .get(&reference.question_version_id)
            .ok_or_else(|| LearningError::internal("题目版本快照缺失"))?;
        let mode = AnswerMode::parse(&answer.answer_mode)
            .ok_or_else(|| LearningError::validation("answer_mode 不合法"))?;
        if let Err(_error) = validate_submission(
            snapshot,
            mode,
            answer.answer_text.as_deref(),
            answer.answer_json.as_ref(),
            active,
        ) {
            invalid_questions.push(reference.question_id.clone());
            continue;
        }
        let outcome = if snapshot.question_type.is_subjective() {
            service.plan_ai_grading(context, reference, answer).await
        } else {
            match rule_grade(snapshot, answer.answer_json.as_ref(), reference.score) {
                Ok(score) => GradingOutcome::Rule { score },
                Err(error) => GradingOutcome::Failed {
                    method: "rule".to_owned(),
                    code: Some(error.code.to_owned()),
                    message: error.message,
                },
            }
        };
        plans.push(AnswerSubmissionPlan {
            answer_id: answer.id.clone(),
            question_id: reference.question_id.clone(),
            question_version_id: reference.question_version_id.clone(),
            max_score: reference.score,
            outcome,
        });
    }
    if !invalid_questions.is_empty() {
        return Err(LearningError::validation_with_data(
            "存在缺少必要答案的草稿，无法提交",
            json!({"question_ids": invalid_questions}),
        ));
    }
    Ok(plans)
}

fn normalize_idempotency_key(raw: Option<&str>) -> Result<Option<String>, LearningError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let key = raw.trim();
    if key.is_empty() || key.chars().count() > 128 || key.chars().any(char::is_control) {
        return Err(LearningError::validation(
            "幂等键必须为 1 到 128 个非控制字符",
        ));
    }
    Ok(Some(key.to_owned()))
}

fn hash_request<T: Serialize>(request: &T) -> Result<String, LearningError> {
    let bytes = serde_json::to_vec(request)
        .map_err(|error| LearningError::internal(format!("请求无法序列化: {error}")))?;
    Ok(hex::encode(Sha256::digest(&bytes)))
}

fn decode_attachment_base64(raw: &str) -> Result<Vec<u8>, LearningError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(LearningError::validation("图片内容为空"));
    }
    base64::engine::general_purpose::STANDARD
        .decode(trimmed)
        .map_err(|_| LearningError::validation("图片 Base64 无效"))
}

fn sanitize_upload_filename(raw: &str) -> String {
    let basename = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let cleaned = basename
        .chars()
        .filter(|character| !character.is_control() && *character != '\0')
        .collect::<String>();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "image".to_owned()
    } else {
        trimmed.chars().take(255).collect()
    }
}

fn media_validation_error(error: super::images::MediaError) -> LearningError {
    let reason = if error.message.contains("过大") {
        "image_too_large"
    } else {
        "image_invalid"
    };
    LearningError::validation_with_data(error.message, json!({"reason": reason}))
}

fn media_storage_error(error: super::images::MediaError) -> LearningError {
    if error.retryable {
        LearningError::Unavailable(error.message)
    } else {
        LearningError::internal(error.message)
    }
}

fn ensure_attachment_mutable(
    context: &AttachmentActionContext,
    now: i64,
) -> Result<(), LearningError> {
    if context.answer.submission_status != "draft" || !context.answer.is_latest {
        return Err(LearningError::conflict("仅最新草稿可以修改附件"));
    }
    if context.session_type == "exam" {
        if context.exam_status.as_deref() != Some("in_progress") {
            return Err(LearningError::conflict("考试当前不可作答"));
        }
        if context
            .exam_deadline_at
            .is_some_and(|deadline| now >= deadline)
        {
            return Err(LearningError::conflict("考试已截止"));
        }
        return Ok(());
    }
    if !matches!(context.session_status.as_str(), "in_progress" | "paused") {
        return Err(LearningError::conflict("会话已结束"));
    }
    Ok(())
}

fn attachment_view_from_record(record: &AttachmentRecord) -> AttachmentView {
    AttachmentView {
        id: record.id.clone(),
        answer_id: record.answer_id.clone(),
        sort_order: record.sort_order,
        original_filename: record.original_filename.clone(),
        mime_type: record.mime_type.clone(),
        size_bytes: record.size_bytes,
        width: record.width,
        height: record.height,
        rotation_degrees: record.rotation_degrees,
        crop: record.crop.clone(),
        compress: record.compress.clone(),
        recognition_status: record.recognition_status.clone(),
        ocr_text: record.ocr_text.clone(),
        ocr_confidence: record.ocr_confidence,
        recognition_source: record.recognition_source.clone(),
        recognition_job_id: record.recognition_job_id.clone(),
        has_processed: record.processed_relative_path.is_some(),
        created_at: record.created_at,
        updated_at: record.updated_at,
    }
}

fn answer_attachments_result(answer: PracticeAnswerRecord) -> AnswerAttachmentsResult {
    AnswerAttachmentsResult {
        answer_id: answer.id,
        attachments: answer
            .attachments
            .iter()
            .map(attachment_view_from_record)
            .collect(),
    }
}

fn validate_stats_date(date: &str) -> Result<(), LearningError> {
    if super::time::parse_local_date_start_ms_tz(date, "UTC").is_none() {
        return Err(LearningError::validation("日期必须为 YYYY-MM-DD"));
    }
    Ok(())
}

fn validate_stats_query(query: &StatsQuery) -> Result<(), LearningError> {
    if let Some(from) = query.from_date.as_deref() {
        validate_stats_date(from)?;
    }
    if let Some(to) = query.to_date.as_deref() {
        validate_stats_date(to)?;
    }
    if let (Some(from), Some(to)) = (query.from_date.as_deref(), query.to_date.as_deref()) {
        if from > to {
            return Err(LearningError::validation("开始日期不能晚于结束日期"));
        }
    }
    Ok(())
}

fn validate_exam_group(group: &ExamGroupInput) -> Result<(), LearningError> {
    if !(1..=500).contains(&group.count) {
        return Err(LearningError::validation(
            "分组题目数量必须在 1 到 500 之间",
        ));
    }
    if !group.score_each.is_finite() || group.score_each <= 0.0 {
        return Err(LearningError::validation("分组每题分值必须大于 0"));
    }
    Ok(())
}

fn parse_exam_types(raw: &[String]) -> Result<Vec<QuestionType>, LearningError> {
    let mut parsed = Vec::new();
    for value in raw {
        let question_type =
            QuestionType::parse(value).ok_or_else(|| LearningError::validation("未知题型"))?;
        if !parsed.contains(&question_type) {
            parsed.push(question_type);
        }
    }
    Ok(parsed)
}

fn parse_exam_difficulties(raw: &[String]) -> Result<Vec<Difficulty>, LearningError> {
    let mut parsed = Vec::new();
    for value in raw {
        let difficulty =
            Difficulty::parse(value).ok_or_else(|| LearningError::validation("未知难度"))?;
        if !parsed.contains(&difficulty) {
            parsed.push(difficulty);
        }
    }
    Ok(parsed)
}

async fn build_exam_submission_plans(
    service: &LearningService,
    context: &PracticeContext,
    _now: i64,
    timeout: bool,
) -> Result<(Vec<AnswerSubmissionPlan>, Vec<ExamMissingAnswer>), LearningError> {
    let mut answers = Vec::new();
    let mut missing = Vec::new();
    let mut invalid_questions = Vec::new();
    for (index, reference) in context.session.question_refs.iter().enumerate() {
        let Some(answer) = latest_answer(context, &reference.question_id) else {
            missing.push(ExamMissingAnswer {
                question_id: reference.question_id.clone(),
                question_version_id: reference.question_version_id.clone(),
                question_index: index as i64,
                max_score: reference.score,
            });
            continue;
        };
        if answer.submission_status != "draft" {
            continue;
        }
        let snapshot = context
            .snapshots
            .get(&reference.question_version_id)
            .ok_or_else(|| LearningError::internal("题目版本快照缺失"))?;
        let active = context
            .active_attachment_counts
            .get(&answer.id)
            .copied()
            .unwrap_or(0);
        if is_empty_answer(
            answer.answer_json.as_ref(),
            answer.answer_text.as_deref(),
            active,
        ) {
            answers.push(AnswerSubmissionPlan {
                answer_id: answer.id.clone(),
                question_id: reference.question_id.clone(),
                question_version_id: reference.question_version_id.clone(),
                max_score: reference.score,
                outcome: GradingOutcome::Rule { score: 0.0 },
            });
            continue;
        }
        let mode = AnswerMode::parse(&answer.answer_mode)
            .ok_or_else(|| LearningError::validation("answer_mode 不合法"))?;
        let structurally_valid = validate_submission(
            snapshot,
            mode,
            answer.answer_text.as_deref(),
            answer.answer_json.as_ref(),
            active,
        )
        .is_ok();
        let outcome = if snapshot.question_type.is_subjective() {
            if structurally_valid {
                service.plan_ai_grading(context, reference, answer).await
            } else if timeout {
                GradingOutcome::Rule { score: 0.0 }
            } else {
                invalid_questions.push(reference.question_id.clone());
                continue;
            }
        } else if !structurally_valid {
            if timeout {
                GradingOutcome::Rule { score: 0.0 }
            } else {
                invalid_questions.push(reference.question_id.clone());
                continue;
            }
        } else {
            match rule_grade(snapshot, answer.answer_json.as_ref(), reference.score) {
                Ok(score) => GradingOutcome::Rule { score },
                Err(error) => GradingOutcome::Failed {
                    method: "rule".to_owned(),
                    code: Some(error.code.to_owned()),
                    message: error.message,
                },
            }
        };
        answers.push(AnswerSubmissionPlan {
            answer_id: answer.id.clone(),
            question_id: reference.question_id.clone(),
            question_version_id: reference.question_version_id.clone(),
            max_score: reference.score,
            outcome,
        });
    }
    if !invalid_questions.is_empty() {
        return Err(LearningError::validation_with_data(
            "考试作答校验未通过",
            json!({"question_ids": invalid_questions}),
        ));
    }
    Ok((answers, missing))
}

fn normalize_grading_reason(raw: &str, label: &str) -> Result<String, LearningError> {
    let reason = raw.trim();
    if reason.is_empty() {
        return Err(LearningError::validation(format!("{label}不能为空")));
    }
    if reason.chars().count() > 1_000 {
        return Err(LearningError::validation(format!("{label}过长")));
    }
    Ok(reason.to_owned())
}

fn generate_seed() -> u64 {
    let raw = Uuid::new_v4().as_u128();
    (raw & ((1_u128 << 53) - 1)) as u64
}
