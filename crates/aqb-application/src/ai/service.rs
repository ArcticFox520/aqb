use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use aqb_common::now_ms;
use aqb_domain::content::{normalize_name, normalize_optional_text};
use aqb_domain::{
    AiCapabilityKind, AiCapabilitySource, AiModel, AiProbeStatus, AiProvider, AiPurpose,
    AiTestStatus, AiUsageRecord,
};
use serde_json::{json, Map, Value};
use url::Url;
use uuid::Uuid;

use crate::content::Page;
use crate::repositories::SettingsRepository;

use super::client::{AiAttemptUsage, AiClient, AiConnection, AiProbeCheck, AiProbeReport};
use super::dto::{
    manual_capabilities, AiBindingsView, AiModelView, AiProbeRequest, AiProbeResult,
    AiProviderView, AiUsageFilter, AiUsageView, CreateModel, CreateProvider, UpdateModel,
    UpdateProvider,
};
use super::error::AiError;
use super::repository::{
    AiRepository, ApiKeyStore, NewAiModel, NewAiProvider, UpdateAiModel, UpdateAiProvider,
};

const BINDINGS_KEY: &str = "ai.purpose_bindings";
const BINDINGS_CATEGORY: &str = "ai";
const BINDINGS_DESCRIPTION: &str = "AI 用途绑定";
const MAX_HEADER_NAME_LEN: usize = 128;
const MAX_HEADER_VALUE_LEN: usize = 4096;

#[derive(Clone)]
pub struct AiService {
    repository: Arc<dyn AiRepository>,
    settings: Arc<dyn SettingsRepository>,
    key_store: Arc<dyn ApiKeyStore>,
    client: Arc<dyn AiClient>,
}

impl AiService {
    pub fn new(
        repository: Arc<dyn AiRepository>,
        settings: Arc<dyn SettingsRepository>,
        key_store: Arc<dyn ApiKeyStore>,
        client: Arc<dyn AiClient>,
    ) -> Self {
        Self {
            repository,
            settings,
            key_store,
            client,
        }
    }

    pub async fn list_providers(&self) -> Result<Vec<AiProviderView>, AiError> {
        Ok(self
            .repository
            .list_providers()
            .await?
            .into_iter()
            .map(AiProviderView::from)
            .collect())
    }

    pub async fn get_provider(&self, id: &str) -> Result<AiProviderView, AiError> {
        self.require_provider(id).await.map(AiProviderView::from)
    }

    pub async fn create_provider(
        &self,
        request: CreateProvider,
    ) -> Result<AiProviderView, AiError> {
        let name = normalize_name(&request.name, "Provider 名称")?;
        let base_url = normalize_base_url(&request.base_url)?;
        validate_provider_settings(request.timeout_seconds, request.max_retries)?;
        let custom_headers = validate_custom_headers(&request.custom_headers)?;
        if self.repository.provider_name_taken(&name, None).await? {
            return Err(AiError::Conflict("Provider 名称已存在".to_owned()));
        }
        let (ciphertext, hint) = match request.api_key.as_deref() {
            Some(key) => {
                let key = normalize_api_key(key)?;
                let ciphertext = self
                    .key_store
                    .encrypt(&key)
                    .await
                    .map_err(|_| AiError::Unavailable("API Key 无法加密".to_owned()))?;
                (Some(ciphertext), Some(key_hint(&key)))
            }
            None => (None, None),
        };
        let now = now_ms();
        let created = self
            .repository
            .create_provider(
                &NewAiProvider {
                    id: Uuid::new_v4().to_string(),
                    name,
                    base_url,
                    api_key_ciphertext: ciphertext,
                    api_key_hint: hint,
                    key_version: 1,
                    timeout_seconds: request.timeout_seconds,
                    max_retries: request.max_retries,
                    custom_headers,
                    enabled: request.enabled,
                },
                now,
            )
            .await?;
        Ok(AiProviderView::from(created))
    }

