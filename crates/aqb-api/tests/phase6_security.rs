use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use aqb_api::router_with_security;
use aqb_api::security::{LanSecurity, LanSecurityConfig};
use aqb_application::Application;
use aqb_security::{generate_token, load_token, validate_token};
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tempfile::tempdir;
use tower::ServiceExt;

const LOOPBACK: &str = "127.0.0.1:40000";
const LAN_PEER: &str = "192.168.1.20:40000";
const PUBLIC_PEER: &str = "8.8.8.8:40000";
const OTHER_ORIGIN: &str = "http://evil.example";

fn peer(raw: &str) -> SocketAddr {
    raw.parse().expect("socket addr")
}

fn request(method: Method, uri: &str, peer: SocketAddr) -> Request<Body> {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .body(Body::empty())
        .expect("request");
    request.extensions_mut().insert(ConnectInfo(peer));
    request
}

fn request_with_header(
    method: Method,
    uri: &str,
    peer: SocketAddr,
    name: &str,
    value: &str,
) -> Request<Body> {
    let mut request = request(method, uri, peer);
    request.headers_mut().insert(
        header::HeaderName::from_bytes(name.as_bytes()).expect("header name"),
        header::HeaderValue::from_str(value).expect("header value"),
    );
    request
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let response = app.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes()
        .to_vec();
    (status, headers, bytes)
}

fn json_body(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap_or_else(|_| json!({"raw": String::from_utf8_lossy(bytes)}))
}

fn read_security_log(path: &Path) -> Vec<Value> {
    let Ok(content) = fs::read_to_string(path) else {
        return Vec::new();
    };
    content
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).expect("security log json"))
        .collect()
}

struct SecurityFixture {
    _temp: tempfile::TempDir,
    app: Router,
    security: Arc<LanSecurity>,
    log_path: PathBuf,
    token_path: PathBuf,
    application: Arc<Application>,
}

fn fixture(config: LanSecurityConfig, web_dir: Option<PathBuf>) -> SecurityFixture {
    let temp = tempdir().expect("tempdir");
    let log_path = temp.path().join("logs").join("security.jsonl");
    let token_path = temp.path().join("secrets").join("lan.token");
    let security = Arc::new(
        LanSecurity::new(config, Some(token_path.clone()), Some(log_path.clone()))
            .expect("security"),
    );
    let application = Arc::new(Application::new());
    let app = router_with_security(application.clone(), security.clone(), web_dir);
    SecurityFixture {
        _temp: temp,
        app,
        security,
        log_path,
        token_path,
        application,
    }
}

fn lan_config() -> LanSecurityConfig {
    LanSecurityConfig {
        lan_enabled: true,
        token: None,
        allowed_origins: Vec::new(),
        ..LanSecurityConfig::default()
    }
}

