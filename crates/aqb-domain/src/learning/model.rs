use serde::{Deserialize, Serialize};

macro_rules! string_enum {
    ($name:ident { $($variant:ident => $value:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $value),+
                }
            }

            pub fn parse(value: &str) -> Option<Self> {
                match value {
                    $($value => Some(Self::$variant)),+,
                    _ => None,
                }
            }
        }
    };
}

string_enum!(SessionType {
    Practice => "practice",
    Review => "review",
    Exam => "exam",
});

string_enum!(SessionStatus {
    InProgress => "in_progress",
    Paused => "paused",
    Finished => "finished",
    Cancelled => "cancelled",
});

string_enum!(PracticeMode {
    Sequential => "sequential",
    Random => "random",
    Knowledge => "knowledge",
    Difficulty => "difficulty",
    Type => "type",
    Wrong => "wrong",
    Favorite => "favorite",
    Custom => "custom",
});

string_enum!(SessionMode {
    Sequential => "sequential",
    Random => "random",
    Knowledge => "knowledge",
    Difficulty => "difficulty",
    Type => "type",
    Wrong => "wrong",
    Favorite => "favorite",
    Custom => "custom",
    Due => "due",
    Manual => "manual",
    Paper => "paper",
});

impl SessionMode {
    pub fn practice_mode(self) -> Option<PracticeMode> {
        match self {
            Self::Sequential => Some(PracticeMode::Sequential),
            Self::Random => Some(PracticeMode::Random),
            Self::Knowledge => Some(PracticeMode::Knowledge),
            Self::Difficulty => Some(PracticeMode::Difficulty),
            Self::Type => Some(PracticeMode::Type),
            Self::Wrong => Some(PracticeMode::Wrong),
            Self::Favorite => Some(PracticeMode::Favorite),
            Self::Custom => Some(PracticeMode::Custom),
            Self::Due | Self::Manual | Self::Paper => None,
        }
    }
}

string_enum!(SubmissionStatus {
    Draft => "draft",
    Submitted => "submitted",
    Cancelled => "cancelled",
});

string_enum!(AnswerMode {
    Text => "text",
    Image => "image",
    Mixed => "mixed",
});

string_enum!(AnswerGradingStatus {
    Ungraded => "ungraded",
    Queued => "queued",
    Grading => "grading",
    PendingConfirmation => "pending_confirmation",
    Confirmed => "confirmed",
    Rejected => "rejected",
    Failed => "failed",
});

string_enum!(RecognitionStatus {
    None => "none",
    Pending => "pending",
    Recognized => "recognized",
    Confirmed => "confirmed",
    Failed => "failed",
});

string_enum!(RecognitionSource {
    Ocr => "ocr",
    VisionAi => "vision_ai",
});

string_enum!(GradingMethod {
    Rule => "rule",
    Ai => "ai",
});

string_enum!(GradingStatus {
    PendingConfirmation => "pending_confirmation",
    Confirmed => "confirmed",
    Rejected => "rejected",
    Superseded => "superseded",
    Failed => "failed",
});

string_enum!(ReviewScheduleStatus {
    Active => "active",
    Paused => "paused",
    Mastered => "mastered",
});

string_enum!(ExamStatus {
    Draft => "draft",
    Published => "published",
    Archived => "archived",
});

string_enum!(ExamAssemblyMode {
    Manual => "manual",
    Random => "random",
});

string_enum!(ExamAttemptStatus {
    InProgress => "in_progress",
    Submitted => "submitted",
    Confirmed => "confirmed",
    Cancelled => "cancelled",
});

string_enum!(ExamSubmitReason {
    Manual => "manual",
    Timeout => "timeout",
});

string_enum!(LearningEventType {
    GradingConfirmed => "grading_confirmed",
    GradingAdjusted => "grading_adjusted",
    GradingRejected => "grading_rejected",
});

