use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::validation::{normalize_optional_text, normalize_required_text, ValidationError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum QuestionType {
    SingleChoice,
    MultipleChoice,
    TrueFalse,
    FillBlank,
    ShortAnswer,
    Calculation,
    Comprehensive,
}

impl QuestionType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SingleChoice => "single_choice",
            Self::MultipleChoice => "multiple_choice",
            Self::TrueFalse => "true_false",
            Self::FillBlank => "fill_blank",
            Self::ShortAnswer => "short_answer",
            Self::Calculation => "calculation",
            Self::Comprehensive => "comprehensive",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "single_choice" => Some(Self::SingleChoice),
            "multiple_choice" => Some(Self::MultipleChoice),
            "true_false" => Some(Self::TrueFalse),
            "fill_blank" => Some(Self::FillBlank),
            "short_answer" => Some(Self::ShortAnswer),
            "calculation" => Some(Self::Calculation),
            "comprehensive" => Some(Self::Comprehensive),
            _ => None,
        }
    }

    pub const fn is_choice(self) -> bool {
        matches!(self, Self::SingleChoice | Self::MultipleChoice)
    }

    pub const fn is_subjective(self) -> bool {
        matches!(
            self,
            Self::ShortAnswer | Self::Calculation | Self::Comprehensive
        )
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Difficulty {
    Easy,
    #[default]
    Medium,
    Hard,
}

impl Difficulty {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Easy => "easy",
            Self::Medium => "medium",
            Self::Hard => "hard",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "easy" => Some(Self::Easy),
            "medium" => Some(Self::Medium),
            "hard" => Some(Self::Hard),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReviewStatus {
    PendingReview,
    Approved,
    Rejected,
}

impl ReviewStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PendingReview => "pending_review",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending_review" => Some(Self::PendingReview),
            "approved" => Some(Self::Approved),
            "rejected" => Some(Self::Rejected),
            _ => None,
        }
    }

    pub const fn can_review(self) -> bool {
        matches!(self, Self::PendingReview)
    }

    pub fn transition(
        self,
        action: ReviewAction,
        reason: Option<&str>,
    ) -> Result<Self, ValidationError> {
        if !self.can_review() {
            return Err(ValidationError::new("只有待审核题目可以审核"));
        }
        action.normalize_reason(reason)?;
        Ok(match action {
            ReviewAction::Confirm => Self::Approved,
            ReviewAction::Reject => Self::Rejected,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum QuestionStatus {
    Active,
    Archived,
}

impl QuestionStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Archived => "archived",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "active" => Some(Self::Active),
            "archived" => Some(Self::Archived),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum QuestionOrigin {
    Manual,
    Import,
    Ai,
}

impl QuestionOrigin {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Import => "import",
            Self::Ai => "ai",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "manual" => Some(Self::Manual),
            "import" => Some(Self::Import),
            "ai" => Some(Self::Ai),
            _ => None,
        }
    }

    pub const fn initial_review_status(self) -> ReviewStatus {
        match self {
            Self::Manual | Self::Import => ReviewStatus::Approved,
            Self::Ai => ReviewStatus::PendingReview,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReviewAction {
    Confirm,
    Reject,
}

impl ReviewAction {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Confirm => "confirm",
            Self::Reject => "reject",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "confirm" => Some(Self::Confirm),
            "reject" => Some(Self::Reject),
            _ => None,
        }
    }

    pub fn normalize_reason(self, reason: Option<&str>) -> Result<Option<String>, ValidationError> {
        match self {
            Self::Confirm => Ok(None),
            Self::Reject => {
                let reason = reason.unwrap_or("").trim();
                if reason.is_empty() {
                    return Err(ValidationError::new("驳回原因不能为空"));
                }
                if reason.chars().count() > 2000 {
                    return Err(ValidationError::new("驳回原因不能超过 2000 个字符"));
                }
                Ok(Some(reason.to_owned()))
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct QuestionOption {
    pub key: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ScoringPoint {
    pub point: String,
    #[serde(default)]
    pub score: f64,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct NamedRef {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct QuestionSourceSnapshot {
    pub document_id: String,
    pub title: String,
    pub original_filename: String,
    pub page_numbers: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, utoipa::ToSchema)]
pub struct QuestionSource {
    #[serde(default)]
    pub document_id: Option<String>,
    #[serde(default)]
    pub page_numbers: Vec<i64>,
    #[serde(default)]
    pub snapshot: Option<QuestionSourceSnapshot>,
    #[serde(default)]
    pub excerpt: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct QuestionKnowledgePoint {
    pub id: String,
    pub name: String,
    pub is_primary: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Question {
    pub id: String,
    pub bank_id: String,
    pub category_id: Option<String>,
    #[serde(rename = "type")]
    pub question_type: QuestionType,
    pub stem: String,
    pub options: Vec<QuestionOption>,
    pub answer_json: Option<Value>,
    pub reference_answer: Option<String>,
    pub explanation: Option<String>,
    pub difficulty: Difficulty,
    pub default_score: f64,
    pub scoring_rubric: Vec<ScoringPoint>,
    pub review_status: ReviewStatus,
    pub status: QuestionStatus,
    pub created_via: QuestionOrigin,
    pub ai_generated: bool,
    pub ai_generation_job_id: Option<String>,
    pub source: QuestionSource,
    pub knowledge_points: Vec<QuestionKnowledgePoint>,
    pub tags: Vec<NamedRef>,
    pub current_version_no: i64,
    pub revision: i64,
    pub reviewed_at: Option<i64>,
    pub rejected_reason: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct QuestionDraft {
    #[serde(rename = "type")]
    pub question_type: QuestionType,
    pub stem: String,
    #[serde(default)]
    pub options: Vec<QuestionOption>,
    #[serde(default)]
    pub answer_json: Option<Value>,
    #[serde(default)]
    pub reference_answer: Option<String>,
    #[serde(default)]
    pub explanation: Option<String>,
    #[serde(default)]
    pub difficulty: Difficulty,
    #[serde(default = "default_score")]
    pub default_score: f64,
    #[serde(default)]
    pub scoring_rubric: Vec<ScoringPoint>,
    #[serde(default)]
    pub category_id: Option<String>,
    #[serde(default)]
    pub knowledge_point_ids: Vec<String>,
    #[serde(default)]
    pub primary_knowledge_point_id: Option<String>,
    #[serde(default)]
    pub tag_ids: Vec<String>,
    #[serde(default)]
    pub source: QuestionSource,
}

pub fn default_score() -> f64 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct QuestionContent {
    #[serde(rename = "type")]
    pub question_type: QuestionType,
    pub stem: String,
    pub options: Vec<QuestionOption>,
    pub answer_json: Option<Value>,
    pub reference_answer: Option<String>,
    pub explanation: Option<String>,
    pub difficulty: Difficulty,
    pub default_score: f64,
    pub scoring_rubric: Vec<ScoringPoint>,
    pub category_id: Option<String>,
    pub knowledge_point_ids: Vec<String>,
    pub primary_knowledge_point_id: Option<String>,
    pub tag_ids: Vec<String>,
    pub source: QuestionSource,
}

impl QuestionContent {
    pub fn validate(draft: QuestionDraft) -> Result<Self, ValidationError> {
        let QuestionDraft {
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
            primary_knowledge_point_id,
            tag_ids,
            source,
        } = draft;

        let stem = normalize_required_text(&stem, "题干", 50_000)?;
        let options = normalize_options(options)?;
        if !question_type.is_choice() && !options.is_empty() {
            return Err(ValidationError::new("非选择题不能设置选项"));
        }
        let reference_answer =
            normalize_optional_text(reference_answer.as_deref(), "参考答案", 50_000)?;
        let explanation = normalize_optional_text(explanation.as_deref(), "解析", 50_000)?;
        let answer_json = validate_answer(
            question_type,
            &options,
            answer_json,
            reference_answer.as_deref(),
        )?;
        if !default_score.is_finite() || default_score <= 0.0 {
            return Err(ValidationError::new("分值必须大于 0"));
        }
        let scoring_rubric = normalize_rubric(scoring_rubric)?;
        let category_id = normalize_id(category_id);
        let knowledge_point_ids = normalize_ids(knowledge_point_ids, "知识点 ID")?;
        let primary_knowledge_point_id = normalize_id(primary_knowledge_point_id);
        if let Some(primary) = &primary_knowledge_point_id {
            if !knowledge_point_ids.contains(primary) {
                return Err(ValidationError::new("主知识点必须在知识点列表中"));
            }
        }
        let tag_ids = normalize_ids(tag_ids, "标签 ID")?;
        let source = normalize_source(source)?;

        Ok(Self {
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
            primary_knowledge_point_id,
            tag_ids,
            source,
        })
    }
}

fn normalize_options(options: Vec<QuestionOption>) -> Result<Vec<QuestionOption>, ValidationError> {
    let mut normalized = Vec::with_capacity(options.len());
    let mut keys = BTreeSet::new();
    for option in options {
        let key = normalize_required_text(&option.key, "选项 key", 16)?;
        let text = normalize_required_text(&option.text, "选项内容", 2_000)?;
        if !keys.insert(key.clone()) {
            return Err(ValidationError::new("选项 key 不能重复"));
        }
        normalized.push(QuestionOption { key, text });
    }
    Ok(normalized)
}

fn normalize_rubric(rubric: Vec<ScoringPoint>) -> Result<Vec<ScoringPoint>, ValidationError> {
    let mut normalized = Vec::with_capacity(rubric.len());
    for point in rubric {
        let point_text = normalize_required_text(&point.point, "评分标准要点", 2_000)?;
        if !point.score.is_finite() || point.score < 0.0 {
            return Err(ValidationError::new("评分标准 score 不能小于 0"));
        }
        let description =
            normalize_optional_text(point.description.as_deref(), "评分标准说明", 10_000)?;
        normalized.push(ScoringPoint {
            point: point_text,
            score: point.score,
            description,
        });
    }
    Ok(normalized)
}

fn validate_answer(
    question_type: QuestionType,
    options: &[QuestionOption],
    answer_json: Option<Value>,
    reference_answer: Option<&str>,
) -> Result<Option<Value>, ValidationError> {
    let keys: BTreeSet<&str> = options.iter().map(|option| option.key.as_str()).collect();
    match question_type {
        QuestionType::SingleChoice => {
            if options.len() < 2 {
                return Err(ValidationError::new("选择题至少需要两个选项"));
            }
            let Some(Value::String(answer)) = answer_json else {
                return Err(ValidationError::new("单选题答案必须是选项 key"));
            };
            let answer = answer.trim();
            if !keys.contains(answer) {
                return Err(ValidationError::new("单选题答案必须是选项 key"));
            }
            Ok(Some(Value::String(answer.to_owned())))
        }
        QuestionType::MultipleChoice => {
            if options.len() < 2 {
                return Err(ValidationError::new("选择题至少需要两个选项"));
            }
            let Some(Value::Array(items)) = answer_json else {
                return Err(ValidationError::new("多选题答案必须是选项 key 数组"));
            };
            if items.is_empty() {
                return Err(ValidationError::new("多选题答案必须是非空数组"));
            }
            let mut seen = BTreeSet::new();
            let mut normalized = Vec::with_capacity(items.len());
            for item in items {
                let Value::String(value) = item else {
                    return Err(ValidationError::new("多选题答案必须是选项 key 数组"));
                };
                let value = value.trim().to_owned();
                if !keys.contains(value.as_str()) {
                    return Err(ValidationError::new("多选题答案包含无效选项"));
                }
                if !seen.insert(value.clone()) {
                    return Err(ValidationError::new("多选题答案不能重复"));
                }
                normalized.push(Value::String(value));
            }
            Ok(Some(Value::Array(normalized)))
        }
        QuestionType::TrueFalse => {
            let Some(Value::Bool(value)) = answer_json else {
                return Err(ValidationError::new("判断题答案必须是布尔值"));
            };
            Ok(Some(Value::Bool(value)))
        }
        QuestionType::FillBlank => match answer_json {
            Some(Value::Array(items)) => {
                if items.is_empty() {
                    return Err(ValidationError::new("填空题答案必须是非空字符串数组"));
                }
                let mut normalized = Vec::with_capacity(items.len());
                for item in items {
                    let Value::String(value) = item else {
                        return Err(ValidationError::new("填空题答案必须是非空字符串数组"));
                    };
                    let value = value.trim();
                    if value.is_empty() {
                        return Err(ValidationError::new("填空题答案必须是非空字符串数组"));
                    }
                    normalized.push(Value::String(value.to_owned()));
                }
                Ok(Some(Value::Array(normalized)))
            }
            Some(_) => Err(ValidationError::new("填空题答案必须是非空字符串数组")),
            None => {
                if reference_answer.is_none() {
                    return Err(ValidationError::new("填空题至少需要答案数组或参考答案"));
                }
                Ok(None)
            }
        },
        QuestionType::ShortAnswer | QuestionType::Calculation | QuestionType::Comprehensive => {
            if reference_answer.is_none() {
                return Err(ValidationError::new("主观题必须提供参考答案"));
            }
            Ok(answer_json)
        }
    }
}

fn normalize_id(value: Option<String>) -> Option<String> {
    value.and_then(|value| {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        }
    })
}

fn normalize_ids(values: Vec<String>, field: &str) -> Result<Vec<String>, ValidationError> {
    let mut normalized = BTreeSet::new();
    for value in values {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(ValidationError::new(format!("{field}不能为空")));
        }
        normalized.insert(trimmed.to_owned());
    }
    Ok(normalized.into_iter().collect())
}

fn normalize_source(mut source: QuestionSource) -> Result<QuestionSource, ValidationError> {
    source.document_id = normalize_id(source.document_id);
    let mut pages = BTreeSet::new();
    for page in source.page_numbers {
        if page < 1 {
            return Err(ValidationError::new("来源页码必须是正整数"));
        }
        pages.insert(page);
    }
    source.page_numbers = pages.into_iter().collect();
    source.excerpt = normalize_optional_text(source.excerpt.as_deref(), "来源摘录", 50_000)?;
    Ok(source)
}
