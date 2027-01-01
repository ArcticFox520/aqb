use std::collections::HashSet;
use std::sync::Arc;

use aqb_domain::content::{normalize_optional_text, Difficulty, QuestionType};
use aqb_domain::{
    is_empty_answer, rule_grade, select_questions, validate_draft, validate_submission, AnswerMode,
    PracticeMode, QuestionCandidate, SelectionError, SelectionOutcome, SelectionRequest,
};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::content::Page;

use super::clock::Clock;
use super::dto::{
    CreatePracticeRequest, CreatePracticeResult, FinishPracticeRequest, PracticePreview,
    PracticePreviewQuestion, PracticeSelectionRequest, PracticeSessionDetail,
    PracticeSessionFilter, PracticeSessionSummary, SaveAnswerRequest, SubmitPracticeRequest,
    SubmitPracticeResult,
};
use super::error::LearningError;
use super::repository::{
    AnswerSubmissionPlan, CreatePracticePlan, FinishPracticePlan, GradingOutcome,
    IdempotencyRequest, LearningRepository, PracticeAnswerRecord, PracticeContext, SaveAnswerPlan,
    SubmitPracticePlan,
};

#[derive(Clone)]
pub struct LearningService {
    repo: Arc<dyn LearningRepository>,
    clock: Arc<dyn Clock>,
}

struct LoadedSelection {
    mode: PracticeMode,
    random_seed: Option<u64>,
    outcome: SelectionOutcome,
}

impl LearningService {
    pub fn new(repo: Arc<dyn LearningRepository>, clock: Arc<dyn Clock>) -> Self {
        Self { repo, clock }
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
        let answers = build_submission_plans(&context, Some(&request.question_ids), now)?;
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
            build_submission_plans(&context, None, now)?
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

fn build_submission_plans(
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
            GradingOutcome::Failed {
                method: "ai".to_owned(),
                code: Some("ai_binding_unavailable".to_owned()),
                message: "该主观题暂未接入 AI 评分，请人工评分".to_owned(),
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

fn generate_seed() -> u64 {
    let raw = Uuid::new_v4().as_u128();
    (raw & ((1_u128 << 53) - 1)) as u64
}
