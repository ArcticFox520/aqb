//! Shared application assembly for the HTTP server and desktop adapters.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use aqb_ai::{DefaultPromptBuilder, OpenAiCompatibleClient};
use aqb_application::ai::{AiClient, AiPromptBuilder, AiService};
use aqb_application::content::ContentService;
use aqb_application::document::{
    DocumentLimits, DocumentOcrHandler, DocumentParseHandler, DocumentParser, DocumentService,
};
use aqb_application::generation::{
    GenerationConfig, GenerationService, KnowledgeExtractionHandler, QuestionGenerationHandler,
};
use aqb_application::jobs::JobService;
use aqb_application::learning::{
    ImageGradingHandler, ImageRecognitionHandler, LearningService, SystemClock, TextGradingHandler,
};
use aqb_application::ops::OperationGate;
use aqb_application::settings::SettingsService;
use aqb_application::Application;
use aqb_document::ExternalDocumentParser;
use aqb_domain::JobKind;
use aqb_jobs::{JobDispatcher, JobWorker, WorkerConfig};

use crate::ai::{SecretApiKeyStore, SqliteAiRepository};
use crate::backup::{BackupScheduler, BackupService};
use crate::content::{
    QuestionExportHandler, QuestionImportHandler, SpreadsheetQuestionCodec,
    SqliteContentRepository, TransferService,
};
use crate::document::{FileDocumentFileStore, SqliteDocumentRepository};
use crate::files::FileStorage;
use crate::generation::SqliteGenerationRepository;
use crate::learning::{
    DefaultAnswerImageProcessor, DocumentParserOcr, FileAnswerFileStore, SqliteLearningRepository,
};
use crate::paths::DataPaths;
use crate::repositories::{
    SqliteExportFileRepository, SqliteJobRepository, SqliteSettingsRepository,
};
use crate::runtime_lock::DataRootLock;
use crate::secrets::SecretStore;
use crate::{Database, StorageError};

#[derive(Clone)]
pub struct AppRuntime {
    pub application: Arc<Application>,
    pub worker: Arc<JobWorker>,
    pub sweeper: Arc<ExamExpirySweeper>,
    pub gate: OperationGate,
    pub data_root_lock: Arc<DataRootLock>,
    pub backups: Arc<BackupService>,
    pub backup_scheduler: Arc<BackupScheduler>,
    pub shutdown: tokio::sync::watch::Sender<bool>,
    pub maintenance: Arc<AtomicBool>,
    pub database: Database,
}

impl AppRuntime {
    pub fn shutdown_receiver(&self) -> tokio::sync::watch::Receiver<bool> {
        self.shutdown.subscribe()
    }

    pub fn shutdown_sender(&self) -> tokio::sync::watch::Sender<bool> {
        self.shutdown.clone()
    }

    pub fn signal_shutdown(&self) {
        let _ = self.shutdown.send(true);
    }

    pub fn maintenance_flag(&self) -> Arc<AtomicBool> {
        self.maintenance.clone()
    }

    pub fn is_maintenance(&self) -> bool {
        self.maintenance.load(Ordering::SeqCst)
    }
}

/// Periodic exam timeout sweeper; it never adds a job kind.
pub struct ExamExpirySweeper {
    application: Arc<Application>,
}

impl ExamExpirySweeper {
    pub fn new(application: Arc<Application>) -> Self {
        Self { application }
    }

    pub async fn sweep_once(
        &self,
    ) -> Result<aqb_application::learning::SweepExpiredExamsResult, aqb_common::AppError> {
        if self.application.is_maintenance() {
            return Ok(Default::default());
        }
        let _guard = match self.application.gate().try_shared() {
            Some(guard) => guard,
            None => return Ok(Default::default()),
        };
        if self.application.is_maintenance() {
            return Ok(Default::default());
        }
        let learning = self.application.learning()?;
        learning.sweep_expired_exams().await.map_err(Into::into)
    }

    pub async fn run(&self) {
        let (_shutdown_sender, shutdown_receiver) = tokio::sync::watch::channel(false);
        self.run_with_shutdown(shutdown_receiver).await;
    }

    pub async fn run_with_shutdown(&self, mut shutdown: tokio::sync::watch::Receiver<bool>) {
        if *shutdown.borrow() {
            return;
        }
        loop {
            if !self.application.is_maintenance() {
                if let Err(error) = self.sweep_once().await {
                    tracing::error!(%error, "exam sweeper iteration failed");
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(std::time::Duration::from_secs(30)) => {}
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        break;
                    }
                }
            }
        }
    }
}

