use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use aqb_application::ai::{
    AiAttemptUsage, AiChatRequest, AiChatResult, AiClient, AiClientError, AiClientErrorKind,
    AiConnection, AiError, AiListModelsResult, AiModelView, AiProbeCheck, AiProbeCheckReport,
    AiProbeReport, AiProbeRequest, AiProviderView, AiRepository, AiService, AiUsageFilter,
    CreateModel, CreateProvider, UpdateModel, UpdateProvider,
};
use aqb_application::repositories::SettingsRepository;
use aqb_domain::{
    AiCapability, AiCapabilityKind, AiCapabilitySource, AiProbeStatus, AiPurpose, AiTestStatus,
    AiUsageRecord, AiUsageStatus,
};
use aqb_infrastructure::ai::{SecretApiKeyStore, SqliteAiRepository};
use aqb_infrastructure::repositories::SqliteSettingsRepository;
use aqb_infrastructure::{DataPaths, Database, SecretStore};
use async_trait::async_trait;
use serde_json::json;
use tempfile::tempdir;

#[derive(Default)]
struct FakeAiClient {
    report: Mutex<AiProbeReport>,
    last_connection: Mutex<Option<AiConnection>>,
    last_checks: Mutex<Vec<AiProbeCheck>>,
    calls: AtomicUsize,
}

impl FakeAiClient {
    fn set_report(&self, report: AiProbeReport) {
        *self.report.lock().unwrap() = report;
    }
}

#[async_trait]
impl AiClient for FakeAiClient {
    async fn list_models(
        &self,
        _connection: &AiConnection,
    ) -> Result<AiListModelsResult, AiClientError> {
        Err(unused_error())
    }

    async fn chat(
        &self,
        _connection: &AiConnection,
        _request: AiChatRequest,
    ) -> Result<AiChatResult, AiClientError> {
        Err(unused_error())
    }

    async fn probe(&self, connection: &AiConnection, checks: &[AiProbeCheck]) -> AiProbeReport {
        self.calls.fetch_add(1, Ordering::SeqCst);
        *self.last_connection.lock().unwrap() = Some(connection.clone());
        *self.last_checks.lock().unwrap() = checks.to_vec();
        self.report.lock().unwrap().clone()
    }
}

fn unused_error() -> AiClientError {
    AiClientError {
        kind: AiClientErrorKind::Configuration,
        message: "unused".to_owned(),
        retryable: false,
        http_status: None,
        usage: Vec::new(),
    }
}

struct Harness {
    _temp: tempfile::TempDir,
    database: Database,
    repo: Arc<SqliteAiRepository>,
    settings: Arc<SqliteSettingsRepository>,
    secrets: Arc<SecretStore>,
    client: Arc<FakeAiClient>,
    service: Arc<AiService>,
}

async fn setup() -> Harness {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("ensure");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    let repo = Arc::new(SqliteAiRepository::new(database.clone()));
    let settings = Arc::new(SqliteSettingsRepository::new(database.clone()));
    let secrets = Arc::new(SecretStore::open(&paths).expect("secret store"));
    let keys = Arc::new(SecretApiKeyStore::new(secrets.clone()));
    let client = Arc::new(FakeAiClient::default());
    let service = Arc::new(AiService::new(
        repo.clone(),
        settings.clone(),
        keys,
        client.clone(),
    ));
    Harness {
        _temp: temp,
        database,
        repo,
        settings,
        secrets,
        client,
        service,
    }
}

fn provider_request(name: &str, base_url: &str, api_key: Option<&str>) -> CreateProvider {
    CreateProvider {
        name: name.to_owned(),
        base_url: base_url.to_owned(),
        api_key: api_key.map(str::to_owned),
        timeout_seconds: 30.0,
        max_retries: 2,
        custom_headers: BTreeMap::from([("X-Test".to_owned(), "ok".to_owned())]),
        enabled: true,
    }
}

fn update_provider_request(
    name: &str,
    base_url: &str,
    api_key: Option<&str>,
    clear_api_key: bool,
) -> UpdateProvider {
    UpdateProvider {
        name: name.to_owned(),
        base_url: base_url.to_owned(),
        api_key: api_key.map(str::to_owned),
        clear_api_key,
        timeout_seconds: 30.0,
        max_retries: 2,
        custom_headers: BTreeMap::from([("X-Test".to_owned(), "ok".to_owned())]),
        enabled: true,
    }
}

