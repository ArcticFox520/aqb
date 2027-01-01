use aqb_domain::content::{
    normalize_name, normalize_optional_text, normalize_tag_name, BankStatus, ChangeType,
    Difficulty, KnowledgeOrigin, KnowledgeStatus, NamedRef, QuestionContent, QuestionDraft,
    QuestionKnowledgePoint, QuestionOption, QuestionOrigin, QuestionSource, QuestionStatus,
    QuestionType, QuestionVersionSnapshot, ReviewAction, ReviewStatus, ScoringPoint,
    ValidationError,
};
use serde_json::json;

fn draft(question_type: QuestionType) -> QuestionDraft {
    QuestionDraft {
        question_type,
        stem: "Stem".to_owned(),
        options: Vec::new(),
        answer_json: None,
        reference_answer: None,
        explanation: None,
        difficulty: Difficulty::Medium,
        default_score: 1.0,
        scoring_rubric: Vec::new(),
        category_id: None,
        knowledge_point_ids: Vec::new(),
        primary_knowledge_point_id: None,
        tag_ids: Vec::new(),
        source: QuestionSource::default(),
    }
}

fn options() -> Vec<QuestionOption> {
    vec![
        QuestionOption {
            key: "A".to_owned(),
            text: "Alpha".to_owned(),
        },
        QuestionOption {
            key: "B".to_owned(),
            text: "Beta".to_owned(),
        },
    ]
}

fn base_snapshot() -> QuestionVersionSnapshot {
    QuestionVersionSnapshot {
        snapshot_version: 1,
        bank_id: "bank-1".to_owned(),
        category_id: Some("cat-1".to_owned()),
        question_type: QuestionType::MultipleChoice,
        stem: "Stem".to_owned(),
        options: options(),
        answer_json: Some(json!(["A", "B"])),
        reference_answer: None,
        explanation: Some("Because".to_owned()),
        difficulty: Difficulty::Medium,
        default_score: 2.0,
        scoring_rubric: vec![ScoringPoint {
            point: "answer".to_owned(),
            score: 2.0,
            description: None,
        }],
        knowledge_points: vec![
            QuestionKnowledgePoint {
                id: "kp-a".to_owned(),
                name: "Alpha point".to_owned(),
                is_primary: true,
            },
            QuestionKnowledgePoint {
                id: "kp-b".to_owned(),
                name: "Beta point".to_owned(),
                is_primary: false,
            },
        ],
        tags: vec![
            NamedRef {
                id: "tag-a".to_owned(),
                name: "Alpha tag".to_owned(),
            },
            NamedRef {
                id: "tag-b".to_owned(),
                name: "Beta tag".to_owned(),
            },
        ],
        source: QuestionSource {
            document_id: Some("doc-1".to_owned()),
            page_numbers: vec![1, 2],
            snapshot: None,
            excerpt: Some("excerpt".to_owned()),
        },
    }
}

#[test]
fn question_types_enforce_answer_contracts() {
    let mut single = draft(QuestionType::SingleChoice);
    single.options = options();
    single.answer_json = Some(json!("A"));
    assert!(QuestionContent::validate(single.clone()).is_ok());
    single.answer_json = Some(json!("C"));
    assert!(matches!(
        QuestionContent::validate(single.clone()),
        Err(ValidationError { .. })
    ));
    single.answer_json = Some(json!(1));
    assert!(QuestionContent::validate(single).is_err());

    let mut choice_without_options = draft(QuestionType::SingleChoice);
    choice_without_options.answer_json = Some(json!("A"));
    assert!(QuestionContent::validate(choice_without_options).is_err());

    let mut multiple = draft(QuestionType::MultipleChoice);
    multiple.options = options();
    multiple.answer_json = Some(json!(["B", "A"]));
    assert!(QuestionContent::validate(multiple.clone()).is_ok());
    multiple.answer_json = Some(json!(["A", "A"]));
    assert!(QuestionContent::validate(multiple.clone()).is_err());
    multiple.answer_json = Some(json!(["A", "C"]));
    assert!(QuestionContent::validate(multiple.clone()).is_err());
    multiple.answer_json = Some(json!("A"));
    assert!(QuestionContent::validate(multiple).is_err());

    let mut true_false = draft(QuestionType::TrueFalse);
    true_false.answer_json = Some(json!(true));
    assert!(QuestionContent::validate(true_false.clone()).is_ok());
    true_false.answer_json = Some(json!("true"));
    assert!(QuestionContent::validate(true_false).is_err());

    let mut fill = draft(QuestionType::FillBlank);
    fill.answer_json = Some(json!(["x", "y"]));
    assert!(QuestionContent::validate(fill.clone()).is_ok());
    fill.answer_json = None;
    fill.reference_answer = Some("reference".to_owned());
    assert!(QuestionContent::validate(fill.clone()).is_ok());
    fill.answer_json = Some(json!("not-an-array"));
    assert!(QuestionContent::validate(fill.clone()).is_err());
    fill.answer_json = Some(json!(["x", " "]));
    assert!(QuestionContent::validate(fill).is_err());

    for question_type in [
        QuestionType::ShortAnswer,
        QuestionType::Calculation,
        QuestionType::Comprehensive,
    ] {
        let mut subjective = draft(question_type);
        subjective.reference_answer = Some("reference".to_owned());
        assert!(QuestionContent::validate(subjective.clone()).is_ok());
        subjective.reference_answer = Some(" ".to_owned());
        assert!(QuestionContent::validate(subjective.clone()).is_err());
        subjective.reference_answer = None;
        assert!(QuestionContent::validate(subjective).is_err());
    }

    let mut options_on_non_choice = draft(QuestionType::TrueFalse);
    options_on_non_choice.options = options();
    options_on_non_choice.answer_json = Some(json!(true));
    assert!(QuestionContent::validate(options_on_non_choice).is_err());
}

