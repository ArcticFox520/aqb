use std::collections::BTreeMap;
use std::time::Duration;

use aqb_application::ai::{
    AiAttemptUsage, AiChatRequest, AiChatResult, AiClient, AiClientError, AiClientErrorKind,
    AiConnection, AiListModelsResult, AiProbeCheck, AiProbeCheckReport, AiProbeReport,
};
use aqb_common::now_ms;
use aqb_domain::{
    AiCapabilities, AiCapability, AiCapabilityKind, AiCapabilitySource, AiProbeStatus,
    AiTestStatus, AiUsageStatus,
};
use async_trait::async_trait;
use reqwest::header::{HeaderName, HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use reqwest::{Client, Method};
use serde_json::{json, Value};

use crate::probe::{json_object_format, json_schema_format, probe_image_data_url};
use crate::prompt::parse_json_object_text;

const MAX_ERROR_CHARS: usize = 300;
const RETRY_BASE_DELAY_MS: u64 = 50;

#[derive(Debug, Clone, Default)]
pub struct OpenAiCompatibleClient;

impl OpenAiCompatibleClient {
    pub fn new() -> Self {
        Self
    }

    async fn request_json(
        &self,
        connection: &AiConnection,
        method: Method,
        path: &str,
        body: Option<&Value>,
        request_type: &str,
    ) -> Result<(Value, Vec<AiAttemptUsage>), AiClientError> {
        let http = self.build_http_client(connection)?;
        let custom_headers = custom_headers(connection)?;
        let authorization = authorization_header(connection)?;
        let url = endpoint(&connection.base_url, path);
        let max_retries = connection.max_retries.max(0);
        let mut usage = Vec::new();
        let mut last_error = None;

        for attempt in 0..=max_retries {
            let request_at = now_ms();
            let mut builder = http
                .request(method.clone(), &url)
                .header(ACCEPT, "application/json");
            for (name, value) in &custom_headers {
                builder = builder.header(name.clone(), value.clone());
            }
            if let Some(authorization) = &authorization {
                builder = builder.header(AUTHORIZATION, authorization.clone());
            }
            if let Some(body) = body {
                builder = builder.header(CONTENT_TYPE, "application/json").json(body);
            }
            let response = builder.send().await;
            let response_at = now_ms();
            match response {
                Err(error) => {
                    let timeout = error.is_timeout();
                    let (status, kind, code, message) = if timeout {
                        (
                            AiUsageStatus::Timeout,
                            AiClientErrorKind::Timeout,
                            "timeout",
                            "请求超时",
                        )
                    } else {
                        (
                            AiUsageStatus::Error,
                            AiClientErrorKind::Network,
                            "network",
                            "网络请求失败",
                        )
                    };
                    usage.push(attempt_usage(
                        request_type,
                        status,
                        request_at,
                        response_at,
                        None,
                        (None, None, None),
                        Some(code.to_owned()),
                        Some(message.to_owned()),
                        None,
                    ));
                    last_error = Some(AiClientError {
                        kind,
                        message: message.to_owned(),
                        retryable: true,
                        http_status: None,
                        usage: usage.clone(),
                    });
                    if attempt < max_retries {
                        sleep_backoff(attempt).await;
                        continue;
                    }
                    break;
                }
                Ok(response) => {
                    let status = response.status();
                    let request_id = response
                        .headers()
                        .get("x-request-id")
                        .and_then(|value| value.to_str().ok())
                        .map(str::to_owned);
                    let text = match response.text().await {
                        Ok(text) => text,
                        Err(error) => {
                            let timeout = error.is_timeout();
                            let (usage_status, kind, code, message) = if timeout {
                                (
                                    AiUsageStatus::Timeout,
                                    AiClientErrorKind::Timeout,
                                    "timeout",
                                    "请求超时",
                                )
                            } else {
                                (
                                    AiUsageStatus::Error,
                                    AiClientErrorKind::Network,
                                    "network",
                                    "网络请求失败",
                                )
                            };
                            usage.push(attempt_usage(
                                request_type,
                                usage_status,
                                request_at,
                                response_at,
                                Some(status.as_u16() as i64),
                                (None, None, None),
                                Some(code.to_owned()),
                                Some(message.to_owned()),
                                request_id,
                            ));
                            last_error = Some(AiClientError {
                                kind,
                                message: message.to_owned(),
                                retryable: true,
                                http_status: Some(status.as_u16() as i64),
                                usage: usage.clone(),
                            });
                            if attempt < max_retries {
                                sleep_backoff(attempt).await;
                                continue;
                            }
                            break;
                        }
                    };
                    if !status.is_success() {
                        let http_status = status.as_u16() as i64;
                        let sanitized = sanitize_error_text(&text, connection.api_key.as_deref());
                        let error_code = format!("http_{}", status.as_u16());
                        let retryable = status.as_u16() == 429 || status.is_server_error();
                        usage.push(attempt_usage(
                            request_type,
                            AiUsageStatus::Error,
                            request_at,
                            response_at,
                            Some(http_status),
                            (None, None, None),
                            Some(error_code),
                            Some(sanitized.clone()),
                            request_id,
                        ));
                        let message = if sanitized.is_empty() {
                            format!("上游返回 HTTP {}", status.as_u16())
                        } else {
                            format!("上游返回 HTTP {}: {sanitized}", status.as_u16())
                        };
                        last_error = Some(AiClientError {
                            kind: AiClientErrorKind::Http,
                            message,
                            retryable,
                            http_status: Some(http_status),
                            usage: usage.clone(),
                        });
                        if retryable && attempt < max_retries {
                            sleep_backoff(attempt).await;
                            continue;
                        }
                        break;
                    }
                    match serde_json::from_str::<Value>(&text) {
                        Ok(value) => {
                            let (prompt_tokens, completion_tokens, total_tokens) =
                                token_usage(&value);
                            let upstream_request_id = request_id.or_else(|| {
                                value.get("id").and_then(Value::as_str).map(str::to_owned)
                            });
                            usage.push(attempt_usage(
                                request_type,
                                AiUsageStatus::Success,
                                request_at,
                                response_at,
                                Some(status.as_u16() as i64),
                                (prompt_tokens, completion_tokens, total_tokens),
                                None,
                                None,
                                upstream_request_id,
                            ));
                            return Ok((value, usage));
                        }
                        Err(_) => {
                            let message = "上游响应不是有效 JSON";
                            usage.push(attempt_usage(
                                request_type,
                                AiUsageStatus::Error,
                                request_at,
                                response_at,
                                Some(status.as_u16() as i64),
                                (None, None, None),
                                Some("invalid_response".to_owned()),
                                Some(message.to_owned()),
                                request_id,
                            ));
                            last_error = Some(AiClientError {
                                kind: AiClientErrorKind::InvalidResponse,
                                message: message.to_owned(),
                                retryable: false,
                                http_status: Some(status.as_u16() as i64),
                                usage: usage.clone(),
                            });
                            break;
                        }
                    }
                }
            }
        }
        Err(last_error.unwrap_or_else(|| configuration_error("请求失败")))
    }

    fn build_http_client(&self, connection: &AiConnection) -> Result<Client, AiClientError> {
        let timeout = if connection.timeout_seconds.is_finite() && connection.timeout_seconds > 0.0
        {
            connection.timeout_seconds
        } else {
            60.0
        };
        Client::builder()
            .timeout(Duration::from_secs_f64(timeout))
            .build()
            .map_err(|_| configuration_error("HTTP 客户端初始化失败"))
    }

    fn chat_body(
        connection: &AiConnection,
        messages: Vec<Value>,
        response_format: Option<Value>,
        temperature: Option<f64>,
        max_tokens: Option<i64>,
    ) -> Value {
        let mut body = json!({
            "model": connection.model_name,
            "messages": messages,
        });
        if let Some(response_format) = response_format {
            body["response_format"] = response_format;
        }
        if let Some(temperature) = temperature.or(connection.temperature) {
            body["temperature"] = json!(temperature);
        }
        if let Some(max_tokens) = max_tokens {
            body["max_tokens"] = json!(max_tokens);
        }
        body
    }

    async fn probe_connectivity(&self, connection: &AiConnection) -> CheckOutcome {
        let has_model = has_model(connection);
        if has_model && connection.model_name.trim().is_empty() {
            return CheckOutcome::failure("缺少模型名称");
        }
        if has_model {
            let body = Self::chat_body(
                connection,
                vec![json!({"role": "user", "content": "Reply with OK."})],
                None,
                Some(0.0),
                Some(8),
            );
            match self
                .request_json(
                    connection,
                    Method::POST,
                    "/chat/completions",
                    Some(&body),
                    "probe_connectivity",
                )
                .await
            {
                Ok((value, usage)) => {
                    let ok = extract_chat_content(&value)
                        .is_some_and(|content| !content.trim().is_empty());
                    CheckOutcome {
                        ok,
                        supported: None,
                        error: (!ok).then(|| "响应缺少可用内容".to_owned()),
                        capabilities: BTreeMap::new(),
                        usage,
                    }
                }
                Err(error) => CheckOutcome {
                    ok: false,
                    supported: None,
                    error: Some(error.message),
                    capabilities: BTreeMap::new(),
                    usage: error.usage,
                },
            }
        } else {
            match self
                .request_json(
                    connection,
                    Method::GET,
                    "/models",
                    None,
                    "probe_connectivity",
                )
                .await
            {
                Ok((_value, usage)) => CheckOutcome {
                    ok: true,
                    supported: None,
                    error: None,
                    capabilities: BTreeMap::new(),
                    usage,
                },
                Err(error) => CheckOutcome {
                    ok: false,
                    supported: None,
                    error: Some(error.message),
                    capabilities: BTreeMap::new(),
                    usage: error.usage,
                },
            }
        }
    }

    async fn probe_structured(&self, connection: &AiConnection) -> CheckOutcome {
        let now = now_ms();
        let messages = vec![json!({
            "role": "user",
            "content": "Return a JSON object with boolean ok and integer value 42. Output only JSON."
        })];
        let schema_body = Self::chat_body(
            connection,
            messages.clone(),
            Some(json_schema_format()),
            Some(0.0),
            None,
        );
        let mut usage = Vec::new();
        let mut schema_explicit_false = false;
        match self
            .request_json(
                connection,
                Method::POST,
                "/chat/completions",
                Some(&schema_body),
                "probe_structured_output",
            )
            .await
        {
            Ok((value, mut attempt_usage)) => {
                if structured_content_valid(&value) {
                    usage.extend(attempt_usage);
                    let mut capabilities = AiCapabilities::new();
                    capabilities.insert(
                        AiCapabilityKind::StructuredOutput,
                        capability(Some(true), None, now),
                    );
                    capabilities.insert(
                        AiCapabilityKind::JsonMode,
                        capability(Some(true), Some("由 json_schema 探测推断".to_owned()), now),
                    );
                    return CheckOutcome {
                        ok: true,
                        supported: Some(true),
                        error: None,
                        capabilities,
                        usage,
                    };
                }
                mark_last_invalid(&mut attempt_usage, "结构化输出不是有效 JSON");
                usage.extend(attempt_usage);
            }
            Err(error) => {
                schema_explicit_false = explicit_unsupported(&error);
                usage.extend(error.usage);
                if !schema_explicit_false && error.kind != AiClientErrorKind::InvalidResponse {
                    let mut capabilities = AiCapabilities::new();
                    capabilities.insert(
                        AiCapabilityKind::StructuredOutput,
                        capability(None, Some(error.message.clone()), now),
                    );
                    return CheckOutcome {
                        ok: false,
                        supported: None,
                        error: Some(error.message),
                        capabilities,
                        usage,
                    };
                }
            }
        }

        let fallback_body = Self::chat_body(
            connection,
            messages,
            Some(json_object_format()),
            Some(0.0),
            None,
        );
        match self
            .request_json(
                connection,
                Method::POST,
                "/chat/completions",
                Some(&fallback_body),
                "probe_structured_output",
            )
            .await
        {
            Ok((value, mut attempt_usage)) => {
                let valid = structured_content_valid(&value);
                if valid {
                    usage.extend(attempt_usage);
                    let mut capabilities = AiCapabilities::new();
                    capabilities.insert(
                        AiCapabilityKind::StructuredOutput,
                        capability(
                            Some(false),
                            Some("json_schema 不受支持，已回退 json_object".to_owned()),
                            now,
                        ),
                    );
                    capabilities.insert(
                        AiCapabilityKind::JsonMode,
                        capability(Some(true), None, now),
                    );
                    return CheckOutcome {
                        ok: true,
                        supported: Some(false),
                        error: None,
                        capabilities,
                        usage,
                    };
                }
                mark_last_invalid(&mut attempt_usage, "JSON 模式未返回有效对象");
                usage.extend(attempt_usage);
                let mut capabilities = AiCapabilities::new();
                capabilities.insert(
                    AiCapabilityKind::StructuredOutput,
                    capability(Some(false), Some("JSON 模式未返回有效对象".to_owned()), now),
                );
                capabilities.insert(
                    AiCapabilityKind::JsonMode,
                    capability(Some(false), Some("JSON 模式未返回有效对象".to_owned()), now),
                );
                CheckOutcome {
                    ok: false,
                    supported: Some(false),
                    error: Some("JSON 模式未返回有效对象".to_owned()),
                    capabilities,
                    usage,
                }
            }
            Err(error) => {
                let json_mode_supported = if explicit_unsupported(&error) {
                    Some(false)
                } else {
                    None
                };
                let structured_supported =
                    if schema_explicit_false || json_mode_supported == Some(false) {
                        Some(false)
                    } else {
                        None
                    };
                usage.extend(error.usage);
                let mut capabilities = AiCapabilities::new();
                capabilities.insert(
                    AiCapabilityKind::StructuredOutput,
                    capability(structured_supported, Some(error.message.clone()), now),
                );
                capabilities.insert(
                    AiCapabilityKind::JsonMode,
                    capability(json_mode_supported, Some(error.message.clone()), now),
                );
                CheckOutcome {
                    ok: false,
                    supported: structured_supported,
                    error: Some(error.message),
                    capabilities,
                    usage,
                }
            }
        }
    }

    async fn probe_vision(&self, connection: &AiConnection) -> CheckOutcome {
        let now = now_ms();
        let body = Self::chat_body(
            connection,
            vec![json!({
                "role": "user",
                "content": [
                    {"type": "text", "text": "What number is shown in this image? Reply with the number only."},
                    {"type": "image_url", "image_url": {"url": probe_image_data_url()}}
                ]
            })],
            None,
            Some(0.0),
            None,
        );
        let mut capabilities = AiCapabilities::new();
        match self
            .request_json(
                connection,
                Method::POST,
                "/chat/completions",
                Some(&body),
                "probe_vision",
            )
            .await
        {
            Ok((value, mut usage)) => {
                let recognized =
                    extract_chat_content(&value).is_some_and(|content| content.contains("42"));
                if recognized {
                    capabilities
                        .insert(AiCapabilityKind::Vision, capability(Some(true), None, now));
                    CheckOutcome {
                        ok: true,
                        supported: Some(true),
                        error: None,
                        capabilities,
                        usage,
                    }
                } else {
                    mark_last_invalid(&mut usage, "模型未识别测试图");
                    capabilities.insert(
                        AiCapabilityKind::Vision,
                        capability(Some(false), Some("模型未识别测试图".to_owned()), now),
                    );
                    CheckOutcome {
                        ok: false,
                        supported: Some(false),
                        error: Some("模型未识别测试图".to_owned()),
                        capabilities,
                        usage,
                    }
                }
            }
            Err(error) => {
                let supported = if explicit_unsupported(&error) {
                    Some(false)
                } else {
                    None
                };
                capabilities.insert(
                    AiCapabilityKind::Vision,
                    capability(supported, Some(error.message.clone()), now),
                );
                CheckOutcome {
                    ok: false,
                    supported,
                    error: Some(error.message),
                    capabilities,
                    usage: error.usage,
                }
            }
        }
    }
}

#[async_trait]
impl AiClient for OpenAiCompatibleClient {
    async fn list_models(
        &self,
        connection: &AiConnection,
    ) -> Result<AiListModelsResult, AiClientError> {
        let (value, mut usage) = self
            .request_json(connection, Method::GET, "/models", None, "list_models")
            .await?;
        let Some(models) = parse_model_ids(&value) else {
            let message = "模型列表响应格式无效";
            mark_last_invalid(&mut usage, message);
            return Err(AiClientError {
                kind: AiClientErrorKind::InvalidResponse,
                message: message.to_owned(),
                retryable: false,
                http_status: usage.last().and_then(|usage| usage.http_status),
                usage,
            });
        };
        Ok(AiListModelsResult { models, usage })
    }

    async fn chat(
        &self,
        connection: &AiConnection,
        request: AiChatRequest,
    ) -> Result<AiChatResult, AiClientError> {
        if connection.model_name.trim().is_empty() {
            return Err(configuration_error("缺少模型名称"));
        }
        let messages = request
            .messages
            .into_iter()
            .map(|message| {
                let content = if message.images.is_empty() {
                    json!(message.content)
                } else {
                    let mut parts = vec![json!({
                        "type": "text",
                        "text": message.content,
                    })];
                    for image in message.images {
                        parts.push(json!({
                            "type": "image_url",
                            "image_url": {
                                "url": format!(
                                    "data:{};base64,{}",
                                    image.media_type, image.data_base64
                                )
                            }
                        }));
                    }
                    Value::Array(parts)
                };
                json!({
                    "role": message.role,
                    "content": content,
                })
            })
            .collect();
        let response_format = if request.json_mode && connection.json_mode {
            Some(json_object_format())
        } else {
            None
        };
        let body = Self::chat_body(
            connection,
            messages,
            response_format,
            request.temperature,
            request.max_tokens,
        );
        let (value, mut usage) = self
            .request_json(
                connection,
                Method::POST,
                "/chat/completions",
                Some(&body),
                "chat",
            )
            .await?;
        let Some(content) = extract_chat_content(&value) else {
            let message = "响应缺少消息内容";
            mark_last_invalid(&mut usage, message);
            return Err(AiClientError {
                kind: AiClientErrorKind::InvalidResponse,
                message: message.to_owned(),
                retryable: false,
                http_status: usage.last().and_then(|usage| usage.http_status),
                usage,
            });
        };
        Ok(AiChatResult {
            content: content.to_owned(),
            usage,
        })
    }

    async fn probe(&self, connection: &AiConnection, checks: &[AiProbeCheck]) -> AiProbeReport {
        let checks = normalize_checks(checks);
        let has_model = has_model(connection);
        let mut report = AiProbeReport::default();
        let mut connectivity: Option<(bool, Option<String>)> = None;
        let mut model_unknown = false;

        for check in checks {
            match check {
                AiProbeCheck::Connectivity => {
                    let outcome = self.probe_connectivity(connection).await;
                    connectivity = Some((outcome.ok, outcome.error.clone()));
                    report.checks.push(AiProbeCheckReport {
                        check,
                        ok: outcome.ok,
                        supported: outcome.supported,
                        error: outcome.error,
                    });
                    report.usage.extend(outcome.usage);
                    report.capabilities.extend(outcome.capabilities);
                }
                AiProbeCheck::StructuredOutput | AiProbeCheck::Vision => {
                    if !has_model || connection.model_name.trim().is_empty() {
                        report.checks.push(AiProbeCheckReport {
                            check,
                            ok: false,
                            supported: None,
                            error: Some("模型级探测需要指定 model_id".to_owned()),
                        });
                        if has_model {
                            model_unknown = true;
                        }
                        continue;
                    }
                    let outcome = if check == AiProbeCheck::StructuredOutput {
                        self.probe_structured(connection).await
                    } else {
                        self.probe_vision(connection).await
                    };
                    if outcome.supported.is_none() {
                        model_unknown = true;
                    }
                    report.checks.push(AiProbeCheckReport {
                        check,
                        ok: outcome.ok,
                        supported: outcome.supported,
                        error: outcome.error,
                    });
                    report.usage.extend(outcome.usage);
                    report.capabilities.extend(outcome.capabilities);
                }
            }
        }

        if let Some((ok, error)) = &connectivity {
            report.provider_status = Some(if *ok {
                AiTestStatus::Ok
            } else {
                AiTestStatus::Failed
            });
            report.provider_message = Some(if *ok {
                "连接成功".to_owned()
            } else {
                error.clone().unwrap_or_else(|| "连接失败".to_owned())
            });
        }
        if has_model {
            report.model_status = Some(if connectivity.as_ref().is_some_and(|(ok, _)| !ok) {
                AiProbeStatus::Failed
            } else if model_unknown {
                AiProbeStatus::Partial
            } else {
                AiProbeStatus::Ok
            });
        }
        report
    }
}

struct CheckOutcome {
    ok: bool,
    supported: Option<bool>,
    error: Option<String>,
    capabilities: AiCapabilities,
    usage: Vec<AiAttemptUsage>,
}

impl CheckOutcome {
    fn failure(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            supported: None,
            error: Some(message.into()),
            capabilities: BTreeMap::new(),
            usage: Vec::new(),
        }
    }
}