    pub async fn update_provider(
        &self,
        id: &str,
        request: UpdateProvider,
    ) -> Result<AiProviderView, AiError> {
        let existing = self.require_provider(id).await?;
        let name = normalize_name(&request.name, "Provider 名称")?;
        let base_url = normalize_base_url(&request.base_url)?;
        validate_provider_settings(request.timeout_seconds, request.max_retries)?;
        let custom_headers = validate_custom_headers(&request.custom_headers)?;
        if self.repository.provider_name_taken(&name, Some(id)).await? {
            return Err(AiError::Conflict("Provider 名称已存在".to_owned()));
        }
        if request.clear_api_key && request.api_key.is_some() {
            return Err(AiError::Validation("不能同时设置和清除 API Key".to_owned()));
        }
        let (ciphertext, hint, key_version) = if request.clear_api_key {
            (None, None, existing.key_version + 1)
        } else if let Some(raw) = request.api_key.as_deref() {
            let key = normalize_api_key(raw)?;
            let ciphertext = self
                .key_store
                .encrypt(&key)
                .await
                .map_err(|_| AiError::Unavailable("API Key 无法加密".to_owned()))?;
            (
                Some(ciphertext),
                Some(key_hint(&key)),
                existing.key_version + 1,
            )
        } else {
            (
                existing.api_key_ciphertext,
                existing.api_key_hint,
                existing.key_version,
            )
        };
        let updated = self
            .repository
            .update_provider(
                &UpdateAiProvider {
                    id: id.to_owned(),
                    name,
                    base_url,
                    api_key_ciphertext: ciphertext,
                    api_key_hint: hint,
                    key_version,
                    timeout_seconds: request.timeout_seconds,
                    max_retries: request.max_retries,
                    custom_headers,
                    enabled: request.enabled,
                },
                now_ms(),
            )
            .await?
            .ok_or_else(|| AiError::NotFound("Provider 不存在".to_owned()))?;
        Ok(AiProviderView::from(updated))
    }

    pub async fn delete_provider(&self, id: &str, force: bool) -> Result<(), AiError> {
        let _existing = self.require_provider(id).await?;
        let models = self.repository.list_models(Some(id)).await?;
        let model_ids: BTreeSet<&str> = models.iter().map(|model| model.id.as_str()).collect();
        let mut bindings = self.load_binding_object().await?;
        let refs: Vec<String> = binding_references(&bindings, &model_ids);
        if !refs.is_empty() && !force {
            return Err(AiError::ModelCapability(
                "Provider 仍被 AI 用途绑定，无法删除".to_owned(),
            ));
        }
        if !refs.is_empty() {
            for key in refs {
                bindings.insert(key, Value::Null);
            }
            self.save_binding_object(&bindings).await?;
        }
        if !self.repository.delete_provider(id, now_ms()).await? {
            return Err(AiError::NotFound("Provider 不存在".to_owned()));
        }
        Ok(())
    }

    pub async fn list_models(
        &self,
        provider_id: Option<&str>,
    ) -> Result<Vec<AiModelView>, AiError> {
        Ok(self
            .repository
            .list_models(provider_id)
            .await?
            .into_iter()
            .map(AiModelView::from)
            .collect())
    }

    pub async fn get_model(&self, id: &str) -> Result<AiModelView, AiError> {
        self.require_model(id).await.map(AiModelView::from)
    }

    pub async fn create_model(&self, request: CreateModel) -> Result<AiModelView, AiError> {
        let provider = self.require_provider(&request.provider_id).await?;
        let model_name = normalize_name(&request.model_name, "模型名称")?;
        let display_name =
            normalize_optional_text(request.display_name.as_deref(), "模型显示名称", 200)?;
        validate_model_numbers(
            request.context_window,
            request.max_output_tokens,
            request.default_temperature,
        )?;
        if self
            .repository
            .model_name_taken(&provider.id, &model_name, None)
            .await?
        {
            return Err(AiError::Conflict("模型名称已存在".to_owned()));
        }
        let now = now_ms();
        let capabilities = manual_capabilities(request.capabilities, now);
        let created = self
            .repository
            .create_model(
                &NewAiModel {
                    id: Uuid::new_v4().to_string(),
                    provider_id: provider.id,
                    model_name,
                    display_name,
                    context_window: request.context_window,
                    max_output_tokens: request.max_output_tokens,
                    default_temperature: request.default_temperature,
                    capabilities,
                    enabled: request.enabled,
                },
                now,
            )
            .await?;
        Ok(AiModelView::from(created))
    }

