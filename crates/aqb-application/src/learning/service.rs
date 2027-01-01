use std::collections::HashSet;
use std::sync::Arc;

use aqb_domain::content::{normalize_optional_text, Difficulty, QuestionType};
use aqb_domain::{
    is_empty_answer, rule_grade, select_questions, validate_draft, validate_submission, AiPurpose,
    AnswerMode, Job, JobLogLevel, PracticeMode, QuestionCandidate, QuestionRef, SelectionError,
    SelectionOutcome, SelectionRequest,
};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::ai::{AiChatRequest, AiClient, AiPromptBuilder, AiService, TextGradingPrompt};
use crate::content::Page;
use crate::jobs::{JobContext, JobFailure, JobOutcome};

use super::clock::Clock;
use super::dto::{
    AdjustGradingRequest, BatchConfirmFailure, BatchConfirmRequest, BatchConfirmResult,
    CreatePracticeRequest, CreatePracticeResult, FinishPracticeRequest, GradingActionResult,
    GradingDetail, GradingFilter, GradingListItem, PracticePreview, PracticePreviewQuestion,
    PracticeSelectionRequest, PracticeSessionDetail, PracticeSessionFilter, PracticeSessionSummary,
    RegradeGradingResult, RejectGradingRequest, SaveAnswerRequest, SubmitPracticeRequest,
    SubmitPracticeResult,
};
use super::error::LearningError;
use super::repository::{
    AiGradingProposal, AnswerSubmissionPlan, CreatePracticePlan, FinishPracticePlan, GradingAction,
    GradingActionPlan, GradingOutcome, IdempotencyRequest, LearningRepository,
    PracticeAnswerRecord, PracticeContext, RegradeGradingPlan, SaveAnswerPlan, SubmitPracticePlan,
};

#[derive(Clone)]
pub struct LearningService {
    repo: Arc<dyn LearningRepository>,
    clock: Arc<dyn Clock>,
    ai_service: Option<Arc<AiService>>,
    ai_client: Option<Arc<dyn AiClient>>,
    prompt_builder: Option<Arc<dyn AiPromptBuilder>>,
}

struct LoadedSelection {
    mode: PracticeMode,
    random_seed: Option<u64>,
    outcome: SelectionOutcome,
}

impl LearningService {
    pub fn new(repo: Arc<dyn LearningRepository>, clock: Arc<dyn Clock>) -> Self {
        Self {
            repo,
            clock,
            ai_service: None,
            ai_client: None,
            prompt_builder: None,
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
        }
    }

    async fn plan_ai_grading(
        &self,
        context: &PracticeContext,
        reference: &QuestionRef,
        answer: &PracticeAnswerRecord,
        active_attachments: usize,
    ) -> GradingOutcome {
        let has_text = answer
            .answer_text
            .as_deref()
            .is_some_and(|text| !text.trim().is_empty());
        if !has_text {
            return GradingOutcome::Failed {
                method: "ai".to_owned(),
                code: Some(if active_attachments > 0 {
                    "image_grading_unavailable".to_owned()
                } else {
                    "ai_text_missing".to_owned()
                }),
                message: if active_attachments > 0 {
                    "图片评分尚未接入，请人工评分".to_owned()
                } else {
                    "主观题缺少可评分文本".to_owned()
                },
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
                    "max_score": reference.score,
                    "model_id": connection.model_id,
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
        if !has_text {
            if !detail.attachments.is_empty() {
                return Err(LearningError::conflict("图片评分尚未接入"));
            }
            return Err(LearningError::conflict("主观题缺少可评分文本"));
        }
        let ai_service = self
            .ai_service
            .as_ref()
            .ok_or_else(|| LearningError::conflict("AI 评分服务不可用"))?;
        let connection = ai_service
            .resolve_connection(AiPurpose::TextGrading, None)
            .await
            .map_err(|error| LearningError::conflict(format!("AI 评分不可用: {error}")))?;
        let payload = json!({
            "answer_id": detail.answer_id,
            "question_id": detail.question_id,
            "question_version_id": detail.question_version_id,
            "session_id": detail.session_id,
            "attempt_no": detail.attempt_no,
            "max_score": detail.max_score,
            "model_id": connection.model_id,
            "purpose": "text_grading",
        });
        let plan = RegradeGradingPlan {
            grading_id: grading_id.to_owned(),
            job_kind: "text_grading".to_owned(),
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
            service
                .plan_ai_grading(context, reference, answer, active)
                .await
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