#[test]
fn question_content_normalizes_and_bounds_fields() {
    let mut value = draft(QuestionType::SingleChoice);
    value.stem = "  Stem  ".to_owned();
    value.options = vec![
        QuestionOption {
            key: " A ".to_owned(),
            text: " Alpha ".to_owned(),
        },
        QuestionOption {
            key: "B".to_owned(),
            text: "Beta".to_owned(),
        },
    ];
    value.answer_json = Some(json!(" A "));
    value.explanation = Some("  ".to_owned());
    value.source.excerpt = Some("  ".to_owned());
    value.knowledge_point_ids = vec!["kp-b".to_owned(), "kp-a".to_owned(), "kp-b".to_owned()];
    value.primary_knowledge_point_id = Some(" kp-a ".to_owned());
    value.tag_ids = vec!["tag-b".to_owned(), "tag-a".to_owned(), "tag-b".to_owned()];
    value.source.page_numbers = vec![3, 1, 3, 2];

    let content = QuestionContent::validate(value).expect("valid content");
    assert_eq!(content.stem, "Stem");
    assert_eq!(content.options[0].key, "A");
    assert_eq!(content.options[0].text, "Alpha");
    assert_eq!(content.answer_json, Some(json!("A")));
    assert_eq!(content.explanation, None);
    assert_eq!(content.source.excerpt, None);
    assert_eq!(
        content.knowledge_point_ids,
        vec!["kp-a".to_owned(), "kp-b".to_owned()]
    );
    assert_eq!(content.primary_knowledge_point_id.as_deref(), Some("kp-a"));
    assert_eq!(
        content.tag_ids,
        vec!["tag-a".to_owned(), "tag-b".to_owned()]
    );
    assert_eq!(content.source.page_numbers, vec![1, 2, 3]);

    let mut zero_score = draft(QuestionType::ShortAnswer);
    zero_score.reference_answer = Some("reference".to_owned());
    zero_score.default_score = 0.0;
    assert!(QuestionContent::validate(zero_score).is_err());

    let mut bad_rubric = draft(QuestionType::ShortAnswer);
    bad_rubric.reference_answer = Some("reference".to_owned());
    bad_rubric.scoring_rubric = vec![ScoringPoint {
        point: " ".to_owned(),
        score: 1.0,
        description: None,
    }];
    assert!(QuestionContent::validate(bad_rubric).is_err());

    let mut negative_rubric = draft(QuestionType::ShortAnswer);
    negative_rubric.reference_answer = Some("reference".to_owned());
    negative_rubric.scoring_rubric = vec![ScoringPoint {
        point: "point".to_owned(),
        score: -1.0,
        description: None,
    }];
    assert!(QuestionContent::validate(negative_rubric).is_err());

    let mut primary_not_in_list = draft(QuestionType::SingleChoice);
    primary_not_in_list.options = options();
    primary_not_in_list.answer_json = Some(json!("A"));
    primary_not_in_list.knowledge_point_ids = vec!["kp-a".to_owned()];
    primary_not_in_list.primary_knowledge_point_id = Some("kp-b".to_owned());
    assert!(QuestionContent::validate(primary_not_in_list).is_err());

    assert_eq!(
        normalize_name("  Bank  ", "题库名称").expect("trimmed name"),
        "Bank"
    );
    assert!(normalize_name("   ", "题库名称").is_err());
    assert!(normalize_name(&"x".repeat(201), "题库名称").is_err());
    assert!(normalize_tag_name(&"x".repeat(101)).is_err());
    assert_eq!(
        normalize_optional_text(Some("  "), "描述", 10_000).expect("empty"),
        None
    );
    assert!(normalize_optional_text(Some(&"x".repeat(10_001)), "描述", 10_000).is_err());
}