fn endpoint(base_url: &str, path: &str) -> String {
    format!(
        "{}/{}",
        base_url.trim_end_matches('/'),
        path.trim_start_matches('/')
    )
}

fn custom_headers(
    connection: &AiConnection,
) -> Result<Vec<(HeaderName, HeaderValue)>, AiClientError> {
    let mut headers = Vec::new();
    for (name, value) in &connection.custom_headers {
        let lower = name.trim().to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "authorization" | "cookie" | "proxy-authorization"
        ) {
            continue;
        }
        let header_name = HeaderName::from_bytes(name.trim().as_bytes())
            .map_err(|_| configuration_error("自定义 Header 名称无效"))?;
        let header_value = HeaderValue::from_str(value)
            .map_err(|_| configuration_error("自定义 Header 值无效"))?;
        headers.push((header_name, header_value));
    }
    Ok(headers)
}

fn authorization_header(connection: &AiConnection) -> Result<Option<HeaderValue>, AiClientError> {
    let Some(key) = connection.api_key.as_deref() else {
        return Ok(None);
    };
    HeaderValue::from_str(&format!("Bearer {key}"))
        .map(Some)
        .map_err(|_| configuration_error("API Key 无法作为请求头"))
}

fn configuration_error(message: &str) -> AiClientError {
    AiClientError {
        kind: AiClientErrorKind::Configuration,
        message: message.to_owned(),
        retryable: false,
        http_status: None,
        usage: Vec::new(),
    }
}

