use std::collections::HashSet;

use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

use crate::content::{QuestionType, QuestionVersionSnapshot, ValidationError};

use super::model::AnswerMode;

pub const MAX_ANSWER_TEXT_CHARS: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleUnavailable {
    pub code: &'static str,
    pub message: String,
}

impl RuleUnavailable {
    fn new(code: &'static str, message: &str) -> Self {
        Self {
            code,
            message: message.to_owned(),
        }
    }
}

pub fn normalize_text(value: &str) -> String {
    value.trim().nfkc().collect::<String>().to_lowercase()
}

fn round_score(value: f64) -> f64 {
    (value * 1_000_000.0).round() / 1_000_000.0
}

fn validate_text_length(text: Option<&str>) -> Result<(), ValidationError> {
    if let Some(text) = text {
        if text.chars().count() > MAX_ANSWER_TEXT_CHARS {
            return Err(ValidationError::new(format!(
                "答案文本不能超过 {MAX_ANSWER_TEXT_CHARS} 个字符"
            )));
        }
    }
    Ok(())
}

fn option_keys(snapshot: &QuestionVersionSnapshot) -> HashSet<&str> {
    snapshot
        .options
        .iter()
        .map(|option| option.key.trim())
        .collect()
}

fn validate_objective_value(
    snapshot: &QuestionVersionSnapshot,
    value: &Value,
) -> Result<(), ValidationError> {
    let keys = option_keys(snapshot);
    match snapshot.question_type {
        QuestionType::SingleChoice => {
            let key = value
                .as_str()
                .map(str::trim)
                .filter(|key| !key.is_empty())
                .ok_or_else(|| ValidationError::new("单选题答案格式错误"))?;
            if !keys.contains(key) {
                return Err(ValidationError::new("单选答案不在选项中"));
            }
        }
        QuestionType::MultipleChoice => {
            let values = value
                .as_array()
                .filter(|items| !items.is_empty())
                .ok_or_else(|| ValidationError::new("多选题答案格式错误"))?;
            let mut seen = HashSet::new();
            for item in values {
                let key = item
                    .as_str()
                    .map(str::trim)
                    .ok_or_else(|| ValidationError::new("多选题答案格式错误"))?;
                if !keys.contains(key) {
                    return Err(ValidationError::new("多选答案包含非法选项"));
                }
                if !seen.insert(key) {
                    return Err(ValidationError::new("多选题答案不能重复"));
                }
            }
        }
        QuestionType::TrueFalse => {
            if !value.is_boolean() {
                return Err(ValidationError::new("判断题答案必须是布尔值"));
            }
        }
        QuestionType::FillBlank => {
            let values = value
                .as_array()
                .ok_or_else(|| ValidationError::new("填空题答案必须是字符串数组"))?;
            if values.iter().any(|item| !item.is_string()) {
                return Err(ValidationError::new("填空题答案必须是字符串数组"));
            }
        }
        QuestionType::ShortAnswer | QuestionType::Calculation | QuestionType::Comprehensive => {
            return Err(ValidationError::new("主观题不接受结构化客观答案"));
        }
    }
    Ok(())
}

pub fn validate_draft(
    snapshot: &QuestionVersionSnapshot,
    mode: AnswerMode,
    answer_text: Option<&str>,
    answer_json: Option<&Value>,
) -> Result<(), ValidationError> {
    validate_text_length(answer_text)?;
    if snapshot.question_type.is_subjective() {
        if mode == AnswerMode::Text
            && answer_text
                .map(|text| text.trim().is_empty())
                .unwrap_or(true)
        {
            return Err(ValidationError::new("主观题需要文本答案"));
        }
        return Ok(());
    }

    match answer_json {
        Some(value) => validate_objective_value(snapshot, value),
        None if mode == AnswerMode::Text => Err(ValidationError::new("该题需要结构化答案")),
        None => Ok(()),
    }
}

pub fn is_empty_answer(
    answer_json: Option<&Value>,
    answer_text: Option<&str>,
    active_attachment_count: usize,
) -> bool {
    answer_json.is_none()
        && answer_text
            .map(|text| text.trim().is_empty())
            .unwrap_or(true)
        && active_attachment_count == 0
}

pub fn validate_submission(
    snapshot: &QuestionVersionSnapshot,
    _mode: AnswerMode,
    answer_text: Option<&str>,
    answer_json: Option<&Value>,
    active_attachment_count: usize,
) -> Result<(), ValidationError> {
    validate_text_length(answer_text)?;
    if snapshot.question_type.is_subjective() {
        let has_text = answer_text
            .map(|text| !text.trim().is_empty())
            .unwrap_or(false);
        if !has_text && active_attachment_count == 0 {
            return Err(ValidationError::new("主观题需要文本答案或图片"));
        }
        return Ok(());
    }

    let value = answer_json.ok_or_else(|| ValidationError::new("客观题需要先确认结构化答案"))?;
    validate_objective_value(snapshot, value)
}