#[test]
fn version_snapshots_ignore_relation_names_and_order_but_detect_content_changes() {
    let base = base_snapshot();
    let mut equivalent = base.clone();
    equivalent.knowledge_points.reverse();
    for point in &mut equivalent.knowledge_points {
        point.name = format!("renamed {}", point.name);
    }
    equivalent.tags.reverse();
    for tag in &mut equivalent.tags {
        tag.name = format!("renamed {}", tag.name);
    }
    assert!(base.content_matches(&equivalent));

    let mut changed_stem = base.clone();
    changed_stem.stem = "Different".to_owned();
    assert!(!base.content_matches(&changed_stem));

    let mut changed_primary = base.clone();
    changed_primary.knowledge_points[0].is_primary = false;
    changed_primary.knowledge_points[1].is_primary = true;
    assert!(!base.content_matches(&changed_primary));

    let mut changed_tag = base.clone();
    changed_tag.tags[0].id = "tag-c".to_owned();
    assert!(!base.content_matches(&changed_tag));

    let mut changed_source = base.clone();
    changed_source.source.page_numbers = vec![1];
    assert!(!base.content_matches(&changed_source));
}

#[test]
fn review_initial_status_and_transition_rules() {
    assert_eq!(
        QuestionOrigin::Manual.initial_review_status(),
        ReviewStatus::Approved
    );
    assert_eq!(
        QuestionOrigin::Import.initial_review_status(),
        ReviewStatus::Approved
    );
    assert_eq!(
        QuestionOrigin::Ai.initial_review_status(),
        ReviewStatus::PendingReview
    );
    assert!(ReviewStatus::PendingReview.can_review());
    assert!(!ReviewStatus::Approved.can_review());
    assert!(!ReviewStatus::Rejected.can_review());

    assert_eq!(
        ReviewStatus::PendingReview
            .transition(ReviewAction::Confirm, None)
            .expect("confirm"),
        ReviewStatus::Approved
    );
    assert_eq!(
        ReviewStatus::PendingReview
            .transition(ReviewAction::Reject, Some("  reason  "))
            .expect("reject"),
        ReviewStatus::Rejected
    );
    assert!(ReviewStatus::PendingReview
        .transition(ReviewAction::Reject, None)
        .is_err());
    assert!(ReviewStatus::PendingReview
        .transition(ReviewAction::Reject, Some("   "))
        .is_err());
    assert!(ReviewStatus::PendingReview
        .transition(ReviewAction::Reject, Some(&"x".repeat(2001)))
        .is_err());
    assert!(ReviewStatus::Approved
        .transition(ReviewAction::Confirm, None)
        .is_err());
    assert!(ReviewStatus::Rejected
        .transition(ReviewAction::Confirm, None)
        .is_err());
    assert_eq!(
        ReviewAction::Reject
            .normalize_reason(Some("  reason  "))
            .expect("reason"),
        Some("reason".to_owned())
    );
    assert_eq!(
        ReviewAction::Confirm
            .normalize_reason(Some("ignored"))
            .expect("confirm reason"),
        None
    );
}

#[test]
fn enum_string_conversions_roundtrip() {
    macro_rules! assert_roundtrip {
        ($type:ty, $values:expr) => {
            for value in $values {
                let text = value.as_str();
                assert_eq!(<$type>::parse(text), Some(value), "roundtrip {text}");
            }
        };
    }

    assert_roundtrip!(BankStatus, [BankStatus::Active, BankStatus::Archived]);
    assert_roundtrip!(
        KnowledgeOrigin,
        [
            KnowledgeOrigin::Manual,
            KnowledgeOrigin::Ai,
            KnowledgeOrigin::Import
        ]
    );
    assert_roundtrip!(
        KnowledgeStatus,
        [
            KnowledgeStatus::Active,
            KnowledgeStatus::Merged,
            KnowledgeStatus::Archived
        ]
    );
    assert_roundtrip!(
        QuestionType,
        [
            QuestionType::SingleChoice,
            QuestionType::MultipleChoice,
            QuestionType::TrueFalse,
            QuestionType::FillBlank,
            QuestionType::ShortAnswer,
            QuestionType::Calculation,
            QuestionType::Comprehensive
        ]
    );
    assert_roundtrip!(
        Difficulty,
        [Difficulty::Easy, Difficulty::Medium, Difficulty::Hard]
    );
    assert_roundtrip!(
        ReviewStatus,
        [
            ReviewStatus::PendingReview,
            ReviewStatus::Approved,
            ReviewStatus::Rejected
        ]
    );
    assert_roundtrip!(
        QuestionStatus,
        [QuestionStatus::Active, QuestionStatus::Archived]
    );
    assert_roundtrip!(
        QuestionOrigin,
        [
            QuestionOrigin::Manual,
            QuestionOrigin::Import,
            QuestionOrigin::Ai
        ]
    );
    assert_roundtrip!(
        ChangeType,
        [
            ChangeType::Create,
            ChangeType::Edit,
            ChangeType::Import,
            ChangeType::AiGenerate,
            ChangeType::Restore
        ]
    );
    assert_roundtrip!(ReviewAction, [ReviewAction::Confirm, ReviewAction::Reject]);
}