fn model_request(provider_id: &str, model_name: &str) -> CreateModel {
    CreateModel {
        provider_id: provider_id.to_owned(),
        model_name: model_name.to_owned(),
        display_name: Some(format!("Display {model_name}")),
        context_window: Some(4096),
        max_output_tokens: Some(1024),
        default_temperature: Some(0.7),
        capabilities: BTreeMap::new(),
        enabled: true,
    }
}

fn update_model_request(
    model_name: &str,
    enabled: bool,
    capabilities: Option<BTreeMap<AiCapabilityKind, AiCapability>>,
) -> UpdateModel {
    UpdateModel {
        model_name: model_name.to_owned(),
        display_name: Some(format!("Display {model_name}")),
        context_window: Some(4096),
        max_output_tokens: Some(1024),
        default_temperature: Some(0.7),
        capabilities,
        enabled,
    }
}

async fn create_provider(harness: &Harness, name: &str) -> AiProviderView {
    harness
        .service
        .create_provider(provider_request(
            name,
            "http://localhost:1234/v1/",
            Some("sk-provider-key-1234"),
        ))
        .await
        .expect("create provider")
}

async fn create_model(harness: &Harness, provider_id: &str, name: &str) -> AiModelView {
    harness
        .service
        .create_model(model_request(provider_id, name))
        .await
        .expect("create model")
}

fn capability(
    supported: Option<bool>,
    source: AiCapabilitySource,
    checked_at: Option<i64>,
    note: Option<&str>,
) -> AiCapability {
    AiCapability {
        supported,
        source,
        checked_at,
        note: note.map(str::to_owned),
    }
}

fn attempt(
    request_type: &str,
    status: AiUsageStatus,
    http_status: Option<i64>,
    error_message: Option<&str>,
) -> AiAttemptUsage {
    AiAttemptUsage {
        request_type: request_type.to_owned(),
        status,
        request_at: 1_000,
        response_at: Some(1_100),
        latency_ms: Some(100),
        http_status,
        prompt_tokens: Some(10),
        completion_tokens: Some(5),
        total_tokens: Some(15),
        error_code: http_status
            .filter(|status| *status >= 400)
            .map(|status| format!("http_{status}")),
        error_message: error_message.map(str::to_owned),
        upstream_request_id: Some("req-1".to_owned()),
        metadata: None,
    }
}

fn probe_report(
    checks: Vec<AiProbeCheckReport>,
    usage: Vec<AiAttemptUsage>,
    provider_status: Option<AiTestStatus>,
    provider_message: Option<&str>,
    model_status: Option<AiProbeStatus>,
    capabilities: BTreeMap<AiCapabilityKind, AiCapability>,
) -> AiProbeReport {
    AiProbeReport {
        checks,
        usage,
        provider_status,
        provider_message: provider_message.map(str::to_owned),
        model_status,
        capabilities,
    }
}

