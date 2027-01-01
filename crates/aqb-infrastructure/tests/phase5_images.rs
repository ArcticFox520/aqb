use std::collections::{BTreeMap, VecDeque};
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use aqb_ai::DefaultPromptBuilder;
use aqb_application::ai::{
    AiAttemptUsage, AiChatRequest, AiChatResult, AiClient, AiClientError, AiClientErrorKind,
    AiConnection, AiListModelsResult, AiProbeCheck, AiProbeReport, AiPromptBuilder, AiService,
    CreateModel, CreateProvider,
};
use aqb_application::learning::{
    AttachmentUpload, Clock, ConfirmRecognitionRequest, CreatePracticeRequest, ImageOcr,
    LearningError, LearningRepository, LearningService, MediaError, OcrText,
    PracticeSelectionRequest, ProcessAttachmentRequest, ReorderAttachmentsRequest,
    SaveAnswerRequest, SubmitPracticeRequest, TriggerRecognitionRequest, UploadAttachmentsRequest,
};
use aqb_application::repositories::{JobRepository, RepositoryError};
use aqb_domain::content::{
    Difficulty, QuestionOption, QuestionSource, QuestionType, QuestionVersionSnapshot,
};
use aqb_domain::{
    AiCapability, AiCapabilityKind, AiCapabilitySource, AiUsageStatus, JobKind, JobStatus,
};
use aqb_infrastructure::ai::{SecretApiKeyStore, SqliteAiRepository};
use aqb_infrastructure::learning::{
    DefaultAnswerImageProcessor, FileAnswerFileStore, SqliteLearningRepository,
};
use aqb_infrastructure::repositories::{SqliteJobRepository, SqliteSettingsRepository};
use aqb_infrastructure::{DataPaths, Database, FileStorage, SecretStore};
use aqb_jobs::{JobDispatcher, JobWorker, WorkerConfig};
use async_trait::async_trait;
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use image::{ImageFormat, Rgba, RgbaImage};
use serde_json::json;
use tempfile::tempdir;

struct TestClock {
    now: AtomicI64,
}

impl TestClock {
    fn new(now: i64) -> Self {
        Self {
            now: AtomicI64::new(now),
        }
    }
}

impl Clock for TestClock {
    fn now_ms(&self) -> i64 {
        self.now.load(Ordering::SeqCst)
    }
}

struct FakeOcr {
    available: bool,
    results: Mutex<VecDeque<Result<OcrText, MediaError>>>,
    calls: AtomicUsize,
}

impl FakeOcr {
    fn new(available: bool) -> Self {
        Self {
            available,
            results: Mutex::new(VecDeque::new()),
            calls: AtomicUsize::new(0),
        }
    }

    fn push(&self, result: Result<OcrText, MediaError>) {
        self.results.lock().unwrap().push_back(result);
    }
}

#[async_trait]
impl ImageOcr for FakeOcr {
    async fn available(&self) -> bool {
        self.available
    }

    async fn recognize(
        &self,
        _path: &std::path::Path,
        _cancel: Arc<AtomicBool>,
    ) -> Result<OcrText, MediaError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(self
            .results
            .lock()
            .unwrap()
            .pop_front()
            .transpose()?
            .unwrap_or(OcrText {
                text: String::new(),
                confidence: None,
            }))
    }
}

#[derive(Default)]
struct FakeAiClient {
    results: Mutex<VecDeque<Result<AiChatResult, AiClientError>>>,
    calls: AtomicUsize,
}

impl FakeAiClient {
    fn push_success(&self, content: &str) {
        self.results.lock().unwrap().push_back(Ok(AiChatResult {
            content: content.to_owned(),
            usage: vec![attempt_usage(AiUsageStatus::Success)],
        }));
    }

    fn push_error(&self, message: &str) {
        self.results.lock().unwrap().push_back(Err(AiClientError {
            kind: AiClientErrorKind::Http,
            message: message.to_owned(),
            retryable: true,
            http_status: Some(500),
            usage: vec![attempt_usage(AiUsageStatus::Error)],
        }));
    }
}