    pub async fn update_model(
        &self,
        id: &str,
        request: UpdateModel,
    ) -> Result<AiModelView, AiError> {
        let existing = self.require_model(id).await?;
        let model_name = normalize_name(&request.model_name, "模型名称")?;
        let display_name =
            normalize_optional_text(request.display_name.as_deref(), "模型显示名称", 200)?;
        validate_model_numbers(
            request.context_window,
            request.max_output_tokens,
            request.default_temperature,
        )?;
        if self
            .repository
            .model_name_taken(&existing.provider_id, &model_name, Some(id))
            .await?
        {
            return Err(AiError::Conflict("模型名称已存在".to_owned()));
        }
        let now = now_ms();
        let capabilities = match request.capabilities {
            Some(capabilities) => manual_capabilities(capabilities, now),
            None => existing.capabilities,
        };
        let updated = self
            .repository
            .update_model(
                &UpdateAiModel {
                    id: id.to_owned(),
                    model_name,
                    display_name,
                    context_window: request.context_window,
                    max_output_tokens: request.max_output_tokens,
                    default_temperature: request.default_temperature,
                    capabilities,
                    enabled: request.enabled,
                },
                now,
            )
            .await?
            .ok_or_else(|| AiError::NotFound("模型不存在".to_owned()))?;
        Ok(AiModelView::from(updated))
    }

    pub async fn delete_model(&self, id: &str, force: bool) -> Result<(), AiError> {
        let _existing = self.require_model(id).await?;
        let mut bindings = self.load_binding_object().await?;
        let refs = binding_references(&bindings, &BTreeSet::from([id]));
        if !refs.is_empty() && !force {
            return Err(AiError::ModelCapability(
                "模型仍被 AI 用途绑定，无法删除".to_owned(),
            ));
        }
        if !refs.is_empty() {
            for key in refs {
                bindings.insert(key, Value::Null);
            }
            self.save_binding_object(&bindings).await?;
        }
        if !self.repository.delete_model(id, now_ms()).await? {
            return Err(AiError::NotFound("模型不存在".to_owned()));
        }
        Ok(())
    }

    pub async fn get_bindings(&self) -> Result<AiBindingsView, AiError> {
        let object = self.load_binding_object().await?;
        let bindings = known_bindings(&object);
        let models = self
            .repository
            .list_enabled_models()
            .await?
            .into_iter()
            .map(AiModelView::from)
            .collect();
        Ok(AiBindingsView { bindings, models })
    }

    pub async fn set_bindings(
        &self,
        bindings: BTreeMap<String, Option<String>>,
    ) -> Result<AiBindingsView, AiError> {
        let mut object = self.load_binding_object().await?;
        for (purpose, model_id) in &bindings {
            if purpose_key(purpose).is_none() {
                return Err(AiError::Validation("未知的 AI 用途".to_owned()));
            }
            match model_id {
                None => {
                    object.insert(purpose.clone(), Value::Null);
                }
                Some(model_id) => {
                    let model_id = model_id.trim();
                    let model =
                        self.repository.get_model(model_id).await?.ok_or_else(|| {
                            AiError::ModelCapability("绑定的模型不存在".to_owned())
                        })?;
                    if !model.enabled {
                        return Err(AiError::ModelCapability("绑定的模型已禁用".to_owned()));
                    }
                    let provider = self
                        .repository
                        .get_provider(&model.provider_id)
                        .await?
                        .ok_or_else(|| {
                            AiError::ModelCapability("模型所属 Provider 不可用".to_owned())
                        })?;
                    if !provider.enabled {
                        return Err(AiError::ModelCapability(
                            "模型所属 Provider 已禁用".to_owned(),
                        ));
                    }
                    object.insert(purpose.clone(), Value::String(model.id));
                }
            }
        }
        self.save_binding_object(&object).await?;
        self.get_bindings().await
    }