#[tokio::test]
async fn provider_crud_encrypts_key_and_never_returns_it() {
    let harness = setup().await;
    let key = "sk-secret-12345678";
    let created = harness
        .service
        .create_provider(provider_request(
            " Local ",
            " http://localhost:1234/v1/ ",
            Some(key),
        ))
        .await
        .expect("create");
    assert_eq!(created.name, "Local");
    assert_eq!(created.base_url, "http://localhost:1234/v1");
    assert!(created.has_api_key);
    assert_eq!(created.api_key_hint.as_deref(), Some("5678"));
    assert_eq!(created.key_version, 1);
    let serialized = serde_json::to_string(&created).expect("serialize");
    assert!(!serialized.contains(key));
    assert!(!serialized.contains("api_key_ciphertext"));
    assert!(!serialized.contains("v1:"));

    let (ciphertext, hint, version): (Option<String>, Option<String>, i64) = sqlx::query_as(
        "SELECT api_key_ciphertext, api_key_hint, key_version FROM ai_providers WHERE id = ?",
    )
    .bind(&created.id)
    .fetch_one(harness.database.pool())
    .await
    .expect("provider row");
    let ciphertext = ciphertext.expect("ciphertext");
    assert!(ciphertext.starts_with("v1:"));
    assert!(!ciphertext.contains(key));
    assert_eq!(hint.as_deref(), Some("5678"));
    assert_eq!(version, 1);
    assert_eq!(harness.secrets.decrypt(&ciphertext).expect("decrypt"), key);

    let new_key = "sk-new-secret-9999";
    let updated = harness
        .service
        .update_provider(
            &created.id,
            update_provider_request("Local 2", "http://localhost:1234/v2", Some(new_key), false),
        )
        .await
        .expect("update key");
    assert_eq!(updated.name, "Local 2");
    assert_eq!(updated.base_url, "http://localhost:1234/v2");
    assert_eq!(updated.api_key_hint.as_deref(), Some("9999"));
    assert_eq!(updated.key_version, 2);
    assert!(!serde_json::to_string(&updated)
        .expect("serialize")
        .contains(new_key));

    let kept = harness
        .service
        .update_provider(
            &created.id,
            update_provider_request("Local 2", "http://localhost:1234/v2", None, false),
        )
        .await
        .expect("keep key");
    assert!(kept.has_api_key);
    assert_eq!(kept.api_key_hint.as_deref(), Some("9999"));
    assert_eq!(kept.key_version, 2);
    let (kept_cipher,): (Option<String>,) =
        sqlx::query_as("SELECT api_key_ciphertext FROM ai_providers WHERE id = ?")
            .bind(&created.id)
            .fetch_one(harness.database.pool())
            .await
            .expect("row");
    assert_eq!(
        harness
            .secrets
            .decrypt(&kept_cipher.expect("cipher"))
            .unwrap(),
        new_key
    );

    let cleared = harness
        .service
        .update_provider(
            &created.id,
            update_provider_request("Local 2", "http://localhost:1234/v2", None, true),
        )
        .await
        .expect("clear key");
    assert!(!cleared.has_api_key);
    assert_eq!(cleared.api_key_hint, None);
    assert_eq!(cleared.key_version, 3);

    let corrupt_key = "sk-corrupt-me";
    harness
        .service
        .update_provider(
            &created.id,
            update_provider_request(
                "Local 2",
                "http://localhost:1234/v2",
                Some(corrupt_key),
                false,
            ),
        )
        .await
        .expect("set corrupt key");
    sqlx::query("UPDATE ai_providers SET api_key_ciphertext = 'v1:broken' WHERE id = ?")
        .bind(&created.id)
        .execute(harness.database.pool())
        .await
        .expect("corrupt key");
    let calls_before = harness.client.calls.load(Ordering::SeqCst);
    let failure = harness
        .service
        .test_provider(&created.id, AiProbeRequest::default())
        .await
        .expect_err("decrypt failure");
    assert!(matches!(failure, AiError::Unavailable(_)), "{failure:?}");
    assert!(!failure.to_string().contains(corrupt_key));
    assert_eq!(harness.client.calls.load(Ordering::SeqCst), calls_before);
    let usage_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ai_usage_logs")
        .fetch_one(harness.database.pool())
        .await
        .expect("count usage");
    assert_eq!(usage_count, 0);
}

