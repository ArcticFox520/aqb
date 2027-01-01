use serde_json::Value;

use super::client::AiMessage;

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

pub trait AiPromptBuilder: Send + Sync {
    fn knowledge_extraction_messages(&self, prompt: &KnowledgeExtractionPrompt) -> Vec<AiMessage>;
    fn generation_messages(&self, input: &GenerationPromptInput) -> Vec<AiMessage>;
    fn parse_json_object(&self, raw: &str) -> Result<Value, String>;
}
