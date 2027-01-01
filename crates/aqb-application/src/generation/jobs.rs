use std::sync::Arc;

use aqb_domain::Job;
use async_trait::async_trait;

use crate::jobs::{JobContext, JobFailure, JobHandler, JobOutcome};

use super::service::GenerationService;

#[derive(Clone)]
pub struct KnowledgeExtractionHandler {
    service: Arc<GenerationService>,
}

impl KnowledgeExtractionHandler {
    pub fn new(service: Arc<GenerationService>) -> Self {
        Self { service }
    }
}

#[async_trait]
impl JobHandler for KnowledgeExtractionHandler {
    async fn handle(&self, job: &Job, ctx: &JobContext) -> Result<JobOutcome, JobFailure> {
        self.service.run_knowledge_extraction(job, ctx).await
    }
}

#[derive(Clone)]
pub struct QuestionGenerationHandler {
    service: Arc<GenerationService>,
}

impl QuestionGenerationHandler {
    pub fn new(service: Arc<GenerationService>) -> Self {
        Self { service }
    }
}

#[async_trait]
impl JobHandler for QuestionGenerationHandler {
    async fn handle(&self, job: &Job, ctx: &JobContext) -> Result<JobOutcome, JobFailure> {
        self.service.run_question_generation(job, ctx).await
    }
}
