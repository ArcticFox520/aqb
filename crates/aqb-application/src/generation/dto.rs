use aqb_domain::content::{Difficulty, QuestionType};
use aqb_domain::{GenerationStatus, GenerationTaskType};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone)]
pub struct GenerationConfig {
    pub default_count: i64,
    pub default_types: Vec<QuestionType>,
    pub default_difficulty: Difficulty,
    pub chunk_max_chars: usize,
}

impl Default for GenerationConfig {
    fn default() -> Self {
        Self {
            default_count: 10,
            default_types: vec![
                QuestionType::SingleChoice,
                QuestionType::MultipleChoice,
                QuestionType::TrueFalse,
                QuestionType::ShortAnswer,
            ],
            default_difficulty: Difficulty::Medium,
            chunk_max_chars: 12_000,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CreateKnowledgeExtraction {
    pub bank_id: String,
    pub document_id: String,
    pub page_from: Option<i64>,
    pub page_to: Option<i64>,
    pub model_id: Option<String>,
    pub instructions: Option<String>,
    pub idempotency_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CreateGeneration {
    pub bank_id: String,
    pub document_id: Option<String>,
    pub knowledge_point_ids: Vec<String>,
    pub category_id: Option<String>,
    pub count: Option<i64>,
    pub question_types: Option<Vec<QuestionType>>,
    pub difficulty: Option<Difficulty>,
    pub model_id: Option<String>,
    pub instructions: Option<String>,
    pub auto_extract_knowledge: bool,
    pub idempotency_key: Option<String>,
}

impl Default for CreateGeneration {
    fn default() -> Self {
        Self {
            bank_id: String::new(),
            document_id: None,
            knowledge_point_ids: Vec::new(),
            category_id: None,
            count: None,
            question_types: None,
            difficulty: None,
            model_id: None,
            instructions: None,
            auto_extract_knowledge: true,
            idempotency_key: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateGenerationResult {
    pub generation_id: String,
    pub job_id: String,
    pub created: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GenerationFilter {
    pub task_type: Option<GenerationTaskType>,
    pub status: Option<GenerationStatus>,
    pub bank_id: Option<String>,
    pub document_id: Option<String>,
    pub page: i64,
    pub page_size: i64,
}

impl Default for GenerationFilter {
    fn default() -> Self {
        Self {
            task_type: None,
            status: None,
            bank_id: None,
            document_id: None,
            page: 1,
            page_size: 20,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenerationCounts {
    pub total: i64,
    pub pending_review: i64,
    pub approved: i64,
    pub rejected: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedKnowledgePoint {
    pub name: String,
    pub description: Option<String>,
    pub page_numbers: Vec<i64>,
    pub source_excerpt: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgePointSummary {
    pub id: String,
    pub name: String,
    pub created: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnowledgePointUpsertSummary {
    pub created: usize,
    pub existing: usize,
    pub points: Vec<KnowledgePointSummary>,
}