#[tokio::test]
async fn provider_model_validation_uniqueness_and_custom_headers() {
    let harness = setup().await;
    for (index, url) in [
        "not a url",
        "ftp://example.com/v1",
        "http://user:pass@example.com/v1",
        "http://example.com/v1?x=1",
        "http://example.com/v1#frag",
    ]
    .into_iter()
    .enumerate()
    {
        let error = harness
            .service
            .create_provider(provider_request(&format!("Bad URL {index}"), url, None))
            .await
            .expect_err("invalid URL");
        assert!(matches!(error, AiError::Validation(_)), "{error:?}");
    }

    let mut zero_timeout = provider_request("Zero Timeout", "http://example.com", None);
    zero_timeout.timeout_seconds = 0.0;
    assert!(matches!(
        harness.service.create_provider(zero_timeout).await,
        Err(AiError::Validation(_))
    ));
    let mut negative_retries = provider_request("Negative Retries", "http://example.com", None);
    negative_retries.max_retries = -1;
    assert!(matches!(
        harness.service.create_provider(negative_retries).await,
        Err(AiError::Validation(_))
    ));

    for (header, value) in [
        ("Authorization", "Bearer secret"),
        ("cookie", "sid=1"),
        ("Proxy-Authorization", "Basic abc"),
        ("Bad Header", "value"),
        ("X-Test", "bad\nvalue"),
    ] {
        let mut request = provider_request("Bad Header", "http://example.com", None);
        request.custom_headers = BTreeMap::from([(header.to_owned(), value.to_owned())]);
        assert!(
            matches!(
                harness.service.create_provider(request).await,
                Err(AiError::Validation(_))
            ),
            "header must be rejected: {header}"
        );
    }

    let first = harness
        .service
        .create_provider(provider_request("Dup", "http://example.com/v1", None))
        .await
        .expect("first");
    assert_eq!(
        first.custom_headers.get("X-Test").map(String::as_str),
        Some("ok")
    );
    assert!(matches!(
        harness
            .service
            .create_provider(provider_request("Dup", "http://example.com/v1", None))
            .await,
        Err(AiError::Conflict(_))
    ));
    let other = harness
        .service
        .create_provider(provider_request("Other", "http://example.com/v1", None))
        .await
        .expect("other");
    assert!(matches!(
        harness
            .service
            .update_provider(
                &other.id,
                update_provider_request("Dup", "http://example.com/v1", None, false)
            )
            .await,
        Err(AiError::Conflict(_))
    ));
    harness
        .service
        .delete_provider(&first.id, false)
        .await
        .expect("delete");
    harness
        .service
        .create_provider(provider_request("Dup", "http://example.com/v1", None))
        .await
        .expect("recreate deleted name");

    let provider = harness
        .service
        .create_provider(provider_request("Models", "http://example.com/v1", None))
        .await
        .expect("provider");
    let invalid_model = CreateModel {
        model_name: String::new(),
        ..model_request(&provider.id, "unused")
    };
    assert!(matches!(
        harness.service.create_model(invalid_model).await,
        Err(AiError::Validation(_))
    ));
    for invalid in [
        CreateModel {
            context_window: Some(0),
            ..model_request(&provider.id, "bad-window")
        },
        CreateModel {
            max_output_tokens: Some(0),
            ..model_request(&provider.id, "bad-output")
        },
        CreateModel {
            default_temperature: Some(2.5),
            ..model_request(&provider.id, "bad-temp")
        },
    ] {
        assert!(matches!(
            harness.service.create_model(invalid).await,
            Err(AiError::Validation(_))
        ));
    }
    assert!(matches!(
        harness
            .service
            .create_model(model_request("missing-provider", "model"))
            .await,
        Err(AiError::NotFound(_))
    ));

    let model_a = create_model(&harness, &provider.id, "model-a").await;
    let model_b = create_model(&harness, &provider.id, "model-b").await;
    assert!(matches!(
        harness
            .service
            .create_model(model_request(&provider.id, "model-a"))
            .await,
        Err(AiError::Conflict(_))
    ));
    let other_provider = create_provider(&harness, "Other Models").await;
    harness
        .service
        .create_model(model_request(&other_provider.id, "model-a"))
        .await
        .expect("same model name on another provider");
    assert!(matches!(
        harness
            .service
            .update_model(&model_a.id, update_model_request("model-b", true, None))
            .await,
        Err(AiError::Conflict(_))
    ));
    harness
        .service
        .delete_model(&model_b.id, false)
        .await
        .expect("delete model");
    create_model(&harness, &provider.id, "model-b").await;
}

