use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use aqb_ai::{DefaultPromptBuilder, OpenAiCompatibleClient};
use aqb_application::ai::{
    AiChatRequest, AiClient, AiClientError, AiClientErrorKind, AiConnection, AiImagePart,
    AiMessage, AiProbeCheck, AiPromptBuilder, GenerationPromptInput, ImageGradingPrompt,
    ImageRecognitionPrompt, KnowledgeChunk, KnowledgeExtractionPrompt, TextGradingPrompt,
};
use aqb_domain::content::{Difficulty, QuestionSource, QuestionType, QuestionVersionSnapshot};
use aqb_domain::{
    AiCapabilityKind, AiCapabilitySource, AiProbeStatus, AiTestStatus, AiUsageStatus,
};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use tokio::net::TcpListener;

struct RunningServer {
    addr: SocketAddr,
    handle: tokio::task::JoinHandle<()>,
}

impl RunningServer {
    fn base_url(&self) -> String {
        format!("http://{}/v1", self.addr)
    }
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

async fn start_server(router: Router) -> RunningServer {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind test server");
    let addr = listener.local_addr().expect("local addr");
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    RunningServer { addr, handle }
}

struct Captured {
    headers: HeaderMap,
    body: Value,
    uri: String,
}

struct ChatState {
    requests: Mutex<Vec<Captured>>,
    failures_remaining: AtomicUsize,
    failure_status: StatusCode,
    failure_body: String,
    success_content: String,
    prompt_tokens: i64,
    completion_tokens: i64,
}

impl ChatState {
    fn new(success_content: &str) -> Self {
        Self {
            requests: Mutex::new(Vec::new()),
            failures_remaining: AtomicUsize::new(0),
            failure_status: StatusCode::INTERNAL_SERVER_ERROR,
            failure_body: String::new(),
            success_content: success_content.to_owned(),
            prompt_tokens: 10,
            completion_tokens: 5,
        }
    }
}

fn chat_success(content: &str, prompt_tokens: i64, completion_tokens: i64) -> Response {
    let total = prompt_tokens + completion_tokens;
    let mut response = Json(json!({
        "id": "chatcmpl-test",
        "choices": [{
            "message": {"role": "assistant", "content": content},
            "finish_reason": "stop"
        }],
        "usage": {
            "prompt_tokens": prompt_tokens,
            "completion_tokens": completion_tokens,
            "total_tokens": total
        }
    }))
    .into_response();
    response
        .headers_mut()
        .insert("x-request-id", "req-123".parse().unwrap());
    response
}

async fn chat_handler(
    State(state): State<Arc<ChatState>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    state.requests.lock().unwrap().push(Captured {
        headers,
        body: body.clone(),
        uri: "/v1/chat/completions".to_owned(),
    });
    if state.failures_remaining.load(Ordering::SeqCst) > 0 {
        state.failures_remaining.fetch_sub(1, Ordering::SeqCst);
        return (state.failure_status, state.failure_body.clone()).into_response();
    }
    chat_success(
        &state.success_content,
        state.prompt_tokens,
        state.completion_tokens,
    )
}

async fn start_chat_server(state: Arc<ChatState>) -> RunningServer {
    let router = Router::new()
        .route("/v1/chat/completions", post(chat_handler))
        .with_state(state);
    start_server(router).await
}

struct ProbeState {
    requests: Mutex<Vec<Captured>>,
    schema_success: AtomicBool,
}

fn captured_body_has_image(body: &Value) -> bool {
    body.get("messages")
        .and_then(Value::as_array)
        .is_some_and(|messages| {
            messages.iter().any(|message| {
                message
                    .get("content")
                    .and_then(Value::as_array)
                    .is_some_and(|parts| {
                        parts.iter().any(|part| {
                            part.get("type").and_then(Value::as_str) == Some("image_url")
                                && part
                                    .pointer("/image_url/url")
                                    .and_then(Value::as_str)
                                    .is_some_and(|url| url.starts_with("data:image/png;base64,"))
                        })
                    })
            })
        })
}

async fn probe_chat_handler(
    State(state): State<Arc<ProbeState>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    state.requests.lock().unwrap().push(Captured {
        headers,
        body: body.clone(),
        uri: "/v1/chat/completions".to_owned(),
    });
    let response_format = body
        .get("response_format")
        .and_then(|format| format.get("type"))
        .and_then(Value::as_str);
    if response_format == Some("json_schema") {
        if state.schema_success.load(Ordering::SeqCst) {
            return chat_success(r#"{"ok":true,"value":42}"#, 10, 5);
        }
        return (StatusCode::BAD_REQUEST, "json_schema unsupported").into_response();
    }
    if response_format == Some("json_object") {
        return chat_success(r#"{"ok":true,"value":42}"#, 10, 5);
    }
    if captured_body_has_image(&body) {
        return chat_success("42", 20, 2);
    }
    chat_success("OK", 2, 1)
}

async fn probe_models_handler(
    State(state): State<Arc<ProbeState>>,
    headers: HeaderMap,
) -> Response {
    state.requests.lock().unwrap().push(Captured {
        headers,
        body: Value::Null,
        uri: "/v1/models".to_owned(),
    });
    Json(json!({"data": [{"id": "test-model"}]})).into_response()
}

async fn start_probe_server(state: Arc<ProbeState>) -> RunningServer {
    let router = Router::new()
        .route("/v1/models", get(probe_models_handler))
        .route("/v1/chat/completions", post(probe_chat_handler))
        .with_state(state);
    start_server(router).await
}

fn make_connection(
    server: &RunningServer,
    model: Option<&str>,
    api_key: Option<&str>,
    max_retries: i32,
) -> AiConnection {
    AiConnection {
        provider_id: Some("provider-1".to_owned()),
        provider_name: "Provider".to_owned(),
        model_id: model.map(|_| "model-1".to_owned()),
        model_name: model.unwrap_or_default().to_owned(),
        base_url: server.base_url(),
        api_key: api_key.map(str::to_owned),
        timeout_seconds: 2.0,
        max_retries,
        custom_headers: BTreeMap::from([("X-Custom".to_owned(), "abc".to_owned())]),
        json_mode: true,
        temperature: Some(0.5),
        capabilities: BTreeMap::new(),
    }
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
}

#[tokio::test]
async fn chat_sends_bearer_custom_headers_json_mode_and_returns_usage() {
    let state = Arc::new(ChatState::new("hello"));
    let server = start_chat_server(state.clone()).await;
    let connection = make_connection(&server, Some("test-model"), Some("sk-test-key"), 1);
    let result = OpenAiCompatibleClient::new()
        .chat(
            &connection,
            AiChatRequest {
                messages: vec![AiMessage::system("sys"), AiMessage::user("hi")],
                json_mode: true,
                temperature: Some(0.2),
                max_tokens: Some(64),
            },
        )
        .await
        .expect("chat");
    assert_eq!(result.content, "hello");
    assert_eq!(result.usage.len(), 1);
    let usage = &result.usage[0];
    assert_eq!(usage.request_type, "chat");
    assert_eq!(usage.status, AiUsageStatus::Success);
    assert_eq!(usage.http_status, Some(200));
    assert_eq!(usage.prompt_tokens, Some(10));
    assert_eq!(usage.completion_tokens, Some(5));
    assert_eq!(usage.total_tokens, Some(15));
    assert_eq!(usage.upstream_request_id.as_deref(), Some("req-123"));
    assert!(usage.latency_ms.is_some());

    let requests = state.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.uri, "/v1/chat/completions");
    assert_eq!(
        header(&request.headers, "authorization"),
        "Bearer sk-test-key"
    );
    assert_eq!(header(&request.headers, "x-custom"), "abc");
    assert_eq!(request.body["model"], json!("test-model"));
    assert_eq!(request.body["messages"][0]["role"], json!("system"));
    assert_eq!(request.body["messages"][0]["content"], json!("sys"));
    assert_eq!(request.body["messages"][1]["content"], json!("hi"));
    assert_eq!(
        request.body["response_format"],
        json!({"type": "json_object"})
    );
    assert_eq!(request.body["temperature"], json!(0.2));
    assert_eq!(request.body["max_tokens"], json!(64));
}

#[tokio::test]
async fn chat_retries_transient_errors_and_records_each_attempt() {
    let mut raw_state = ChatState::new("ok");
    raw_state.failures_remaining = AtomicUsize::new(1);
    raw_state.failure_status = StatusCode::INTERNAL_SERVER_ERROR;
    raw_state.failure_body = "temporary failure".to_owned();
    let state = Arc::new(raw_state);
    let server = start_chat_server(state.clone()).await;
    let connection = make_connection(&server, Some("test-model"), Some("sk-key"), 1);
    let result = OpenAiCompatibleClient::new()
        .chat(
            &connection,
            AiChatRequest {
                messages: vec![AiMessage::user("hi")],
                json_mode: false,
                temperature: None,
                max_tokens: None,
            },
        )
        .await
        .expect("retry succeeds");
    assert_eq!(result.content, "ok");
    assert_eq!(result.usage.len(), 2);
    assert_eq!(result.usage[0].status, AiUsageStatus::Error);
    assert_eq!(result.usage[0].http_status, Some(500));
    assert_eq!(result.usage[0].error_code.as_deref(), Some("http_500"));
    assert_eq!(result.usage[1].status, AiUsageStatus::Success);
    assert_eq!(result.usage[1].http_status, Some(200));
    assert_eq!(state.requests.lock().unwrap().len(), 2);

    let mut raw_bad = ChatState::new("never");
    raw_bad.failures_remaining = AtomicUsize::new(5);
    raw_bad.failure_status = StatusCode::BAD_REQUEST;
    raw_bad.failure_body = "bad request".to_owned();
    let bad_state = Arc::new(raw_bad);
    let bad_server = start_chat_server(bad_state.clone()).await;
    let bad_connection = make_connection(&bad_server, Some("test-model"), Some("sk-key"), 2);
    let error = OpenAiCompatibleClient::new()
        .chat(
            &bad_connection,
            AiChatRequest {
                messages: vec![AiMessage::user("hi")],
                json_mode: false,
                temperature: None,
                max_tokens: None,
            },
        )
        .await
        .expect_err("4xx must not retry");
    assert_eq!(error.kind, AiClientErrorKind::Http);
    assert!(!error.retryable);
    assert_eq!(error.http_status, Some(400));
    assert_eq!(error.usage.len(), 1);
    assert_eq!(error.usage[0].status, AiUsageStatus::Error);
    assert_eq!(bad_state.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn chat_error_is_sanitized_and_error_includes_usage() {
    let key = "sk-very-secret-key";
    let mut raw_state = ChatState::new("never");
    raw_state.failures_remaining = AtomicUsize::new(10);
    raw_state.failure_status = StatusCode::INTERNAL_SERVER_ERROR;
    raw_state.failure_body = format!("upstream failed with {key} {}", "x".repeat(1_000));
    let state = Arc::new(raw_state);
    let server = start_chat_server(state.clone()).await;
    let connection = make_connection(&server, Some("test-model"), Some(key), 0);
    let error = OpenAiCompatibleClient::new()
        .chat(
            &connection,
            AiChatRequest {
                messages: vec![AiMessage::user("FULL_PROMPT_SECRET")],
                json_mode: false,
                temperature: None,
                max_tokens: None,
            },
        )
        .await
        .expect_err("upstream failure");
    assert_eq!(error.kind, AiClientErrorKind::Http);
    assert!(error.retryable);
    assert!(!error.message.contains(key));
    assert!(!error.message.contains("FULL_PROMPT_SECRET"));
    assert!(error.message.chars().count() <= 400);
    assert_eq!(error.usage.len(), 1);
    let usage_message = error.usage[0].error_message.as_deref().unwrap_or("");
    assert!(!usage_message.contains(key));
    assert!(usage_message.chars().count() <= 320);
}

#[tokio::test]
async fn prompt_builder_enforces_allowed_sources_and_strict_json() {
    let builder = DefaultPromptBuilder;
    let generation = builder.generation_messages(&GenerationPromptInput {
        count: 3,
        question_types: vec!["single_choice".to_owned(), "multiple_choice".to_owned()],
        difficulty: "easy".to_owned(),
        instructions: Some("focus".to_owned()),
        allowed_pages: vec![1, 3],
        allowed_knowledge_point_ids: vec!["kp-1".to_owned(), "kp-2".to_owned()],
        source_text: "source-text".to_owned(),
        truncated: true,
    });
    let combined = generation
        .iter()
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    for expected in [
        "count: 3",
        "question_types: [\"single_choice\",\"multiple_choice\"]",
        "difficulty: easy",
        "allowed_pages: [1,3]",
        "allowed_knowledge_point_ids: [\"kp-1\",\"kp-2\"]",
        "instructions: focus",
        "truncated: true",
        "source-text",
        "\"questions\"",
    ] {
        assert!(
            combined.contains(expected),
            "missing {expected}: {combined}"
        );
    }

    let extraction = builder.knowledge_extraction_messages(&KnowledgeExtractionPrompt {
        chunk: KnowledgeChunk {
            chunk_index: 2,
            page_numbers: vec![2, 4],
            text: "chunk-text".to_owned(),
        },
        instructions: Some("extract".to_owned()),
    });
    let combined = extraction
        .iter()
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    for expected in [
        "page_numbers: [2,4]",
        "instructions: extract",
        "chunk-text",
        "\"knowledge_points\"",
    ] {
        assert!(
            combined.contains(expected),
            "missing {expected}: {combined}"
        );
    }

    assert!(builder.parse_json_object("{\"a\":1}").is_ok());
    assert!(builder.parse_json_object("\u{feff}{\"a\":1}").is_ok());
    assert!(builder.parse_json_object("```json\n{\"a\":1}\n```").is_ok());
    assert!(builder
        .parse_json_object("Here is the JSON:\n```json\n{\"a\":{\"b\":2}}\n```")
        .is_ok());
    assert!(builder.parse_json_object("[1,2]").is_err());
    assert!(builder.parse_json_object("{\"a\":1} trailing").is_err());
    assert!(builder.parse_json_object("{\"a\":1}{\"b\":2}").is_err());
    assert!(builder.parse_json_object("not json").is_err());
}

#[tokio::test]
async fn probe_reports_connectivity_structured_and_vision() {
    let state = Arc::new(ProbeState {
        requests: Mutex::new(Vec::new()),
        schema_success: AtomicBool::new(false),
    });
    let server = start_probe_server(state.clone()).await;
    let connection = make_connection(&server, Some("test-model"), Some("sk-probe"), 0);
    let report = OpenAiCompatibleClient::new()
        .probe(
            &connection,
            &[
                AiProbeCheck::Connectivity,
                AiProbeCheck::StructuredOutput,
                AiProbeCheck::Vision,
            ],
        )
        .await;
    assert_eq!(report.checks.len(), 3);
    assert!(report.checks[0].ok);
    assert_eq!(report.checks[0].check, AiProbeCheck::Connectivity);
    assert!(report.checks[1].ok);
    assert_eq!(report.checks[1].supported, Some(false));
    assert!(report.checks[2].ok);
    assert_eq!(report.checks[2].supported, Some(true));
    assert_eq!(report.provider_status, Some(AiTestStatus::Ok));
    assert_eq!(report.model_status, Some(AiProbeStatus::Ok));
    assert_eq!(
        report.capabilities[&AiCapabilityKind::StructuredOutput].supported,
        Some(false)
    );
    assert_eq!(
        report.capabilities[&AiCapabilityKind::StructuredOutput].source,
        AiCapabilitySource::Probe
    );
    assert_eq!(
        report.capabilities[&AiCapabilityKind::JsonMode].supported,
        Some(true)
    );
    assert_eq!(
        report.capabilities[&AiCapabilityKind::Vision].supported,
        Some(true)
    );
    assert_eq!(report.usage.len(), 4);
    let request_types: Vec<&str> = report
        .usage
        .iter()
        .map(|usage| usage.request_type.as_str())
        .collect();
    assert_eq!(
        request_types,
        vec![
            "probe_connectivity",
            "probe_structured_output",
            "probe_structured_output",
            "probe_vision"
        ]
    );
    assert_eq!(report.usage[1].status, AiUsageStatus::Error);
    assert_eq!(report.usage[1].http_status, Some(400));
    {
        let requests = state.requests.lock().unwrap();
        assert_eq!(requests.len(), 4);
        assert!(requests
            .iter()
            .any(|request| { request.body["response_format"]["type"] == json!("json_schema") }));
        assert!(requests
            .iter()
            .any(|request| { request.body["response_format"]["type"] == json!("json_object") }));
        assert!(requests
            .iter()
            .any(|request| captured_body_has_image(&request.body)));
    }

    state.schema_success.store(true, Ordering::SeqCst);
    let structured = OpenAiCompatibleClient::new()
        .probe(&connection, &[AiProbeCheck::StructuredOutput])
        .await;
    assert_eq!(structured.checks.len(), 1);
    assert!(structured.checks[0].ok);
    assert_eq!(structured.checks[0].supported, Some(true));
    assert_eq!(
        structured.capabilities[&AiCapabilityKind::StructuredOutput].supported,
        Some(true)
    );
    assert_eq!(structured.usage.len(), 1);
    assert_eq!(structured.usage[0].status, AiUsageStatus::Success);

    let provider_connection = make_connection(&server, None, Some("sk-probe"), 0);
    let provider_report = OpenAiCompatibleClient::new()
        .probe(&provider_connection, &[AiProbeCheck::Connectivity])
        .await;
    assert_eq!(provider_report.checks.len(), 1);
    assert!(provider_report.checks[0].ok);
    assert_eq!(provider_report.provider_status, Some(AiTestStatus::Ok));
    assert_eq!(provider_report.model_status, None);
    assert_eq!(provider_report.usage.len(), 1);
    assert_eq!(provider_report.usage[0].request_type, "probe_connectivity");
    assert!(state
        .requests
        .lock()
        .unwrap()
        .iter()
        .any(|request| request.uri == "/v1/models"));

    let invalid = OpenAiCompatibleClient::new()
        .probe(&provider_connection, &[AiProbeCheck::StructuredOutput])
        .await;
    assert_eq!(invalid.checks.len(), 1);
    assert!(!invalid.checks[0].ok);
    assert_eq!(invalid.checks[0].supported, None);
    assert!(invalid.checks[0].error.is_some());
    assert!(invalid.usage.is_empty());
}

#[tokio::test]
async fn missing_server_is_retryable_network_error() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    drop(listener);
    let server = RunningServer {
        addr,
        handle: tokio::spawn(async {}),
    };
    let connection = make_connection(&server, Some("test-model"), Some("sk-key"), 1);
    let error: AiClientError = OpenAiCompatibleClient::new()
        .chat(
            &connection,
            AiChatRequest {
                messages: vec![AiMessage::user("hi")],
                json_mode: false,
                temperature: None,
                max_tokens: None,
            },
        )
        .await
        .expect_err("connection refused");
    assert_eq!(error.kind, AiClientErrorKind::Network);
    assert!(error.retryable);
    assert_eq!(error.usage.len(), 2);
    assert!(error
        .usage
        .iter()
        .all(|usage| usage.status == AiUsageStatus::Error
            && usage.error_code.as_deref() == Some("network")));
    assert!(!error.message.contains("sk-key"));
}

#[tokio::test]
async fn chat_serializes_image_messages_as_content_parts() {
    let state = Arc::new(ChatState::new("hello"));
    let server = start_chat_server(state.clone()).await;
    let connection = make_connection(&server, Some("test-model"), Some("sk-test"), 0);
    let result = OpenAiCompatibleClient::new()
        .chat(
            &connection,
            AiChatRequest {
                messages: vec![
                    AiMessage::system("sys"),
                    AiMessage::user_with_images(
                        "look",
                        vec![AiImagePart {
                            media_type: "image/png".to_owned(),
                            data_base64: "QUJD".to_owned(),
                        }],
                    ),
                ],
                json_mode: false,
                temperature: None,
                max_tokens: None,
            },
        )
        .await
        .expect("chat");
    assert_eq!(result.content, "hello");

    let requests = state.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].body["messages"][0]["content"], json!("sys"));
    let parts = requests[0].body["messages"][1]["content"]
        .as_array()
        .expect("content parts");
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0]["type"], json!("text"));
    assert_eq!(parts[0]["text"], json!("look"));
    assert_eq!(parts[1]["type"], json!("image_url"));
    assert_eq!(
        parts[1]["image_url"]["url"],
        json!("data:image/png;base64,QUJD")
    );
}

