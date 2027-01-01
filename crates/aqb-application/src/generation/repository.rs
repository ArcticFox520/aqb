// Explicit field-by-field repository ports keep the generation boundary typed.
#![allow(clippy::too_many_arguments)]

use aqb_domain::{Generation, GenerationItem, GenerationStatus, GenerationTaskType};
use async_trait::async_trait;
use serde_json::Value;

use crate::content::NewQuestionRecord;
use crate::content::Page;
use crate::jobs::JobFence;
use crate::repositories::RepositoryError;

use super::dto::{
    GenerationCounts, GenerationFilter, KnowledgePointUpsertSummary, PreparedKnowledgePoint,
};

#[derive(Debug, Clone)]
pub struct NewGeneration {
    pub id: String,
    pub task_type: GenerationTaskType,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub provider_name: Option<String>,
    pub model_name: Option<String>,
    pub bank_id: Option<String>,
    pub document_id: Option<String>,
    pub params: Value,
}

#[derive(Debug, Clone)]
pub enum CreateGenerationOutcome {
    Created {
        generation: Generation,
        job_id: String,
    },
    Existing {
        generation: Generation,
        job_id: String,
    },
    IdempotencyConflict,
}

#[async_trait]
pub trait GenerationRepository: Send + Sync {
    async fn create_generation_with_job(
        &self,
        generation: &NewGeneration,
        job: &aqb_domain::NewJob,
        idempotency_key: Option<&str>,
        canonical_params: &Value,
        now_ms: i64,
    ) -> Result<CreateGenerationOutcome, RepositoryError>;
    async fn get_generation(&self, id: &str) -> Result<Option<Generation>, RepositoryError>;
    async fn get_generation_by_idempotency(
        &self,
        key: &str,
    ) -> Result<Option<Generation>, RepositoryError>;
    async fn list_generations(
        &self,
        filter: &GenerationFilter,
    ) -> Result<Page<Generation>, RepositoryError>;
    async fn list_items(&self, generation_id: &str)
        -> Result<Vec<GenerationItem>, RepositoryError>;
    async fn mark_generation_running(
        &self,
        fence: &JobFence,
        generation_id: &str,
        now_ms: i64,
    ) -> Result<bool, RepositoryError>;
    async fn finalize_knowledge_extraction(
        &self,
        fence: &JobFence,
        generation_id: &str,
        job_id: &str,
        status: GenerationStatus,
        result: &Value,
        points: &[PreparedKnowledgePoint],
        now_ms: i64,
    ) -> Result<Option<Generation>, RepositoryError>;
    async fn upsert_auto_extraction_points(
        &self,
        fence: &JobFence,
        generation_id: &str,
        bank_id: &str,
        document_id: &str,
        points: &[PreparedKnowledgePoint],
        now_ms: i64,
    ) -> Result<Option<KnowledgePointUpsertSummary>, RepositoryError>;
    async fn finalize_question_generation(
        &self,
        fence: &JobFence,
        generation_id: &str,
        job_id: &str,
        status: GenerationStatus,
        result: &Value,
        records: &[NewQuestionRecord],
        now_ms: i64,
    ) -> Result<Option<Generation>, RepositoryError>;
    async fn generation_counts(
        &self,
        generation_id: &str,
    ) -> Result<GenerationCounts, RepositoryError>;
}