    pub async fn test_provider(
        &self,
        provider_id: &str,
        request: AiProbeRequest,
    ) -> Result<AiProbeResult, AiError> {
        let provider = self.require_provider(provider_id).await?;
        let checks = normalize_checks(request.checks);
        let model = match request.model_id.as_deref() {
            Some(model_id) => {
                let model = self
                    .repository
                    .get_model(model_id)
                    .await?
                    .ok_or_else(|| AiError::NotFound("模型不存在".to_owned()))?;
                if model.provider_id != provider.id {
                    return Err(AiError::Validation("模型不属于该 Provider".to_owned()));
                }
                Some(model)
            }
            None => None,
        };
        if model.is_none()
            && checks
                .iter()
                .any(|check| !matches!(check, AiProbeCheck::Connectivity))
        {
            return Err(AiError::Validation(
                "模型级探测检查需要指定 model_id".to_owned(),
            ));
        }
        let connection = self.build_connection(&provider, model.as_ref()).await?;
        let report = self.client.probe(&connection, &checks).await;
        let now = now_ms();
        self.persist_probe_usage(&provider, model.as_ref(), &report, now)
            .await?;

        let updated_provider = if checks.contains(&AiProbeCheck::Connectivity) {
            let connectivity = report
                .checks
                .iter()
                .find(|check| check.check == AiProbeCheck::Connectivity);
            let status = connectivity
                .map(|check| {
                    if check.ok {
                        AiTestStatus::Ok
                    } else {
                        AiTestStatus::Failed
                    }
                })
                .or(report.provider_status);
            if let Some(status) = status {
                let message = connectivity
                    .and_then(|check| check.error.clone())
                    .or_else(|| report.provider_message.clone());
                self.repository
                    .update_provider_test(&provider.id, status, message.as_deref(), now)
                    .await?
                    .unwrap_or(provider.clone())
            } else {
                provider.clone()
            }
        } else {
            provider.clone()
        };

        let updated_model = if let Some(existing) = model.as_ref() {
            let status = report
                .model_status
                .unwrap_or_else(|| derive_probe_status(&report));
            let mut capabilities = existing.capabilities.clone();
            for (kind, mut capability) in report.capabilities.clone() {
                capability.source = AiCapabilitySource::Probe;
                capability.checked_at = capability.checked_at.or(Some(now));
                capabilities.insert(kind, capability);
            }
            self.repository
                .update_model_probe(&existing.id, &capabilities, status, now)
                .await?
                .or(Some(existing.clone()))
        } else {
            None
        };
        Ok(AiProbeResult {
            checks: report.checks,
            provider: AiProviderView::from(updated_provider),
            model: updated_model.map(AiModelView::from),
        })
    }

    pub async fn usage(&self, filter: AiUsageFilter) -> Result<Page<AiUsageView>, AiError> {
        let page = self.repository.list_usage(&filter).await?;
        Ok(Page {
            items: page.items.into_iter().map(AiUsageView::from).collect(),
            total: page.total,
            page: page.page,
            page_size: page.page_size,
        })
    }

    pub async fn persist_generation_usage(
        &self,
        connection: &AiConnection,
        generation_id: &str,
        request_type: &str,
        attempts: &[AiAttemptUsage],
    ) -> Result<(), AiError> {
        self.persist_usage(
            connection,
            request_type,
            Some(generation_id),
            "generation",
            generation_id,
            attempts,
        )
        .await
    }

    pub async fn record_usage_for_entity(
        &self,
        connection: &AiConnection,
        request_type: &str,
        related_entity_type: &str,
        related_entity_id: &str,
        attempts: &[AiAttemptUsage],
    ) -> Result<(), AiError> {
        self.persist_usage(
            connection,
            request_type,
            None,
            related_entity_type,
            related_entity_id,
            attempts,
        )
        .await
    }