fn standard_single(snapshot: &QuestionVersionSnapshot) -> Result<String, RuleUnavailable> {
    let value = snapshot
        .answer_json
        .as_ref()
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| RuleUnavailable::new("invalid_standard_answer", "标准答案无效"))?;
    if !snapshot.options.is_empty()
        && !snapshot
            .options
            .iter()
            .any(|option| option.key.trim() == value)
    {
        return Err(RuleUnavailable::new(
            "invalid_standard_answer",
            "标准答案无效",
        ));
    }
    Ok(normalize_text(value))
}

fn standard_multiple(
    snapshot: &QuestionVersionSnapshot,
) -> Result<HashSet<String>, RuleUnavailable> {
    let values = snapshot
        .answer_json
        .as_ref()
        .and_then(Value::as_array)
        .filter(|items| !items.is_empty())
        .ok_or_else(|| RuleUnavailable::new("invalid_standard_answer", "标准答案无效"))?;
    let keys = option_keys(snapshot);
    let mut standard = HashSet::new();
    for item in values {
        let key = item
            .as_str()
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .ok_or_else(|| RuleUnavailable::new("invalid_standard_answer", "标准答案无效"))?;
        if !keys.contains(key) || !standard.insert(normalize_text(key)) {
            return Err(RuleUnavailable::new(
                "invalid_standard_answer",
                "标准答案无效",
            ));
        }
    }
    Ok(standard)
}

fn standard_true_false(snapshot: &QuestionVersionSnapshot) -> Result<bool, RuleUnavailable> {
    snapshot
        .answer_json
        .as_ref()
        .and_then(Value::as_bool)
        .ok_or_else(|| RuleUnavailable::new("invalid_standard_answer", "标准答案无效"))
}

fn standard_fill_blank(snapshot: &QuestionVersionSnapshot) -> Result<Vec<String>, RuleUnavailable> {
    let values = snapshot
        .answer_json
        .as_ref()
        .and_then(Value::as_array)
        .filter(|items| !items.is_empty())
        .ok_or_else(|| RuleUnavailable::new("invalid_standard_answer", "标准答案无效"))?;
    let mut standard = Vec::with_capacity(values.len());
    for item in values {
        let value = item
            .as_str()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| RuleUnavailable::new("invalid_standard_answer", "标准答案无效"))?;
        standard.push(normalize_text(value));
    }
    Ok(standard)
}

