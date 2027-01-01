use std::sync::Arc;

use aqb_domain::Job;
use async_trait::async_trait;

use crate::jobs::{JobContext, JobFailure, JobHandler, JobOutcome};

use super::LearningService;

#[derive(Clone)]
pub struct TextGradingHandler {
    service: Arc<LearningService>,
}

impl TextGradingHandler {
    pub fn new(service: Arc<LearningService>) -> Self {
        Self { service }
    }
}

#[async_trait]
impl JobHandler for TextGradingHandler {
    async fn handle(&self, job: &Job, ctx: &JobContext) -> Result<JobOutcome, JobFailure> {
        self.service.run_text_grading(job, ctx).await
    }
}