    async fn persist_usage(
        &self,
        connection: &AiConnection,
        request_type: &str,
        generation_job_id: Option<&str>,
        related_entity_type: &str,
        related_entity_id: &str,
        attempts: &[AiAttemptUsage],
    ) -> Result<(), AiError> {
        for attempt in attempts {
            let record = AiUsageRecord {
                generation_job_id: generation_job_id.map(str::to_owned),
                provider_id: connection.provider_id.clone(),
                model_id: connection.model_id.clone(),
                provider_name: connection.provider_name.clone(),
                model_name: connection.model_name.clone(),
                request_type: request_type.to_owned(),
                status: attempt.status,
                request_at: attempt.request_at,
                response_at: attempt.response_at,
                latency_ms: attempt.latency_ms,
                http_status: attempt.http_status,
                prompt_tokens: attempt.prompt_tokens,
                completion_tokens: attempt.completion_tokens,
                total_tokens: attempt.total_tokens,
                error_code: attempt.error_code.clone(),
                error_message: attempt.error_message.clone(),
                upstream_request_id: attempt.upstream_request_id.clone(),
                related_entity_type: Some(related_entity_type.to_owned()),
                related_entity_id: Some(related_entity_id.to_owned()),
                metadata: attempt.metadata.clone(),
            };
            self.repository.insert_usage(&record, now_ms()).await?;
        }
        Ok(())
    }

    pub async fn resolve_connection(
        &self,
        purpose: AiPurpose,
        model_id: Option<&str>,
    ) -> Result<AiConnection, AiError> {
        let model = if let Some(model_id) = model_id {
            self.repository
                .get_model(model_id)
                .await?
                .ok_or_else(|| AiError::NotFound("模型不存在".to_owned()))?
        } else {
            let object = self.load_binding_object().await?;
            let bound = object
                .get(purpose.as_str())
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| AiError::ModelCapability("该 AI 用途尚未绑定模型".to_owned()))?;
            self.repository
                .get_model(&bound)
                .await?
                .ok_or_else(|| AiError::ModelCapability("绑定的模型不存在".to_owned()))?
        };
        if !model.enabled {
            return Err(AiError::ModelCapability("绑定的模型已禁用".to_owned()));
        }
        let provider = self
            .repository
            .get_provider(&model.provider_id)
            .await?
            .ok_or_else(|| AiError::ModelCapability("模型所属 Provider 不可用".to_owned()))?;
        if !provider.enabled {
            return Err(AiError::ModelCapability(
                "模型所属 Provider 已禁用".to_owned(),
            ));
        }
        self.build_connection(&provider, Some(&model)).await
    }

    async fn build_connection(
        &self,
        provider: &AiProvider,
        model: Option<&AiModel>,
    ) -> Result<AiConnection, AiError> {
        let api_key = match provider.api_key_ciphertext.as_deref() {
            Some(ciphertext) => Some(
                self.key_store
                    .decrypt(ciphertext)
                    .await
                    .map_err(|_| AiError::Unavailable("API Key 无法解密".to_owned()))?,
            ),
            None => None,
        };
        let json_mode = model.is_some_and(|model| {
            model
                .capabilities
                .get(&AiCapabilityKind::JsonMode)
                .and_then(|capability| capability.supported)
                == Some(true)
        });
        Ok(AiConnection {
            provider_id: Some(provider.id.clone()),
            provider_name: provider.name.clone(),
            model_id: model.map(|model| model.id.clone()),
            model_name: model
                .map(|model| model.model_name.clone())
                .unwrap_or_default(),
            base_url: provider.base_url.clone(),
            api_key,
            timeout_seconds: provider.timeout_seconds,
            max_retries: provider.max_retries,
            custom_headers: provider.custom_headers.clone(),
            json_mode,
            temperature: model.and_then(|model| model.default_temperature),
            capabilities: model
                .map(|model| model.capabilities.clone())
                .unwrap_or_default(),
        })
    }

    async fn persist_probe_usage(
        &self,
        provider: &AiProvider,
        model: Option<&AiModel>,
        report: &AiProbeReport,
        now: i64,
    ) -> Result<(), AiError> {
        for attempt in &report.usage {
            let record = AiUsageRecord {
                generation_job_id: None,
                provider_id: Some(provider.id.clone()),
                model_id: model.map(|model| model.id.clone()),
                provider_name: provider.name.clone(),
                model_name: model
                    .map(|model| model.model_name.clone())
                    .unwrap_or_default(),
                request_type: attempt.request_type.clone(),
                status: attempt.status,
                request_at: attempt.request_at,
                response_at: attempt.response_at,
                latency_ms: attempt.latency_ms,
                http_status: attempt.http_status,
                prompt_tokens: attempt.prompt_tokens,
                completion_tokens: attempt.completion_tokens,
                total_tokens: attempt.total_tokens,
                error_code: attempt.error_code.clone(),
                error_message: attempt.error_message.clone(),
                upstream_request_id: attempt.upstream_request_id.clone(),
                related_entity_type: Some("provider".to_owned()),
                related_entity_id: Some(provider.id.clone()),
                metadata: attempt.metadata.clone(),
            };
            self.repository.insert_usage(&record, now).await?;
        }
        Ok(())
    }

    async fn require_provider(&self, id: &str) -> Result<AiProvider, AiError> {
        self.repository
            .get_provider(id)
            .await?
            .ok_or_else(|| AiError::NotFound("Provider 不存在".to_owned()))
    }

    async fn require_model(&self, id: &str) -> Result<AiModel, AiError> {
        self.repository
            .get_model(id)
            .await?
            .ok_or_else(|| AiError::NotFound("模型不存在".to_owned()))
    }

    async fn load_binding_object(&self) -> Result<Map<String, Value>, AiError> {
        let value = self
            .settings
            .get(BINDINGS_KEY)
            .await?
            .map(|setting| setting.value)
            .unwrap_or_else(|| json!({}));
        Ok(value.as_object().cloned().unwrap_or_default())
    }

    async fn save_binding_object(&self, object: &Map<String, Value>) -> Result<(), AiError> {
        self.settings
            .upsert_audited(
                BINDINGS_KEY,
                &Value::Object(object.clone()),
                BINDINGS_CATEGORY,
                Some(BINDINGS_DESCRIPTION),
                None,
                "ai-service",
                now_ms(),
            )
            .await?;
        Ok(())
    }
}