fn attempt_usage(status: AiUsageStatus) -> AiAttemptUsage {
    AiAttemptUsage {
        request_type: "chat".to_owned(),
        status,
        request_at: 100,
        response_at: Some(150),
        latency_ms: Some(50),
        http_status: Some(if status == AiUsageStatus::Success {
            200
        } else {
            500
        }),
        prompt_tokens: Some(5),
        completion_tokens: Some(3),
        total_tokens: Some(8),
        error_code: (status != AiUsageStatus::Success).then(|| "http_500".to_owned()),
        error_message: (status != AiUsageStatus::Success).then(|| "AI failure".to_owned()),
        upstream_request_id: None,
        metadata: None,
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
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.results.lock().unwrap().pop_front().unwrap_or_else(|| {
            Err(AiClientError {
                kind: AiClientErrorKind::Configuration,
                message: "no scripted AI result".to_owned(),
                retryable: false,
                http_status: None,
                usage: Vec::new(),
            })
        })
    }

    async fn probe(&self, _connection: &AiConnection, _checks: &[AiProbeCheck]) -> AiProbeReport {
        AiProbeReport::default()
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

struct Setup {
    ai: bool,
    vision: bool,
    ocr: bool,
}

struct Harness {
    _temp: tempfile::TempDir,
    paths: DataPaths,
    database: Database,
    service: Arc<LearningService>,
    repo: Arc<dyn LearningRepository>,
    jobs: Arc<dyn JobRepository>,
    worker: Arc<JobWorker>,
    client: Arc<FakeAiClient>,
    ocr: Arc<FakeOcr>,
}

async fn setup(config: Setup) -> Harness {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("paths");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    let clock: Arc<dyn Clock> = Arc::new(TestClock::new(1_000));
    let learning_repo: Arc<dyn LearningRepository> =
        Arc::new(SqliteLearningRepository::new(database.clone()));
    let storage = FileStorage::new(paths.clone());
    let file_store: Arc<dyn aqb_application::learning::AnswerFileStore> =
        Arc::new(FileAnswerFileStore::new(storage));
    let processor: Arc<dyn aqb_application::learning::AnswerImageProcessor> =
        Arc::new(DefaultAnswerImageProcessor::new());
    let ocr = Arc::new(FakeOcr::new(config.ocr));
    let client = Arc::new(FakeAiClient::default());
    let service = if config.ai {
        let ai_repo = Arc::new(SqliteAiRepository::new(database.clone()));
        let settings = Arc::new(SqliteSettingsRepository::new(database.clone()));
        let secrets = Arc::new(SecretStore::open(&paths).expect("secret store"));
        let key_store = Arc::new(SecretApiKeyStore::new(secrets));
        let ai_service = Arc::new(AiService::new(ai_repo, settings, key_store, client.clone()));
        let provider = ai_service
            .create_provider(CreateProvider {
                name: "Image Provider".to_owned(),
                base_url: "http://localhost:1234/v1/".to_owned(),
                api_key: Some("sk-test-key-12345678".to_owned()),
                timeout_seconds: 30.0,
                max_retries: 2,
                custom_headers: BTreeMap::new(),
                enabled: true,
            })
            .await
            .expect("provider");
        let mut capabilities = BTreeMap::new();
        if config.vision {
            capabilities.insert(
                AiCapabilityKind::Vision,
                AiCapability {
                    supported: Some(true),
                    source: AiCapabilitySource::Manual,
                    checked_at: None,
                    note: None,
                },
            );
        }
        let model = ai_service
            .create_model(CreateModel {
                provider_id: provider.id.clone(),
                model_name: "image-model".to_owned(),
                display_name: Some("Image Model".to_owned()),
                context_window: Some(4096),
                max_output_tokens: Some(1024),
                default_temperature: Some(0.0),
                capabilities,
                enabled: true,
            })
            .await
            .expect("model");
        let mut bindings = BTreeMap::from([("text_grading".to_owned(), Some(model.id.clone()))]);
        if config.vision {
            bindings.insert("image_recognition".to_owned(), Some(model.id.clone()));
            bindings.insert("image_grading".to_owned(), Some(model.id));
        }
        ai_service.set_bindings(bindings).await.expect("bindings");
        let prompt_builder: Arc<dyn AiPromptBuilder> = Arc::new(DefaultPromptBuilder);
        Arc::new(
            LearningService::with_ai(
                learning_repo.clone(),
                clock,
                ai_service,
                client.clone(),
                prompt_builder,
            )
            .with_media(file_store, processor, ocr.clone()),
        )
    } else {
        Arc::new(
            LearningService::new(learning_repo.clone(), clock).with_media(
                file_store,
                processor,
                ocr.clone(),
            ),
        )
    };
    let jobs: Arc<dyn JobRepository> = Arc::new(SqliteJobRepository::new(database.clone()));
    let mut dispatcher = JobDispatcher::new();
    dispatcher.register(
        JobKind::TextGrading,
        Arc::new(aqb_application::learning::TextGradingHandler::new(
            service.clone(),
        )),
    );
    dispatcher.register(
        JobKind::ImageGrading,
        Arc::new(aqb_application::learning::ImageGradingHandler::new(
            service.clone(),
        )),
    );
    dispatcher.register(
        JobKind::ImageRecognition,
        Arc::new(aqb_application::learning::ImageRecognitionHandler::new(
            service.clone(),
        )),
    );
    let worker_config = WorkerConfig {
        worker_id: "image-test-worker".to_owned(),
        ..Default::default()
    };
    let worker = Arc::new(JobWorker::new(
        jobs.clone(),
        Arc::new(dispatcher),
        worker_config,
    ));
    Harness {
        _temp: temp,
        paths,
        database,
        service,
        repo: learning_repo,
        jobs,
        worker,
        client,
        ocr,
    }
}

async fn create_bank(database: &Database) {
    sqlx::query(
        "INSERT INTO question_banks (id, name, sort_order, status, created_at, updated_at) \
         VALUES ('bank-1', 'Bank', 0, 'active', 1, 1)",
    )
    .execute(database.pool())
    .await
    .expect("bank");
}

async fn insert_subjective_question(database: &Database) {
    let snapshot = QuestionVersionSnapshot {
        snapshot_version: 1,
        bank_id: "bank-1".to_owned(),
        category_id: None,
        question_type: QuestionType::ShortAnswer,
        stem: "stem q1".to_owned(),
        options: Vec::<QuestionOption>::new(),
        answer_json: None,
        reference_answer: Some("标准答案".to_owned()),
        explanation: None,
        difficulty: Difficulty::Medium,
        default_score: 5.0,
        scoring_rubric: Vec::new(),
        knowledge_points: Vec::new(),
        tags: Vec::new(),
        source: QuestionSource::default(),
    };
    sqlx::query(
        "INSERT INTO questions \
         (id, bank_id, type, stem, options_json, answer_json, difficulty, default_score, \
          review_status, status, created_via, ai_generated, current_version_no, created_at, updated_at) \
         VALUES ('q1', 'bank-1', 'short_answer', 'stem q1', '[]', NULL, 'medium', 5.0, 'approved', 'active', 'manual', 0, 1, 10, 10)",
    )
    .execute(database.pool())
    .await
    .expect("question");
    sqlx::query(
        "INSERT INTO question_versions \
         (id, question_id, version_no, snapshot_json, snapshot_version, change_type, created_at) \
         VALUES ('q1-v1', 'q1', 1, ?, 1, 'create', 10)",
    )
    .bind(serde_json::to_string(&snapshot).expect("snapshot"))
    .execute(database.pool())
    .await
    .expect("version");
}

async fn create_draft(harness: &Harness, answer_text: Option<&str>) -> (String, String) {
    create_bank(&harness.database).await;
    insert_subjective_question(&harness.database).await;
    let session = harness
        .service
        .create_practice(
            CreatePracticeRequest {
                selection: PracticeSelectionRequest {
                    mode: "custom".to_owned(),
                    bank_id: Some("bank-1".to_owned()),
                    category_ids: Vec::new(),
                    knowledge_point_ids: Vec::new(),
                    types: Vec::new(),
                    difficulties: Vec::new(),
                    count: 1,
                    question_ids: vec!["q1".to_owned()],
                    random_seed: None,
                },
                title: Some("Images".to_owned()),
            },
            None,
        )
        .await
        .expect("create")
        .session;
    harness
        .service
        .save_answer(
            &session.id,
            SaveAnswerRequest {
                question_id: "q1".to_owned(),
                answer_mode: if answer_text.is_some() {
                    "text".to_owned()
                } else {
                    "image".to_owned()
                },
                answer_text: answer_text.map(str::to_owned),
                answer_json: None,
                time_spent_ms: Some(1_000),
            },
        )
        .await
        .expect("save");
    let answer_id: String = sqlx::query_scalar(
        "SELECT id FROM practice_answers WHERE session_id = ? AND question_id = 'q1' \
         AND is_latest = 1",
    )
    .bind(&session.id)
    .fetch_one(harness.database.pool())
    .await
    .expect("answer id");
    (session.id, answer_id)
}

fn png_bytes(width: u32, height: u32) -> Vec<u8> {
    let image = RgbaImage::from_pixel(width, height, Rgba([180, 20, 20, 255]));
    let mut cursor = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut cursor, ImageFormat::Png)
        .expect("encode png");
    cursor.into_inner()
}

async fn upload_one(
    harness: &Harness,
    answer_id: &str,
    filename: &str,
    bytes: Vec<u8>,
) -> aqb_application::learning::AttachmentView {
    harness
        .service
        .upload_attachments(
            answer_id,
            UploadAttachmentsRequest {
                attachments: vec![AttachmentUpload {
                    filename: filename.to_owned(),
                    content_base64: BASE64.encode(bytes),
                }],
            },
        )
        .await
        .expect("upload")
        .attachments
        .into_iter()
        .last()
        .expect("attachment")
}

#[tokio::test]
async fn upload_validates_real_images_count_and_size() {
    let harness = setup(Setup {
        ai: false,
        vision: false,
        ocr: false,
    })
    .await;
    let (_, answer_id) = create_draft(&harness, Some("初始")).await;
    let invalid = harness
        .service
        .upload_attachments(
            &answer_id,
            UploadAttachmentsRequest {
                attachments: vec![AttachmentUpload {
                    filename: "bad.png".to_owned(),
                    content_base64: "not-base64".to_owned(),
                }],
            },
        )
        .await
        .expect_err("invalid base64");
    assert!(matches!(invalid, LearningError::Validation { .. }));

    let unsupported = harness
        .service
        .upload_attachments(
            &answer_id,
            UploadAttachmentsRequest {
                attachments: vec![AttachmentUpload {
                    filename: "bad.txt".to_owned(),
                    content_base64: BASE64.encode(b"hello world"),
                }],
            },
        )
        .await
        .expect_err("unsupported");
    assert!(matches!(unsupported, LearningError::Validation { .. }));

    let attachment = upload_one(&harness, &answer_id, "shot.png", png_bytes(20, 10)).await;
    assert_eq!(attachment.original_filename, "shot.png");
    assert_eq!(attachment.mime_type, "image/png");
    assert_eq!(attachment.width, Some(20));
    assert_eq!(attachment.height, Some(10));
    assert_eq!(attachment.sort_order, 0);
    assert!(!attachment.has_processed);

    for index in 0..4 {
        upload_one(
            &harness,
            &answer_id,
            &format!("shot-{index}.png"),
            png_bytes(4, 4),
        )
        .await;
    }
    let too_many = harness
        .service
        .upload_attachments(
            &answer_id,
            UploadAttachmentsRequest {
                attachments: vec![AttachmentUpload {
                    filename: "sixth.png".to_owned(),
                    content_base64: BASE64.encode(png_bytes(4, 4)),
                }],
            },
        )
        .await
        .expect_err("too many");
    assert!(matches!(
        too_many,
        LearningError::Validation { data: Some(_), .. }
    ));

    let harness = setup(Setup {
        ai: false,
        vision: false,
        ocr: false,
    })
    .await;
    let (_, answer_id) = create_draft(&harness, Some("初始")).await;
    let oversized = harness
        .service
        .upload_attachments(
            &answer_id,
            UploadAttachmentsRequest {
                attachments: vec![AttachmentUpload {
                    filename: "huge.png".to_owned(),
                    content_base64: BASE64.encode(vec![0_u8; 10 * 1024 * 1024 + 1]),
                }],
            },
        )
        .await
        .expect_err("oversized");
    assert!(matches!(oversized, LearningError::Validation { .. }));

    let mut first = png_bytes(2, 2);
    first.resize(9 * 1024 * 1024, 0);
    let mut second = png_bytes(2, 2);
    second.resize(9 * 1024 * 1024, 0);
    let mut third = png_bytes(2, 2);
    third.resize(8 * 1024 * 1024, 0);
    upload_one(&harness, &answer_id, "a.png", first).await;
    upload_one(&harness, &answer_id, "b.png", second).await;
    let total = harness
        .service
        .upload_attachments(
            &answer_id,
            UploadAttachmentsRequest {
                attachments: vec![AttachmentUpload {
                    filename: "c.png".to_owned(),
                    content_base64: BASE64.encode(third),
                }],
            },
        )
        .await
        .expect_err("total bytes");
    assert!(matches!(total, LearningError::Validation { .. }));
}

#[tokio::test]
async fn process_order_delete_and_content_variants() {
    let harness = setup(Setup {
        ai: false,
        vision: false,
        ocr: false,
    })
    .await;
    let (_, answer_id) = create_draft(&harness, Some("初始")).await;
    let attachment = upload_one(&harness, &answer_id, "shot.png", png_bytes(200, 100)).await;
    let attachment_id = attachment.id.clone();

    let rotated = harness
        .service
        .process_attachment(
            &answer_id,
            &attachment_id,
            ProcessAttachmentRequest {
                rotation_degrees: 90,
                crop: None,
                compress: None,
            },
        )
        .await
        .expect("rotate");
    let rotated_view = &rotated.attachments[0];
    assert_eq!(rotated_view.width, Some(100));
    assert_eq!(rotated_view.height, Some(200));
    assert_eq!(rotated_view.rotation_degrees, 90);
    assert!(rotated_view.has_processed);
    let processed = harness
        .service
        .get_attachment_content(&attachment_id, Some("processed"))
        .await
        .expect("processed content");
    let processed_bytes = BASE64.decode(&processed.content_base64).expect("base64");
    let decoded = image::load_from_memory(&processed_bytes).expect("decode processed");
    assert_eq!((decoded.width(), decoded.height()), (100, 200));
    let original = harness
        .service
        .get_attachment_content(&attachment_id, Some("original"))
        .await
        .expect("original content");
    let original_bytes = BASE64.decode(&original.content_base64).expect("base64");
    let decoded = image::load_from_memory(&original_bytes).expect("decode original");
    assert_eq!((decoded.width(), decoded.height()), (200, 100));

    let cropped = harness
        .service
        .process_attachment(
            &answer_id,
            &attachment_id,
            ProcessAttachmentRequest {
                rotation_degrees: 0,
                crop: Some(aqb_application::learning::CropRect {
                    x: 0,
                    y: 0,
                    width: 5,
                    height: 4,
                }),
                compress: None,
            },
        )
        .await
        .expect("crop");
    assert_eq!(cropped.attachments[0].width, Some(5));
    assert_eq!(cropped.attachments[0].height, Some(4));
    let compressed = harness
        .service
        .process_attachment(
            &answer_id,
            &attachment_id,
            ProcessAttachmentRequest {
                rotation_degrees: 0,
                crop: None,
                compress: Some(aqb_application::learning::CompressOptions {
                    max_side: Some(64),
                    quality: Some(90),
                }),
            },
        )
        .await
        .expect("compress");
    assert_eq!(compressed.attachments[0].width, Some(64));
    assert_eq!(compressed.attachments[0].height, Some(32));
    let repeated = harness
        .service
        .process_attachment(
            &answer_id,
            &attachment_id,
            ProcessAttachmentRequest {
                rotation_degrees: 0,
                crop: None,
                compress: Some(aqb_application::learning::CompressOptions {
                    max_side: Some(64),
                    quality: Some(90),
                }),
            },
        )
        .await
        .expect("repeat");
    assert_eq!(
        repeated.attachments[0].width,
        compressed.attachments[0].width
    );
    let first_content = harness
        .service
        .get_attachment_content(&attachment_id, Some("processed"))
        .await
        .expect("processed content");
    assert!(!first_content.content_base64.is_empty());
    let out_of_bounds = harness
        .service
        .process_attachment(
            &answer_id,
            &attachment_id,
            ProcessAttachmentRequest {
                rotation_degrees: 0,
                crop: Some(aqb_application::learning::CropRect {
                    x: 199,
                    y: 99,
                    width: 5,
                    height: 5,
                }),
                compress: None,
            },
        )
        .await
        .expect_err("crop bounds");
    assert!(matches!(out_of_bounds, LearningError::Validation { .. }));

    let second = upload_one(&harness, &answer_id, "second.png", png_bytes(8, 8)).await;
    let ordered = harness
        .service
        .reorder_attachments(
            &answer_id,
            ReorderAttachmentsRequest {
                attachment_ids: vec![second.id.clone(), attachment_id.clone()],
            },
        )
        .await
        .expect("reorder");
    assert_eq!(ordered.attachments[0].id, second.id);
    let bad_order = harness
        .service
        .reorder_attachments(
            &answer_id,
            ReorderAttachmentsRequest {
                attachment_ids: vec![second.id.clone()],
            },
        )
        .await
        .expect_err("partial order");
    assert!(matches!(bad_order, LearningError::Validation { .. }));

    let relative_path: String =
        sqlx::query_scalar("SELECT original_relative_path FROM answer_attachments WHERE id = ?")
            .bind(&second.id)
            .fetch_one(harness.database.pool())
            .await
            .expect("path");
    let deleted = harness
        .service
        .delete_attachment(&answer_id, &second.id)
        .await
        .expect("delete");
    assert_eq!(deleted.attachments.len(), 1);
    let deleted_at: Option<i64> =
        sqlx::query_scalar("SELECT deleted_at FROM answer_attachments WHERE id = ?")
            .bind(&second.id)
            .fetch_one(harness.database.pool())
            .await
            .expect("deleted_at");
    assert!(deleted_at.is_some());
    let file_path = harness.paths.data_dir().join("answers").join(relative_path);
    assert!(file_path.exists());
    let missing = harness
        .service
        .get_attachment_content(&second.id, None)
        .await
        .expect_err("deleted content");
    assert!(matches!(missing, LearningError::NotFound { .. }));
}

#[tokio::test]
async fn recognition_ocr_success_then_manual_confirm() {
    let harness = setup(Setup {
        ai: true,
        vision: true,
        ocr: true,
    })
    .await;
    let (_, answer_id) = create_draft(&harness, Some("初始")).await;
    let attachment = upload_one(&harness, &answer_id, "shot.png", png_bytes(20, 10)).await;
    harness.ocr.push(Ok(OcrText {
        text: "识别文本".to_owned(),
        confidence: Some(0.9),
    }));
    let capabilities = harness.service.recognition_capabilities().await;
    assert!(capabilities.ocr_available);
    assert!(capabilities.vision_available);
    let triggered = harness
        .service
        .trigger_recognition(&answer_id, TriggerRecognitionRequest::default())
        .await
        .expect("trigger");
    assert_eq!(triggered.recognition_status, "pending");
    assert_eq!(triggered.attachment_ids, vec![attachment.id.clone()]);
    let pending: (String, String) = sqlx::query_as(
        "SELECT submission_status, recognition_status FROM practice_answers WHERE id = ?",
    )
    .bind(&answer_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("answer");
    assert_eq!(pending, ("draft".to_owned(), "pending".to_owned()));
    let job: (String, String) = sqlx::query_as("SELECT kind, status FROM jobs WHERE id = ?")
        .bind(&triggered.job_id)
        .fetch_one(harness.database.pool())
        .await
        .expect("job");
    assert_eq!(job, ("image_recognition".to_owned(), "pending".to_owned()));

    let duplicate = harness
        .service
        .trigger_recognition(&answer_id, TriggerRecognitionRequest::default())
        .await
        .expect_err("duplicate trigger");
    match duplicate {
        LearningError::Conflict {
            data: Some(data), ..
        } => {
            assert_eq!(data["job_id"], json!(triggered.job_id));
        }
        other => panic!("expected conflict data, got {other:?}"),
    }

    let ran = harness
        .worker
        .run_once()
        .await
        .expect("worker")
        .expect("job");
    assert_eq!(ran.status, JobStatus::Succeeded);
    let attachment_row: (String, Option<String>, Option<f64>, Option<String>) = sqlx::query_as(
        "SELECT recognition_status, ocr_text, ocr_confidence, recognition_source \
         FROM answer_attachments WHERE id = ?",
    )
    .bind(&attachment.id)
    .fetch_one(harness.database.pool())
    .await
    .expect("attachment");
    assert_eq!(attachment_row.0, "recognized");
    assert_eq!(attachment_row.1.as_deref(), Some("识别文本"));
    assert_eq!(attachment_row.2, Some(0.9));
    assert_eq!(attachment_row.3.as_deref(), Some("ocr"));
    let answer: (String, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT recognition_status, recognized_text, answer_text FROM practice_answers WHERE id = ?",
    )
    .bind(&answer_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("answer");
    assert_eq!(answer.0, "recognized");
    assert_eq!(answer.1.as_deref(), Some("识别文本"));
    assert_eq!(answer.2.as_deref(), Some("初始"));

    let confirmed = harness
        .service
        .confirm_recognition(
            &answer_id,
            ConfirmRecognitionRequest {
                text: "  确认文本  ".to_owned(),
            },
        )
        .await
        .expect("confirm");
    assert_eq!(confirmed.answer_text, "确认文本");
    assert_eq!(confirmed.recognition_status, "confirmed");
    let answer: (String, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT recognition_status, answer_text, answer_json FROM practice_answers WHERE id = ?",
    )
    .bind(&answer_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("answer after confirm");
    assert_eq!(answer.0, "confirmed");
    assert_eq!(answer.1.as_deref(), Some("确认文本"));
    assert!(answer.2.is_none());
}

#[tokio::test]
async fn recognition_auto_falls_back_to_vision_and_records_usage() {
    let harness = setup(Setup {
        ai: true,
        vision: true,
        ocr: true,
    })
    .await;
    let (_, answer_id) = create_draft(&harness, Some("初始")).await;
    let attachment = upload_one(&harness, &answer_id, "shot.png", png_bytes(20, 10)).await;
    harness.ocr.push(Ok(OcrText {
        text: "  ".to_owned(),
        confidence: Some(0.1),
    }));
    harness.client.push_success(r#"{"text":"视觉文本"}"#);
    let triggered = harness
        .service
        .trigger_recognition(&answer_id, TriggerRecognitionRequest::default())
        .await
        .expect("trigger");
    let ran = harness
        .worker
        .run_once()
        .await
        .expect("worker")
        .expect("job");
    assert_eq!(ran.status, JobStatus::Succeeded);
    assert_eq!(triggered.recognition_status, "pending");
    let row: (String, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT recognition_status, ocr_text, recognition_source FROM answer_attachments WHERE id = ?",
    )
    .bind(&attachment.id)
    .fetch_one(harness.database.pool())
    .await
    .expect("attachment");
    assert_eq!(row.0, "recognized");
    assert_eq!(row.1.as_deref(), Some("视觉文本"));
    assert_eq!(row.2.as_deref(), Some("vision_ai"));
    let usage: (i64, String) =
        sqlx::query_as("SELECT COUNT(*), MIN(request_type) FROM ai_usage_logs")
            .fetch_one(harness.database.pool())
            .await
            .expect("usage");
    assert_eq!(usage, (1, "image_recognition".to_owned()));
    assert_eq!(harness.ocr.calls.load(Ordering::SeqCst), 1);
    assert_eq!(harness.client.calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn vision_recognition_retry_exhaustion_marks_failed_once() {
    let harness = setup(Setup {
        ai: true,
        vision: true,
        ocr: true,
    })
    .await;
    let (_, answer_id) = create_draft(&harness, Some("初始")).await;
    let attachment = upload_one(&harness, &answer_id, "shot.png", png_bytes(20, 10)).await;
    harness.client.push_error("vision down");
    harness.client.push_error("vision down");
    harness.client.push_error("vision down");
    let triggered = harness
        .service
        .trigger_recognition(
            &answer_id,
            TriggerRecognitionRequest {
                attachment_ids: None,
                method: Some("vision".to_owned()),
            },
        )
        .await
        .expect("trigger");
    for attempt in 1..=2 {
        let ran = harness
            .worker
            .run_once()
            .await
            .expect("worker")
            .expect("job");
        assert_eq!(ran.status, JobStatus::Pending);
        assert_eq!(ran.attempt, attempt + 1);
    }
    let ran = harness
        .worker
        .run_once()
        .await
        .expect("worker")
        .expect("job");
    assert_eq!(ran.status, JobStatus::Failed);
    let attachment_status: String =
        sqlx::query_scalar("SELECT recognition_status FROM answer_attachments WHERE id = ?")
            .bind(&attachment.id)
            .fetch_one(harness.database.pool())
            .await
            .expect("attachment");
    assert_eq!(attachment_status, "failed");
    let answer_status: String =
        sqlx::query_scalar("SELECT recognition_status FROM practice_answers WHERE id = ?")
            .bind(&answer_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("answer");
    assert_eq!(answer_status, "failed");
    assert!(harness.worker.run_once().await.expect("worker").is_none());
    let _ = triggered;
}

#[tokio::test]
async fn submit_settles_pending_recognition_and_late_handler_cannot_write() {
    let harness = setup(Setup {
        ai: true,
        vision: true,
        ocr: true,
    })
    .await;
    let (session_id, answer_id) = create_draft(&harness, Some("初始")).await;
    let attachment = upload_one(&harness, &answer_id, "shot.png", png_bytes(20, 10)).await;
    harness.ocr.push(Ok(OcrText {
        text: "识别文本".to_owned(),
        confidence: Some(0.9),
    }));
    let triggered = harness
        .service
        .trigger_recognition(&answer_id, TriggerRecognitionRequest::default())
        .await
        .expect("trigger");
    let claimed = harness
        .jobs
        .claim_next("late-worker", 10_000_000, 2_000)
        .await
        .expect("claim")
        .expect("job");
    assert_eq!(claimed.id, triggered.job_id);
    harness
        .service
        .submit_practice(&session_id, SubmitPracticeRequest::default(), None)
        .await
        .expect("submit");
    let job_status: String = sqlx::query_scalar("SELECT status FROM jobs WHERE id = ?")
        .bind(&triggered.job_id)
        .fetch_one(harness.database.pool())
        .await
        .expect("job status");
    assert_eq!(job_status, "running");
    let cancel_requested: i64 =
        sqlx::query_scalar("SELECT cancel_requested FROM jobs WHERE id = ?")
            .bind(&triggered.job_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("cancel requested");
    assert_eq!(cancel_requested, 1);
    let answer: (String, String, String, Option<String>) = sqlx::query_as(
        "SELECT submission_status, recognition_status, grading_status, recognized_text \
         FROM practice_answers WHERE id = ?",
    )
    .bind(&answer_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("answer");
    assert_eq!(answer.0, "submitted");
    assert_eq!(answer.1, "failed");
    assert_eq!(answer.2, "queued");
    assert_eq!(answer.3, None);
    let attachment_status: String =
        sqlx::query_scalar("SELECT recognition_status FROM answer_attachments WHERE id = ?")
            .bind(&attachment.id)
            .fetch_one(harness.database.pool())
            .await
            .expect("attachment");
    assert_eq!(attachment_status, "failed");
    let proposal = aqb_application::learning::RecognitionProposal {
        fence: aqb_application::jobs::JobFence {
            job_id: triggered.job_id.clone(),
            worker_id: "late-worker".to_owned(),
            attempt: claimed.attempt,
        },
        answer_id: answer_id.clone(),
        results: vec![aqb_application::learning::AttachmentRecognitionOutcome {
            attachment_id: attachment.id.clone(),
            text: Some("晚到文本".to_owned()),
            confidence: Some(1.0),
            source: Some("ocr".to_owned()),
            status: "recognized".to_owned(),
        }],
    };
    let error = harness
        .repo
        .finalize_recognition(proposal)
        .await
        .expect_err("late write");
    assert!(matches!(error, RepositoryError::Conflict(_)));
    let recognized_text: Option<String> =
        sqlx::query_scalar("SELECT recognized_text FROM practice_answers WHERE id = ?")
            .bind(&answer_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("recognized text");
    assert_eq!(recognized_text, None);
    let upload = harness
        .service
        .upload_attachments(
            &answer_id,
            UploadAttachmentsRequest {
                attachments: vec![AttachmentUpload {
                    filename: "after.png".to_owned(),
                    content_base64: BASE64.encode(png_bytes(4, 4)),
                }],
            },
        )
        .await
        .expect_err("submitted upload");
    assert!(matches!(upload, LearningError::Conflict { .. }));
}

#[tokio::test]
async fn image_grading_routes_to_vision_and_falls_back_without_vision() {
    let harness = setup(Setup {
        ai: true,
        vision: true,
        ocr: true,
    })
    .await;
    let (session_id, answer_id) = create_draft(&harness, None).await;
    upload_one(&harness, &answer_id, "shot.png", png_bytes(20, 10)).await;
    harness.client.push_success(
        r#"{"score":4.5,"reason":"图片要点齐全","scoring_points":[],"confidence":0.8}"#,
    );
    let submitted = harness
        .service
        .submit_practice(&session_id, SubmitPracticeRequest::default(), None)
        .await
        .expect("submit");
    assert_eq!(submitted.submitted[0].grading_status, "queued");
    let job: (String, String) = sqlx::query_as("SELECT kind, status FROM jobs")
        .fetch_one(harness.database.pool())
        .await
        .expect("job");
    assert_eq!(job, ("image_grading".to_owned(), "pending".to_owned()));
    let ran = harness
        .worker
        .run_once()
        .await
        .expect("worker")
        .expect("job");
    assert_eq!(ran.status, JobStatus::Succeeded);
    let grading: (String, f64, Option<f64>, String) = sqlx::query_as(
        "SELECT status, raw_score, final_score, method FROM grading_records WHERE answer_id = ?",
    )
    .bind(&answer_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("grading");
    assert_eq!(
        grading,
        (
            "pending_confirmation".to_owned(),
            4.5,
            None,
            "ai".to_owned()
        )
    );

    let harness = setup(Setup {
        ai: true,
        vision: false,
        ocr: true,
    })
    .await;
    let (session_id, answer_id) = create_draft(&harness, Some("文字答案")).await;
    upload_one(&harness, &answer_id, "shot.png", png_bytes(20, 10)).await;
    harness.client.push_success(
        r#"{"score":4.0,"reason":"按文本评分","scoring_points":[],"confidence":0.9}"#,
    );
    let submitted = harness
        .service
        .submit_practice(&session_id, SubmitPracticeRequest::default(), None)
        .await
        .expect("submit text fallback");
    assert_eq!(submitted.submitted[0].grading_status, "queued");
    let job: (String, String) = sqlx::query_as("SELECT kind, status FROM jobs")
        .fetch_one(harness.database.pool())
        .await
        .expect("job");
    assert_eq!(job, ("text_grading".to_owned(), "pending".to_owned()));
    harness.worker.run_once().await.expect("worker");

    let harness = setup(Setup {
        ai: false,
        vision: false,
        ocr: true,
    })
    .await;
    let (session_id, answer_id) = create_draft(&harness, None).await;
    upload_one(&harness, &answer_id, "shot.png", png_bytes(20, 10)).await;
    let submitted = harness
        .service
        .submit_practice(&session_id, SubmitPracticeRequest::default(), None)
        .await
        .expect("submit no vision");
    assert_eq!(submitted.submitted[0].grading_status, "failed");
    assert_eq!(
        submitted.submitted[0].failure_code.as_deref(),
        Some("vision_unavailable")
    );
    let job_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs")
        .fetch_one(harness.database.pool())
        .await
        .expect("jobs");
    assert_eq!(job_count, 0);
    let record: (String, Option<String>) = sqlx::query_as(
        "SELECT status, failure_code FROM grading_records WHERE answer_id = ? AND is_current = 1",
    )
    .bind(&answer_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("record");
    assert_eq!(
        record,
        ("failed".to_owned(), Some("vision_unavailable".to_owned()))
    );
}

#[tokio::test]
async fn auto_recognition_uses_ocr_when_vision_binding_is_missing() {
    let harness = setup(Setup {
        ai: true,
        vision: false,
        ocr: true,
    })
    .await;
    let (_, answer_id) = create_draft(&harness, None).await;
    let attachment = upload_one(&harness, &answer_id, "shot.png", png_bytes(20, 10)).await;
    harness.ocr.push(Ok(OcrText {
        text: "42".to_owned(),
        confidence: Some(0.9),
    }));
    let triggered = harness
        .service
        .trigger_recognition(
            &answer_id,
            TriggerRecognitionRequest {
                attachment_ids: None,
                method: Some("auto".to_owned()),
            },
        )
        .await
        .expect("auto recognition should fall back to local OCR");
    assert_eq!(triggered.recognition_status, "pending");
    let ran = harness
        .worker
        .run_once()
        .await
        .expect("worker")
        .expect("job");
    assert_eq!(ran.status, JobStatus::Succeeded);
    let stored: (String, Option<String>) =
        sqlx::query_as("SELECT recognition_status, ocr_text FROM answer_attachments WHERE id = ?")
            .bind(&attachment.id)
            .fetch_one(harness.database.pool())
            .await
            .expect("attachment");
    assert_eq!(stored, ("recognized".to_owned(), Some("42".to_owned())));

    let vision_error = harness
        .service
        .trigger_recognition(
            &answer_id,
            TriggerRecognitionRequest {
                attachment_ids: None,
                method: Some("vision".to_owned()),
            },
        )
        .await
        .expect_err("vision-only recognition still requires a vision binding");
    assert!(matches!(vision_error, LearningError::Conflict { .. }));
}

#[tokio::test]
async fn regrade_keeps_image_grading_for_image_and_mixed_answers() {
    for answer_text in [None, Some("文字答案")] {
        let harness = setup(Setup {
            ai: true,
            vision: true,
            ocr: true,
        })
        .await;
        let (session_id, answer_id) = create_draft(&harness, answer_text).await;
        upload_one(&harness, &answer_id, "shot.png", png_bytes(20, 10)).await;
        harness.client.push_success(
            r#"{"score":4.0,"reason":"图片评分","scoring_points":[],"confidence":0.8}"#,
        );
        let submitted = harness
            .service
            .submit_practice(&session_id, SubmitPracticeRequest::default(), None)
            .await
            .expect("submit");
        assert_eq!(submitted.submitted[0].grading_status, "queued");
        harness
            .worker
            .run_once()
            .await
            .expect("worker")
            .expect("image grading job");
        let grading_id: String = sqlx::query_scalar(
            "SELECT id FROM grading_records WHERE answer_id = ? AND is_current = 1",
        )
        .bind(&answer_id)
        .fetch_one(harness.database.pool())
        .await
        .expect("grading");
        harness.client.push_success(
            r#"{"score":3.5,"reason":"图片重判","scoring_points":[],"confidence":0.8}"#,
        );
        let regraded = harness
            .service
            .regrade_grading(&grading_id, None)
            .await
            .expect("image regrade");
        assert_eq!(regraded.grading_status, "queued");
        let job_kind: String = sqlx::query_scalar("SELECT kind FROM jobs WHERE id = ?")
            .bind(&regraded.job_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("job kind");
        assert_eq!(job_kind, "image_grading");
    }
}

#[tokio::test]
async fn concurrent_recognition_triggers_conflict_instead_of_backend_error() {
    let harness = setup(Setup {
        ai: false,
        vision: false,
        ocr: true,
    })
    .await;
    let (_, answer_id) = create_draft(&harness, None).await;
    let _ = upload_one(&harness, &answer_id, "shot.png", png_bytes(20, 10)).await;
    let service = harness.service.clone();
    let first = service.trigger_recognition(&answer_id, TriggerRecognitionRequest::default());
    let second = service.trigger_recognition(&answer_id, TriggerRecognitionRequest::default());
    let (first, second) = tokio::join!(first, second);
    let mut ok = 0;
    let mut conflict = 0;
    for result in [first, second] {
        match result {
            Ok(_) => ok += 1,
            Err(LearningError::Conflict { .. }) => conflict += 1,
            Err(error) => panic!("concurrent recognition must not return backend error: {error:?}"),
        }
    }
    assert_eq!((ok, conflict), (1, 1));
}
