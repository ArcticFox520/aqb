use super::model::ReviewScheduleStatus;

pub const INITIAL_INTERVAL_DAYS: f64 = 1.0;
pub const EASE_DEFAULT: f64 = 2.5;
pub const MIN_EASE: f64 = 1.3;
pub const MASTERED_INTERVAL_DAYS: f64 = 21.0;
pub const DAY_MS: i64 = 86_400_000;

#[derive(Debug, Clone, PartialEq)]
pub struct ReviewState {
    pub interval_days: f64,
    pub ease_factor: f64,
    pub repetitions: i64,
    pub lapses: i64,
    pub mastery_level: i64,
    pub status: ReviewScheduleStatus,
    pub manual_mastered: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReviewResult {
    pub interval_days: f64,
    pub ease_factor: f64,
    pub repetitions: i64,
    pub lapses: i64,
    pub mastery_level: i64,
    pub status: ReviewScheduleStatus,
    pub due_at: i64,
    pub manual_mastered: bool,
}

impl ReviewResult {
    pub fn state(&self) -> ReviewState {
        ReviewState {
            interval_days: self.interval_days,
            ease_factor: self.ease_factor,
            repetitions: self.repetitions,
            lapses: self.lapses,
            mastery_level: self.mastery_level,
            status: self.status,
            manual_mastered: self.manual_mastered,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReviewInput {
    pub quality: i64,
    pub confirmed_at: i64,
    pub review_eligible: bool,
}

fn round6(value: f64) -> f64 {
    (value * 1_000_000.0).round() / 1_000_000.0
}

pub fn quality_for_ratio(ratio: f64) -> i64 {
    if ratio >= 0.9 {
        5
    } else if ratio >= 0.75 {
        4
    } else if ratio >= 0.5 {
        3
    } else if ratio >= 0.25 {
        2
    } else {
        1
    }
}

fn initial_result(at: i64) -> ReviewResult {
    ReviewResult {
        interval_days: 0.0,
        ease_factor: EASE_DEFAULT,
        repetitions: 0,
        lapses: 0,
        mastery_level: 0,
        status: ReviewScheduleStatus::Active,
        due_at: at,
        manual_mastered: false,
    }
}

pub fn schedule_review(state: Option<ReviewState>, quality: i64, at: i64) -> ReviewResult {
    let quality = quality.clamp(0, 5);
    let paused = state
        .as_ref()
        .is_some_and(|state| state.status == ReviewScheduleStatus::Paused);
    let manual_before = state.as_ref().is_some_and(|state| state.manual_mastered);
    let ease = state
        .as_ref()
        .map(|state| state.ease_factor)
        .unwrap_or(EASE_DEFAULT);
    let repetitions = state.as_ref().map(|state| state.repetitions).unwrap_or(0);
    let lapses = state.as_ref().map(|state| state.lapses).unwrap_or(0);
    let interval = state
        .as_ref()
        .map(|state| state.interval_days)
        .unwrap_or(0.0);

    let ease =
        (ease + 0.1 - (5 - quality) as f64 * (0.08 + (5 - quality) as f64 * 0.02)).max(MIN_EASE);
    let (repetitions, lapses, interval) = if quality < 3 {
        (0, lapses + 1, INITIAL_INTERVAL_DAYS)
    } else {
        let repetitions = repetitions + 1;
        let interval = if repetitions == 1 {
            INITIAL_INTERVAL_DAYS
        } else if repetitions == 2 {
            6.0
        } else {
            interval.max(0.0) * ease
        };
        (repetitions, lapses, interval)
    };
    let manual_mastered = manual_before && quality >= 3;
    let base_status = if quality < 3 || interval < MASTERED_INTERVAL_DAYS {
        ReviewScheduleStatus::Active
    } else {
        ReviewScheduleStatus::Mastered
    };
    let status = if paused {
        ReviewScheduleStatus::Paused
    } else if manual_mastered {
        ReviewScheduleStatus::Mastered
    } else {
        base_status
    };
    let due_at = at.saturating_add((interval * DAY_MS as f64).round() as i64);
    ReviewResult {
        interval_days: round6(interval),
        ease_factor: round6(ease),
        repetitions,
        lapses,
        mastery_level: quality,
        status,
        due_at,
        manual_mastered,
    }
}

pub fn recompute_review(
    inputs: &[ReviewInput],
    paused: bool,
    manual_mastered: bool,
    at: i64,
) -> ReviewResult {
    let mut eligible = inputs
        .iter()
        .filter(|input| input.review_eligible)
        .collect::<Vec<_>>();
    eligible.sort_by_key(|input| input.confirmed_at);

    let mut state: Option<ReviewState> = None;
    let mut last: Option<ReviewResult> = None;
    for input in eligible {
        let result = schedule_review(state, input.quality, input.confirmed_at);
        state = Some(result.state());
        last = Some(result);
    }
    let mut result = last.unwrap_or_else(|| initial_result(at));
    result.manual_mastered = manual_mastered;
    result.status = if paused {
        ReviewScheduleStatus::Paused
    } else if manual_mastered {
        ReviewScheduleStatus::Mastered
    } else {
        result.status
    };
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learning::model::ReviewScheduleStatus;

    const DAY_MS: i64 = 86_400_000;

    fn state(
        interval_days: f64,
        ease_factor: f64,
        repetitions: i64,
        lapses: i64,
        mastery_level: i64,
        status: ReviewScheduleStatus,
        manual_mastered: bool,
    ) -> ReviewState {
        ReviewState {
            interval_days,
            ease_factor,
            repetitions,
            lapses,
            mastery_level,
            status,
            manual_mastered,
        }
    }

    fn input(quality: i64, confirmed_at: i64, review_eligible: bool) -> ReviewInput {
        ReviewInput {
            quality,
            confirmed_at,
            review_eligible,
        }
    }

    #[test]
    fn quality_mapping_matches_ratio_boundaries() {
        assert_eq!(quality_for_ratio(1.0), 5);
        assert_eq!(quality_for_ratio(0.9), 5);
        assert_eq!(quality_for_ratio(0.899999), 4);
        assert_eq!(quality_for_ratio(0.75), 4);
        assert_eq!(quality_for_ratio(0.749999), 3);
        assert_eq!(quality_for_ratio(0.5), 3);
        assert_eq!(quality_for_ratio(0.499999), 2);
        assert_eq!(quality_for_ratio(0.25), 2);
        assert_eq!(quality_for_ratio(0.249999), 1);
        assert_eq!(quality_for_ratio(0.0), 1);
        assert_eq!(quality_for_ratio(-1.0), 1);
    }

    #[test]
    fn schedule_follows_the_reference_sequence() {
        let at = 1_000_000;
        let first = schedule_review(None, 5, at);
        assert_eq!(first.interval_days, 1.0);
        assert_eq!(first.ease_factor, 2.6);
        assert_eq!(first.repetitions, 1);
        assert_eq!(first.lapses, 0);
        assert_eq!(first.mastery_level, 5);
        assert_eq!(first.status, ReviewScheduleStatus::Active);
        assert_eq!(first.due_at, at + DAY_MS);
        assert!(!first.manual_mastered);

        let second = schedule_review(Some(first.state()), 5, at + DAY_MS);
        assert_eq!(second.interval_days, 6.0);
        assert_eq!(second.ease_factor, 2.7);
        assert_eq!(second.repetitions, 2);
        assert_eq!(second.status, ReviewScheduleStatus::Active);
        assert_eq!(second.due_at, at + DAY_MS + 6 * DAY_MS);

        let third = schedule_review(Some(second.state()), 5, at + 7 * DAY_MS);
        assert_eq!(third.interval_days, 16.8);
        assert_eq!(third.ease_factor, 2.8);
        assert_eq!(third.repetitions, 3);
        assert_eq!(third.status, ReviewScheduleStatus::Active);

        let fourth = schedule_review(Some(third.state()), 5, at + 23 * DAY_MS);
        assert_eq!(fourth.interval_days, 48.72);
        assert_eq!(fourth.ease_factor, 2.9);
        assert_eq!(fourth.repetitions, 4);
        assert_eq!(fourth.status, ReviewScheduleStatus::Mastered);

        let lapse = schedule_review(Some(fourth.state()), 2, at + 24 * DAY_MS);
        assert_eq!(lapse.interval_days, 1.0);
        assert_eq!(lapse.ease_factor, 2.58);
        assert_eq!(lapse.repetitions, 0);
        assert_eq!(lapse.lapses, 1);
        assert_eq!(lapse.mastery_level, 2);
        assert_eq!(lapse.status, ReviewScheduleStatus::Active);
        assert_eq!(lapse.due_at, at + 25 * DAY_MS);
    }

    #[test]
    fn manual_mastery_survives_correct_reviews_and_clears_on_wrong() {
        let manual = state(6.0, 2.7, 2, 0, 5, ReviewScheduleStatus::Mastered, true);
        let correct = schedule_review(Some(manual.clone()), 5, 1_000);
        assert_eq!(correct.status, ReviewScheduleStatus::Mastered);
        assert!(correct.manual_mastered);

        let wrong = schedule_review(Some(manual.clone()), 2, 1_000);
        assert_eq!(wrong.status, ReviewScheduleStatus::Active);
        assert!(!wrong.manual_mastered);

        let paused = state(6.0, 2.7, 2, 0, 5, ReviewScheduleStatus::Paused, true);
        let paused_correct = schedule_review(Some(paused.clone()), 5, 1_000);
        assert_eq!(paused_correct.status, ReviewScheduleStatus::Paused);
        assert!(paused_correct.manual_mastered);
        let paused_wrong = schedule_review(Some(paused), 2, 1_000);
        assert_eq!(paused_wrong.status, ReviewScheduleStatus::Paused);
        assert!(!paused_wrong.manual_mastered);
    }

    #[test]
    fn ease_is_clamped_and_quality_is_clamped() {
        let low = state(1.0, 1.3, 0, 0, 1, ReviewScheduleStatus::Active, false);
        let result = schedule_review(Some(low), 0, 500);
        assert_eq!(result.ease_factor, 1.3);
        assert_eq!(result.interval_days, 1.0);
        assert_eq!(result.mastery_level, 0);
        assert_eq!(result.due_at, 500 + DAY_MS);

        let high = schedule_review(None, 99, 500);
        assert_eq!(high.mastery_level, 5);
        assert_eq!(high.ease_factor, 2.6);
    }

    #[test]
    fn recompute_replays_eligible_inputs_in_confirmed_order() {
        let inputs = vec![
            input(2, 2_000, true),
            input(5, 1_000, true),
            input(5, 3_000, false),
        ];
        let result = recompute_review(&inputs, false, false, 9_000);
        assert_eq!(result.interval_days, 1.0);
        assert_eq!(result.ease_factor, 2.28);
        assert_eq!(result.repetitions, 0);
        assert_eq!(result.lapses, 1);
        assert_eq!(result.mastery_level, 2);
        assert_eq!(result.status, ReviewScheduleStatus::Active);
        assert_eq!(result.due_at, 2_000 + DAY_MS);

        let paused = recompute_review(&inputs, true, false, 9_000);
        assert_eq!(paused.status, ReviewScheduleStatus::Paused);

        let manual = recompute_review(&[input(5, 1_000, true)], false, true, 9_000);
        assert_eq!(manual.status, ReviewScheduleStatus::Mastered);
        assert!(manual.manual_mastered);
        assert_eq!(manual.interval_days, 1.0);

        let no_input = recompute_review(&[input(5, 1_000, false)], false, false, 9_000);
        assert_eq!(no_input.interval_days, 0.0);
        assert_eq!(no_input.due_at, 9_000);
        assert_eq!(no_input.status, ReviewScheduleStatus::Active);
    }
}
