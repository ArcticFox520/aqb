use std::sync::Arc;

use aqb_domain::Job;
use async_trait::async_trait;

use crate::jobs::{JobContext, JobFailure, JobHandler, JobOutcome};

use super::service::DocumentService;

#[derive(Clone)]
pub struct DocumentParseHandler {
    service: Arc<DocumentService>,
}

impl DocumentParseHandler {
    pub fn new(service: Arc<DocumentService>) -> Self {
        Self { service }
    }
}

#[async_trait]
impl JobHandler for DocumentParseHandler {
    async fn handle(&self, job: &Job, ctx: &JobContext) -> Result<JobOutcome, JobFailure> {
        self.service.run_parse(job, ctx).await
    }
}

#[derive(Clone)]
pub struct DocumentOcrHandler {
    service: Arc<DocumentService>,
}

impl DocumentOcrHandler {
    pub fn new(service: Arc<DocumentService>) -> Self {
        Self { service }
    }
}

#[async_trait]
impl JobHandler for DocumentOcrHandler {
    async fn handle(&self, job: &Job, ctx: &JobContext) -> Result<JobOutcome, JobFailure> {
        self.service.run_ocr(job, ctx).await
    }
}