#[tokio::test]
async fn bindings_validate_enabled_models_and_force_delete() {
    let harness = setup().await;
    let provider_one = create_provider(&harness, "Provider One").await;
    let model_one = create_model(&harness, &provider_one.id, "model-1").await;
    let model_two = create_model(&harness, &provider_one.id, "model-2").await;
    let provider_two = create_provider(&harness, "Provider Two").await;
    let model_three = create_model(&harness, &provider_two.id, "model-3").await;

    let default = harness.service.get_bindings().await.expect("bindings");
    assert_eq!(default.models.len(), 3);
    assert_eq!(default.bindings.get("knowledge_extraction"), Some(&None));
    assert_eq!(default.bindings.get("question_generation"), Some(&None));
    assert_eq!(default.bindings.get("text_grading"), Some(&None));
    assert_eq!(default.bindings.get("image_recognition"), Some(&None));
    assert_eq!(default.bindings.get("image_grading"), Some(&None));
    assert!(!default.bindings.contains_key("future_purpose"));

    harness
        .settings
        .upsert(
            "ai.purpose_bindings",
            &json!({
                "knowledge_extraction": null,
                "question_generation": null,
                "future_purpose": "model-1"
            }),
            "ai",
            None,
        )
        .await
        .expect("seed future binding");
    let view = harness
        .service
        .set_bindings(BTreeMap::from([(
            "knowledge_extraction".to_owned(),
            Some(model_one.id.clone()),
        )]))
        .await
        .expect("set binding");
    assert_eq!(
        view.bindings.get("knowledge_extraction"),
        Some(&Some(model_one.id.clone()))
    );
    let stored = harness
        .settings
        .get("ai.purpose_bindings")
        .await
        .expect("get")
        .expect("setting");
    assert_eq!(stored.value["future_purpose"], json!("model-1"));
    assert_eq!(stored.value["question_generation"], json!(null));
    assert!(matches!(
        harness
            .service
            .set_bindings(BTreeMap::from([(
                "document_analysis".to_owned(),
                Some(model_one.id.clone())
            )]))
            .await,
        Err(AiError::Validation(_))
    ));

    harness
        .service
        .update_model(&model_two.id, update_model_request("model-2", false, None))
        .await
        .expect("disable model two");
    let disabled_model = harness
        .service
        .set_bindings(BTreeMap::from([(
            "question_generation".to_owned(),
            Some(model_two.id.clone()),
        )]))
        .await
        .expect_err("disabled model");
    assert!(matches!(disabled_model, AiError::ModelCapability(_)));

    harness
        .service
        .update_provider(
            &provider_two.id,
            UpdateProvider {
                name: "Provider Two".to_owned(),
                base_url: "http://localhost:1234/v2".to_owned(),
                api_key: None,
                clear_api_key: false,
                timeout_seconds: 30.0,
                max_retries: 2,
                custom_headers: BTreeMap::new(),
                enabled: false,
            },
        )
        .await
        .expect("disable provider two");
    let disabled_provider = harness
        .service
        .set_bindings(BTreeMap::from([(
            "question_generation".to_owned(),
            Some(model_three.id.clone()),
        )]))
        .await
        .expect_err("disabled provider");
    assert!(matches!(disabled_provider, AiError::ModelCapability(_)));

    harness
        .service
        .set_bindings(BTreeMap::from([(
            "knowledge_extraction".to_owned(),
            Some(model_one.id.clone()),
        )]))
        .await
        .expect("bind model one");
    assert!(matches!(
        harness.service.delete_model(&model_one.id, false).await,
        Err(AiError::ModelCapability(_))
    ));
    harness
        .service
        .delete_model(&model_one.id, true)
        .await
        .expect("force delete model");
    let stored = harness
        .settings
        .get("ai.purpose_bindings")
        .await
        .expect("get")
        .expect("setting");
    assert_eq!(stored.value["knowledge_extraction"], json!(null));
    assert_eq!(stored.value["future_purpose"], json!("model-1"));

    harness
        .service
        .update_model(&model_two.id, update_model_request("model-2", true, None))
        .await
        .expect("enable model two");
    harness
        .service
        .set_bindings(BTreeMap::from([(
            "question_generation".to_owned(),
            Some(model_two.id.clone()),
        )]))
        .await
        .expect("bind model two");
    assert!(matches!(
        harness
            .service
            .delete_provider(&provider_one.id, false)
            .await,
        Err(AiError::ModelCapability(_))
    ));
    harness
        .service
        .delete_provider(&provider_one.id, true)
        .await
        .expect("force delete provider");
    let stored = harness
        .settings
        .get("ai.purpose_bindings")
        .await
        .expect("get")
        .expect("setting");
    assert_eq!(stored.value["question_generation"], json!(null));
    assert_eq!(stored.value["future_purpose"], json!("model-1"));
    let after = harness.service.get_bindings().await.expect("bindings");
    assert!(after.models.is_empty());
}

#[tokio::test]
async fn learning_usage_records_the_related_answer() {
    let harness = setup().await;
    let provider = create_provider(&harness, "Usage Provider").await;
    let model = create_model(&harness, &provider.id, "usage-model").await;
    let connection = harness
        .service
        .resolve_connection(AiPurpose::TextGrading, Some(&model.id))
        .await
        .expect("resolve connection");

    harness
        .service
        .record_usage_for_entity(
            &connection,
            "text_grading",
            "practice_answer",
            "answer-1",
            &[attempt(
                "text_grading",
                AiUsageStatus::Success,
                Some(200),
                None,
            )],
        )
        .await
        .expect("record usage");

    let page = harness
        .service
        .usage(AiUsageFilter::default())
        .await
        .expect("usage page");
    assert_eq!(page.total, 1);
    let item = &page.items[0];
    assert_eq!(item.request_type, "text_grading");
    assert_eq!(item.related_entity_type.as_deref(), Some("practice_answer"));
    assert_eq!(item.related_entity_id.as_deref(), Some("answer-1"));
    assert!(item.generation_job_id.is_none());
}

