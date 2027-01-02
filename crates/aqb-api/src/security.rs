//! LAN security: bearer token, CIDR/Origin checks, rate limits, security log,
//! request IDs, upload limits and HTTP write gating.

use std::fmt;
use std::fs::OpenOptions;
use std::io::Write;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::RwLock;

use aqb_common::{now_ms, AppError, ErrorCode};
use aqb_security::{
    constant_time_eq, host_is_loopback, host_matches_allowed_origin, is_loopback,
    is_origin_allowed, load_or_create_token, normalize_ip, rotate_token, validate_allowed_origins,
    validate_token, CidrSet, RateLimitOutcome, RateLimiter, TokenError, DEFAULT_LAN_CIDRS,
};
use axum::extract::{ConnectInfo, Extension, Request as AxumRequest, State};
use axum::http::header::{AUTHORIZATION, CONTENT_LENGTH, HOST, ORIGIN, RETRY_AFTER};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::{Deserialize, Serialize};

use crate::{app_error_response, respond_result, ApiState, RequestId};

const REQUEST_ID_HEADER: &str = "x-request-id";
const LOCAL_ONLY_PREFIX: &str = "/api/v1/security/lan";
const MAX_ATTACHMENT_BODY_BYTES: u64 = 64 * 1024 * 1024;
const MAX_DOCUMENT_BODY_BYTES: u64 = 200 * 1024 * 1024;
const UPLOAD_RATE_DIVISOR: u32 = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanSecurityConfig {
    pub lan_enabled: bool,
    pub token: Option<String>,
    pub allowed_origins: Vec<String>,
    pub lan_cidrs: Vec<String>,
    pub rate_limit_per_minute: u32,
}

impl Default for LanSecurityConfig {
    fn default() -> Self {
        Self {
            lan_enabled: false,
            token: None,
            allowed_origins: Vec::new(),
            lan_cidrs: DEFAULT_LAN_CIDRS
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            rate_limit_per_minute: 300,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecuritySetupError {
    InvalidToken,
    InvalidOrigin(String),
    InvalidCidr(String),
    TokenRequired,
    TokenIo,
    RotationUnavailable,
}

impl fmt::Display for SecuritySetupError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidToken => formatter.write_str("LAN token is missing or invalid"),
            Self::InvalidOrigin(message) => write!(formatter, "invalid allowed origin: {message}"),
            Self::InvalidCidr(message) => write!(formatter, "invalid LAN CIDR: {message}"),
            Self::TokenRequired => formatter.write_str("LAN mode requires a bearer token"),
            Self::TokenIo => formatter.write_str("LAN token storage is unavailable"),
            Self::RotationUnavailable => formatter.write_str("LAN token rotation is unavailable"),
        }
    }
}

impl std::error::Error for SecuritySetupError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PeerAddr(pub IpAddr);

pub struct LanSecurity {
    lan_enabled: bool,
    token: RwLock<Option<String>>,
    token_path: Option<PathBuf>,
    allowed_origins: Vec<String>,
    cidrs: CidrSet,
    lan_cidrs: Vec<String>,
    rate_limit_per_minute: u32,
    rate_limiter: RateLimiter,
    upload_limiter: RateLimiter,
    security_log: Option<PathBuf>,
}

impl LanSecurity {
    pub fn new(
        config: LanSecurityConfig,
        token_path: Option<PathBuf>,
        security_log: Option<PathBuf>,
    ) -> Result<Self, SecuritySetupError> {
        let allowed_origins = validate_allowed_origins(&config.allowed_origins)
            .map_err(|error| SecuritySetupError::InvalidOrigin(error.to_string()))?;
        let lan_cidrs = if config.lan_cidrs.is_empty() {
            DEFAULT_LAN_CIDRS
                .iter()
                .map(|value| (*value).to_owned())
                .collect::<Vec<_>>()
        } else {
            config.lan_cidrs.clone()
        };
        let cidrs = CidrSet::parse(&lan_cidrs)
            .map_err(|error| SecuritySetupError::InvalidCidr(error.to_string()))?;
        let explicit_token = config.token.is_some();
        let token = match config.token.as_deref() {
            Some(token) => {
                let token = token.trim();
                if !validate_token(token) {
                    return Err(SecuritySetupError::InvalidToken);
                }
                Some(token.to_owned())
            }
            None if config.lan_enabled => {
                let path = token_path
                    .as_ref()
                    .ok_or(SecuritySetupError::TokenRequired)?;
                match load_or_create_token(path) {
                    Ok(token) => Some(token),
                    Err(TokenError::Invalid) => return Err(SecuritySetupError::InvalidToken),
                    Err(TokenError::Io) => return Err(SecuritySetupError::TokenIo),
                }
            }
            None => None,
        };
        let rate_limiter = RateLimiter::per_minute(config.rate_limit_per_minute);
        let upload_limit = if config.rate_limit_per_minute == 0 {
            0
        } else {
            (config.rate_limit_per_minute / UPLOAD_RATE_DIVISOR).max(1)
        };
        Ok(Self {
            lan_enabled: config.lan_enabled,
            token: RwLock::new(token),
            // A token supplied by environment/CLI is fixed for the lifetime of
            // the configuration; rotating a file could not survive a restart.
            token_path: if explicit_token { None } else { token_path },
            allowed_origins,
            cidrs,
            lan_cidrs,
            rate_limit_per_minute: config.rate_limit_per_minute,
            rate_limiter,
            upload_limiter: RateLimiter::per_minute(upload_limit),
            security_log,
        })
    }