/// Acquire the data-root lock, open/migrate the database and build all
/// services. Production entrypoints must use this instead of opening the
/// database themselves so the lock always precedes the SQLite connection.
pub async fn bootstrap_runtime(paths: DataPaths) -> Result<AppRuntime, StorageError> {
    bootstrap_runtime_with_runtime_info(paths, "application", "loopback").await
}

/// Bootstrap runtime with explicit read-only runtime context shown in settings.
pub async fn bootstrap_runtime_with_runtime_info(
    paths: DataPaths,
    entry_mode: &str,
    security_mode: &str,
) -> Result<AppRuntime, StorageError> {
    paths.ensure()?;
    // The instance lock must be held before any restore/reconciliation step so
    // a second process cannot replace the database while the first is running.
    let data_root_lock = Arc::new(DataRootLock::acquire(&paths)?);
    crate::restore::complete_pending_restore(&paths)
        .await
        .map_err(|error| StorageError::Restore(error.to_string()))?;
    let database = Database::connect(&paths.database_path()).await?;
    database.migrate().await?;
    crate::restore::reconcile_startup(&database, &paths)
        .await
        .map_err(|error| StorageError::Restore(error.to_string()))?;
    build_application_locked(paths, database, data_root_lock, entry_mode, security_mode).await
}

/// Build all Phase 4 services, job handlers and the worker from shared storage.
/// This test/embedding entrypoint acquires the data-root lock for the runtime.
pub async fn build_application(
    paths: DataPaths,
    database: Database,
) -> Result<AppRuntime, StorageError> {
    paths.ensure()?;
    let data_root_lock = Arc::new(DataRootLock::acquire(&paths)?);
    build_application_locked(paths, database, data_root_lock, "application", "loopback").await
}

