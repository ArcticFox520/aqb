use std::collections::BTreeMap;

use aqb_application::ai::{
    AiRepository, AiUsageFilter, NewAiModel, NewAiProvider, UpdateAiModel, UpdateAiProvider,
};
use aqb_application::content::Page;
use aqb_application::repositories::RepositoryError;
use aqb_domain::{
    AiCapabilities, AiModel, AiProbeStatus, AiProvider, AiTestStatus, AiUsageLog, AiUsageRecord,
    AiUsageStatus,
};
use async_trait::async_trait;
use sqlx::FromRow;
use uuid::Uuid;

use crate::database::Database;

use super::super::repositories::database_error;

#[derive(Clone)]
pub struct SqliteAiRepository {
    database: Database,
}

impl SqliteAiRepository {
    pub fn new(database: Database) -> Self {
        Self { database }
    }
}

#[derive(FromRow)]
struct ProviderRow {
    id: String,
    name: String,
    base_url: String,
    api_key_ciphertext: Option<String>,
    api_key_hint: Option<String>,
    key_version: i64,
    timeout_seconds: f64,
    max_retries: i32,
    custom_headers_json: Option<String>,
    enabled: i64,
    last_test_at: Option<i64>,
    last_test_status: Option<String>,
    last_test_message: Option<String>,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

impl ProviderRow {
    fn into_domain(self) -> Result<AiProvider, RepositoryError> {
        let custom_headers: BTreeMap<String, String> = self
            .custom_headers_json
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?
            .unwrap_or_default();
        let last_test_status = self
            .last_test_status
            .as_deref()
            .map(|value| {
                AiTestStatus::parse(value).ok_or_else(|| {
                    RepositoryError::InvalidData(format!("unknown provider test status {value}"))
                })
            })
            .transpose()?;
        Ok(AiProvider {
            id: self.id,
            name: self.name,
            base_url: self.base_url,
            api_key_ciphertext: self.api_key_ciphertext,
            api_key_hint: self.api_key_hint,
            key_version: self.key_version,
            timeout_seconds: self.timeout_seconds,
            max_retries: self.max_retries,
            custom_headers,
            enabled: self.enabled != 0,
            last_test_at: self.last_test_at,
            last_test_status,
            last_test_message: self.last_test_message,
            created_at: self.created_at,
            updated_at: self.updated_at,
            deleted_at: self.deleted_at,
        })
    }
}

#[derive(FromRow)]
struct ModelRow {
    id: String,
    provider_id: String,
    model_name: String,
    display_name: Option<String>,
    context_window: Option<i64>,
    max_output_tokens: Option<i64>,
    default_temperature: Option<f64>,
    capabilities_json: String,
    enabled: i64,
    last_probe_at: Option<i64>,
    last_probe_status: Option<String>,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

impl ModelRow {
    fn into_domain(self) -> Result<AiModel, RepositoryError> {
        let capabilities: AiCapabilities = serde_json::from_str(&self.capabilities_json)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let last_probe_status = self
            .last_probe_status
            .as_deref()
            .map(|value| {
                AiProbeStatus::parse(value).ok_or_else(|| {
                    RepositoryError::InvalidData(format!("unknown model probe status {value}"))
                })
            })
            .transpose()?;
        Ok(AiModel {
            id: self.id,
            provider_id: self.provider_id,
            model_name: self.model_name,
            display_name: self.display_name,
            context_window: self.context_window,
            max_output_tokens: self.max_output_tokens,
            default_temperature: self.default_temperature,
            capabilities,
            enabled: self.enabled != 0,
            last_probe_at: self.last_probe_at,
            last_probe_status,
            created_at: self.created_at,
            updated_at: self.updated_at,
            deleted_at: self.deleted_at,
        })
    }
}

#[derive(FromRow)]
struct UsageRow {
    id: String,
    generation_job_id: Option<String>,
    provider_id: Option<String>,
    model_id: Option<String>,
    provider_name: String,
    model_name: String,
    request_type: String,
    status: String,
    request_at: i64,
    response_at: Option<i64>,
    latency_ms: Option<i64>,
    http_status: Option<i64>,
    prompt_tokens: Option<i64>,
    completion_tokens: Option<i64>,
    total_tokens: Option<i64>,
    error_code: Option<String>,
    error_message: Option<String>,
    upstream_request_id: Option<String>,
    related_entity_type: Option<String>,
    related_entity_id: Option<String>,
    metadata_json: Option<String>,
    created_at: i64,
}

impl UsageRow {
    fn into_domain(self) -> Result<AiUsageLog, RepositoryError> {
        let status = AiUsageStatus::parse(&self.status).ok_or_else(|| {
            RepositoryError::InvalidData(format!("unknown usage status {}", self.status))
        })?;
        let metadata = self
            .metadata_json
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        Ok(AiUsageLog {
            id: self.id,
            record: AiUsageRecord {
                generation_job_id: self.generation_job_id,
                provider_id: self.provider_id,
                model_id: self.model_id,
                provider_name: self.provider_name,
                model_name: self.model_name,
                request_type: self.request_type,
                status,
                request_at: self.request_at,
                response_at: self.response_at,
                latency_ms: self.latency_ms,
                http_status: self.http_status,
                prompt_tokens: self.prompt_tokens,
                completion_tokens: self.completion_tokens,
                total_tokens: self.total_tokens,
                error_code: self.error_code,
                error_message: self.error_message,
                upstream_request_id: self.upstream_request_id,
                related_entity_type: self.related_entity_type,
                related_entity_id: self.related_entity_id,
                metadata,
            },
            created_at: self.created_at,
        })
    }
}

fn headers_json(headers: &BTreeMap<String, String>) -> Result<String, RepositoryError> {
    serde_json::to_string(headers).map_err(|error| RepositoryError::InvalidData(error.to_string()))
}

fn capabilities_json(capabilities: &AiCapabilities) -> Result<String, RepositoryError> {
    serde_json::to_string(capabilities)
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))
}