fn normalize_base_url(raw: &str) -> Result<String, AiError> {
    let url =
        Url::parse(raw.trim()).map_err(|_| AiError::Validation("Base URL 无效".to_owned()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AiError::Validation(
            "Base URL 只支持 http 或 https".to_owned(),
        ));
    }
    if url.host_str().is_none() {
        return Err(AiError::Validation("Base URL 缺少主机名".to_owned()));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(AiError::Validation("Base URL 不能包含认证信息".to_owned()));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(AiError::Validation(
            "Base URL 不能包含查询参数或片段".to_owned(),
        ));
    }
    Ok(url.to_string().trim_end_matches('/').to_owned())
}

fn normalize_api_key(raw: &str) -> Result<String, AiError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AiError::Validation("API Key 不能为空".to_owned()));
    }
    Ok(trimmed.to_owned())
}

fn key_hint(key: &str) -> String {
    let characters: Vec<char> = key.chars().collect();
    let start = characters.len().saturating_sub(4);
    characters[start..].iter().collect()
}

fn validate_provider_settings(timeout_seconds: f64, max_retries: i32) -> Result<(), AiError> {
    if !timeout_seconds.is_finite() || timeout_seconds <= 0.0 {
        return Err(AiError::Validation("超时时间必须大于 0".to_owned()));
    }
    if max_retries < 0 {
        return Err(AiError::Validation("最大重试次数不能为负数".to_owned()));
    }
    Ok(())
}

