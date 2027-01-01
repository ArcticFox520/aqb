use aqb_domain::content::QuestionVersionSnapshot;
use serde_json::Value;

use super::client::{AiImagePart, AiMessage};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnowledgeChunk {
    pub chunk_index: i64,
    pub page_numbers: Vec<i64>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnowledgeExtractionPrompt {
    pub chunk: KnowledgeChunk,
    pub instructions: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerationPromptInput {
    pub count: usize,
    pub question_types: Vec<String>,
    pub difficulty: String,
    pub instructions: Option<String>,
    pub allowed_pages: Vec<i64>,
    pub allowed_knowledge_point_ids: Vec<String>,
    pub source_text: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextGradingPrompt {
    pub question: QuestionVersionSnapshot,
    pub answer_text: String,
    pub max_score: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImageGradingPrompt {
    pub question: QuestionVersionSnapshot,
    pub answer_text: String,
    pub max_score: f64,
    pub images: Vec<AiImagePart>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImageRecognitionPrompt {
    pub images: Vec<AiImagePart>,
}

pub trait AiPromptBuilder: Send + Sync {
    fn knowledge_extraction_messages(&self, prompt: &KnowledgeExtractionPrompt) -> Vec<AiMessage>;
    fn generation_messages(&self, input: &GenerationPromptInput) -> Vec<AiMessage>;
    fn text_grading_messages(&self, prompt: &TextGradingPrompt) -> Vec<AiMessage>;
    fn image_grading_messages(&self, prompt: &ImageGradingPrompt) -> Vec<AiMessage>;
    fn image_recognition_messages(&self, prompt: &ImageRecognitionPrompt) -> Vec<AiMessage>;
    fn parse_json_object(&self, raw: &str) -> Result<Value, String>;
}
