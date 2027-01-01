#![allow(clippy::too_many_arguments)]

use aqb_domain::{Document, DocumentChunk, DocumentPage, DocumentStatus, NewJob};
use async_trait::async_trait;
use serde_json::Value;

use crate::content::Page;
use crate::jobs::JobFence;
use crate::repositories::RepositoryError;

use super::dto::{DocumentChunkWrite, DocumentFilter, NewDocument};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentJob {
    pub job_id: String,
}

#[async_trait]
pub trait DocumentRepository: Send + Sync {
    async fn bank_exists(&self, bank_id: &str) -> Result<bool, RepositoryError>;
    async fn create_document(
        &self,
        document: &NewDocument,
        auto_parse_job: Option<&NewJob>,
        now_ms: i64,
    ) -> Result<Document, RepositoryError>;
    async fn list_documents(
        &self,
        filter: &DocumentFilter,
    ) -> Result<Page<Document>, RepositoryError>;
    async fn get_document(
        &self,
        id: &str,
        include_deleted: bool,
    ) -> Result<Option<Document>, RepositoryError>;
    async fn delete_document(&self, id: &str, now_ms: i64) -> Result<bool, RepositoryError>;
    async fn list_pages(
        &self,
        document_id: &str,
        page: i64,
        page_size: i64,
    ) -> Result<Page<DocumentPage>, RepositoryError>;
    async fn get_page(
        &self,
        document_id: &str,
        page_no: i64,
    ) -> Result<Option<DocumentPage>, RepositoryError>;
    async fn list_all_pages(&self, document_id: &str)
        -> Result<Vec<DocumentPage>, RepositoryError>;
    async fn list_chunks(&self, document_id: &str) -> Result<Vec<DocumentChunk>, RepositoryError>;
    async fn start_document_job(
        &self,
        document_id: &str,
        job: &NewJob,
        parse_config: &Value,
        force: bool,
        now_ms: i64,
    ) -> Result<DocumentJob, RepositoryError>;
    async fn mark_document_parsing(
        &self,
        fence: &JobFence,
        document_id: &str,
        now_ms: i64,
    ) -> Result<bool, RepositoryError>;
    async fn mark_document_failed(
        &self,
        fence: &JobFence,
        document_id: &str,
        error: &str,
        now_ms: i64,
    ) -> Result<bool, RepositoryError>;
    async fn mark_document_cancelled(
        &self,
        fence: &JobFence,
        document_id: &str,
        now_ms: i64,
    ) -> Result<bool, RepositoryError>;
    async fn commit_document_pages(
        &self,
        fence: &JobFence,
        document_id: &str,
        pages: &[DocumentPage],
        chunks: &[DocumentChunkWrite],
        status: DocumentStatus,
        error: Option<&str>,
        page_count: i64,
        parsed_page_count: i64,
        ocr_page_count: i64,
        now_ms: i64,
    ) -> Result<Option<Document>, RepositoryError>;
}