#[tokio::test]
async fn default_security_rejects_non_loopback_and_keeps_loopback_usable() {
    let fixture = fixture(LanSecurityConfig::default(), None);
    let (status, _, _) = send(
        &fixture.app,
        request(Method::GET, "/api/v1/health", peer(LAN_PEER)),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, _) = send(
        &fixture.app,
        request(Method::GET, "/api/v1/health", peer(LOOPBACK)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let log = read_security_log(&fixture.log_path);
    assert!(log
        .iter()
        .any(|entry| entry["event"] == "lan_disabled" && entry["peer"] == "192.168.1.20"));
}

#[tokio::test]
async fn lan_requires_token_and_cidr_and_never_logs_token() {
    let fixture = fixture(lan_config(), None);
    let token = fixture.security.token().expect("generated token");
    assert!(validate_token(&token));
    assert!(fixture.token_path.is_file());
    assert_eq!(load_token(&fixture.token_path).expect("token file"), token);

    let missing = send(
        &fixture.app,
        request(Method::GET, "/api/v1/health", peer(LAN_PEER)),
    )
    .await;
    assert_eq!(missing.0, StatusCode::UNAUTHORIZED);
    assert_eq!(json_body(&missing.2)["code"], json!(40101));

    let wrong = send(
        &fixture.app,
        request_with_header(
            Method::GET,
            "/api/v1/health",
            peer(LAN_PEER),
            "authorization",
            "Bearer wrong-token-value",
        ),
    )
    .await;
    assert_eq!(wrong.0, StatusCode::UNAUTHORIZED);

    let allowed = send(
        &fixture.app,
        request_with_header(
            Method::GET,
            "/api/v1/health",
            peer(LAN_PEER),
            "authorization",
            &format!("Bearer {token}"),
        ),
    )
    .await;
    assert_eq!(allowed.0, StatusCode::OK);

    let cidr_denied = send(
        &fixture.app,
        request_with_header(
            Method::GET,
            "/api/v1/health",
            peer(PUBLIC_PEER),
            "authorization",
            &format!("Bearer {token}"),
        ),
    )
    .await;
    assert_eq!(cidr_denied.0, StatusCode::FORBIDDEN);

    let log_content = fs::read_to_string(&fixture.log_path).expect("security log");
    assert!(!log_content.contains(&token));
    assert!(!log_content.contains("wrong-token-value"));
    assert!(!log_content.contains("authorization"));
    let log = read_security_log(&fixture.log_path);
    assert!(log.iter().any(|entry| entry["event"] == "token_failed"));
    assert!(log.iter().any(|entry| entry["event"] == "cidr_denied"));
}

#[tokio::test]
async fn origin_and_cors_are_allowlist_only_and_preflight_works() {
    let config = LanSecurityConfig {
        allowed_origins: vec!["http://localhost:5173".to_owned()],
        ..LanSecurityConfig::default()
    };
    let fixture = fixture(config, None);

    let denied = send(
        &fixture.app,
        request_with_header(
            Method::GET,
            "/api/v1/health",
            peer(LOOPBACK),
            "origin",
            OTHER_ORIGIN,
        ),
    )
    .await;
    assert_eq!(denied.0, StatusCode::FORBIDDEN);

    let mut same_request = request_with_header(
        Method::GET,
        "/api/v1/health",
        peer(LOOPBACK),
        "origin",
        "http://127.0.0.1:8787",
    );
    same_request.headers_mut().insert(
        header::HOST,
        header::HeaderValue::from_static("127.0.0.1:8787"),
    );
    let same_origin = send(&fixture.app, same_request).await;
    assert_eq!(same_origin.0, StatusCode::OK);

    let allowed = send(
        &fixture.app,
        request_with_header(
            Method::GET,
            "/api/v1/health",
            peer(LOOPBACK),
            "origin",
            "http://localhost:5173",
        ),
    )
    .await;
    assert_eq!(allowed.0, StatusCode::OK);
    assert_eq!(
        allowed
            .1
            .get("access-control-allow-origin")
            .and_then(|value| value.to_str().ok()),
        Some("http://localhost:5173")
    );

    let preflight = send(
        &fixture.app,
        request_with_header(
            Method::OPTIONS,
            "/api/v1/health",
            peer(LOOPBACK),
            "origin",
            "http://localhost:5173",
        ),
    )
    .await;
    assert_eq!(preflight.0, StatusCode::NO_CONTENT);
    assert_eq!(
        preflight
            .1
            .get("access-control-allow-origin")
            .and_then(|value| value.to_str().ok()),
        Some("http://localhost:5173")
    );
    assert!(!preflight
        .1
        .iter()
        .any(|(name, value)| name == "access-control-allow-origin" && value == "*"));
    assert!(preflight
        .1
        .get("access-control-allow-methods")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("POST")));

    let log = read_security_log(&fixture.log_path);
    assert!(log.iter().any(|entry| entry["event"] == "origin_denied"));

    let wildcard = LanSecurity::new(
        LanSecurityConfig {
            allowed_origins: vec!["*".to_owned()],
            ..LanSecurityConfig::default()
        },
        None,
        None,
    );
    assert!(wildcard.is_err());
}

#[tokio::test]
async fn rate_limit_enforces_per_peer_and_upload_quota() {
    let config = LanSecurityConfig {
        rate_limit_per_minute: 2,
        ..LanSecurityConfig::default()
    };
    let fixture = fixture(config, None);
    for _ in 0..2 {
        let (status, _, _) = send(
            &fixture.app,
            request(Method::GET, "/api/v1/health", peer(LOOPBACK)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
    let limited = send(
        &fixture.app,
        request(Method::GET, "/api/v1/health", peer(LOOPBACK)),
    )
    .await;
    assert_eq!(limited.0, StatusCode::TOO_MANY_REQUESTS);
    assert!(limited.1.get(header::RETRY_AFTER).is_some());
    assert_eq!(json_body(&limited.2)["code"], json!(42901));

    let upload_uri = "/api/v1/practice/answers/a/attachments";
    let first = send(
        &fixture.app,
        request(Method::POST, upload_uri, peer(LOOPBACK)),
    )
    .await;
    assert_ne!(first.0, StatusCode::TOO_MANY_REQUESTS);
    let second = send(
        &fixture.app,
        request(Method::POST, upload_uri, peer(LOOPBACK)),
    )
    .await;
    assert_eq!(second.0, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(json_body(&second.2)["code"], json!(42901));
    let log = read_security_log(&fixture.log_path);
    assert!(log.iter().any(|entry| entry["event"] == "rate_limited"));
}

#[tokio::test]
async fn token_management_is_local_only_and_rotation_invalidates_the_old_token() {
    let fixture = fixture(lan_config(), None);
    let old_token = fixture.security.token().expect("token");

    let status = send(
        &fixture.app,
        request(Method::GET, "/api/v1/security/lan/status", peer(LOOPBACK)),
    )
    .await;
    assert_eq!(status.0, StatusCode::OK);
    let status_body = json_body(&status.2);
    assert_eq!(status_body["data"]["lan_enabled"], true);
    assert_eq!(status_body["data"]["token_configured"], true);
    assert!(!status_body.to_string().contains(&old_token));

    let current = send(
        &fixture.app,
        request(Method::GET, "/api/v1/security/lan/token", peer(LOOPBACK)),
    )
    .await;
    assert_eq!(current.0, StatusCode::OK);
    assert_eq!(json_body(&current.2)["data"]["token"], json!(old_token));

    let remote_status = send(
        &fixture.app,
        request_with_header(
            Method::GET,
            "/api/v1/security/lan/status",
            peer(LAN_PEER),
            "authorization",
            &format!("Bearer {old_token}"),
        ),
    )
    .await;
    assert_eq!(remote_status.0, StatusCode::FORBIDDEN);

    let rotated = send(
        &fixture.app,
        request(
            Method::POST,
            "/api/v1/security/lan/token/rotate",
            peer(LOOPBACK),
        ),
    )
    .await;
    assert_eq!(rotated.0, StatusCode::OK);
    let new_token = json_body(&rotated.2)["data"]["token"]
        .as_str()
        .expect("new token")
        .to_owned();
    assert_ne!(new_token, old_token);
    assert_eq!(
        load_token(&fixture.token_path).expect("token file"),
        new_token
    );

    let old_remote = send(
        &fixture.app,
        request_with_header(
            Method::GET,
            "/api/v1/health",
            peer(LAN_PEER),
            "authorization",
            &format!("Bearer {old_token}"),
        ),
    )
    .await;
    assert_eq!(old_remote.0, StatusCode::UNAUTHORIZED);
    let new_remote = send(
        &fixture.app,
        request_with_header(
            Method::GET,
            "/api/v1/health",
            peer(LAN_PEER),
            "authorization",
            &format!("Bearer {new_token}"),
        ),
    )
    .await;
    assert_eq!(new_remote.0, StatusCode::OK);

    let log = read_security_log(&fixture.log_path);
    assert!(log.iter().any(|entry| entry["event"] == "token_rotated"));
    let log_content = fs::read_to_string(&fixture.log_path).expect("security log");
    assert!(!log_content.contains(&old_token));
    assert!(!log_content.contains(&new_token));
}

#[tokio::test]
async fn write_gate_returns_maintenance_while_exclusive_permit_is_held() {
    let fixture = fixture(LanSecurityConfig::default(), None);
    let guard = fixture.application.gate().clone().acquire_exclusive().await;
    let blocked = send(
        &fixture.app,
        request(Method::DELETE, "/api/v1/not-a-route", peer(LOOPBACK)),
    )
    .await;
    assert_eq!(blocked.0, StatusCode::SERVICE_UNAVAILABLE);
    let body = json_body(&blocked.2);
    assert_eq!(body["code"], json!(50302));
    assert_eq!(body["message"], json!("maintenance"));
    let (status, _, _) = send(
        &fixture.app,
        request(Method::GET, "/api/v1/health", peer(LOOPBACK)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    drop(guard);
    let allowed = send(
        &fixture.app,
        request(Method::DELETE, "/api/v1/not-a-route", peer(LOOPBACK)),
    )
    .await;
    assert_eq!(allowed.0, StatusCode::NOT_FOUND);
    let log = read_security_log(&fixture.log_path);
    assert!(log
        .iter()
        .any(|entry| entry["event"] == "maintenance_rejected"));
}

#[tokio::test]
async fn persistent_maintenance_rejects_writes_but_keeps_reads_and_restore_prepare() {
    let fixture = fixture(LanSecurityConfig::default(), None);
    fixture
        .application
        .maintenance_flag()
        .store(true, Ordering::SeqCst);
    for method in [Method::POST, Method::PUT, Method::DELETE] {
        let blocked = send(
            &fixture.app,
            request(
                method.clone(),
                "/api/v1/settings/backup.retention_count",
                peer(LOOPBACK),
            ),
        )
        .await;
        assert_eq!(blocked.0, StatusCode::SERVICE_UNAVAILABLE, "{method}");
        let body = json_body(&blocked.2);
        assert_eq!(body["code"], json!(50302));
        assert_eq!(body["message"], json!("maintenance"));
    }
    let (status, _, _) = send(
        &fixture.app,
        request(Method::GET, "/api/v1/health", peer(LOOPBACK)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let restore = send(
        &fixture.app,
        request(
            Method::POST,
            "/api/v1/backups/example/restore",
            peer(LOOPBACK),
        ),
    )
    .await;
    let restore_body = json_body(&restore.2);
    assert_ne!(
        restore_body["code"],
        json!(50302),
        "restore prepare route must bypass the maintenance 503"
    );
    let log = read_security_log(&fixture.log_path);
    assert!(
        log.iter()
            .filter(|entry| entry["event"] == "maintenance_rejected")
            .count()
            >= 3
    );
}

#[tokio::test]
async fn oversized_attachment_requests_are_rejected_before_body_reading() {
    let fixture = fixture(LanSecurityConfig::default(), None);
    let mut oversized = request(
        Method::POST,
        "/api/v1/practice/answers/a/attachments",
        peer(LOOPBACK),
    );
    oversized.headers_mut().insert(
        header::CONTENT_LENGTH,
        header::HeaderValue::from_str(&(64 * 1024 * 1024 + 1).to_string()).expect("length"),
    );
    let (status, _, _) = send(&fixture.app, oversized).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn static_web_serves_spa_assets_with_safe_headers_and_protects_sensitive_paths() {
    let temp = tempdir().expect("tempdir");
    let web_dir = temp.path().join("web");
    fs::create_dir_all(web_dir.join("assets")).expect("assets");
    fs::create_dir_all(web_dir.join("secrets")).expect("secrets");
    fs::write(
        web_dir.join("index.html"),
        b"<!doctype html><div id=root></div>",
    )
    .expect("index");
    fs::write(web_dir.join("assets/app.js"), b"console.log('aqb')").expect("asset");
    fs::write(web_dir.join("secrets/lan.token"), b"should-not-leak").expect("sensitive");
    let fixture = fixture(LanSecurityConfig::default(), Some(web_dir));

    let index = send(&fixture.app, request(Method::GET, "/", peer(LOOPBACK))).await;
    assert_eq!(index.0, StatusCode::OK);
    assert_eq!(
        index
            .1
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("text/html; charset=utf-8")
    );
    assert!(index
        .1
        .get("content-security-policy")
        .is_some_and(|value| value
            .to_str()
            .unwrap_or_default()
            .contains("default-src 'self'")));
    assert_eq!(
        index
            .1
            .get("x-content-type-options")
            .and_then(|value| value.to_str().ok()),
        Some("nosniff")
    );
    assert!(String::from_utf8_lossy(&index.2).contains("root"));

    let asset = send(
        &fixture.app,
        request(Method::GET, "/assets/app.js", peer(LOOPBACK)),
    )
    .await;
    assert_eq!(asset.0, StatusCode::OK);
    assert_eq!(
        asset
            .1
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("text/javascript; charset=utf-8")
    );
    assert_eq!(String::from_utf8_lossy(&asset.2), "console.log('aqb')");

    let spa = send(
        &fixture.app,
        request(Method::GET, "/some/deep/route", peer(LOOPBACK)),
    )
    .await;
    assert_eq!(spa.0, StatusCode::OK);
    assert!(String::from_utf8_lossy(&spa.2).contains("root"));

    for path in [
        "/secrets/lan.token",
        "/api/v1/not-a-route",
        "/assets/missing.js",
        "/assets/../secrets/lan.token",
        "/..%2fsecrets%2flan.token",
    ] {
        let (status, _, body) =
            send(&fixture.app, request(Method::GET, path, peer(LOOPBACK))).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        assert!(!String::from_utf8_lossy(&body).contains("should-not-leak"));
    }
    let _ = fixture.security;
}

#[tokio::test]
async fn loopback_host_spoof_is_rejected_before_local_only_token_access() {
    let fixture = fixture(lan_config(), None);
    let token = fixture.security.token().expect("token");
    let mut spoofed = request_with_header(
        Method::GET,
        "/api/v1/security/lan/token",
        peer(LOOPBACK),
        "origin",
        "http://attacker.example:18990",
    );
    spoofed.headers_mut().insert(
        header::HOST,
        header::HeaderValue::from_static("attacker.example:18990"),
    );
    let rejected = send(&fixture.app, spoofed).await;
    assert_eq!(rejected.0, StatusCode::FORBIDDEN);
    let rejected_body = json_body(&rejected.2);
    assert_eq!(rejected_body["code"], json!(40301));
    assert!(!String::from_utf8_lossy(&rejected.2).contains(&token));

    let mut trusted = request_with_header(
        Method::GET,
        "/api/v1/health",
        peer(LOOPBACK),
        "origin",
        "http://127.0.0.1:8787",
    );
    trusted.headers_mut().insert(
        header::HOST,
        header::HeaderValue::from_static("127.0.0.1:8787"),
    );
    assert_eq!(send(&fixture.app, trusted).await.0, StatusCode::OK);
    let log = read_security_log(&fixture.log_path);
    assert!(log.iter().any(|entry| entry["event"] == "host_denied"));
}

#[tokio::test]
async fn lan_static_assets_are_public_but_api_remains_token_protected() {
    let temp = tempdir().expect("tempdir");
    let web_dir = temp.path().join("web");
    fs::create_dir_all(web_dir.join("assets")).expect("assets");
    fs::write(
        web_dir.join("index.html"),
        b"<!doctype html><div id=root>AQB</div>",
    )
    .expect("index");
    fs::write(web_dir.join("assets/app.js"), b"console.log('aqb')").expect("asset");
    let fixture = fixture(lan_config(), Some(web_dir));
    let token = fixture.security.token().expect("token");

    let index = send(&fixture.app, request(Method::GET, "/", peer(LAN_PEER))).await;
    assert_eq!(index.0, StatusCode::OK);
    let asset = send(
        &fixture.app,
        request(Method::GET, "/assets/app.js", peer(LAN_PEER)),
    )
    .await;
    assert_eq!(asset.0, StatusCode::OK);

    let api_without = send(
        &fixture.app,
        request(Method::GET, "/api/v1/health", peer(LAN_PEER)),
    )
    .await;
    assert_eq!(api_without.0, StatusCode::UNAUTHORIZED);
    let api_with = send(
        &fixture.app,
        request_with_header(
            Method::GET,
            "/api/v1/health",
            peer(LAN_PEER),
            "authorization",
            &format!("Bearer {token}"),
        ),
    )
    .await;
    assert_eq!(api_with.0, StatusCode::OK);
}

#[tokio::test]
async fn gated_reads_respect_exclusive_and_maintenance_modes() {
    let fixture = fixture(LanSecurityConfig::default(), None);
    let guard = fixture.application.gate().clone().acquire_exclusive().await;
    for uri in [
        "/api/v1/statistics/overview",
        "/api/v1/exports/example/download",
    ] {
        let blocked = send(&fixture.app, request(Method::GET, uri, peer(LOOPBACK))).await;
        assert_eq!(blocked.0, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
        assert_eq!(json_body(&blocked.2)["code"], json!(50302), "{uri}");
    }
    drop(guard);
    fixture
        .application
        .maintenance_flag()
        .store(true, Ordering::SeqCst);
    let blocked = send(
        &fixture.app,
        request(Method::GET, "/api/v1/statistics/overview", peer(LOOPBACK)),
    )
    .await;
    assert_eq!(blocked.0, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(json_body(&blocked.2)["code"], json!(50302));
}

#[tokio::test]
async fn explicit_token_is_fixed_and_not_rotatable() {
    let token = generate_token().expect("token");
    let config = LanSecurityConfig {
        lan_enabled: true,
        token: Some(token.clone()),
        ..LanSecurityConfig::default()
    };
    let fixture = fixture(config, None);
    let status = send(
        &fixture.app,
        request(Method::GET, "/api/v1/security/lan/status", peer(LOOPBACK)),
    )
    .await;
    assert_eq!(status.0, StatusCode::OK);
    let status_body = json_body(&status.2);
    assert_eq!(status_body["data"]["token_configured"], true);
    assert_eq!(status_body["data"]["token_rotatable"], false);
    let rotate = send(
        &fixture.app,
        request(
            Method::POST,
            "/api/v1/security/lan/token/rotate",
            peer(LOOPBACK),
        ),
    )
    .await;
    assert_eq!(rotate.0, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(fixture.security.token().as_deref(), Some(token.as_str()));
    assert!(!fixture.token_path.exists());
}