pub fn rule_grade(
    snapshot: &QuestionVersionSnapshot,
    answer_json: Option<&Value>,
    max_score: f64,
) -> Result<f64, RuleUnavailable> {
    if !max_score.is_finite() || max_score <= 0.0 {
        return Err(RuleUnavailable::new("invalid_max_score", "满分无效"));
    }
    if snapshot.question_type.is_subjective() {
        return Err(RuleUnavailable::new(
            "subjective",
            "主观题必须使用 AI 或人工评分",
        ));
    }

    match snapshot.question_type {
        QuestionType::SingleChoice => {
            let standard = standard_single(snapshot)?;
            let correct = answer_json
                .and_then(Value::as_str)
                .map(normalize_text)
                .is_some_and(|value| value == standard);
            Ok(if correct { round_score(max_score) } else { 0.0 })
        }
        QuestionType::MultipleChoice => {
            let standard = standard_multiple(snapshot)?;
            let Some(values) = answer_json.and_then(Value::as_array) else {
                return Ok(0.0);
            };
            let mut user = HashSet::new();
            for item in values {
                let Some(key) = item.as_str() else {
                    return Ok(0.0);
                };
                let key = key.trim();
                if key.is_empty() || !user.insert(normalize_text(key)) {
                    return Ok(0.0);
                }
            }
            Ok(if user == standard {
                round_score(max_score)
            } else {
                0.0
            })
        }
        QuestionType::TrueFalse => {
            let standard = standard_true_false(snapshot)?;
            let correct = answer_json.and_then(Value::as_bool) == Some(standard);
            Ok(if correct { round_score(max_score) } else { 0.0 })
        }
        QuestionType::FillBlank => {
            let standard = standard_fill_blank(snapshot)?;
            let Some(values) = answer_json.and_then(Value::as_array) else {
                return Ok(0.0);
            };
            let user = values
                .iter()
                .map(|item| item.as_str().map(normalize_text))
                .collect::<Vec<_>>();
            let correct = standard
                .iter()
                .enumerate()
                .filter(|(index, expected)| {
                    user.get(*index)
                        .and_then(Option::as_ref)
                        .is_some_and(|value| value == *expected)
                })
                .count();
            Ok(round_score(
                max_score * correct as f64 / standard.len() as f64,
            ))
        }
        QuestionType::ShortAnswer | QuestionType::Calculation | QuestionType::Comprehensive => Err(
            RuleUnavailable::new("subjective", "主观题必须使用 AI 或人工评分"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::{
        Difficulty, QuestionOption, QuestionSource, QuestionType, QuestionVersionSnapshot,
    };
    use serde_json::json;

    fn snapshot(
        question_type: QuestionType,
        options: &[(&str, &str)],
        answer_json: Option<serde_json::Value>,
    ) -> QuestionVersionSnapshot {
        QuestionVersionSnapshot {
            snapshot_version: 1,
            bank_id: "bank-1".to_owned(),
            category_id: None,
            question_type,
            stem: "stem".to_owned(),
            options: options
                .iter()
                .map(|(key, text)| QuestionOption {
                    key: (*key).to_owned(),
                    text: (*text).to_owned(),
                })
                .collect(),
            answer_json,
            reference_answer: None,
            explanation: None,
            difficulty: Difficulty::Medium,
            default_score: 5.0,
            scoring_rubric: Vec::new(),
            knowledge_points: Vec::new(),
            tags: Vec::new(),
            source: QuestionSource::default(),
        }
    }

    #[test]
    fn draft_validation_requires_structured_objective_answers_in_text_mode() {
        let single = snapshot(
            QuestionType::SingleChoice,
            &[("A", "a"), ("B", "b")],
            Some(json!("A")),
        );
        assert!(validate_draft(&single, AnswerMode::Text, None, None).is_err());
        assert!(validate_draft(&single, AnswerMode::Text, None, Some(&json!("A"))).is_ok());
        assert!(validate_draft(&single, AnswerMode::Text, None, Some(&json!("C"))).is_err());
        assert!(validate_draft(&single, AnswerMode::Image, None, None).is_ok());
        assert!(validate_draft(&single, AnswerMode::Image, None, Some(&json!(42))).is_err());

        let multiple = snapshot(
            QuestionType::MultipleChoice,
            &[("A", "a"), ("B", "b")],
            None,
        );
        assert!(
            validate_draft(&multiple, AnswerMode::Text, None, Some(&json!(["A", "B"]))).is_ok()
        );
        assert!(validate_draft(&multiple, AnswerMode::Text, None, Some(&json!("A"))).is_err());
        assert!(validate_draft(&multiple, AnswerMode::Text, None, Some(&json!([]))).is_err());
        assert!(
            validate_draft(&multiple, AnswerMode::Text, None, Some(&json!(["A", "A"]))).is_err()
        );
        assert!(
            validate_draft(&multiple, AnswerMode::Text, None, Some(&json!(["A", "C"]))).is_err()
        );

        let true_false = snapshot(QuestionType::TrueFalse, &[], Some(json!(true)));
        assert!(validate_draft(&true_false, AnswerMode::Text, None, Some(&json!(true))).is_ok());
        assert!(validate_draft(&true_false, AnswerMode::Text, None, Some(&json!("true"))).is_err());

        let fill = snapshot(QuestionType::FillBlank, &[], Some(json!(["a", "b"])));
        assert!(validate_draft(&fill, AnswerMode::Text, None, Some(&json!(["a", "b"]))).is_ok());
        assert!(validate_draft(&fill, AnswerMode::Text, None, Some(&json!("a"))).is_err());
    }

    #[test]
    fn draft_validation_handles_subjective_text_and_image_modes() {
        let subjective = snapshot(QuestionType::ShortAnswer, &[], None);
        assert!(validate_draft(&subjective, AnswerMode::Text, None, None).is_err());
        assert!(validate_draft(&subjective, AnswerMode::Text, Some("  "), None).is_err());
        assert!(validate_draft(&subjective, AnswerMode::Text, Some("answer"), None).is_ok());
        assert!(validate_draft(&subjective, AnswerMode::Image, None, None).is_ok());
        assert!(validate_draft(&subjective, AnswerMode::Mixed, None, None).is_ok());
    }

    #[test]
    fn empty_draft_detection_matches_the_design() {
        assert!(is_empty_answer(None, None, 0));
        assert!(is_empty_answer(None, Some("  "), 0));
        assert!(!is_empty_answer(None, Some("answer"), 0));
        assert!(!is_empty_answer(Some(&json!([])), None, 0));
        assert!(!is_empty_answer(None, None, 1));
    }

    #[test]
    fn submission_validation_requires_structured_objective_and_meaningful_subjective_content() {
        let single = snapshot(QuestionType::SingleChoice, &[("A", "a")], Some(json!("A")));
        assert!(validate_submission(&single, AnswerMode::Image, None, None, 1).is_err());
        assert!(
            validate_submission(&single, AnswerMode::Image, None, Some(&json!("A")), 1).is_ok()
        );
        assert!(validate_submission(&single, AnswerMode::Text, None, None, 0).is_err());

        let subjective = snapshot(QuestionType::ShortAnswer, &[], None);
        assert!(
            validate_submission(&subjective, AnswerMode::Text, Some("answer"), None, 0).is_ok()
        );
        assert!(validate_submission(&subjective, AnswerMode::Image, None, None, 1).is_ok());
        assert!(
            validate_submission(&subjective, AnswerMode::Image, None, Some(&json!("x")), 0)
                .is_err()
        );
        assert!(validate_submission(&subjective, AnswerMode::Text, None, None, 0).is_err());
    }

    #[test]
    fn rule_grading_handles_all_objective_types() {
        let single = snapshot(
            QuestionType::SingleChoice,
            &[("A", "a"), ("B", "b")],
            Some(json!("A")),
        );
        assert_eq!(rule_grade(&single, Some(&json!("a")), 5.0).unwrap(), 5.0);
        assert_eq!(rule_grade(&single, Some(&json!("B")), 5.0).unwrap(), 0.0);
        assert_eq!(rule_grade(&single, None, 5.0).unwrap(), 0.0);

        let multiple = snapshot(
            QuestionType::MultipleChoice,
            &[("A", "a"), ("B", "b")],
            Some(json!(["A", "B"])),
        );
        assert_eq!(
            rule_grade(&multiple, Some(&json!(["b", "A"])), 5.0).unwrap(),
            5.0
        );
        assert_eq!(
            rule_grade(&multiple, Some(&json!(["A"])), 5.0).unwrap(),
            0.0
        );
        assert_eq!(
            rule_grade(&multiple, Some(&json!(["A", "A"])), 5.0).unwrap(),
            0.0
        );

        let true_false = snapshot(QuestionType::TrueFalse, &[], Some(json!(true)));
        assert_eq!(
            rule_grade(&true_false, Some(&json!(true)), 5.0).unwrap(),
            5.0
        );
        assert_eq!(
            rule_grade(&true_false, Some(&json!(false)), 5.0).unwrap(),
            0.0
        );

        let fill = snapshot(QuestionType::FillBlank, &[], Some(json!(["x", "Y"])));
        assert_eq!(
            rule_grade(&fill, Some(&json!(["X", "y"])), 5.0).unwrap(),
            5.0
        );
        assert_eq!(rule_grade(&fill, Some(&json!(["X"])), 5.0).unwrap(), 2.5);
        assert_eq!(
            rule_grade(&fill, Some(&json!(["X", "y", "extra"])), 5.0).unwrap(),
            5.0
        );
        assert_eq!(
            rule_grade(&fill, Some(&json!(["x", "z"])), 5.0).unwrap(),
            2.5
        );
        assert_eq!(rule_grade(&fill, None, 5.0).unwrap(), 0.0);
    }

    #[test]
    fn rule_grading_rejects_subjective_invalid_standards_and_invalid_max_scores() {
        let subjective = snapshot(QuestionType::ShortAnswer, &[], Some(json!("answer")));
        assert_eq!(
            rule_grade(&subjective, Some(&json!("answer")), 5.0)
                .expect_err("subjective")
                .code,
            "subjective"
        );

        let bad_single = snapshot(QuestionType::SingleChoice, &[("A", "a")], Some(json!(42)));
        assert_eq!(
            rule_grade(&bad_single, Some(&json!("A")), 5.0)
                .expect_err("bad standard")
                .code,
            "invalid_standard_answer"
        );
        let empty_multiple = snapshot(QuestionType::MultipleChoice, &[("A", "a")], Some(json!([])));
        assert_eq!(
            rule_grade(&empty_multiple, Some(&json!(["A"])), 5.0)
                .expect_err("bad standard")
                .code,
            "invalid_standard_answer"
        );
        let bad_true = snapshot(QuestionType::TrueFalse, &[], Some(json!("true")));
        assert!(rule_grade(&bad_true, Some(&json!(true)), 5.0).is_err());
        let empty_fill = snapshot(QuestionType::FillBlank, &[], Some(json!([])));
        assert!(rule_grade(&empty_fill, Some(&json!(["a"])), 5.0).is_err());

        let single = snapshot(QuestionType::SingleChoice, &[("A", "a")], Some(json!("A")));
        assert_eq!(
            rule_grade(&single, Some(&json!("A")), 0.0)
                .expect_err("zero max")
                .code,
            "invalid_max_score"
        );
    }
}