async fn build_application_locked(
    paths: DataPaths,
    database: Database,
    data_root_lock: Arc<DataRootLock>,
    entry_mode: &str,
    security_mode: &str,
) -> Result<AppRuntime, StorageError> {
    let gate = OperationGate::new();
    let maintenance = Arc::new(AtomicBool::new(false));
    let (shutdown_sender, _) = tokio::sync::watch::channel(false);
    let chunk_max_chars = chunk_max_chars_from_env();
    let limits = DocumentLimits {
        chunk_max_chars,
        ..DocumentLimits::default()
    };
    let generation_config = GenerationConfig {
        chunk_max_chars,
        ..GenerationConfig::default()
    };

    let storage = FileStorage::new(paths.clone());
    let content_repository = Arc::new(SqliteContentRepository::new(database.clone()));
    let content = Arc::new(ContentService::new(
        content_repository.clone(),
        content_repository,
        Arc::new(SpreadsheetQuestionCodec),
    ));

    let settings_repository = Arc::new(SqliteSettingsRepository::new(database.clone()));
    let document_repository = Arc::new(SqliteDocumentRepository::new(database.clone()));
    let job_repository = Arc::new(SqliteJobRepository::new(database.clone()));
    let files = Arc::new(FileDocumentFileStore::new(storage.clone()));
    let engine_options = crate::engines::resolve_document_engine_options(
        |key| std::env::var(key).ok(),
        crate::portable::executable_dir().as_deref(),
    );
    let parser: Arc<dyn DocumentParser> =
        Arc::new(ExternalDocumentParser::new(engine_options, limits.clone()));
    let answer_files = Arc::new(FileAnswerFileStore::new(storage));
    let image_processor = Arc::new(DefaultAnswerImageProcessor::new());
    let image_ocr = Arc::new(DocumentParserOcr::new(parser.clone(), None));
    let document_service = Arc::new(
        DocumentService::new(
            document_repository.clone(),
            files,
            parser,
            job_repository.clone(),
            limits,
        )
        .with_settings(settings_repository.clone()),
    );

    let secret_store = Arc::new(SecretStore::open(&paths)?);
    let key_store = Arc::new(SecretApiKeyStore::new(secret_store));
    let ai_repository = Arc::new(SqliteAiRepository::new(database.clone()));
    let ai_client: Arc<dyn AiClient> = Arc::new(OpenAiCompatibleClient::new());
    let prompt_builder: Arc<dyn AiPromptBuilder> = Arc::new(DefaultPromptBuilder);
    let ai_service = Arc::new(AiService::new(
        ai_repository,
        settings_repository.clone(),
        key_store,
        ai_client.clone(),
    ));

    let generation_repository = Arc::new(SqliteGenerationRepository::new(database.clone()));
    let generation_service = Arc::new(
        GenerationService::new(
            generation_repository,
            content.clone(),
            document_repository,
            ai_service.clone(),
            prompt_builder.clone(),
            ai_client.clone(),
            generation_config,
        )
        .with_settings(settings_repository.clone()),
    );

    let learning_repository = Arc::new(SqliteLearningRepository::new(database.clone()));
    let settings_service = Arc::new(
        SettingsService::new(settings_repository.clone(), learning_repository.clone())
            .with_runtime_info(entry_mode, security_mode),
    );
    let learning_service = Arc::new(
        LearningService::with_ai(
            learning_repository,
            Arc::new(SystemClock),
            ai_service.clone(),
            ai_client.clone(),
            prompt_builder,
        )
        .with_media(answer_files, image_processor, image_ocr),
    );
    let job_service = Arc::new(JobService::new(job_repository.clone()));
    let export_files = SqliteExportFileRepository::new(database.clone());
    let transfer_service = Arc::new(TransferService::new(
        content.clone(),
        job_repository.clone(),
        database.clone(),
        paths.clone(),
    ));
    let mut dispatcher = JobDispatcher::new();
    dispatcher.register(
        JobKind::DocumentParse,
        Arc::new(DocumentParseHandler::new(document_service.clone())),
    );
    dispatcher.register(
        JobKind::Ocr,
        Arc::new(DocumentOcrHandler::new(document_service.clone())),
    );
    dispatcher.register(
        JobKind::KnowledgeExtraction,
        Arc::new(KnowledgeExtractionHandler::new(generation_service.clone())),
    );
    dispatcher.register(
        JobKind::QuestionGeneration,
        Arc::new(QuestionGenerationHandler::new(generation_service.clone())),
    );
    dispatcher.register(
        JobKind::QuestionImport,
        Arc::new(QuestionImportHandler::new(content.clone(), paths.clone())),
    );
    dispatcher.register(
        JobKind::QuestionExport,
        Arc::new(QuestionExportHandler::new(
            content.clone(),
            export_files,
            paths.clone(),
        )),
    );
    dispatcher.register(
        JobKind::TextGrading,
        Arc::new(TextGradingHandler::new(learning_service.clone())),
    );
    dispatcher.register(
        JobKind::ImageGrading,
        Arc::new(ImageGradingHandler::new(learning_service.clone())),
    );
    dispatcher.register(
        JobKind::ImageRecognition,
        Arc::new(ImageRecognitionHandler::new(learning_service.clone())),
    );
    let worker = Arc::new(
        JobWorker::new(
            job_repository,
            Arc::new(dispatcher),
            WorkerConfig::default(),
        )
        .with_gate(gate.clone())
        .with_maintenance(maintenance.clone()),
    );

    let backup_service = Arc::new(
        BackupService::new(database.clone(), paths.clone())
            .with_gate(gate.clone())
            .with_maintenance(maintenance.clone())
            .with_settings(settings_repository.clone()),
    );
    let backup_scheduler = Arc::new(BackupScheduler::new(
        (*backup_service).clone(),
        settings_repository.clone(),
    ));
    let runtime_database = database.clone();
    let application = Arc::new(
        Application::with_storage(Arc::new(database))
            .with_gate(gate.clone())
            .with_maintenance_flag(maintenance.clone())
            .with_content(content)
            .with_documents(document_service)
            .with_ai(ai_service)
            .with_generations(generation_service)
            .with_learning(learning_service)
            .with_jobs(job_service)
            .with_settings(settings_service)
            .with_backups(backup_service.clone())
            .with_transfers(transfer_service),
    );
    let sweeper = Arc::new(ExamExpirySweeper::new(application.clone()));
    Ok(AppRuntime {
        application,
        worker,
        sweeper,
        gate,
        data_root_lock,
        backups: backup_service,
        backup_scheduler,
        shutdown: shutdown_sender,
        maintenance,
        database: runtime_database,
    })
}

fn chunk_max_chars_from_env() -> usize {
    std::env::var("AQB_NEXT_CHUNK_MAX_CHARS")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(12_000)
}