string_enum!(ReviewEventKind {
    Initial => "initial",
    Confirm => "confirm",
    Adjust => "adjust",
    Manual => "manual",
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuestionRef {
    pub question_id: String,
    pub question_version_id: String,
    pub version_no: i64,
    pub score: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! assert_enum_round_trips {
        ($ty:ty, $($variant:ident => $value:literal),+ $(,)?) => {{
            $(
                let value = <$ty>::$variant;
                assert_eq!(value.as_str(), $value);
                assert_eq!(<$ty>::parse($value), Some(value));
                assert_eq!(
                    serde_json::to_string(&value).expect("serialize enum"),
                    format!("\"{}\"", $value)
                );
            )+
            assert!(<$ty>::parse("not_a_real_value").is_none());
        }};
    }

    #[test]
    fn learning_enums_round_trip_as_snake_case() {
        assert_enum_round_trips!(SessionType, Practice => "practice", Review => "review", Exam => "exam");
        assert_enum_round_trips!(
            SessionStatus,
            InProgress => "in_progress",
            Paused => "paused",
            Finished => "finished",
            Cancelled => "cancelled",
        );
        assert_enum_round_trips!(
            PracticeMode,
            Sequential => "sequential",
            Random => "random",
            Knowledge => "knowledge",
            Difficulty => "difficulty",
            Type => "type",
            Wrong => "wrong",
            Favorite => "favorite",
            Custom => "custom",
        );
        assert_enum_round_trips!(
            SessionMode,
            Sequential => "sequential",
            Random => "random",
            Knowledge => "knowledge",
            Difficulty => "difficulty",
            Type => "type",
            Wrong => "wrong",
            Favorite => "favorite",
            Custom => "custom",
            Due => "due",
            Manual => "manual",
            Paper => "paper",
        );
        assert_enum_round_trips!(
            SubmissionStatus,
            Draft => "draft",
            Submitted => "submitted",
            Cancelled => "cancelled",
        );
        assert_enum_round_trips!(
            AnswerMode,
            Text => "text",
            Image => "image",
            Mixed => "mixed",
        );
        assert_enum_round_trips!(
            AnswerGradingStatus,
            Ungraded => "ungraded",
            Queued => "queued",
            Grading => "grading",
            PendingConfirmation => "pending_confirmation",
            Confirmed => "confirmed",
            Rejected => "rejected",
            Failed => "failed",
        );
        assert_enum_round_trips!(
            RecognitionStatus,
            None => "none",
            Pending => "pending",
            Recognized => "recognized",
            Confirmed => "confirmed",
            Failed => "failed",
        );
        assert_enum_round_trips!(RecognitionSource, Ocr => "ocr", VisionAi => "vision_ai");
        assert_enum_round_trips!(GradingMethod, Rule => "rule", Ai => "ai");
        assert_enum_round_trips!(
            GradingStatus,
            PendingConfirmation => "pending_confirmation",
            Confirmed => "confirmed",
            Rejected => "rejected",
            Superseded => "superseded",
            Failed => "failed",
        );
        assert_enum_round_trips!(
            ReviewScheduleStatus,
            Active => "active",
            Paused => "paused",
            Mastered => "mastered",
        );
        assert_enum_round_trips!(
            ExamStatus,
            Draft => "draft",
            Published => "published",
            Archived => "archived",
        );
        assert_enum_round_trips!(ExamAssemblyMode, Manual => "manual", Random => "random");
        assert_enum_round_trips!(
            ExamAttemptStatus,
            InProgress => "in_progress",
            Submitted => "submitted",
            Confirmed => "confirmed",
            Cancelled => "cancelled",
        );
        assert_enum_round_trips!(ExamSubmitReason, Manual => "manual", Timeout => "timeout");
        assert_enum_round_trips!(
            LearningEventType,
            GradingConfirmed => "grading_confirmed",
            GradingAdjusted => "grading_adjusted",
            GradingRejected => "grading_rejected",
        );
        assert_enum_round_trips!(
            ReviewEventKind,
            Initial => "initial",
            Confirm => "confirm",
            Adjust => "adjust",
            Manual => "manual",
        );
    }

    #[test]
    fn question_ref_round_trips_through_json() {
        let reference = QuestionRef {
            question_id: "q1".to_owned(),
            question_version_id: "v1".to_owned(),
            version_no: 2,
            score: 5.0,
        };
        let raw = serde_json::to_string(&reference).expect("serialize");
        let decoded: QuestionRef = serde_json::from_str(&raw).expect("deserialize");
        assert_eq!(decoded, reference);
    }
}
