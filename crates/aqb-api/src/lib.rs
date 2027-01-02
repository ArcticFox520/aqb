//! HTTP adapter exposing the `/api/v1` routes, OpenAPI and optional static Web.

use std::path::PathBuf;
use std::sync::Arc;

use aqb_application::Application;
use aqb_common::{AppError, AppInfo, ErrorCode, HealthReport};
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::middleware;

use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::Value;

mod ai;
mod backups;
mod content;
mod documents;
mod jobs;
mod learning;
pub mod security;
mod settings;
mod sse;
mod transfers;
mod web;

/// Shared API state. The HTTP adapter never owns business logic.
#[derive(Clone)]
pub struct ApiState {
    application: Arc<Application>,
    security: Arc<security::LanSecurity>,
    web_dir: Option<Arc<PathBuf>>,
    shutdown: tokio::sync::watch::Sender<bool>,
}

impl ApiState {
    pub fn new(application: Arc<Application>) -> Self {
        Self::with_security(
            application,
            Arc::new(security::LanSecurity::local_default()),
            None,
        )
    }

    pub(crate) fn with_security(
        application: Arc<Application>,
        security: Arc<security::LanSecurity>,
        web_dir: Option<PathBuf>,
    ) -> Self {
        let (shutdown, _) = tokio::sync::watch::channel(false);
        Self::with_security_and_shutdown(application, security, web_dir, shutdown)
    }

    pub(crate) fn with_security_and_shutdown(
        application: Arc<Application>,
        security: Arc<security::LanSecurity>,
        web_dir: Option<PathBuf>,
        shutdown: tokio::sync::watch::Sender<bool>,
    ) -> Self {
        Self {
            application,
            security,
            web_dir: web_dir.map(Arc::new),
            shutdown,
        }
    }

    pub(crate) fn application(&self) -> &Application {
        &self.application
    }

    pub(crate) fn security(&self) -> &Arc<security::LanSecurity> {
        &self.security
    }

    pub(crate) fn web_dir(&self) -> Option<&std::path::Path> {
        self.web_dir.as_deref().map(PathBuf::as_path)
    }

    pub(crate) fn shutdown_receiver(&self) -> tokio::sync::watch::Receiver<bool> {
        self.shutdown.subscribe()
    }
}

/// Uniform successful response envelope.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ApiEnvelope<T> {
    pub code: i32,
    pub message: String,
    pub data: T,
    pub request_id: String,
}

impl<T> ApiEnvelope<T> {
    pub(crate) fn success(data: T, request_id: String) -> Self {
        Self {
            code: ErrorCode::Success.as_i32(),
            message: "success".to_owned(),
            data,
            request_id,
        }
    }
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ErrorEnvelope {
    code: i32,
    message: String,
    data: Option<Value>,
    request_id: String,
}

#[derive(Clone, Debug)]
pub(crate) struct RequestId(pub(crate) String);

/// Build the API router with the safe loopback-only defaults used by tests and
/// embedders that do not configure LAN access.
pub fn router(application: Arc<Application>) -> Router {
    router_with_security(
        application,
        Arc::new(security::LanSecurity::local_default()),
        None,
    )
}

/// Build the full API/static router with explicit LAN security and optional
/// static web root.
pub fn router_with_security(
    application: Arc<Application>,
    security: Arc<security::LanSecurity>,
    web_dir: Option<PathBuf>,
) -> Router {
    let (shutdown, _) = tokio::sync::watch::channel(false);
    router_with_security_and_shutdown(application, security, web_dir, shutdown)
}

/// Build the full API/static router with explicit LAN security, optional
/// static web root and a server shutdown channel used to close SSE streams.
pub fn router_with_security_and_shutdown(
    application: Arc<Application>,
    security: Arc<security::LanSecurity>,
    web_dir: Option<PathBuf>,
    shutdown: tokio::sync::watch::Sender<bool>,
) -> Router {
    let state = ApiState::with_security_and_shutdown(application, security, web_dir, shutdown);
    Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/info", get(info))
        .route("/api/v1/openapi.json", get(openapi_json))
        .merge(content::router())
        .merge(documents::router())
        .merge(jobs::router())
        .merge(ai::router())
        .merge(backups::router())
        .merge(learning::router())
        .merge(settings::router())
        .merge(transfers::router())
        .merge(security::router())
        .fallback(web::fallback)
        .method_not_allowed_fallback(method_not_allowed)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            security::middleware,
        ))
        .with_state(state)
}

