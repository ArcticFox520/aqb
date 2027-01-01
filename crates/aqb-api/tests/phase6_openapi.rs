use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aqb_api::router;
use aqb_application::Application;
use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;

fn collect_rust_files(dir: &Path, output: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .expect("read dir")
        .map(|entry| entry.expect("entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_rust_files(&path, output);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            output.push(path);
        }
    }
}

fn route_bodies(source: &str) -> Vec<String> {
    let bytes = source.as_bytes();
    let mut bodies = Vec::new();
    let mut search = 0usize;
    while let Some(offset) = source[search..].find(".route(") {
        let start = search + offset + ".route(".len();
        let mut depth = 1usize;
        let mut index = start;
        let mut in_string = false;
        let mut escaped = false;
        while index < bytes.len() && depth > 0 {
            let current = bytes[index] as char;
            if in_string {
                if escaped {
                    escaped = false;
                } else if current == '\\' {
                    escaped = true;
                } else if current == '"' {
                    in_string = false;
                }
            } else if current == '"' {
                in_string = true;
            } else if current == '(' {
                depth += 1;
            } else if current == ')' {
                depth -= 1;
            }
            index += 1;
        }
        if depth == 0 {
            bodies.push(source[start..index - 1].to_owned());
        }
        search = index;
    }
    bodies
}

fn first_quoted(body: &str) -> Option<&str> {
    let start = body.find('"')? + 1;
    let end = body[start..].find('"')? + start;
    Some(&body[start..end])
}

fn route_set_from_source() -> BTreeSet<(String, String)> {
    let source_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rust_files(&source_dir, &mut files);
    let mut routes = BTreeSet::new();
    for file in files {
        let source = fs::read_to_string(&file).expect("read source");
        for body in route_bodies(&source) {
            let Some(path) = first_quoted(&body) else {
                continue;
            };
            let rest = &body[body.find(path).expect("path offset") + path.len()..];
            for method in ["get", "post", "put", "patch", "delete"] {
                let needle = format!("{method}(");
                let mut search = 0usize;
                while let Some(offset) = rest[search..].find(&needle) {
                    let index = search + offset;
                    let boundary = rest[..index].chars().last().is_none_or(|character| {
                        !character.is_ascii_alphanumeric() && character != '_' && character != ':'
                    });
                    if boundary {
                        routes.insert((method.to_owned(), path.to_owned()));
                    }
                    search = index + needle.len();
                }
            }
        }
    }
    routes
}

fn spec_route_set(document: &Value) -> BTreeSet<(String, String)> {
    let mut routes = BTreeSet::new();
    for (path, item) in document["paths"].as_object().expect("paths object") {
        for method in ["get", "post", "put", "patch", "delete"] {
            if item.get(method).is_some() {
                routes.insert((method.to_owned(), path.clone()));
            }
        }
    }
    routes
}

#[test]
fn openapi_paths_match_every_router_operation() {
    let document = serde_json::to_value(aqb_api::openapi()).expect("openapi json");
    let source_routes = route_set_from_source();
    let spec_routes = spec_route_set(&document);
    assert_eq!(source_routes, spec_routes);
    assert!(source_routes.contains(&("get".to_owned(), "/api/v1/openapi.json".to_owned())));
    assert!(source_routes.contains(&("get".to_owned(), "/api/v1/jobs/{id}/events".to_owned())));
    assert_eq!(document["openapi"], "3.1.0");
    assert_eq!(document["info"]["title"], "AQB Next API");
    assert!(!document["paths"].as_object().expect("paths").is_empty());
}

#[test]
fn committed_openapi_artifact_matches_generated_document() {
    let generated = serde_json::to_value(aqb_api::openapi()).expect("openapi json");
    let committed: Value =
        serde_json::from_str(include_str!("../../../docs/openapi-next.json")).expect("artifact");
    assert_eq!(committed, generated);
}

#[tokio::test]
async fn openapi_endpoint_serves_the_generated_document() {
    let app = router(Arc::new(Application::new()));
    let response = app
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/v1/openapi.json")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    assert!(content_type.starts_with("application/json"));
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    let body: Value = serde_json::from_slice(&bytes).expect("json");
    let generated = serde_json::to_value(aqb_api::openapi()).expect("openapi json");
    assert_eq!(body, generated);
    assert_eq!(
        body["paths"]["/api/v1/settings"]["get"]["operationId"],
        "settings_list_settings"
    );
}

#[test]
fn openapi_documents_required_dtos_and_request_contracts() {
    let document = serde_json::to_value(aqb_api::openapi()).expect("openapi json");
    let schemas = document["components"]["schemas"]
        .as_object()
        .expect("schemas");
    for name in [
        "QuestionBank",
        "Question",
        "CreateBank",
        "PracticePreview",
        "PracticeSessionDetail",
        "GradingDetail",
        "ExamDetail",
        "ExamAttemptDetail",
        "LearningSettingsView",
        "SettingsView",
        "SettingsAuditEntry",
        "BackupView",
        "CreateBackupRequest",
        "RestoreStatus",
        "RestorePrepareResult",
        "ImportReport",
        "ExportFile",
        "CreateDocument",
        "DocumentView",
        "GenerationDetailResponse",
        "JobEvent",
        "JobView",
        "ApiEnvelope_Value",
        "ErrorEnvelope",
    ] {
        assert!(schemas.contains_key(name), "missing schema {name}");
    }
    assert_eq!(
        document["paths"]["/api/v1/question-banks"]["post"]["requestBody"]["content"]
            ["application/json"]["schema"]["$ref"],
        "#/components/schemas/CreateBank"
    );
    assert_eq!(
        document["paths"]["/api/v1/backups"]["post"]["requestBody"]["content"]["application/json"]
            ["schema"]["$ref"],
        "#/components/schemas/CreateBackupRequest"
    );
    let idempotency = &document["paths"]["/api/v1/exams"]["post"]["parameters"];
    assert!(idempotency
        .as_array()
        .expect("parameters")
        .iter()
        .any(|parameter| parameter["name"] == "Idempotency-Key" && parameter["in"] == "header"));
    let event_id = &document["paths"]["/api/v1/jobs/{id}/events"]["get"]["parameters"];
    assert!(event_id
        .as_array()
        .expect("path params")
        .iter()
        .any(|parameter| parameter["name"] == "id" && parameter["in"] == "path"));
}

#[test]
fn openapi_operations_have_unique_ids_tags_and_responses() {
    let document = serde_json::to_value(aqb_api::openapi()).expect("openapi json");
    let mut ids = HashSet::new();
    for (path, item) in document["paths"].as_object().expect("paths") {
        for method in ["get", "post", "put", "patch", "delete"] {
            let Some(operation) = item.get(method) else {
                continue;
            };
            let id = operation["operationId"]
                .as_str()
                .unwrap_or_else(|| panic!("missing operationId for {method} {path}"));
            assert!(ids.insert(id.to_owned()), "duplicate operationId {id}");
            assert!(
                operation["tags"]
                    .as_array()
                    .is_some_and(|tags| !tags.is_empty()),
                "missing tags for {method} {path}"
            );
            assert!(
                operation["responses"].as_object().is_some_and(|responses| {
                    responses.contains_key("200") || responses.contains_key("201")
                }),
                "missing success response for {method} {path}"
            );
        }
    }
}