fn validate_custom_headers(
    headers: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, AiError> {
    let mut result = BTreeMap::new();
    let mut lower_names = BTreeSet::new();
    for (name, value) in headers {
        let name = name.trim();
        if name.is_empty()
            || name.len() > MAX_HEADER_NAME_LEN
            || !name.chars().all(is_header_name_char)
        {
            return Err(AiError::Validation("自定义 Header 名称无效".to_owned()));
        }
        let lower = name.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "authorization" | "cookie" | "proxy-authorization"
        ) {
            return Err(AiError::Validation(
                "自定义 Header 不能包含敏感头".to_owned(),
            ));
        }
        if !lower_names.insert(lower) {
            return Err(AiError::Validation("自定义 Header 名称重复".to_owned()));
        }
        if value.len() > MAX_HEADER_VALUE_LEN
            || value
                .chars()
                .any(|character| matches!(character, '\r' | '\n' | '\0'))
        {
            return Err(AiError::Validation("自定义 Header 值无效".to_owned()));
        }
        result.insert(name.to_owned(), value.clone());
    }
    Ok(result)
}

fn is_header_name_char(character: char) -> bool {
    character.is_ascii_alphanumeric()
        || matches!(
            character,
            '!' | '#'
                | '$'
                | '%'
                | '&'
                | '\''
                | '*'
                | '+'
                | '-'
                | '.'
                | '^'
                | '_'
                | '`'
                | '|'
                | '~'
        )
}

fn validate_model_numbers(
    context_window: Option<i64>,
    max_output_tokens: Option<i64>,
    default_temperature: Option<f64>,
) -> Result<(), AiError> {
    if context_window.is_some_and(|value| value <= 0) {
        return Err(AiError::Validation("上下文窗口必须大于 0".to_owned()));
    }
    if max_output_tokens.is_some_and(|value| value <= 0) {
        return Err(AiError::Validation("最大输出必须大于 0".to_owned()));
    }
    if default_temperature.is_some_and(|value| !value.is_finite() || !(0.0..=2.0).contains(&value))
    {
        return Err(AiError::Validation("默认温度必须在 0 到 2 之间".to_owned()));
    }
    Ok(())
}

fn purpose_key(value: &str) -> Option<AiPurpose> {
    AiPurpose::parse(value)
}

fn known_bindings(object: &Map<String, Value>) -> BTreeMap<String, Option<String>> {
    let mut bindings = BTreeMap::new();
    for purpose in [
        AiPurpose::KnowledgeExtraction,
        AiPurpose::QuestionGeneration,
        AiPurpose::TextGrading,
        AiPurpose::ImageRecognition,
        AiPurpose::ImageGrading,
    ] {
        bindings.insert(
            purpose.as_str().to_owned(),
            object
                .get(purpose.as_str())
                .and_then(Value::as_str)
                .map(str::to_owned),
        );
    }
    bindings
}

fn binding_references(object: &Map<String, Value>, model_ids: &BTreeSet<&str>) -> Vec<String> {
    object
        .iter()
        .filter_map(|(key, value)| {
            value
                .as_str()
                .filter(|model_id| model_ids.contains(model_id))
                .map(|_| key.clone())
        })
        .collect()
}

fn normalize_checks(checks: Vec<AiProbeCheck>) -> Vec<AiProbeCheck> {
    if checks.is_empty() {
        return vec![AiProbeCheck::Connectivity];
    }
    let mut result = Vec::new();
    for check in checks {
        if !result.contains(&check) {
            result.push(check);
        }
    }
    result
}

fn derive_probe_status(report: &AiProbeReport) -> AiProbeStatus {
    let connectivity_failed = report
        .checks
        .iter()
        .any(|check| check.check == AiProbeCheck::Connectivity && !check.ok);
    if connectivity_failed {
        return AiProbeStatus::Failed;
    }
    let unknown_capability = report.checks.iter().any(|check| {
        matches!(
            check.check,
            AiProbeCheck::StructuredOutput | AiProbeCheck::Vision
        ) && (check.error.is_some() || check.supported.is_none())
    });
    if unknown_capability {
        AiProbeStatus::Partial
    } else {
        AiProbeStatus::Ok
    }
}