#[tokio::test]
async fn probe_persists_usage_and_updates_capabilities() {
    let harness = setup().await;
    let provider = harness
        .service
        .create_provider(provider_request(
            "Probe Provider",
            "http://localhost:1234/v1",
            Some("sk-probe-secret-4321"),
        ))
        .await
        .expect("provider");
    let mut capabilities = BTreeMap::new();
    capabilities.insert(
        AiCapabilityKind::JsonMode,
        capability(
            Some(true),
            AiCapabilitySource::Manual,
            Some(1),
            Some("manual"),
        ),
    );
    let model = harness
        .service
        .create_model(CreateModel {
            capabilities,
            ..model_request(&provider.id, "probe-model")
        })
        .await
        .expect("model");
    let other_provider = create_provider(&harness, "Other Probe Provider").await;
    let other_model = create_model(&harness, &other_provider.id, "other-model").await;

    let mut probed_capabilities = BTreeMap::new();
    probed_capabilities.insert(
        AiCapabilityKind::StructuredOutput,
        capability(
            Some(true),
            AiCapabilitySource::Probe,
            Some(111),
            Some("json schema works"),
        ),
    );
    probed_capabilities.insert(
        AiCapabilityKind::Vision,
        capability(
            None,
            AiCapabilitySource::Probe,
            Some(111),
            Some("vision unsupported"),
        ),
    );
    harness.client.set_report(probe_report(
        vec![
            AiProbeCheckReport {
                check: AiProbeCheck::Connectivity,
                ok: true,
                supported: None,
                error: None,
            },
            AiProbeCheckReport {
                check: AiProbeCheck::StructuredOutput,
                ok: true,
                supported: Some(true),
                error: None,
            },
            AiProbeCheckReport {
                check: AiProbeCheck::Vision,
                ok: false,
                supported: None,
                error: Some("vision unsupported".to_owned()),
            },
        ],
        vec![
            attempt(
                "probe_connectivity",
                AiUsageStatus::Success,
                Some(200),
                None,
            ),
            attempt(
                "probe_structured_output",
                AiUsageStatus::Success,
                Some(200),
                None,
            ),
            attempt(
                "probe_vision",
                AiUsageStatus::Error,
                Some(400),
                Some("vision unsupported"),
            ),
        ],
        Some(AiTestStatus::Ok),
        Some("connection ok"),
        Some(AiProbeStatus::Partial),
        probed_capabilities,
    ));
    let result = harness
        .service
        .test_provider(
            &provider.id,
            AiProbeRequest {
                model_id: Some(model.id.clone()),
                checks: vec![
                    AiProbeCheck::Connectivity,
                    AiProbeCheck::StructuredOutput,
                    AiProbeCheck::Vision,
                ],
            },
        )
        .await
        .expect("probe");
    assert_eq!(result.checks.len(), 3);
    assert_eq!(result.provider.last_test_status, Some(AiTestStatus::Ok));
    assert_eq!(
        result.provider.last_test_message.as_deref(),
        Some("connection ok")
    );
    let probed_model = result.model.expect("model result");
    assert_eq!(probed_model.last_probe_status, Some(AiProbeStatus::Partial));
    assert_eq!(
        probed_model.capabilities[&AiCapabilityKind::JsonMode].source,
        AiCapabilitySource::Manual
    );
    assert_eq!(
        probed_model.capabilities[&AiCapabilityKind::StructuredOutput].supported,
        Some(true)
    );
    assert_eq!(
        probed_model.capabilities[&AiCapabilityKind::Vision].source,
        AiCapabilitySource::Probe
    );
    assert_eq!(
        probed_model.capabilities[&AiCapabilityKind::Vision].supported,
        None
    );

    let connection = harness
        .client
        .last_connection
        .lock()
        .unwrap()
        .clone()
        .expect("connection");
    assert_eq!(
        connection.provider_id.as_deref(),
        Some(provider.id.as_str())
    );
    assert_eq!(connection.model_id.as_deref(), Some(model.id.as_str()));
    assert_eq!(connection.base_url, "http://localhost:1234/v1");
    assert_eq!(connection.api_key.as_deref(), Some("sk-probe-secret-4321"));
    assert_eq!(connection.model_name, "probe-model");
    assert!(connection.json_mode);
    assert_eq!(connection.temperature, Some(0.7));
    assert_eq!(connection.max_retries, 2);
    assert_eq!(
        connection.custom_headers.get("X-Test").map(String::as_str),
        Some("ok")
    );
    assert_eq!(
        harness.client.last_checks.lock().unwrap().as_slice(),
        &[
            AiProbeCheck::Connectivity,
            AiProbeCheck::StructuredOutput,
            AiProbeCheck::Vision
        ]
    );

    let usage = harness
        .service
        .usage(AiUsageFilter {
            provider_id: Some(provider.id.clone()),
            ..AiUsageFilter::default()
        })
        .await
        .expect("usage");
    assert_eq!(usage.total, 3);
    assert!(usage.items.iter().all(
        |item| item.related_entity_type.as_deref() == Some("provider")
            && item.related_entity_id.as_deref() == Some(provider.id.as_str())
            && item.model_id.as_deref() == Some(model.id.as_str())
    ));
    let serialized = serde_json::to_string(&usage.items).expect("serialize usage");
    assert!(!serialized.contains("sk-probe-secret-4321"));

    assert!(matches!(
        harness
            .service
            .test_provider(
                &provider.id,
                AiProbeRequest {
                    model_id: None,
                    checks: vec![AiProbeCheck::StructuredOutput],
                }
            )
            .await,
        Err(AiError::Validation(_))
    ));
    assert!(matches!(
        harness
            .service
            .test_provider(
                &provider.id,
                AiProbeRequest {
                    model_id: Some(other_model.id.clone()),
                    checks: vec![AiProbeCheck::Connectivity],
                }
            )
            .await,
        Err(AiError::Validation(_))
    ));
    assert!(matches!(
        harness
            .service
            .test_provider(
                &provider.id,
                AiProbeRequest {
                    model_id: Some("missing-model".to_owned()),
                    checks: vec![AiProbeCheck::Connectivity],
                }
            )
            .await,
        Err(AiError::NotFound(_))
    ));
    assert!(matches!(
        harness
            .service
            .test_provider("missing-provider", AiProbeRequest::default())
            .await,
        Err(AiError::NotFound(_))
    ));

    harness.client.set_report(probe_report(
        vec![AiProbeCheckReport {
            check: AiProbeCheck::Connectivity,
            ok: true,
            supported: None,
            error: None,
        }],
        vec![attempt(
            "probe_connectivity",
            AiUsageStatus::Success,
            Some(200),
            None,
        )],
        Some(AiTestStatus::Ok),
        Some("models ok"),
        None,
        BTreeMap::new(),
    ));
    let provider_only = harness
        .service
        .test_provider(&provider.id, AiProbeRequest::default())
        .await
        .expect("provider-only probe");
    assert_eq!(provider_only.checks.len(), 1);
    assert_eq!(provider_only.checks[0].check, AiProbeCheck::Connectivity);
    assert_eq!(provider_only.model, None);
    assert_eq!(
        provider_only.provider.last_test_message.as_deref(),
        Some("models ok")
    );
    let connection = harness
        .client
        .last_connection
        .lock()
        .unwrap()
        .clone()
        .expect("connection");
    assert_eq!(connection.model_id, None);
    assert_eq!(
        harness.client.last_checks.lock().unwrap().as_slice(),
        &[AiProbeCheck::Connectivity]
    );

    let before = harness.service.get_model(&model.id).await.expect("model");
    harness.client.set_report(probe_report(
        vec![AiProbeCheckReport {
            check: AiProbeCheck::Connectivity,
            ok: true,
            supported: None,
            error: None,
        }],
        vec![attempt(
            "probe_connectivity",
            AiUsageStatus::Success,
            Some(200),
            None,
        )],
        Some(AiTestStatus::Ok),
        Some("connection ok"),
        Some(AiProbeStatus::Ok),
        BTreeMap::new(),
    ));
    let no_change = harness
        .service
        .test_provider(
            &provider.id,
            AiProbeRequest {
                model_id: Some(model.id.clone()),
                checks: vec![AiProbeCheck::Connectivity],
            },
        )
        .await
        .expect("connectivity only");
    let after = no_change.model.expect("model");
    assert_eq!(after.capabilities, before.capabilities);
    assert_eq!(after.last_probe_status, Some(AiProbeStatus::Ok));
}

