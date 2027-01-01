// Explicit field-by-field repository ports keep the taxonomy boundary typed
// and map directly to the SQL columns; the argument count is intentional.
#![allow(clippy::too_many_arguments)]

use aqb_domain::content::{
    BankStatus, Category, KnowledgePoint, Question, QuestionBank, QuestionReviewEvent, QuestionTag,
    QuestionVersion, ReviewAction,
};
use async_trait::async_trait;

use crate::repositories::RepositoryError;

use super::codec::ExportQuestion;
use super::dto::{
    CategoryFilter, DocumentSourceInfo, KnowledgePointFilter, NewQuestionRecord, Page,
    QuestionFilter, UpdateQuestionRecord,
};

#[async_trait]
pub trait TaxonomyRepository: Send + Sync {
    async fn list_banks(
        &self,
        status: Option<BankStatus>,
    ) -> Result<Vec<QuestionBank>, RepositoryError>;
    async fn get_bank(&self, id: &str) -> Result<Option<QuestionBank>, RepositoryError>;
    async fn create_bank(
        &self,
        name: &str,
        description: Option<&str>,
        sort_order: i32,
        now_ms: i64,
    ) -> Result<QuestionBank, RepositoryError>;
    async fn update_bank(
        &self,
        id: &str,
        expected_revision: i64,
        name: &str,
        description: Option<&str>,
        sort_order: i32,
        status: BankStatus,
        now_ms: i64,
    ) -> Result<QuestionBank, RepositoryError>;
    async fn delete_bank(
        &self,
        id: &str,
        expected_revision: i64,
        now_ms: i64,
    ) -> Result<(), RepositoryError>;

    async fn list_categories(
        &self,
        filter: &CategoryFilter,
    ) -> Result<Vec<Category>, RepositoryError>;
    async fn get_category(&self, id: &str) -> Result<Option<Category>, RepositoryError>;
    async fn create_category(
        &self,
        bank_id: &str,
        parent_id: Option<&str>,
        name: &str,
        description: Option<&str>,
        sort_order: i32,
        now_ms: i64,
    ) -> Result<Category, RepositoryError>;
    async fn update_category(
        &self,
        id: &str,
        expected_revision: i64,
        name: &str,
        description: Option<&str>,
        sort_order: i32,
        parent_id: Option<&str>,
        now_ms: i64,
    ) -> Result<Category, RepositoryError>;
    async fn delete_category(
        &self,
        id: &str,
        expected_revision: i64,
        now_ms: i64,
    ) -> Result<(), RepositoryError>;

    async fn list_knowledge_points(
        &self,
        filter: &KnowledgePointFilter,
    ) -> Result<Vec<KnowledgePoint>, RepositoryError>;
    async fn get_knowledge_point(
        &self,
        id: &str,
    ) -> Result<Option<KnowledgePoint>, RepositoryError>;
    async fn create_knowledge_point(
        &self,
        bank_id: &str,
        parent_id: Option<&str>,
        name: &str,
        description: Option<&str>,
        sort_order: i32,
        now_ms: i64,
    ) -> Result<KnowledgePoint, RepositoryError>;
    async fn update_knowledge_point(
        &self,
        id: &str,
        expected_revision: i64,
        name: &str,
        description: Option<&str>,
        sort_order: i32,
        parent_id: Option<&str>,
        now_ms: i64,
    ) -> Result<KnowledgePoint, RepositoryError>;
    async fn delete_knowledge_point(
        &self,
        id: &str,
        expected_revision: i64,
        now_ms: i64,
    ) -> Result<(), RepositoryError>;
    async fn merge_knowledge_points(
        &self,
        source_id: &str,
        target_id: &str,
        source_expected_revision: i64,
        target_expected_revision: i64,
        now_ms: i64,
    ) -> Result<KnowledgePoint, RepositoryError>;

    async fn list_tags(&self) -> Result<Vec<QuestionTag>, RepositoryError>;
    async fn get_tag(&self, id: &str) -> Result<Option<QuestionTag>, RepositoryError>;
    async fn create_tag(&self, name: &str, now_ms: i64) -> Result<QuestionTag, RepositoryError>;
    async fn update_tag(
        &self,
        id: &str,
        expected_revision: i64,
        name: &str,
        now_ms: i64,
    ) -> Result<QuestionTag, RepositoryError>;
    async fn delete_tag(
        &self,
        id: &str,
        expected_revision: i64,
        now_ms: i64,
    ) -> Result<(), RepositoryError>;
}

#[async_trait]
pub trait QuestionRepository: Send + Sync {
    async fn list_questions(
        &self,
        filter: &QuestionFilter,
    ) -> Result<Page<Question>, RepositoryError>;
    async fn list_questions_for_export(
        &self,
        filter: &QuestionFilter,
    ) -> Result<Vec<ExportQuestion>, RepositoryError>;
    async fn get_question(&self, id: &str) -> Result<Option<Question>, RepositoryError>;
    async fn create_question(
        &self,
        record: &NewQuestionRecord,
    ) -> Result<Question, RepositoryError>;
    async fn update_question(
        &self,
        id: &str,
        record: &UpdateQuestionRecord,
    ) -> Result<Question, RepositoryError>;
    async fn delete_question(
        &self,
        id: &str,
        expected_revision: i64,
        now_ms: i64,
    ) -> Result<(), RepositoryError>;
    async fn restore_question(
        &self,
        id: &str,
        expected_revision: i64,
        now_ms: i64,
    ) -> Result<Question, RepositoryError>;
    async fn list_versions(
        &self,
        question_id: &str,
    ) -> Result<Vec<QuestionVersion>, RepositoryError>;
    async fn get_version(
        &self,
        question_id: &str,
        version_no: i64,
    ) -> Result<Option<QuestionVersion>, RepositoryError>;
    async fn review_question(
        &self,
        id: &str,
        expected_revision: i64,
        action: ReviewAction,
        reason: Option<&str>,
        now_ms: i64,
    ) -> Result<Question, RepositoryError>;
    async fn list_review_events(
        &self,
        question_id: &str,
    ) -> Result<Vec<QuestionReviewEvent>, RepositoryError>;
    async fn lookup_document_source(
        &self,
        document_id: &str,
    ) -> Result<Option<DocumentSourceInfo>, RepositoryError>;
}