#[async_trait]
impl AiRepository for SqliteAiRepository {
    async fn list_providers(&self) -> Result<Vec<AiProvider>, RepositoryError> {
        let rows = sqlx::query_as::<_, ProviderRow>(
            "SELECT * FROM ai_providers WHERE deleted_at IS NULL ORDER BY name, id",
        )
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        rows.into_iter().map(ProviderRow::into_domain).collect()
    }

    async fn get_provider(&self, id: &str) -> Result<Option<AiProvider>, RepositoryError> {
        let row = sqlx::query_as::<_, ProviderRow>(
            "SELECT * FROM ai_providers WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(self.database.pool())
        .await
        .map_err(database_error)?;
        row.map(ProviderRow::into_domain).transpose()
    }

    async fn provider_name_taken(
        &self,
        name: &str,
        exclude_id: Option<&str>,
    ) -> Result<bool, RepositoryError> {
        let exists: i64 = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM ai_providers \
             WHERE deleted_at IS NULL AND name = ? AND (? IS NULL OR id <> ?))",
        )
        .bind(name)
        .bind(exclude_id)
        .bind(exclude_id)
        .fetch_one(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(exists != 0)
    }

    async fn create_provider(
        &self,
        record: &NewAiProvider,
        now_ms: i64,
    ) -> Result<AiProvider, RepositoryError> {
        sqlx::query(
            "INSERT INTO ai_providers \
             (id, name, base_url, api_key_ciphertext, api_key_hint, key_version, \
              timeout_seconds, max_retries, custom_headers_json, enabled, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&record.id)
        .bind(&record.name)
        .bind(&record.base_url)
        .bind(record.api_key_ciphertext.as_deref())
        .bind(record.api_key_hint.as_deref())
        .bind(record.key_version)
        .bind(record.timeout_seconds)
        .bind(record.max_retries)
        .bind(headers_json(&record.custom_headers)?)
        .bind(i64::from(record.enabled))
        .bind(now_ms)
        .bind(now_ms)
        .execute(self.database.pool())
        .await
        .map_err(database_error)?;
        self.get_provider(&record.id)
            .await?
            .ok_or_else(|| RepositoryError::Backend("created provider disappeared".to_owned()))
    }

    async fn update_provider(
        &self,
        record: &UpdateAiProvider,
        now_ms: i64,
    ) -> Result<Option<AiProvider>, RepositoryError> {
        let result = sqlx::query(
            "UPDATE ai_providers \
             SET name = ?, base_url = ?, api_key_ciphertext = ?, api_key_hint = ?, \
                 key_version = ?, timeout_seconds = ?, max_retries = ?, \
                 custom_headers_json = ?, enabled = ?, updated_at = ? \
             WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(&record.name)
        .bind(&record.base_url)
        .bind(record.api_key_ciphertext.as_deref())
        .bind(record.api_key_hint.as_deref())
        .bind(record.key_version)
        .bind(record.timeout_seconds)
        .bind(record.max_retries)
        .bind(headers_json(&record.custom_headers)?)
        .bind(i64::from(record.enabled))
        .bind(now_ms)
        .bind(&record.id)
        .execute(self.database.pool())
        .await
        .map_err(database_error)?;
        if result.rows_affected() == 0 {
            return Ok(None);
        }
        self.get_provider(&record.id).await
    }

    async fn update_provider_test(
        &self,
        id: &str,
        status: AiTestStatus,
        message: Option<&str>,
        now_ms: i64,
    ) -> Result<Option<AiProvider>, RepositoryError> {
        let result = sqlx::query(
            "UPDATE ai_providers \
             SET last_test_at = ?, last_test_status = ?, last_test_message = ?, updated_at = ? \
             WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(now_ms)
        .bind(status.as_str())
        .bind(message)
        .bind(now_ms)
        .bind(id)
        .execute(self.database.pool())
        .await
        .map_err(database_error)?;
        if result.rows_affected() == 0 {
            return Ok(None);
        }
        self.get_provider(id).await
    }

    async fn delete_provider(&self, id: &str, now_ms: i64) -> Result<bool, RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let result = sqlx::query(
            "UPDATE ai_providers SET deleted_at = ?, updated_at = ? \
             WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(now_ms)
        .bind(now_ms)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        if result.rows_affected() == 0 {
            tx.commit().await.map_err(database_error)?;
            return Ok(false);
        }
        sqlx::query(
            "UPDATE ai_models SET deleted_at = ?, updated_at = ? \
             WHERE provider_id = ? AND deleted_at IS NULL",
        )
        .bind(now_ms)
        .bind(now_ms)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        Ok(true)
    }

    async fn list_models(
        &self,
        provider_id: Option<&str>,
    ) -> Result<Vec<AiModel>, RepositoryError> {
        let rows = sqlx::query_as::<_, ModelRow>(
            "SELECT * FROM ai_models \
             WHERE deleted_at IS NULL AND (? IS NULL OR provider_id = ?) \
             ORDER BY created_at, id",
        )
        .bind(provider_id)
        .bind(provider_id)
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        rows.into_iter().map(ModelRow::into_domain).collect()
    }

    async fn list_enabled_models(&self) -> Result<Vec<AiModel>, RepositoryError> {
        let rows = sqlx::query_as::<_, ModelRow>(
            "SELECT m.* FROM ai_models m \
             JOIN ai_providers p ON p.id = m.provider_id \
             WHERE m.deleted_at IS NULL AND m.enabled = 1 \
               AND p.deleted_at IS NULL AND p.enabled = 1 \
             ORDER BY p.name, m.model_name, m.id",
        )
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        rows.into_iter().map(ModelRow::into_domain).collect()
    }

    async fn get_model(&self, id: &str) -> Result<Option<AiModel>, RepositoryError> {
        let row = sqlx::query_as::<_, ModelRow>(
            "SELECT * FROM ai_models WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(self.database.pool())
        .await
        .map_err(database_error)?;
        row.map(ModelRow::into_domain).transpose()
    }

    async fn model_name_taken(
        &self,
        provider_id: &str,
        model_name: &str,
        exclude_id: Option<&str>,
    ) -> Result<bool, RepositoryError> {
        let exists: i64 = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM ai_models \
             WHERE deleted_at IS NULL AND provider_id = ? AND model_name = ? \
               AND (? IS NULL OR id <> ?))",
        )
        .bind(provider_id)
        .bind(model_name)
        .bind(exclude_id)
        .bind(exclude_id)
        .fetch_one(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(exists != 0)
    }

    async fn create_model(
        &self,
        record: &NewAiModel,
        now_ms: i64,
    ) -> Result<AiModel, RepositoryError> {
        sqlx::query(
            "INSERT INTO ai_models \
             (id, provider_id, model_name, display_name, context_window, max_output_tokens, \
              default_temperature, capabilities_json, enabled, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&record.id)
        .bind(&record.provider_id)
        .bind(&record.model_name)
        .bind(record.display_name.as_deref())
        .bind(record.context_window)
        .bind(record.max_output_tokens)
        .bind(record.default_temperature)
        .bind(capabilities_json(&record.capabilities)?)
        .bind(i64::from(record.enabled))
        .bind(now_ms)
        .bind(now_ms)
        .execute(self.database.pool())
        .await
        .map_err(database_error)?;
        self.get_model(&record.id)
            .await?
            .ok_or_else(|| RepositoryError::Backend("created model disappeared".to_owned()))
    }

    async fn update_model(
        &self,
        record: &UpdateAiModel,
        now_ms: i64,
    ) -> Result<Option<AiModel>, RepositoryError> {
        let result = sqlx::query(
            "UPDATE ai_models \
             SET model_name = ?, display_name = ?, context_window = ?, max_output_tokens = ?, \
                 default_temperature = ?, capabilities_json = ?, enabled = ?, updated_at = ? \
             WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(&record.model_name)
        .bind(record.display_name.as_deref())
        .bind(record.context_window)
        .bind(record.max_output_tokens)
        .bind(record.default_temperature)
        .bind(capabilities_json(&record.capabilities)?)
        .bind(i64::from(record.enabled))
        .bind(now_ms)
        .bind(&record.id)
        .execute(self.database.pool())
        .await
        .map_err(database_error)?;
        if result.rows_affected() == 0 {
            return Ok(None);
        }
        self.get_model(&record.id).await
    }

    async fn update_model_probe(
        &self,
        id: &str,
        capabilities: &AiCapabilities,
        status: AiProbeStatus,
        now_ms: i64,
    ) -> Result<Option<AiModel>, RepositoryError> {
        let result = sqlx::query(
            "UPDATE ai_models \
             SET capabilities_json = ?, last_probe_at = ?, last_probe_status = ?, updated_at = ? \
             WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(capabilities_json(capabilities)?)
        .bind(now_ms)
        .bind(status.as_str())
        .bind(now_ms)
        .bind(id)
        .execute(self.database.pool())
        .await
        .map_err(database_error)?;
        if result.rows_affected() == 0 {
            return Ok(None);
        }
        self.get_model(id).await
    }

    async fn delete_model(&self, id: &str, now_ms: i64) -> Result<bool, RepositoryError> {
        let result = sqlx::query(
            "UPDATE ai_models SET deleted_at = ?, updated_at = ? \
             WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(now_ms)
        .bind(now_ms)
        .bind(id)
        .execute(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(result.rows_affected() == 1)
    }

    async fn insert_usage(
        &self,
        record: &AiUsageRecord,
        now_ms: i64,
    ) -> Result<AiUsageLog, RepositoryError> {
        let id = Uuid::new_v4().to_string();
        let metadata_json = record
            .metadata
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        sqlx::query(
            "INSERT INTO ai_usage_logs \
             (id, generation_job_id, provider_id, model_id, provider_name, model_name, \
              request_type, status, request_at, response_at, latency_ms, http_status, \
              prompt_tokens, completion_tokens, total_tokens, error_code, error_message, \
              upstream_request_id, related_entity_type, related_entity_id, metadata_json, \
              created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(record.generation_job_id.as_deref())
        .bind(record.provider_id.as_deref())
        .bind(record.model_id.as_deref())
        .bind(&record.provider_name)
        .bind(&record.model_name)
        .bind(&record.request_type)
        .bind(record.status.as_str())
        .bind(record.request_at)
        .bind(record.response_at)
        .bind(record.latency_ms)
        .bind(record.http_status)
        .bind(record.prompt_tokens)
        .bind(record.completion_tokens)
        .bind(record.total_tokens)
        .bind(record.error_code.as_deref())
        .bind(record.error_message.as_deref())
        .bind(record.upstream_request_id.as_deref())
        .bind(record.related_entity_type.as_deref())
        .bind(record.related_entity_id.as_deref())
        .bind(metadata_json)
        .bind(now_ms)
        .execute(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(AiUsageLog {
            id,
            record: record.clone(),
            created_at: now_ms,
        })
    }

    async fn list_usage(
        &self,
        filter: &AiUsageFilter,
    ) -> Result<Page<AiUsageLog>, RepositoryError> {
        let page = filter.page.max(1);
        let page_size = filter.page_size.clamp(1, 200);
        let offset = (page - 1) * page_size;
        let provider_id = filter.provider_id.as_deref();
        let model_id = filter.model_id.as_deref();
        let request_type = filter.request_type.as_deref();
        let status = filter.status.map(AiUsageStatus::as_str);
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ai_usage_logs \
             WHERE (? IS NULL OR provider_id = ?) \
               AND (? IS NULL OR model_id = ?) \
               AND (? IS NULL OR request_type = ?) \
               AND (? IS NULL OR status = ?)",
        )
        .bind(provider_id)
        .bind(provider_id)
        .bind(model_id)
        .bind(model_id)
        .bind(request_type)
        .bind(request_type)
        .bind(status)
        .bind(status)
        .fetch_one(self.database.pool())
        .await
        .map_err(database_error)?;
        let rows = sqlx::query_as::<_, UsageRow>(
            "SELECT * FROM ai_usage_logs \
             WHERE (? IS NULL OR provider_id = ?) \
               AND (? IS NULL OR model_id = ?) \
               AND (? IS NULL OR request_type = ?) \
               AND (? IS NULL OR status = ?) \
             ORDER BY request_at DESC, id DESC LIMIT ? OFFSET ?",
        )
        .bind(provider_id)
        .bind(provider_id)
        .bind(model_id)
        .bind(model_id)
        .bind(request_type)
        .bind(request_type)
        .bind(status)
        .bind(status)
        .bind(page_size)
        .bind(offset)
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(Page {
            items: rows
                .into_iter()
                .map(UsageRow::into_domain)
                .collect::<Result<_, _>>()?,
            total,
            page,
            page_size,
        })
    }
}