#[tokio::test]
async fn usage_filter_and_pagination() {
    let harness = setup().await;
    let provider_one = create_provider(&harness, "Usage Provider One").await;
    let provider_two = create_provider(&harness, "Usage Provider Two").await;
    let model_one = create_model(&harness, &provider_one.id, "usage-model-1").await;
    let model_two = create_model(&harness, &provider_one.id, "usage-model-2").await;
    let model_three = create_model(&harness, &provider_two.id, "usage-model-3").await;

    let records = [
        (
            &provider_one,
            &model_one,
            "chat",
            AiUsageStatus::Success,
            500,
        ),
        (&provider_one, &model_one, "chat", AiUsageStatus::Error, 400),
        (
            &provider_one,
            &model_two,
            "probe_connectivity",
            AiUsageStatus::Success,
            300,
        ),
        (
            &provider_two,
            &model_three,
            "chat",
            AiUsageStatus::Success,
            200,
        ),
        (
            &provider_one,
            &model_one,
            "structured_output",
            AiUsageStatus::Timeout,
            100,
        ),
    ];
    for (provider, model, request_type, status, request_at) in records {
        let record = AiUsageRecord {
            generation_job_id: None,
            provider_id: Some(provider.id.clone()),
            model_id: Some(model.id.clone()),
            provider_name: provider.name.clone(),
            model_name: model.model_name.clone(),
            request_type: request_type.to_owned(),
            status,
            request_at,
            response_at: Some(request_at + 50),
            latency_ms: Some(50),
            http_status: Some(200),
            prompt_tokens: Some(1),
            completion_tokens: Some(2),
            total_tokens: Some(3),
            error_code: None,
            error_message: None,
            upstream_request_id: None,
            related_entity_type: None,
            related_entity_id: None,
            metadata: None,
        };
        harness
            .repo
            .insert_usage(&record, 10)
            .await
            .expect("insert usage");
    }

    let all = harness
        .service
        .usage(AiUsageFilter::default())
        .await
        .expect("all usage");
    assert_eq!(all.total, 5);
    assert_eq!(all.items[0].request_at, 500);

    let provider = harness
        .service
        .usage(AiUsageFilter {
            provider_id: Some(provider_one.id.clone()),
            ..AiUsageFilter::default()
        })
        .await
        .expect("provider");
    assert_eq!(provider.total, 4);
    let model = harness
        .service
        .usage(AiUsageFilter {
            model_id: Some(model_one.id.clone()),
            ..AiUsageFilter::default()
        })
        .await
        .expect("model");
    assert_eq!(model.total, 3);
    let request_type = harness
        .service
        .usage(AiUsageFilter {
            request_type: Some("chat".to_owned()),
            ..AiUsageFilter::default()
        })
        .await
        .expect("request type");
    assert_eq!(request_type.total, 3);
    let status = harness
        .service
        .usage(AiUsageFilter {
            status: Some(AiUsageStatus::Error),
            ..AiUsageFilter::default()
        })
        .await
        .expect("status");
    assert_eq!(status.total, 1);
    let combined = harness
        .service
        .usage(AiUsageFilter {
            provider_id: Some(provider_one.id.clone()),
            model_id: Some(model_one.id.clone()),
            status: Some(AiUsageStatus::Success),
            ..AiUsageFilter::default()
        })
        .await
        .expect("combined");
    assert_eq!(combined.total, 1);

    let first_page = harness
        .service
        .usage(AiUsageFilter {
            provider_id: Some(provider_one.id.clone()),
            page: 1,
            page_size: 2,
            ..AiUsageFilter::default()
        })
        .await
        .expect("page 1");
    assert_eq!(first_page.total, 4);
    assert_eq!(first_page.items.len(), 2);
    assert_eq!(first_page.page, 1);
    assert_eq!(first_page.page_size, 2);
    assert_eq!(first_page.items[0].request_at, 500);
    let second_page = harness
        .service
        .usage(AiUsageFilter {
            provider_id: Some(provider_one.id.clone()),
            page: 2,
            page_size: 2,
            ..AiUsageFilter::default()
        })
        .await
        .expect("page 2");
    assert_eq!(second_page.items.len(), 2);
    assert_eq!(second_page.total, 4);
    let third_page = harness
        .service
        .usage(AiUsageFilter {
            provider_id: Some(provider_one.id.clone()),
            page: 3,
            page_size: 2,
            ..AiUsageFilter::default()
        })
        .await
        .expect("page 3");
    assert!(third_page.items.is_empty());
    assert_eq!(third_page.total, 4);
}
