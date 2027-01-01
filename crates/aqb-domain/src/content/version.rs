use serde::{Deserialize, Serialize};

use super::question::{
    Difficulty, NamedRef, QuestionKnowledgePoint, QuestionOption, QuestionSource, QuestionType,
    ReviewAction, ReviewStatus, ScoringPoint,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChangeType {
    Create,
    Edit,
    Import,
    AiGenerate,
    Restore,
}

impl ChangeType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Edit => "edit",
            Self::Import => "import",
            Self::AiGenerate => "ai_generate",
            Self::Restore => "restore",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "create" => Some(Self::Create),
            "edit" => Some(Self::Edit),
            "import" => Some(Self::Import),
            "ai_generate" => Some(Self::AiGenerate),
            "restore" => Some(Self::Restore),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct QuestionVersionSnapshot {
    pub snapshot_version: i64,
    pub bank_id: String,
    pub category_id: Option<String>,
    #[serde(rename = "type")]
    pub question_type: QuestionType,
    pub stem: String,
    pub options: Vec<QuestionOption>,
    pub answer_json: Option<serde_json::Value>,
    pub reference_answer: Option<String>,
    pub explanation: Option<String>,
    pub difficulty: Difficulty,
    pub default_score: f64,
    pub scoring_rubric: Vec<ScoringPoint>,
    pub knowledge_points: Vec<QuestionKnowledgePoint>,
    pub tags: Vec<NamedRef>,
    pub source: QuestionSource,
}

impl QuestionVersionSnapshot {
    /// Compare the effective question content, ignoring display-only relation
    /// names and relation ordering. This keeps tag/KP renames and relation
    /// reordering from creating spurious versions.
    pub fn content_matches(&self, other: &Self) -> bool {
        self.bank_id == other.bank_id
            && self.category_id == other.category_id
            && self.question_type == other.question_type
            && self.stem == other.stem
            && self.options == other.options
            && self.answer_json == other.answer_json
            && self.reference_answer == other.reference_answer
            && self.explanation == other.explanation
            && self.difficulty == other.difficulty
            && self.default_score == other.default_score
            && self.scoring_rubric == other.scoring_rubric
            && self.source == other.source
            && knowledge_point_key(self) == knowledge_point_key(other)
            && tag_key(self) == tag_key(other)
    }
}

fn knowledge_point_key(snapshot: &QuestionVersionSnapshot) -> Vec<(String, bool)> {
    let mut key: Vec<(String, bool)> = snapshot
        .knowledge_points
        .iter()
        .map(|point| (point.id.clone(), point.is_primary))
        .collect();
    key.sort();
    key
}

fn tag_key(snapshot: &QuestionVersionSnapshot) -> Vec<String> {
    let mut key: Vec<String> = snapshot.tags.iter().map(|tag| tag.id.clone()).collect();
    key.sort();
    key
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct QuestionVersion {
    pub id: String,
    pub question_id: String,
    pub version_no: i64,
    pub snapshot: QuestionVersionSnapshot,
    pub snapshot_version: i64,
    pub change_type: ChangeType,
    pub change_note: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct QuestionReviewEvent {
    pub id: String,
    pub question_id: String,
    pub action: ReviewAction,
    pub from_status: ReviewStatus,
    pub to_status: ReviewStatus,
    pub reason: Option<String>,
    pub created_at: i64,
}