#[utoipa::path(
    get,
    path = "/api/v1/health",
    tag = "system",
    operation_id = "system_health",
    responses(
        (status = 200, description = "成功", body = crate::ApiEnvelope<serde_json::Value>),
        (status = 400, description = "请求参数无效", body = crate::ErrorEnvelope),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 404, description = "资源不存在", body = crate::ErrorEnvelope),
        (status = 409, description = "资源冲突", body = crate::ErrorEnvelope),
        (status = 422, description = "业务校验失败", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
async fn health(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
) -> Json<ApiEnvelope<HealthReport>> {
    Json(ApiEnvelope::success(
        state.application.health().await,
        request_id.0,
    ))
}

#[utoipa::path(
    get,
    path = "/api/v1/info",
    tag = "system",
    operation_id = "system_info",
    responses(
        (status = 200, description = "成功", body = crate::ApiEnvelope<serde_json::Value>),
        (status = 400, description = "请求参数无效", body = crate::ErrorEnvelope),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 404, description = "资源不存在", body = crate::ErrorEnvelope),
        (status = 409, description = "资源冲突", body = crate::ErrorEnvelope),
        (status = 422, description = "业务校验失败", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
async fn info(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
) -> Json<ApiEnvelope<AppInfo>> {
    Json(ApiEnvelope::success(state.application.info(), request_id.0))
}

#[utoipa::path(
    get,
    path = "/api/v1/openapi.json",
    tag = "system",
    operation_id = "system_openapi_json",
    responses(
        (status = 200, description = "OpenAPI 文档", body = serde_json::Value, content_type = "application/json"),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
pub async fn openapi_json() -> Json<utoipa::openapi::OpenApi> {
    Json(openapi())
}

async fn method_not_allowed(Extension(request_id): Extension<RequestId>) -> Response {
    error_response(
        request_id,
        StatusCode::METHOD_NOT_ALLOWED,
        ErrorCode::MethodNotAllowed,
        "method not allowed",
    )
}

pub(crate) fn error_response(
    request_id: RequestId,
    status: StatusCode,
    code: ErrorCode,
    message: &str,
) -> Response {
    (
        status,
        Json(ErrorEnvelope {
            code: code.as_i32(),
            message: message.to_owned(),
            data: None,
            request_id: request_id.0,
        }),
    )
        .into_response()
}

pub(crate) fn app_error_response(request_id: RequestId, error: AppError) -> Response {
    let status = error_status(error.code);
    (
        status,
        Json(ErrorEnvelope {
            code: error.code.as_i32(),
            message: error.message,
            data: error.data,
            request_id: request_id.0,
        }),
    )
        .into_response()
}

pub(crate) fn parse_json<T>(
    request_id: &RequestId,
    payload: Result<Json<T>, JsonRejection>,
) -> Result<T, Response> {
    payload.map(|Json(value)| value).map_err(|rejection| {
        if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
            error_response(
                request_id.clone(),
                StatusCode::PAYLOAD_TOO_LARGE,
                ErrorCode::FileTooLarge,
                "请求体过大",
            )
        } else {
            bad_request(
                request_id,
                format!("请求体格式无效: {}", rejection.body_text()),
            )
        }
    })
}

pub(crate) fn parse_query<T>(
    request_id: &RequestId,
    query: Result<Query<T>, QueryRejection>,
) -> Result<T, Response> {
    query.map(|Query(value)| value).map_err(|rejection| {
        bad_request(
            request_id,
            format!("查询参数无效: {}", rejection.body_text()),
        )
    })
}

pub(crate) fn parse_path<T>(
    request_id: &RequestId,
    path: Result<Path<T>, PathRejection>,
) -> Result<T, Response> {
    path.map(|Path(value)| value).map_err(|rejection| {
        bad_request(
            request_id,
            format!("路径参数无效: {}", rejection.body_text()),
        )
    })
}

pub(crate) fn bad_request(request_id: &RequestId, message: String) -> Response {
    error_response(
        request_id.clone(),
        StatusCode::BAD_REQUEST,
        ErrorCode::BadRequest,
        &message,
    )
}

pub(crate) fn success_response<T: Serialize>(
    request_id: RequestId,
    status: StatusCode,
    data: T,
) -> Response {
    (status, Json(ApiEnvelope::success(data, request_id.0))).into_response()
}

pub(crate) fn respond_result<T: Serialize, E: Into<AppError>>(
    request_id: RequestId,
    status: StatusCode,
    result: Result<T, E>,
) -> Response {
    match result {
        Ok(data) => success_response(request_id, status, data),
        Err(error) => app_error_response(request_id, error.into()),
    }
}

pub(crate) fn respond_deleted_result<E: Into<AppError>>(
    request_id: RequestId,
    result: Result<(), E>,
) -> Response {
    match result {
        Ok(()) => success_response(
            request_id,
            StatusCode::OK,
            serde_json::json!({"deleted": true}),
        ),
        Err(error) => app_error_response(request_id, error.into()),
    }
}

#[derive(Debug, Clone, Copy, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub(crate) struct PageQuery {
    pub page: i64,
    pub page_size: i64,
}

impl Default for PageQuery {
    fn default() -> Self {
        Self {
            page: 1,
            page_size: 20,
        }
    }
}

fn error_status(code: ErrorCode) -> StatusCode {
    match code {
        ErrorCode::Success => StatusCode::OK,
        ErrorCode::BadRequest => StatusCode::BAD_REQUEST,
        ErrorCode::Unauthorized => StatusCode::UNAUTHORIZED,
        ErrorCode::Forbidden => StatusCode::FORBIDDEN,
        ErrorCode::NotFound => StatusCode::NOT_FOUND,
        ErrorCode::MethodNotAllowed => StatusCode::METHOD_NOT_ALLOWED,
        ErrorCode::Conflict => StatusCode::CONFLICT,
        ErrorCode::ModelCapability => StatusCode::CONFLICT,
        ErrorCode::FileTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
        ErrorCode::UnsupportedMedia => StatusCode::UNSUPPORTED_MEDIA_TYPE,
        ErrorCode::Validation => StatusCode::UNPROCESSABLE_ENTITY,
        ErrorCode::TooManyRequests => StatusCode::TOO_MANY_REQUESTS,
        ErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        ErrorCode::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        ErrorCode::Maintenance => StatusCode::SERVICE_UNAVAILABLE,
    }
}

/// Build the complete OpenAPI 3.1 document for every `/api/v1` route.
pub fn openapi() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        info(
            title = "AQB Next API",
            version = env!("CARGO_PKG_VERSION"),
            description = "AQB Next 本地题库、练习、阅卷、考试、统计、设置与备份 API。"
        ),
        paths(health, info, openapi_json),
        components(schemas(
            aqb_application::ai::AiBindingsView,
            aqb_application::ai::AiImagePart,
            aqb_application::ai::AiMessage,
            aqb_application::ai::AiModelView,
            aqb_application::ai::AiProbeCheck,
            aqb_application::ai::AiProbeCheckReport,
            aqb_application::ai::AiProbeRequest,
            aqb_application::ai::AiProbeResult,
            aqb_application::ai::AiProviderView,
            aqb_application::ai::AiUsageFilter,
            aqb_application::ai::AiUsageView,
            aqb_application::ai::CreateModel,
            aqb_application::ai::CreateProvider,
            aqb_application::ai::UpdateModel,
            aqb_application::ai::UpdateProvider,
            aqb_application::backup::BackupFilter,
            aqb_application::backup::BackupView,
            aqb_application::backup::CreateBackupRequest,
            aqb_application::backup::RestorePrepareResult,
            aqb_application::backup::RestoreStatus,
            aqb_application::content::CategoryFilter,
            aqb_application::content::CreateBank,
            aqb_application::content::CreateCategory,
            aqb_application::content::CreateKnowledgePoint,
            aqb_application::content::CreateQuestion,
            aqb_application::content::CreateTag,
            aqb_application::content::ExportFile,
            aqb_application::content::ExportFormat,
            aqb_application::content::ExportQuestion,
            aqb_application::content::ExportQuestions,
            aqb_application::content::ImportQuestion,
            aqb_application::content::ImportQuestions,
            aqb_application::content::ImportReport,
            aqb_application::content::ImportRowError,
            aqb_application::content::KnowledgePointFilter,
            aqb_application::content::MergeKnowledgePoints,
            aqb_application::content::QuestionFilter,
            aqb_application::content::QuestionSort,
            aqb_application::content::QuestionStatusFilter,
            aqb_application::content::ReviewFilter,
            aqb_application::content::ReviewQuestion,
            aqb_application::content::RevisionRequest,
            aqb_application::content::SortOrder,
            aqb_application::content::UpdateBank,
            aqb_application::content::UpdateCategory,
            aqb_application::content::UpdateKnowledgePoint,
            aqb_application::content::UpdateQuestion,
            aqb_application::content::UpdateTag,
            aqb_application::document::CreateDocument,
            aqb_application::document::DocumentCapabilities,
            aqb_application::document::DocumentChunkWrite,
            aqb_application::document::DocumentFilter,
            aqb_application::document::DocumentJobView,
            aqb_application::document::DocumentLimits,
            aqb_application::document::DocumentOcrRequest,
            aqb_application::document::DocumentPageDetail,
            aqb_application::document::DocumentPageView,
            aqb_application::document::DocumentParseRequest,
            aqb_application::document::DocumentView,
            aqb_application::document::EngineStatus,
            aqb_application::document::NewDocument,
            aqb_application::document::ParseConfig,
            aqb_application::generation::CreateGeneration,
            aqb_application::generation::CreateGenerationResult,
            aqb_application::generation::CreateKnowledgeExtraction,
            aqb_application::generation::GenerationCounts,
            aqb_application::generation::GenerationDetail,
            aqb_application::generation::GenerationDetailResponse,
            aqb_application::generation::GenerationFilter,
            aqb_application::generation::GenerationItemView,
            aqb_application::generation::GenerationReviewResult,
            aqb_application::generation::GenerationReviewSkipped,
            aqb_application::generation::GenerationView,
            aqb_application::generation::KnowledgePointSummary,
            aqb_application::generation::ReviewGenerationRequest,
            aqb_application::jobs::JobFilter,
            aqb_application::jobs::JobLogView,
            aqb_application::jobs::JobView,
            aqb_application::learning::AdjustGradingRequest,
            aqb_application::learning::AnswerAttachmentsResult,
            aqb_application::learning::AnswerView,
            aqb_application::learning::AttachmentContent,
            aqb_application::learning::AttachmentUpload,
            aqb_application::learning::AttachmentView,
            aqb_application::learning::BatchConfirmFailure,
            aqb_application::learning::BatchConfirmRequest,
            aqb_application::learning::BatchConfirmResult,
            aqb_application::learning::CompressOptions,
            aqb_application::learning::ConfirmRecognitionRequest,
            aqb_application::learning::CreateExamRequest,
            aqb_application::learning::CreateExamResult,
            aqb_application::learning::CreateFavoriteRequest,
            aqb_application::learning::CreatePracticeRequest,
            aqb_application::learning::CreatePracticeResult,
            aqb_application::learning::CreateReviewSessionRequest,
            aqb_application::learning::CropRect,
            aqb_application::learning::ExamAttemptDetail,
            aqb_application::learning::ExamAttemptFilter,
            aqb_application::learning::ExamAttemptSummary,
            aqb_application::learning::ExamDetail,
            aqb_application::learning::ExamFilter,
            aqb_application::learning::ExamGroupInput,
            aqb_application::learning::ExamQuestionInput,
            aqb_application::learning::ExamQuestionView,
            aqb_application::learning::ExamSummary,
            aqb_application::learning::FavoriteFilter,
            aqb_application::learning::FavoriteItem,
            aqb_application::learning::FinishPracticeRequest,
            aqb_application::learning::GradingActionResult,
            aqb_application::learning::GradingAdjustmentView,
            aqb_application::learning::GradingAttachmentView,
            aqb_application::learning::GradingDetail,
            aqb_application::learning::GradingFilter,
            aqb_application::learning::GradingListItem,
            aqb_application::learning::LearningSettings,
            aqb_application::learning::LearningSettingsView,
            aqb_application::learning::MistakeFilter,
            aqb_application::learning::MistakeItem,
            aqb_application::learning::PracticePreview,
            aqb_application::learning::PracticePreviewQuestion,
            aqb_application::learning::PracticeSelectionRequest,
            aqb_application::learning::PracticeSessionDetail,
            aqb_application::learning::PracticeSessionFilter,
            aqb_application::learning::PracticeSessionQuestion,
            aqb_application::learning::PracticeSessionSummary,
            aqb_application::learning::PracticeSummary,
            aqb_application::learning::ProcessAttachmentRequest,
            aqb_application::learning::QuestionReveal,
            aqb_application::learning::RecognitionCapabilities,
            aqb_application::learning::RecognitionConfirmResult,
            aqb_application::learning::RegradeGradingResult,
            aqb_application::learning::RejectGradingRequest,
            aqb_application::learning::ReorderAttachmentsRequest,
            aqb_application::learning::ReviewDetail,
            aqb_application::learning::ReviewEventFilter,
            aqb_application::learning::ReviewEventView,
            aqb_application::learning::ReviewItem,
            aqb_application::learning::ReviewSessionResult,
            aqb_application::learning::ReviewSummary,
            aqb_application::learning::SaveAnswerRequest,
            aqb_application::learning::Sm2Policy,
            aqb_application::learning::StartExamRequest,
            aqb_application::learning::StartExamResult,
            aqb_application::learning::StatsBreakdownItem,
            aqb_application::learning::StatsKnowledgePoints,
            aqb_application::learning::StatsMistakeDistribution,
            aqb_application::learning::StatsOverview,
            aqb_application::learning::StatsQuery,
            aqb_application::learning::StatsRebuildResult,
            aqb_application::learning::StatsStateView,
            aqb_application::learning::StatsTrendPoint,
            aqb_application::learning::StatsTrends,
            aqb_application::learning::StatsTrendsQuery,
            aqb_application::learning::SubmitExamResult,
            aqb_application::learning::SubmitPracticeRequest,
            aqb_application::learning::SubmitPracticeResult,
            aqb_application::learning::SubmittedAnswerView,
            aqb_application::learning::SweepExpiredExamsResult,
            aqb_application::learning::TriggerRecognitionRequest,
            aqb_application::learning::TriggerRecognitionResult,
            aqb_application::learning::UpdateFavoriteRequest,
            aqb_application::learning::UpdateMistakeRequest,
            aqb_application::learning::UploadAttachmentsRequest,
            aqb_application::settings::BatchUpdateSettingsRequest,
            aqb_application::settings::SettingChange,
            aqb_application::settings::SettingEntry,
            aqb_application::settings::SettingsAuditEntry,
            aqb_application::settings::SettingsReadOnly,
            aqb_application::settings::SettingsView,
            aqb_application::settings::UpdateSettingRequest,
            aqb_application::transfers::ExportFileFilter,
            aqb_application::transfers::ExportFileView,
            crate::security::LanStatusView,
            crate::security::LanTokenView,
            aqb_common::AppInfo,
            aqb_common::CommandError,
            aqb_common::ErrorCode,
            aqb_common::HealthReport,
            aqb_common::HealthStatus,
            aqb_domain::AiCapability,
            aqb_domain::AiCapabilityKind,
            aqb_domain::AiCapabilitySource,
            aqb_domain::AiProbeStatus,
            aqb_domain::AiPurpose,
            aqb_domain::AiTestStatus,
            aqb_domain::AiUsageLog,
            aqb_domain::AiUsageRecord,
            aqb_domain::AiUsageStatus,
            aqb_domain::DocumentPageStatus,
            aqb_domain::DocumentStatus,
            aqb_domain::ExtractionMethod,
            aqb_domain::GenerationStatus,
            aqb_domain::GenerationTaskType,
            aqb_domain::JobEvent,
            aqb_domain::JobKind,
            aqb_domain::JobLogLevel,
            aqb_domain::JobStatus,
            aqb_domain::UploadKind,
            aqb_domain::content::BankStatus,
            aqb_domain::content::Category,
            aqb_domain::content::ChangeType,
            aqb_domain::content::Difficulty,
            aqb_domain::content::KnowledgeOrigin,
            aqb_domain::content::KnowledgePoint,
            aqb_domain::content::KnowledgeStatus,
            aqb_domain::content::NamedRef,
            aqb_domain::content::Question,
            aqb_domain::content::QuestionBank,
            aqb_domain::content::QuestionContent,
            aqb_domain::content::QuestionDraft,
            aqb_domain::content::QuestionKnowledgePoint,
            aqb_domain::content::QuestionOption,
            aqb_domain::content::QuestionOrigin,
            aqb_domain::content::QuestionReviewEvent,
            aqb_domain::content::QuestionSource,
            aqb_domain::content::QuestionSourceSnapshot,
            aqb_domain::content::QuestionStatus,
            aqb_domain::content::QuestionTag,
            aqb_domain::content::QuestionType,
            aqb_domain::content::QuestionVersion,
            aqb_domain::content::QuestionVersionSnapshot,
            aqb_domain::content::ReviewAction,
            aqb_domain::content::ReviewStatus,
            aqb_domain::content::ScoringPoint,
        ))
    )]
    struct RootApi;

    let mut document = <RootApi as utoipa::OpenApi>::openapi();
    document.merge(content::openapi());
    document.merge(documents::openapi());
    document.merge(jobs::openapi());
    document.merge(sse::openapi());
    document.merge(ai::openapi());
    document.merge(backups::openapi());
    document.merge(learning::openapi());
    document.merge(settings::openapi());
    document.merge(transfers::openapi());
    document.merge(security::openapi());
    document
}
