use std::collections::BTreeMap;

use aqb_domain::{
    AiCapability, AiCapabilityKind, AiCapabilitySource, AiModel, AiProbeStatus, AiProvider,
    AiTestStatus, AiUsageLog, AiUsageStatus,
};
use serde::{Deserialize, Serialize};

use super::client::{AiProbeCheck, AiProbeCheckReport};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AiProviderView {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub has_api_key: bool,
    pub api_key_hint: Option<String>,
    pub key_version: i64,
    pub timeout_seconds: f64,
    pub max_retries: i32,
    pub custom_headers: BTreeMap<String, String>,
    pub enabled: bool,
    pub last_test_at: Option<i64>,
    pub last_test_status: Option<AiTestStatus>,
    pub last_test_message: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<AiProvider> for AiProviderView {
    fn from(provider: AiProvider) -> Self {
        Self {
            id: provider.id,
            name: provider.name,
            base_url: provider.base_url,
            has_api_key: provider.api_key_ciphertext.is_some(),
            api_key_hint: provider.api_key_hint,
            key_version: provider.key_version,
            timeout_seconds: provider.timeout_seconds,
            max_retries: provider.max_retries,
            custom_headers: provider.custom_headers,
            enabled: provider.enabled,
            last_test_at: provider.last_test_at,
            last_test_status: provider.last_test_status,
            last_test_message: provider.last_test_message,
            created_at: provider.created_at,
            updated_at: provider.updated_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AiModelView {
    pub id: String,
    pub provider_id: String,
    pub model_name: String,
    pub display_name: Option<String>,
    pub context_window: Option<i64>,
    pub max_output_tokens: Option<i64>,
    pub default_temperature: Option<f64>,
    pub capabilities: BTreeMap<AiCapabilityKind, AiCapability>,
    pub enabled: bool,
    pub last_probe_at: Option<i64>,
    pub last_probe_status: Option<AiProbeStatus>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<AiModel> for AiModelView {
    fn from(model: AiModel) -> Self {
        Self {
            id: model.id,
            provider_id: model.provider_id,
            model_name: model.model_name,
            display_name: model.display_name,
            context_window: model.context_window,
            max_output_tokens: model.max_output_tokens,
            default_temperature: model.default_temperature,
            capabilities: model.capabilities,
            enabled: model.enabled,
            last_probe_at: model.last_probe_at,
            last_probe_status: model.last_probe_status,
            created_at: model.created_at,
            updated_at: model.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct CreateProvider {
    pub name: String,
    pub base_url: String,
    pub api_key: Option<String>,
    pub timeout_seconds: f64,
    pub max_retries: i32,
    pub custom_headers: BTreeMap<String, String>,
    pub enabled: bool,
}

impl Default for CreateProvider {
    fn default() -> Self {
        Self {
            name: String::new(),
            base_url: String::new(),
            api_key: None,
            timeout_seconds: 60.0,
            max_retries: 2,
            custom_headers: BTreeMap::new(),
            enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct UpdateProvider {
    pub name: String,
    pub base_url: String,
    pub api_key: Option<String>,
    pub clear_api_key: bool,
    pub timeout_seconds: f64,
    pub max_retries: i32,
    pub custom_headers: BTreeMap<String, String>,
    pub enabled: bool,
}

impl Default for UpdateProvider {
    fn default() -> Self {
        Self {
            name: String::new(),
            base_url: String::new(),
            api_key: None,
            clear_api_key: false,
            timeout_seconds: 60.0,
            max_retries: 2,
            custom_headers: BTreeMap::new(),
            enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct CreateModel {
    pub provider_id: String,
    pub model_name: String,
    pub display_name: Option<String>,
    pub context_window: Option<i64>,
    pub max_output_tokens: Option<i64>,
    pub default_temperature: Option<f64>,
    pub capabilities: BTreeMap<AiCapabilityKind, AiCapability>,
    pub enabled: bool,
}

impl Default for CreateModel {
    fn default() -> Self {
        Self {
            provider_id: String::new(),
            model_name: String::new(),
            display_name: None,
            context_window: None,
            max_output_tokens: None,
            default_temperature: None,
            capabilities: BTreeMap::new(),
            enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct UpdateModel {
    pub model_name: String,
    pub display_name: Option<String>,
    pub context_window: Option<i64>,
    pub max_output_tokens: Option<i64>,
    pub default_temperature: Option<f64>,
    pub capabilities: Option<BTreeMap<AiCapabilityKind, AiCapability>>,
    pub enabled: bool,
}

impl Default for UpdateModel {
    fn default() -> Self {
        Self {
            model_name: String::new(),
            display_name: None,
            context_window: None,
            max_output_tokens: None,
            default_temperature: None,
            capabilities: None,
            enabled: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AiBindingsView {
    pub bindings: BTreeMap<String, Option<String>>,
    pub models: Vec<AiModelView>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct AiProbeRequest {
    pub model_id: Option<String>,
    pub checks: Vec<AiProbeCheck>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AiProbeResult {
    pub checks: Vec<AiProbeCheckReport>,
    pub provider: AiProviderView,
    pub model: Option<AiModelView>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct AiUsageFilter {
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub request_type: Option<String>,
    pub status: Option<AiUsageStatus>,
    pub page: i64,
    pub page_size: i64,
}

impl Default for AiUsageFilter {
    fn default() -> Self {
        Self {
            provider_id: None,
            model_id: None,
            request_type: None,
            status: None,
            page: 1,
            page_size: 20,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AiUsageView {
    pub id: String,
    pub generation_job_id: Option<String>,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub provider_name: String,
    pub model_name: String,
    pub request_type: String,
    pub status: AiUsageStatus,
    pub request_at: i64,
    pub response_at: Option<i64>,
    pub latency_ms: Option<i64>,
    pub http_status: Option<i64>,
    pub prompt_tokens: Option<i64>,
    pub completion_tokens: Option<i64>,
    pub total_tokens: Option<i64>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub upstream_request_id: Option<String>,
    pub related_entity_type: Option<String>,
    pub related_entity_id: Option<String>,
    pub metadata: Option<serde_json::Value>,
    pub created_at: i64,
}

impl From<AiUsageLog> for AiUsageView {
    fn from(log: AiUsageLog) -> Self {
        Self {
            id: log.id,
            generation_job_id: log.record.generation_job_id,
            provider_id: log.record.provider_id,
            model_id: log.record.model_id,
            provider_name: log.record.provider_name,
            model_name: log.record.model_name,
            request_type: log.record.request_type,
            status: log.record.status,
            request_at: log.record.request_at,
            response_at: log.record.response_at,
            latency_ms: log.record.latency_ms,
            http_status: log.record.http_status,
            prompt_tokens: log.record.prompt_tokens,
            completion_tokens: log.record.completion_tokens,
            total_tokens: log.record.total_tokens,
            error_code: log.record.error_code,
            error_message: log.record.error_message,
            upstream_request_id: log.record.upstream_request_id,
            related_entity_type: log.record.related_entity_type,
            related_entity_id: log.record.related_entity_id,
            metadata: log.record.metadata,
            created_at: log.created_at,
        }
    }
}

pub fn manual_capabilities(
    capabilities: BTreeMap<AiCapabilityKind, AiCapability>,
    now_ms: i64,
) -> BTreeMap<AiCapabilityKind, AiCapability> {
    capabilities
        .into_iter()
        .map(|(kind, mut capability)| {
            capability.source = AiCapabilitySource::Manual;
            capability.checked_at = Some(now_ms);
            (kind, capability)
        })
        .collect()
}
