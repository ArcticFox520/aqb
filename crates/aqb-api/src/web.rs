//! Optional static web serving with SPA fallback and safe headers.

use std::fs;
use std::path::Path;

use axum::extract::{Extension, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_TYPE, REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use axum::http::{HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};

use crate::{error_response, ApiState, RequestId};

const CSP: &str = "default-src 'self'; connect-src 'self'; img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; font-src 'self' data:";
const BLOCKED_PREFIXES: &[&str] = &[
    "api", "secrets", "data", "logs", "backups", "exports", "imports", "config",
];

pub(crate) async fn fallback(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    method: Method,
    uri: Uri,
) -> Response {
    let Some(web_dir) = state.web_dir() else {
        return error_response(
            request_id,
            StatusCode::NOT_FOUND,
            aqb_common::ErrorCode::NotFound,
            "resource not found",
        );
    };
    if method != Method::GET && method != Method::HEAD {
        return error_response(
            request_id,
            StatusCode::NOT_FOUND,
            aqb_common::ErrorCode::NotFound,
            "resource not found",
        );
    }
    let path = uri.path();
    if path.starts_with("/api") || is_sensitive_path(path) {
        return error_response(
            request_id,
            StatusCode::NOT_FOUND,
            aqb_common::ErrorCode::NotFound,
            "resource not found",
        );
    }
    let Some(relative) = safe_relative_path(path) else {
        return error_response(
            request_id,
            StatusCode::NOT_FOUND,
            aqb_common::ErrorCode::NotFound,
            "resource not found",
        );
    };
    let root = match fs::canonicalize(web_dir) {
        Ok(root) if root.is_dir() => root,
        _ => {
            return error_response(
                request_id,
                StatusCode::NOT_FOUND,
                aqb_common::ErrorCode::NotFound,
                "resource not found",
            )
        }
    };
    let requested = if relative.as_os_str().is_empty() {
        root.join("index.html")
    } else {
        root.join(&relative)
    };
    let file = if requested.is_file() {
        fs::canonicalize(&requested)
            .ok()
            .filter(|candidate| candidate.starts_with(&root))
    } else {
        None
    };
    let file = match file {
        Some(file) => Some(file),
        None => {
            let has_extension = relative
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.contains('.'));
            if has_extension {
                None
            } else {
                fs::canonicalize(root.join("index.html"))
                    .ok()
                    .filter(|candidate| candidate.starts_with(&root) && candidate.is_file())
            }
        }
    };
    let Some(file) = file else {
        return error_response(
            request_id,
            StatusCode::NOT_FOUND,
            aqb_common::ErrorCode::NotFound,
            "resource not found",
        );
    };
    let bytes = match fs::read(&file) {
        Ok(bytes) => bytes,
        Err(_) => {
            return error_response(
                request_id,
                StatusCode::NOT_FOUND,
                aqb_common::ErrorCode::NotFound,
                "resource not found",
            )
        }
    };
    let content_type = mime_for(&file);
    let mut response = (StatusCode::OK, bytes).into_response();
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        axum::http::header::HeaderName::from_static("content-security-policy"),
        HeaderValue::from_static(CSP),
    );
    response
}

fn is_sensitive_path(path: &str) -> bool {
    if path.contains('\\') || path.contains('\0') || path.contains('%') {
        return true;
    }
    let first = path
        .trim_start_matches('/')
        .split('/')
        .next()
        .unwrap_or_default();
    BLOCKED_PREFIXES.contains(&first)
}

fn safe_relative_path(path: &str) -> Option<std::path::PathBuf> {
    if path.contains('\\') || path.contains('\0') || path.contains('%') {
        return None;
    }
    let mut relative = std::path::PathBuf::new();
    for segment in path.trim_start_matches('/').split('/') {
        if segment.is_empty() {
            continue;
        }
        if segment == "." || segment == ".." || segment.contains("..") {
            return None;
        }
        relative.push(segment);
    }
    Some(relative)
}

fn mime_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("map") => "application/json",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}