    pub fn local_default() -> Self {
        Self::new(LanSecurityConfig::default(), None, None)
            .expect("default loopback security configuration is valid")
    }

    pub fn lan_enabled(&self) -> bool {
        self.lan_enabled
    }

    pub fn token_configured(&self) -> bool {
        self.token
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_some()
    }

    pub fn token(&self) -> Option<String> {
        self.token
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn token_rotatable(&self) -> bool {
        self.token_path.is_some()
    }

    pub fn allowed_origins(&self) -> &[String] {
        &self.allowed_origins
    }

    pub fn lan_cidrs(&self) -> &[String] {
        &self.lan_cidrs
    }

    pub fn rate_limit_per_minute(&self) -> u32 {
        self.rate_limit_per_minute
    }

    pub fn cidrs(&self) -> &CidrSet {
        &self.cidrs
    }

    pub fn check_token(&self, candidate: Option<&str>) -> bool {
        let Some(candidate) = candidate else {
            return false;
        };
        let token = self
            .token
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        token
            .as_deref()
            .is_some_and(|expected| constant_time_eq(expected, candidate))
    }

    pub fn origin_allowed(&self, origin: &str, host: Option<&str>) -> bool {
        is_origin_allowed(origin, host, &self.allowed_origins)
    }

    pub fn host_allowed(&self, host: &str) -> bool {
        host_is_loopback(host) || host_matches_allowed_origin(host, &self.allowed_origins)
    }

    pub fn check_rate(&self, peer: IpAddr, upload: bool) -> RateLimitOutcome {
        if upload {
            self.upload_limiter.check(peer)
        } else {
            self.rate_limiter.check(peer)
        }
    }

    pub fn rotate_token(&self) -> Result<String, SecuritySetupError> {
        let Some(path) = self.token_path.as_ref() else {
            return Err(SecuritySetupError::RotationUnavailable);
        };
        let token = rotate_token(path).map_err(|error| match error {
            TokenError::Invalid => SecuritySetupError::InvalidToken,
            TokenError::Io => SecuritySetupError::TokenIo,
        })?;
        *self
            .token
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(token.clone());
        Ok(token)
    }

    pub fn status(&self) -> LanStatusView {
        LanStatusView {
            lan_enabled: self.lan_enabled,
            token_configured: self.token_configured(),
            token_rotatable: self.token_rotatable(),
            allowed_origins: self.allowed_origins.clone(),
            lan_cidrs: self.lan_cidrs.clone(),
            rate_limit_per_minute: self.rate_limit_per_minute,
            local_only_management: true,
        }
    }

    /// Append a structured security event. Never pass tokens, headers or secrets here.
    pub fn record(
        &self,
        event: &str,
        peer: Option<IpAddr>,
        method: Option<&str>,
        path: Option<&str>,
        request_id: Option<&str>,
        reason: Option<&str>,
    ) {
        let Some(log_path) = self.security_log.as_ref() else {
            return;
        };
        if let Some(parent) = log_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut fields = serde_json::Map::new();
        fields.insert("time".to_owned(), serde_json::json!(now_ms()));
        fields.insert("event".to_owned(), serde_json::json!(event));
        if let Some(peer) = peer {
            fields.insert("peer".to_owned(), serde_json::json!(peer.to_string()));
        }
        if let Some(method) = method {
            fields.insert("method".to_owned(), serde_json::json!(method));
        }
        if let Some(path) = path {
            fields.insert("path".to_owned(), serde_json::json!(path));
        }
        if let Some(request_id) = request_id {
            fields.insert("request_id".to_owned(), serde_json::json!(request_id));
        }
        if let Some(reason) = reason {
            fields.insert("reason".to_owned(), serde_json::json!(reason));
        }
        let line = serde_json::Value::Object(fields);
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(log_path) {
            let _ = writeln!(file, "{line}");
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LanStatusView {
    pub lan_enabled: bool,
    pub token_configured: bool,
    pub token_rotatable: bool,
    pub allowed_origins: Vec<String>,
    pub lan_cidrs: Vec<String>,
    pub rate_limit_per_minute: u32,
    pub local_only_management: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LanTokenView {
    pub token: String,
}

pub(crate) fn router() -> Router<ApiState> {
    Router::new()
        .route("/api/v1/security/lan/status", get(lan_status))
        .route("/api/v1/security/lan/token", get(lan_token))
        .route("/api/v1/security/lan/token/rotate", post(rotate_lan_token))
}

#[utoipa::path(
    get,
    path = "/api/v1/security/lan/status",
    tag = "security",
    operation_id = "security_lan_status",
    responses(
        (status = 200, description = "成功", body = crate::ApiEnvelope<LanStatusView>),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
async fn lan_status(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
) -> Response {
    let status = state.security().status();
    respond_result(request_id, StatusCode::OK, Ok::<_, AppError>(status))
}

#[utoipa::path(
    get,
    path = "/api/v1/security/lan/token",
    tag = "security",
    operation_id = "security_lan_token",
    responses(
        (status = 200, description = "成功", body = crate::ApiEnvelope<LanTokenView>),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 404, description = "资源不存在", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
async fn lan_token(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
) -> Response {
    match state.security().token() {
        Some(token) => respond_result(
            request_id,
            StatusCode::OK,
            Ok::<_, AppError>(LanTokenView { token }),
        ),
        None => app_error_response(
            request_id,
            AppError::new(ErrorCode::NotFound, "LAN Token 未启用"),
        ),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/security/lan/token/rotate",
    tag = "security",
    operation_id = "security_lan_token_rotate",
    responses(
        (status = 200, description = "成功", body = crate::ApiEnvelope<LanTokenView>),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
async fn rotate_lan_token(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
) -> Response {
    match state.security().rotate_token() {
        Ok(token) => {
            state.security().record(
                "token_rotated",
                Some(IpAddr::V4(Ipv4Addr::LOCALHOST)),
                Some("POST"),
                Some("/api/v1/security/lan/token/rotate"),
                Some(&request_id.0),
                None,
            );
            respond_result(
                request_id,
                StatusCode::OK,
                Ok::<_, AppError>(LanTokenView { token }),
            )
        }
        Err(error) => app_error_response(
            request_id,
            AppError::new(ErrorCode::Unavailable, error.to_string()),
        ),
    }
}

pub(crate) fn openapi() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(paths(lan_status, lan_token, rotate_lan_token))]
    struct ModuleApi;

    <ModuleApi as utoipa::OpenApi>::openapi()
}

fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(AUTHORIZATION)?.to_str().ok()?.trim();
    let (scheme, token) = value.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = token.trim();
    (!token.is_empty()).then_some(token)
}

fn is_local_only(path: &str) -> bool {
    path.starts_with(LOCAL_ONLY_PREFIX)
}

fn is_upload_route(method: &Method, path: &str) -> bool {
    method == Method::POST
        && (path == "/api/v1/documents"
            || path == "/api/v1/questions/import"
            || path == "/api/v1/questions/import-jobs"
            || (path.starts_with("/api/v1/practice/answers/") && path.ends_with("/attachments")))
}

fn is_exclusive_route(method: &Method, path: &str) -> bool {
    is_write_method(method) && (path == "/api/v1/backups" || path.starts_with("/api/v1/backups/"))
}

fn is_write_method(method: &Method) -> bool {
    matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    )
}

fn is_public_static_request(method: &Method, path: &str) -> bool {
    matches!(*method, Method::GET | Method::HEAD) && !path.starts_with("/api/") && path != "/api"
}

/// GET routes that may persist derived state (statistics cache repair and
/// missing-export cleanup) are gated like writes while a backup/restore holds
/// the exclusive permit or maintenance is active.
fn is_gated_read(method: &Method, path: &str) -> bool {
    method == Method::GET
        && (path.starts_with("/api/v1/statistics")
            || (path.starts_with("/api/v1/exports/") && path.ends_with("/download")))
}

fn is_restore_prepare_route(method: &Method, path: &str) -> bool {
    method == Method::POST && path.starts_with("/api/v1/backups/") && path.ends_with("/restore")
}

fn max_body_bytes(method: &Method, path: &str) -> u64 {
    if method == Method::POST && path == "/api/v1/documents" {
        MAX_DOCUMENT_BODY_BYTES
    } else {
        MAX_ATTACHMENT_BODY_BYTES
    }
}

fn with_request_id_header(mut response: Response, request_id: &str) -> Response {
    if let Ok(value) = HeaderValue::from_str(request_id) {
        response
            .headers_mut()
            .insert(HeaderName::from_static(REQUEST_ID_HEADER), value);
    }
    response
}

#[allow(clippy::too_many_arguments)]
fn deny(
    security: &LanSecurity,
    request_id: &RequestId,
    peer: IpAddr,
    method: &Method,
    path: &str,
    _status: StatusCode,
    code: ErrorCode,
    message: &str,
    event: &str,
    reason: &str,
) -> Response {
    security.record(
        event,
        Some(peer),
        Some(method.as_str()),
        Some(path),
        Some(&request_id.0),
        Some(reason),
    );
    let saved = request_id.0.clone();
    let response = app_error_response(RequestId(saved.clone()), AppError::new(code, message));
    with_request_id_header(response, &saved)
}

fn add_cors_headers(headers: &mut HeaderMap, origin: &str) {
    if let Ok(value) = HeaderValue::from_str(origin) {
        headers.insert(
            HeaderName::from_static("access-control-allow-origin"),
            value,
        );
        headers.insert(
            HeaderName::from_static("access-control-allow-credentials"),
            HeaderValue::from_static("true"),
        );
        headers.insert(
            HeaderName::from_static("vary"),
            HeaderValue::from_static("Origin"),
        );
    }
}

fn preflight_response(origin: &str, request_id: &str) -> Response {
    let mut response = StatusCode::NO_CONTENT.into_response();
    add_cors_headers(response.headers_mut(), origin);
    response.headers_mut().insert(
        HeaderName::from_static("access-control-allow-methods"),
        HeaderValue::from_static("GET, POST, PUT, PATCH, DELETE, OPTIONS"),
    );
    response.headers_mut().insert(
        HeaderName::from_static("access-control-allow-headers"),
        HeaderValue::from_static(
            "Accept, Authorization, Content-Type, Idempotency-Key, Last-Event-ID",
        ),
    );
    response.headers_mut().insert(
        HeaderName::from_static("access-control-max-age"),
        HeaderValue::from_static("600"),
    );
    with_request_id_header(response, request_id)
}

pub(crate) async fn middleware(
    State(state): State<ApiState>,
    mut request: AxumRequest,
    next: Next,
) -> Response {
    let request_id = request
        .headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| uuid::Uuid::parse_str(value).ok())
        .map(|value| value.to_string())
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    request
        .extensions_mut()
        .insert(RequestId(request_id.clone()));

    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|connect| normalize_ip(connect.0.ip()))
        .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
    request.extensions_mut().insert(PeerAddr(peer));
    let loopback = is_loopback(peer);
    let security = state.security().clone();

    if !loopback && !security.lan_enabled() {
        return deny(
            &security,
            &RequestId(request_id),
            peer,
            &method,
            &path,
            StatusCode::FORBIDDEN,
            ErrorCode::Forbidden,
            "禁止访问",
            "lan_disabled",
            "lan_disabled",
        );
    }
    if !loopback && !security.cidrs().contains(peer) {
        return deny(
            &security,
            &RequestId(request_id),
            peer,
            &method,
            &path,
            StatusCode::FORBIDDEN,
            ErrorCode::Forbidden,
            "禁止访问",
            "cidr_denied",
            "cidr",
        );
    }
    if !loopback && is_local_only(&path) {
        return deny(
            &security,
            &RequestId(request_id),
            peer,
            &method,
            &path,
            StatusCode::FORBIDDEN,
            ErrorCode::Forbidden,
            "禁止访问",
            "local_only_denied",
            "local_only",
        );
    }

    let host = match request.headers().get(HOST) {
        None => None,
        Some(value) => match value.to_str() {
            Ok(host) => Some(host.to_owned()),
            Err(_) => {
                return deny(
                    &security,
                    &RequestId(request_id),
                    peer,
                    &method,
                    &path,
                    StatusCode::FORBIDDEN,
                    ErrorCode::Forbidden,
                    "禁止访问",
                    "host_denied",
                    "invalid_host",
                )
            }
        },
    };
    // Loopback requests must not trust an arbitrary Host header: otherwise a
    // DNS-rebinding page could look same-origin with its own hostname and reach
    // local-only management endpoints (including the LAN token).
    if loopback {
        if let Some(host) = host.as_deref() {
            let trusted =
                security.host_allowed(host) && (!is_local_only(&path) || host_is_loopback(host));
            if !trusted {
                return deny(
                    &security,
                    &RequestId(request_id),
                    peer,
                    &method,
                    &path,
                    StatusCode::FORBIDDEN,
                    ErrorCode::Forbidden,
                    "禁止访问",
                    "host_denied",
                    "host",
                );
            }
        }
    }

    let origin = request
        .headers()
        .get(ORIGIN)
        .map(|value| value.to_str().map(str::to_owned));
    let origin = match origin {
        Some(Ok(origin)) => Some(origin),
        Some(Err(_)) => {
            return deny(
                &security,
                &RequestId(request_id),
                peer,
                &method,
                &path,
                StatusCode::FORBIDDEN,
                ErrorCode::Forbidden,
                "禁止访问",
                "origin_denied",
                "invalid_origin",
            )
        }
        None => None,
    };
    if let Some(origin) = origin.as_deref() {
        if !security.origin_allowed(origin, host.as_deref()) {
            return deny(
                &security,
                &RequestId(request_id),
                peer,
                &method,
                &path,
                StatusCode::FORBIDDEN,
                ErrorCode::Forbidden,
                "禁止访问",
                "origin_denied",
                "origin",
            );
        }
        if method == Method::OPTIONS {
            return preflight_response(origin, &request_id);
        }
    }

    if !loopback && !is_public_static_request(&method, &path) {
        let candidate = bearer_token(request.headers());
        if !security.check_token(candidate) {
            let reason = if candidate.is_some() {
                "invalid"
            } else {
                "missing"
            };
            return deny(
                &security,
                &RequestId(request_id),
                peer,
                &method,
                &path,
                StatusCode::UNAUTHORIZED,
                ErrorCode::Unauthorized,
                "未授权",
                "token_failed",
                reason,
            );
        }
    }

    let upload = is_upload_route(&method, &path);
    if let RateLimitOutcome::Limited {
        retry_after_seconds,
    } = security.check_rate(peer, upload)
    {
        let saved = request_id.clone();
        let mut response = deny(
            &security,
            &RequestId(request_id),
            peer,
            &method,
            &path,
            StatusCode::TOO_MANY_REQUESTS,
            ErrorCode::TooManyRequests,
            "请求过于频繁",
            "rate_limited",
            if upload { "upload" } else { "request" },
        );
        if let Ok(value) = HeaderValue::from_str(&retry_after_seconds.to_string()) {
            response.headers_mut().insert(RETRY_AFTER, value);
        }
        return with_request_id_header(response, &saved);
    }

    if is_write_method(&method) || method == Method::POST {
        if let Some(length) = request
            .headers()
            .get(CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok())
        {
            if length > max_body_bytes(&method, &path) {
                return deny(
                    &security,
                    &RequestId(request_id),
                    peer,
                    &method,
                    &path,
                    StatusCode::PAYLOAD_TOO_LARGE,
                    ErrorCode::FileTooLarge,
                    "请求体过大",
                    "upload_limit",
                    "content_length",
                );
            }
        }
    }

    if (is_write_method(&method) || is_gated_read(&method, &path))
        && state.application().is_maintenance()
        && !is_restore_prepare_route(&method, &path)
    {
        return deny(
            &security,
            &RequestId(request_id),
            peer,
            &method,
            &path,
            StatusCode::SERVICE_UNAVAILABLE,
            ErrorCode::Maintenance,
            "maintenance",
            "maintenance_rejected",
            "maintenance_mode",
        );
    }

    let write_guard = if (is_write_method(&method) && !is_exclusive_route(&method, &path))
        || is_gated_read(&method, &path)
    {
        match state.application().gate().try_shared() {
            Some(guard) => Some(guard),
            None => {
                return deny(
                    &security,
                    &RequestId(request_id),
                    peer,
                    &method,
                    &path,
                    StatusCode::SERVICE_UNAVAILABLE,
                    ErrorCode::Maintenance,
                    "maintenance",
                    "maintenance_rejected",
                    "write_gate",
                )
            }
        }
    } else {
        None
    };

    let mut response = next.run(request).await;
    drop(write_guard);
    if let Some(origin) = origin.as_deref() {
        add_cors_headers(response.headers_mut(), origin);
    }
    with_request_id_header(response, &request_id)
}
