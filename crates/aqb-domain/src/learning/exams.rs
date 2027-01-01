use super::model::ExamAttemptStatus;

#[derive(Debug, Clone, PartialEq)]
pub struct ExamReconcile {
    pub status: ExamAttemptStatus,
    pub raw_score: f64,
    pub confirmed_score: f64,
    pub all_confirmed: bool,
    pub set_confirmed_at: bool,
}

fn round6(value: f64) -> f64 {
    (value * 1_000_000.0).round() / 1_000_000.0
}

pub fn reconcile_exam(
    raw_sum: f64,
    confirmed_sum: f64,
    confirmed_count: i64,
    question_count: i64,
    had_confirmed_at: bool,
) -> ExamReconcile {
    let all_confirmed = question_count > 0 && confirmed_count >= question_count;
    let status = if all_confirmed || had_confirmed_at {
        ExamAttemptStatus::Confirmed
    } else {
        ExamAttemptStatus::Submitted
    };
    ExamReconcile {
        status,
        raw_score: round6(raw_sum),
        confirmed_score: round6(confirmed_sum),
        all_confirmed,
        set_confirmed_at: all_confirmed && !had_confirmed_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learning::model::ExamAttemptStatus;

    #[test]
    fn partial_confirmation_stays_submitted() {
        let reconcile = reconcile_exam(12.0, 8.0, 2, 3, false);
        assert_eq!(reconcile.status, ExamAttemptStatus::Submitted);
        assert_eq!(reconcile.raw_score, 12.0);
        assert_eq!(reconcile.confirmed_score, 8.0);
        assert!(!reconcile.all_confirmed);
        assert!(!reconcile.set_confirmed_at);
    }

    #[test]
    fn all_confirmed_confirms_once() {
        let first = reconcile_exam(10.0, 10.0, 3, 3, false);
        assert_eq!(first.status, ExamAttemptStatus::Confirmed);
        assert!(first.all_confirmed);
        assert!(first.set_confirmed_at);
        assert_eq!(first.raw_score, 10.0);
        assert_eq!(first.confirmed_score, 10.0);

        let again = reconcile_exam(10.0, 10.0, 3, 3, true);
        assert_eq!(again.status, ExamAttemptStatus::Confirmed);
        assert!(again.all_confirmed);
        assert!(!again.set_confirmed_at);
    }

    #[test]
    fn once_confirmed_never_reverts_and_scores_round() {
        let partial = reconcile_exam(1.2345678, 0.12345678, 1, 3, true);
        assert_eq!(partial.status, ExamAttemptStatus::Confirmed);
        assert!(!partial.all_confirmed);
        assert!(!partial.set_confirmed_at);
        assert_eq!(partial.raw_score, 1.234568);
        assert_eq!(partial.confirmed_score, 0.123457);
    }

    #[test]
    fn empty_exam_is_not_confirmed() {
        let reconcile = reconcile_exam(0.0, 0.0, 0, 0, false);
        assert_eq!(reconcile.status, ExamAttemptStatus::Submitted);
        assert!(!reconcile.all_confirmed);
        assert!(!reconcile.set_confirmed_at);
    }
}
