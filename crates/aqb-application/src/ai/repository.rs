use std::collections::BTreeMap;

use aqb_domain::{
    AiCapabilities, AiModel, AiProbeStatus, AiProvider, AiTestStatus, AiUsageLog, AiUsageRecord,
};
use async_trait::async_trait;

use crate::content::Page;
use crate::repositories::RepositoryError;

use super::dto::AiUsageFilter;

#[derive(Debug, Clone)]
pub struct NewAiProvider {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub api_key_ciphertext: Option<String>,
    pub api_key_hint: Option<String>,
    pub key_version: i64,
    pub timeout_seconds: f64,
    pub max_retries: i32,
    pub custom_headers: BTreeMap<String, String>,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct UpdateAiProvider {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub api_key_ciphertext: Option<String>,
    pub api_key_hint: Option<String>,
    pub key_version: i64,
    pub timeout_seconds: f64,
    pub max_retries: i32,
    pub custom_headers: BTreeMap<String, String>,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct NewAiModel {
    pub id: String,
    pub provider_id: String,
    pub model_name: String,
    pub display_name: Option<String>,
    pub context_window: Option<i64>,
    pub max_output_tokens: Option<i64>,
    pub default_temperature: Option<f64>,
    pub capabilities: AiCapabilities,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct UpdateAiModel {
    pub id: String,
    pub model_name: String,
    pub display_name: Option<String>,
    pub context_window: Option<i64>,
    pub max_output_tokens: Option<i64>,
    pub default_temperature: Option<f64>,
    pub capabilities: AiCapabilities,
    pub enabled: bool,
}

#[async_trait]
pub trait ApiKeyStore: Send + Sync {
    async fn encrypt(&self, plaintext: &str) -> Result<String, String>;
    async fn decrypt(&self, ciphertext: &str) -> Result<String, String>;
}

#[async_trait]
pub trait AiRepository: Send + Sync {
    async fn list_providers(&self) -> Result<Vec<AiProvider>, RepositoryError>;
    async fn get_provider(&self, id: &str) -> Result<Option<AiProvider>, RepositoryError>;
    async fn provider_name_taken(
        &self,
        name: &str,
        exclude_id: Option<&str>,
    ) -> Result<bool, RepositoryError>;
    async fn create_provider(
        &self,
        record: &NewAiProvider,
        now_ms: i64,
    ) -> Result<AiProvider, RepositoryError>;
    async fn update_provider(
        &self,
        record: &UpdateAiProvider,
        now_ms: i64,
    ) -> Result<Option<AiProvider>, RepositoryError>;
    async fn update_provider_test(
        &self,
        id: &str,
        status: AiTestStatus,
        message: Option<&str>,
        now_ms: i64,
    ) -> Result<Option<AiProvider>, RepositoryError>;
    async fn delete_provider(&self, id: &str, now_ms: i64) -> Result<bool, RepositoryError>;

    async fn list_models(&self, provider_id: Option<&str>)
        -> Result<Vec<AiModel>, RepositoryError>;
    async fn list_enabled_models(&self) -> Result<Vec<AiModel>, RepositoryError>;
    async fn get_model(&self, id: &str) -> Result<Option<AiModel>, RepositoryError>;
    async fn model_name_taken(
        &self,
        provider_id: &str,
        model_name: &str,
        exclude_id: Option<&str>,
    ) -> Result<bool, RepositoryError>;
    async fn create_model(
        &self,
        record: &NewAiModel,
        now_ms: i64,
    ) -> Result<AiModel, RepositoryError>;
    async fn update_model(
        &self,
        record: &UpdateAiModel,
        now_ms: i64,
    ) -> Result<Option<AiModel>, RepositoryError>;
    async fn update_model_probe(
        &self,
        id: &str,
        capabilities: &AiCapabilities,
        status: AiProbeStatus,
        now_ms: i64,
    ) -> Result<Option<AiModel>, RepositoryError>;
    async fn delete_model(&self, id: &str, now_ms: i64) -> Result<bool, RepositoryError>;

    async fn insert_usage(
        &self,
        record: &AiUsageRecord,
        now_ms: i64,
    ) -> Result<AiUsageLog, RepositoryError>;
    async fn list_usage(&self, filter: &AiUsageFilter)
        -> Result<Page<AiUsageLog>, RepositoryError>;
}