async fn sleep_backoff(attempt: i32) {
    let exponent = attempt.clamp(0, 3) as u32;
    let delay = RETRY_BASE_DELAY_MS.saturating_mul(1_u64 << exponent);
    tokio::time::sleep(Duration::from_millis(delay)).await;
}

#[allow(clippy::too_many_arguments)]
fn attempt_usage(
    request_type: &str,
    status: AiUsageStatus,
    request_at: i64,
    response_at: i64,
    http_status: Option<i64>,
    tokens: (Option<i64>, Option<i64>, Option<i64>),
    error_code: Option<String>,
    error_message: Option<String>,
    upstream_request_id: Option<String>,
) -> AiAttemptUsage {
    AiAttemptUsage {
        request_type: request_type.to_owned(),
        status,
        request_at,
        response_at: Some(response_at),
        latency_ms: Some((response_at - request_at).max(0)),
        http_status,
        prompt_tokens: tokens.0,
        completion_tokens: tokens.1,
        total_tokens: tokens.2,
        error_code,
        error_message,
        upstream_request_id,
        metadata: None,
    }
}

fn sanitize_error_text(text: &str, api_key: Option<&str>) -> String {
    let mut sanitized = text.to_owned();
    if let Some(key) = api_key.filter(|key| !key.is_empty()) {
        sanitized = sanitized.replace(key, "[redacted]");
    }
    let sanitized = sanitized.replace(['\r', '\n'], " ");
    sanitized
        .trim()
        .chars()
        .take(MAX_ERROR_CHARS)
        .collect::<String>()
}

