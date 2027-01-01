use std::cmp::Ordering;
use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::content::{Difficulty, QuestionType};

use super::model::PracticeMode;

#[derive(Debug, Clone, PartialEq)]
pub struct QuestionCandidate {
    pub id: String,
    pub bank_id: String,
    pub category_id: Option<String>,
    pub category_sort_order: Option<i64>,
    pub created_at: i64,
    pub question_type: QuestionType,
    pub difficulty: Difficulty,
    pub default_score: f64,
    pub knowledge_point_ids: Vec<String>,
    pub is_favorite: bool,
    pub is_wrong_unmastered: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SelectionRequest {
    pub mode: PracticeMode,
    pub bank_id: Option<String>,
    pub category_ids: Vec<String>,
    pub knowledge_point_ids: Vec<String>,
    pub types: Vec<QuestionType>,
    pub difficulties: Vec<Difficulty>,
    pub count: i64,
    pub question_ids: Vec<String>,
    pub random_seed: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SelectionOutcome {
    pub valid: bool,
    pub available: i64,
    pub requested: i64,
    pub selected: Vec<QuestionCandidate>,
    pub missing_question_ids: Vec<String>,
    pub shortage: bool,
    pub random_seed: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionError {
    InvalidCount,
    MissingKnowledgePoints,
    MissingDifficulties,
    MissingTypes,
    MissingQuestionIds,
}

pub struct SeededRng {
    state: u64,
}

impl SeededRng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut value = self.state;
        value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        value ^ (value >> 31)
    }

    fn bounded(&mut self, upper: usize) -> usize {
        (self.next_u64() % upper as u64) as usize
    }
}

pub fn select_questions(
    request: &SelectionRequest,
    candidates: &[QuestionCandidate],
) -> Result<SelectionOutcome, SelectionError> {
    let custom = request.mode == PracticeMode::Custom;
    if !custom && !(1..=500).contains(&request.count) {
        return Err(SelectionError::InvalidCount);
    }
    if request.mode == PracticeMode::Knowledge && request.knowledge_point_ids.is_empty() {
        return Err(SelectionError::MissingKnowledgePoints);
    }
    if request.mode == PracticeMode::Difficulty && request.difficulties.is_empty() {
        return Err(SelectionError::MissingDifficulties);
    }
    if request.mode == PracticeMode::Type && request.types.is_empty() {
        return Err(SelectionError::MissingTypes);
    }
    if custom && request.question_ids.is_empty() {
        return Err(SelectionError::MissingQuestionIds);
    }

    let category_ids: HashSet<&str> = request.category_ids.iter().map(String::as_str).collect();
    let knowledge_point_ids: HashSet<&str> = request
        .knowledge_point_ids
        .iter()
        .map(String::as_str)
        .collect();
    let mut filtered: Vec<QuestionCandidate> = candidates
        .iter()
        .filter(|candidate| {
            request
                .bank_id
                .as_deref()
                .is_none_or(|bank_id| candidate.bank_id == bank_id)
                && (category_ids.is_empty()
                    || candidate
                        .category_id
                        .as_deref()
                        .is_some_and(|id| category_ids.contains(id)))
                && (knowledge_point_ids.is_empty()
                    || candidate
                        .knowledge_point_ids
                        .iter()
                        .any(|id| knowledge_point_ids.contains(id.as_str())))
                && (request.types.is_empty() || request.types.contains(&candidate.question_type))
                && (request.difficulties.is_empty()
                    || request.difficulties.contains(&candidate.difficulty))
                && (request.mode != PracticeMode::Wrong || candidate.is_wrong_unmastered)
                && (request.mode != PracticeMode::Favorite || candidate.is_favorite)
        })
        .cloned()
        .collect();

    if custom {
        let available_by_id: HashSet<&str> = filtered.iter().map(|item| item.id.as_str()).collect();
        let mut requested_ids = Vec::new();
        let mut seen = HashSet::new();
        for id in &request.question_ids {
            if seen.insert(id.as_str()) {
                requested_ids.push(id.clone());
            }
        }
        let missing: Vec<String> = requested_ids
            .iter()
            .filter(|id| !available_by_id.contains(id.as_str()))
            .cloned()
            .collect();
        let selected: Vec<QuestionCandidate> = requested_ids
            .iter()
            .filter_map(|id| {
                filtered
                    .iter()
                    .find(|candidate| &candidate.id == id)
                    .cloned()
            })
            .collect();
        return Ok(SelectionOutcome {
            valid: missing.is_empty(),
            available: selected.len() as i64,
            requested: requested_ids.len() as i64,
            selected,
            missing_question_ids: missing,
            shortage: false,
            random_seed: None,
        });
    }

    if request.mode == PracticeMode::Sequential {
        filtered.sort_by(|left, right| {
            left.bank_id
                .cmp(&right.bank_id)
                .then_with(|| {
                    left.category_sort_order
                        .unwrap_or(i64::MAX)
                        .cmp(&right.category_sort_order.unwrap_or(i64::MAX))
                })
                .then_with(|| match (&left.category_id, &right.category_id) {
                    (Some(left), Some(right)) => left.cmp(right),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => Ordering::Equal,
                })
                .then_with(|| left.created_at.cmp(&right.created_at))
                .then_with(|| left.id.cmp(&right.id))
        });
    } else {
        filtered.sort_by(|left, right| {
            left.created_at
                .cmp(&right.created_at)
                .then_with(|| left.id.cmp(&right.id))
        });
        if request.mode == PracticeMode::Random {
            let mut rng = SeededRng::new(request.random_seed.unwrap_or(0));
            for index in (1..filtered.len()).rev() {
                let swap = rng.bounded(index + 1);
                filtered.swap(index, swap);
            }
        }
    }

    let available = filtered.len() as i64;
    let requested = request.count;
    let shortage = available < requested;
    let selected = filtered
        .into_iter()
        .take(requested.max(0) as usize)
        .collect::<Vec<_>>();
    Ok(SelectionOutcome {
        valid: !shortage,
        available,
        requested,
        selected,
        missing_question_ids: Vec::new(),
        shortage,
        random_seed: if request.mode == PracticeMode::Random {
            Some(request.random_seed.unwrap_or(0))
        } else {
            None
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::{Difficulty, QuestionType};

    #[allow(clippy::too_many_arguments)]
    fn candidate(
        id: &str,
        bank_id: &str,
        category_id: Option<&str>,
        category_sort_order: Option<i64>,
        created_at: i64,
        question_type: QuestionType,
        difficulty: Difficulty,
        knowledge_point_ids: &[&str],
    ) -> QuestionCandidate {
        QuestionCandidate {
            id: id.to_owned(),
            bank_id: bank_id.to_owned(),
            category_id: category_id.map(str::to_owned),
            category_sort_order,
            created_at,
            question_type,
            difficulty,
            default_score: 5.0,
            knowledge_point_ids: knowledge_point_ids
                .iter()
                .map(|id| (*id).to_owned())
                .collect(),
            is_favorite: false,
            is_wrong_unmastered: false,
        }
    }

    fn request(mode: PracticeMode) -> SelectionRequest {
        SelectionRequest {
            mode,
            bank_id: None,
            category_ids: Vec::new(),
            knowledge_point_ids: Vec::new(),
            types: Vec::new(),
            difficulties: Vec::new(),
            count: 2,
            question_ids: Vec::new(),
            random_seed: None,
        }
    }

    fn sample() -> Vec<QuestionCandidate> {
        vec![
            candidate(
                "a",
                "bank-1",
                Some("c1"),
                Some(1),
                10,
                QuestionType::SingleChoice,
                Difficulty::Easy,
                &["k1"],
            ),
            candidate(
                "b",
                "bank-1",
                Some("c2"),
                Some(2),
                20,
                QuestionType::MultipleChoice,
                Difficulty::Hard,
                &["k2"],
            ),
            candidate(
                "c",
                "bank-2",
                Some("c3"),
                Some(1),
                30,
                QuestionType::SingleChoice,
                Difficulty::Easy,
                &["k1"],
            ),
            candidate(
                "d",
                "bank-1",
                Some("c1"),
                Some(1),
                40,
                QuestionType::ShortAnswer,
                Difficulty::Medium,
                &["k3"],
            ),
        ]
    }

    #[test]
    fn filters_by_bank_category_knowledge_type_and_difficulty() {
        let mut candidates = sample();
        candidates[0].is_favorite = true;
        candidates[1].is_wrong_unmastered = true;
        candidates[2].is_favorite = true;
        candidates[3].is_wrong_unmastered = true;

        let mut req = request(PracticeMode::Knowledge);
        req.bank_id = Some("bank-1".to_owned());
        req.category_ids = vec!["c1".to_owned()];
        req.knowledge_point_ids = vec!["k1".to_owned()];
        req.types = vec![QuestionType::SingleChoice];
        req.difficulties = vec![Difficulty::Easy];
        req.count = 1;
        let outcome = select_questions(&req, &candidates).expect("selection");
        assert!(outcome.valid);
        assert_eq!(outcome.available, 1);
        assert_eq!(outcome.selected[0].id, "a");

        let mut favorite = request(PracticeMode::Favorite);
        favorite.count = 5;
        let outcome = select_questions(&favorite, &candidates).expect("favorites");
        assert_eq!(
            outcome
                .selected
                .iter()
                .map(|q| q.id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "c"]
        );

        let mut wrong = request(PracticeMode::Wrong);
        wrong.count = 5;
        let outcome = select_questions(&wrong, &candidates).expect("wrong");
        assert_eq!(
            outcome
                .selected
                .iter()
                .map(|q| q.id.as_str())
                .collect::<Vec<_>>(),
            vec!["b", "d"]
        );

        let mut typed = request(PracticeMode::Type);
        typed.types = vec![QuestionType::SingleChoice];
        typed.count = 5;
        let outcome = select_questions(&typed, &candidates).expect("type");
        assert_eq!(
            outcome
                .selected
                .iter()
                .map(|q| q.id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "c"]
        );

        let mut difficulty = request(PracticeMode::Difficulty);
        difficulty.difficulties = vec![Difficulty::Hard];
        difficulty.count = 5;
        let outcome = select_questions(&difficulty, &candidates).expect("difficulty");
        assert_eq!(
            outcome
                .selected
                .iter()
                .map(|q| q.id.as_str())
                .collect::<Vec<_>>(),
            vec!["b"]
        );
    }

    #[test]
    fn non_custom_shortage_is_reported_without_padding() {
        let req = SelectionRequest {
            count: 5,
            ..request(PracticeMode::Sequential)
        };
        let outcome = select_questions(&req, &sample()).expect("selection");
        assert!(!outcome.valid);
        assert!(outcome.shortage);
        assert_eq!(outcome.available, 4);
        assert_eq!(outcome.requested, 5);
        assert_eq!(outcome.selected.len(), 4);
    }

    #[test]
    fn sequential_orders_by_bank_category_and_creation() {
        let candidates = vec![
            candidate(
                "b2",
                "bank-1",
                Some("c2"),
                Some(2),
                1,
                QuestionType::SingleChoice,
                Difficulty::Easy,
                &[],
            ),
            candidate(
                "b1",
                "bank-1",
                Some("c1"),
                Some(1),
                2,
                QuestionType::SingleChoice,
                Difficulty::Easy,
                &[],
            ),
            candidate(
                "none",
                "bank-1",
                None,
                None,
                0,
                QuestionType::SingleChoice,
                Difficulty::Easy,
                &[],
            ),
            candidate(
                "other-bank",
                "bank-2",
                Some("c0"),
                Some(0),
                0,
                QuestionType::SingleChoice,
                Difficulty::Easy,
                &[],
            ),
        ];
        let mut req = request(PracticeMode::Sequential);
        req.count = 10;
        let outcome = select_questions(&req, &candidates).expect("selection");
        assert_eq!(
            outcome
                .selected
                .iter()
                .map(|q| q.id.as_str())
                .collect::<Vec<_>>(),
            vec!["b1", "b2", "none", "other-bank"]
        );
    }

    #[test]
    fn random_is_reproducible_and_only_random_shuffles() {
        let candidates = (0..12)
            .map(|index| {
                candidate(
                    &format!("q{index:02}"),
                    "bank-1",
                    Some("c1"),
                    Some(1),
                    index,
                    QuestionType::SingleChoice,
                    Difficulty::Easy,
                    &[],
                )
            })
            .collect::<Vec<_>>();

        let mut first = request(PracticeMode::Random);
        first.count = 12;
        first.random_seed = Some(1);
        let mut second = request(PracticeMode::Random);
        second.count = 12;
        second.random_seed = Some(1);
        let mut different = request(PracticeMode::Random);
        different.count = 12;
        different.random_seed = Some(2);

        let first_out = select_questions(&first, &candidates).expect("first");
        let second_out = select_questions(&second, &candidates).expect("second");
        let different_out = select_questions(&different, &candidates).expect("different");
        let ids = |outcome: &SelectionOutcome| {
            outcome
                .selected
                .iter()
                .map(|q| q.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&first_out), ids(&second_out));
        assert_ne!(ids(&first_out), ids(&different_out));
        assert_eq!(first_out.random_seed, Some(1));

        let mut typed = request(PracticeMode::Type);
        typed.types = vec![QuestionType::SingleChoice];
        typed.count = 12;
        typed.random_seed = Some(1);
        let mut typed_other = request(PracticeMode::Type);
        typed_other.types = vec![QuestionType::SingleChoice];
        typed_other.count = 12;
        typed_other.random_seed = Some(2);
        let typed_out = select_questions(&typed, &candidates).expect("typed");
        let typed_other_out = select_questions(&typed_other, &candidates).expect("typed other");
        assert_eq!(ids(&typed_out), ids(&typed_other_out));
        assert_eq!(
            ids(&typed_out),
            (0..12)
                .map(|index| format!("q{index:02}"))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn custom_keeps_request_order_deduplicates_and_ignores_count() {
        let mut req = request(PracticeMode::Custom);
        req.count = 1;
        req.question_ids = vec![
            "d".to_owned(),
            "a".to_owned(),
            "d".to_owned(),
            "missing".to_owned(),
        ];
        let outcome = select_questions(&req, &sample()).expect("custom");
        assert!(!outcome.valid);
        assert_eq!(outcome.selected.len(), 2);
        assert_eq!(
            outcome
                .selected
                .iter()
                .map(|q| q.id.as_str())
                .collect::<Vec<_>>(),
            vec!["d", "a"]
        );
        assert_eq!(outcome.missing_question_ids, vec!["missing"]);
        assert_eq!(outcome.available, 2);
        assert_eq!(outcome.requested, 3);

        req.question_ids = vec!["a".to_owned(), "d".to_owned()];
        let outcome = select_questions(&req, &sample()).expect("custom valid");
        assert!(outcome.valid);
        assert_eq!(outcome.selected.len(), 2);
    }

    #[test]
    fn custom_respects_other_filters() {
        let mut req = request(PracticeMode::Custom);
        req.bank_id = Some("bank-1".to_owned());
        req.question_ids = vec!["a".to_owned(), "c".to_owned()];
        let outcome = select_questions(&req, &sample()).expect("custom");
        assert!(!outcome.valid);
        assert_eq!(
            outcome
                .selected
                .iter()
                .map(|q| q.id.as_str())
                .collect::<Vec<_>>(),
            vec!["a"]
        );
        assert_eq!(outcome.missing_question_ids, vec!["c"]);
    }

    #[test]
    fn required_filters_and_count_are_validated() {
        assert_eq!(
            select_questions(&request(PracticeMode::Knowledge), &sample()),
            Err(SelectionError::MissingKnowledgePoints)
        );
        assert_eq!(
            select_questions(&request(PracticeMode::Difficulty), &sample()),
            Err(SelectionError::MissingDifficulties)
        );
        assert_eq!(
            select_questions(&request(PracticeMode::Type), &sample()),
            Err(SelectionError::MissingTypes)
        );
        assert_eq!(
            select_questions(&request(PracticeMode::Custom), &sample()),
            Err(SelectionError::MissingQuestionIds)
        );

        let mut zero = request(PracticeMode::Sequential);
        zero.count = 0;
        assert_eq!(
            select_questions(&zero, &sample()),
            Err(SelectionError::InvalidCount)
        );
        let mut too_many = request(PracticeMode::Sequential);
        too_many.count = 501;
        assert_eq!(
            select_questions(&too_many, &sample()),
            Err(SelectionError::InvalidCount)
        );

        let mut custom = request(PracticeMode::Custom);
        custom.count = 0;
        custom.question_ids = vec!["a".to_owned()];
        assert!(select_questions(&custom, &sample()).is_ok());
    }

    #[test]
    fn seeded_rng_is_stable_and_does_not_modify_inputs() {
        let mut first = SeededRng::new(7);
        let mut second = SeededRng::new(7);
        assert_eq!(first.next_u64(), second.next_u64());
        assert_eq!(first.next_u64(), second.next_u64());

        let candidates = sample();
        let before = candidates.clone();
        let outcome =
            select_questions(&request(PracticeMode::Favorite), &candidates).expect("selection");
        assert!(!outcome.valid);
        assert_eq!(candidates, before);
    }
}