fn prompt_snapshot() -> QuestionVersionSnapshot {
    QuestionVersionSnapshot {
        snapshot_version: 1,
        bank_id: "bank-1".to_owned(),
        category_id: None,
        question_type: QuestionType::ShortAnswer,
        stem: "Explain the answer".to_owned(),
        options: Vec::new(),
        answer_json: Some(json!("42")),
        reference_answer: Some("forty-two".to_owned()),
        explanation: None,
        difficulty: Difficulty::Medium,
        default_score: 5.0,
        scoring_rubric: Vec::new(),
        knowledge_points: Vec::new(),
        tags: Vec::new(),
        source: QuestionSource {
            document_id: Some("doc-secret".to_owned()),
            page_numbers: vec![3],
            snapshot: None,
            excerpt: None,
        },
    }
}

#[test]
fn prompt_builder_builds_grading_and_recognition_messages() {
    let builder = DefaultPromptBuilder;
    let text = builder.text_grading_messages(&TextGradingPrompt {
        question: prompt_snapshot(),
        answer_text: "student answer".to_owned(),
        max_score: 5.0,
    });
    let combined = text
        .iter()
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(combined.contains("Explain the answer"));
    assert!(combined.contains("student answer"));
    assert!(combined.contains("max_score"));
    assert!(combined.contains("\"score\""));
    assert!(!combined.contains("doc-secret"));

    let images = vec![AiImagePart {
        media_type: "image/png".to_owned(),
        data_base64: "QUJD".to_owned(),
    }];
    let image_messages = builder.image_grading_messages(&ImageGradingPrompt {
        question: prompt_snapshot(),
        answer_text: "student answer".to_owned(),
        max_score: 5.0,
        images: images.clone(),
    });
    assert!(
        image_messages
            .iter()
            .any(|message| message.images == images),
        "image grading prompt must attach the images"
    );

    let recognition = builder.image_recognition_messages(&ImageRecognitionPrompt {
        images: images.clone(),
    });
    assert!(recognition.iter().any(|message| message.images == images));
    let recognition_text = recognition
        .iter()
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(recognition_text.contains("\"text\""));
}