fn token_usage(value: &Value) -> (Option<i64>, Option<i64>, Option<i64>) {
    let usage = value.get("usage");
    (
        usage
            .and_then(|usage| usage.get("prompt_tokens"))
            .and_then(Value::as_i64),
        usage
            .and_then(|usage| usage.get("completion_tokens"))
            .and_then(Value::as_i64),
        usage
            .and_then(|usage| usage.get("total_tokens"))
            .and_then(Value::as_i64),
    )
}

fn extract_chat_content(value: &Value) -> Option<&str> {
    value
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
}

fn parse_model_ids(value: &Value) -> Option<Vec<String>> {
    let data = value.get("data")?.as_array()?;
    let mut models = Vec::with_capacity(data.len());
    for item in data {
        models.push(item.get("id")?.as_str()?.to_owned());
    }
    Some(models)
}

fn structured_content_valid(value: &Value) -> bool {
    extract_chat_content(value)
        .and_then(|content| parse_json_object_text(content).ok())
        .is_some()
}

fn mark_last_invalid(usage: &mut [AiAttemptUsage], message: &str) {
    if let Some(last) = usage.last_mut() {
        last.status = AiUsageStatus::Error;
        last.error_code = Some("invalid_response".to_owned());
        last.error_message = Some(message.to_owned());
    }
}

fn explicit_unsupported(error: &AiClientError) -> bool {
    matches!(error.http_status, Some(400 | 404 | 422))
}

fn capability(supported: Option<bool>, note: Option<String>, now: i64) -> AiCapability {
    AiCapability {
        supported,
        source: AiCapabilitySource::Probe,
        checked_at: Some(now),
        note,
    }
}

fn has_model(connection: &AiConnection) -> bool {
    connection.model_id.is_some() || !connection.model_name.trim().is_empty()
}

fn normalize_checks(checks: &[AiProbeCheck]) -> Vec<AiProbeCheck> {
    if checks.is_empty() {
        return vec![AiProbeCheck::Connectivity];
    }
    let mut result = Vec::new();
    for check in checks {
        if !result.contains(check) {
            result.push(*check);
        }
    }
    result
}
