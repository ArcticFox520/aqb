use aqb_application::content::{CreateQuestion, QuestionFilter, ReviewQuestion, UpdateQuestion};
use aqb_domain::content::{Difficulty, QuestionType, ReviewAction};
use serde_json::json;

#[test]
fn create_question_deserializes_type_alias_and_defaults() {
    let request: CreateQuestion = serde_json::from_value(json!({
        "bank_id": "bank-1",
        "type": "true_false",
        "stem": "Is this true?",
        "answer_json": true
    }))
    .expect("create question request");

    assert_eq!(request.question_type, QuestionType::TrueFalse);
    assert_eq!(request.difficulty, Difficulty::Medium);
    assert_eq!(request.default_score, 1.0);
    assert!(request.options.is_empty());
    assert!(request.knowledge_point_ids.is_empty());
    assert!(request.source_document_id.is_none());
}

#[test]
fn update_question_deserializes_type_alias_and_optional_change_note() {
    let request: UpdateQuestion = serde_json::from_value(json!({
        "expected_revision": 3,
        "category_id": null,
        "type": "single_choice",
        "stem": "Stem",
        "options": [
            {"key": "A", "text": "Alpha"},
            {"key": "B", "text": "Beta"}
        ],
        "answer_json": "A",
        "reference_answer": null,
        "explanation": null,
        "difficulty": "easy",
        "default_score": 2.0,
        "scoring_rubric": [],
        "knowledge_point_ids": [],
        "primary_knowledge_point_id": null,
        "tag_ids": []
    }))
    .expect("update question request");

    assert_eq!(request.question_type, QuestionType::SingleChoice);
    assert_eq!(request.difficulty, Difficulty::Easy);
    assert!(request.change_note.is_none());
}

#[test]
fn question_filter_uses_public_aliases_and_page_defaults() {
    let filter: QuestionFilter = serde_json::from_value(json!({
        "type": "multiple_choice",
        "from": 100,
        "to": 200
    }))
    .expect("question filter");

    assert_eq!(filter.question_type, Some(QuestionType::MultipleChoice));
    assert_eq!(filter.from_ms, Some(100));
    assert_eq!(filter.to_ms, Some(200));
    assert!(filter.include_subcategories);
    assert_eq!(filter.page, 1);
    assert_eq!(filter.page_size, 20);
}

#[test]
fn review_reason_is_optional() {
    let request: ReviewQuestion = serde_json::from_value(json!({
        "expected_revision": 1,
        "action": "reject"
    }))
    .expect("review request");

    assert_eq!(request.action, ReviewAction::Reject);
    assert!(request.reason.is_none());
}
