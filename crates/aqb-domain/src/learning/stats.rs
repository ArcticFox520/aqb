use crate::content::QuestionType;

pub fn is_correct(
    question_type: QuestionType,
    final_score: f64,
    max_score: f64,
    subjective_threshold: f64,
) -> bool {
    if !final_score.is_finite()
        || !max_score.is_finite()
        || max_score <= 0.0
        || !subjective_threshold.is_finite()
    {
        return false;
    }
    if question_type.is_subjective() {
        final_score / max_score + 1e-9 >= subjective_threshold
    } else {
        final_score + 1e-9 >= max_score
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::QuestionType;

    #[test]
    fn correctness_uses_full_score_for_objective_and_threshold_for_subjective() {
        assert!(is_correct(QuestionType::SingleChoice, 5.0, 5.0, 0.6));
        assert!(!is_correct(QuestionType::SingleChoice, 4.99, 5.0, 0.6));
        assert!(!is_correct(QuestionType::FillBlank, 2.5, 5.0, 0.6));
        assert!(!is_correct(QuestionType::MultipleChoice, 0.0, 5.0, 0.6));

        assert!(is_correct(QuestionType::ShortAnswer, 3.0, 5.0, 0.6));
        assert!(!is_correct(QuestionType::ShortAnswer, 2.99, 5.0, 0.6));
        assert!(is_correct(QuestionType::Calculation, 0.6, 1.0, 0.6));
        assert!(!is_correct(QuestionType::Comprehensive, 0.59, 1.0, 0.6));
    }

    #[test]
    fn correctness_is_false_for_invalid_max_scores() {
        assert!(!is_correct(QuestionType::SingleChoice, 0.0, 0.0, 0.6));
        assert!(!is_correct(QuestionType::ShortAnswer, 0.0, 0.0, 0.6));
    }
}
