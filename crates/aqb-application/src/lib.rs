//! Application use-case layer. No HTTP, desktop or database framework lives here.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use aqb_common::{AppError, AppInfo, ErrorCode, HealthReport, HealthStatus};
use async_trait::async_trait;

pub mod ai;
pub mod backup;
pub mod content;
pub mod document;
pub mod generation;
pub mod jobs;
pub mod learning;
pub mod ops;
pub mod repositories;
pub mod settings;
pub mod transfers;

use ai::AiService;
use backup::BackupApplication;
use content::ContentService;
use document::DocumentService;
use generation::GenerationService;
use jobs::JobService;
use learning::LearningService;
use ops::OperationGate;
use settings::SettingsService;
use transfers::TransferApplication;

/// Port used to check whether the backing storage is reachable.
#[async_trait]
pub trait StorageHealth: Send + Sync {
    async fn check(&self) -> Result<(), String>;
}

/// Shared application context created by both the Axum server and Tauri desktop.
#[derive(Clone)]
pub struct Application {
    info: AppInfo,
    storage: Option<Arc<dyn StorageHealth>>,
    content: Option<Arc<ContentService>>,
    documents: Option<Arc<DocumentService>>,
    ai: Option<Arc<AiService>>,
    generations: Option<Arc<GenerationService>>,
    learning: Option<Arc<LearningService>>,
    jobs: Option<Arc<JobService>>,
    settings: Option<Arc<SettingsService>>,
    backups: Option<Arc<dyn BackupApplication>>,
    transfers: Option<Arc<dyn TransferApplication>>,
    gate: OperationGate,
    maintenance: Arc<AtomicBool>,
    shutdown_requested: Arc<AtomicBool>,
    shutdown_notify: Arc<tokio::sync::Notify>,
}

impl fmt::Debug for Application {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Application")
            .field("info", &self.info)
            .field("has_storage", &self.storage.is_some())
            .field("has_content", &self.content.is_some())
            .field("has_documents", &self.documents.is_some())
            .field("has_ai", &self.ai.is_some())
            .field("has_generations", &self.generations.is_some())
            .field("has_learning", &self.learning.is_some())
            .field("has_jobs", &self.jobs.is_some())
            .field("has_settings", &self.settings.is_some())
            .field("has_backups", &self.backups.is_some())
            .field("has_transfers", &self.transfers.is_some())
            .field("has_gate", &true)
            .finish()
    }
}

impl Application {
    pub fn new() -> Self {
        Self {
            info: AppInfo::current(),
            storage: None,
            content: None,
            documents: None,
            ai: None,
            generations: None,
            learning: None,
            jobs: None,
            settings: None,
            backups: None,
            transfers: None,
            gate: OperationGate::new(),
            maintenance: Arc::new(AtomicBool::new(false)),
            shutdown_requested: Arc::new(AtomicBool::new(false)),
            shutdown_notify: Arc::new(tokio::sync::Notify::new()),
        }
    }

    pub fn with_storage(storage: Arc<dyn StorageHealth>) -> Self {
        let mut application = Self::new();
        application.storage = Some(storage);
        application
    }

    pub fn with_content(mut self, content: Arc<ContentService>) -> Self {
        self.content = Some(content);
        self
    }

    pub fn with_documents(mut self, documents: Arc<DocumentService>) -> Self {
        self.documents = Some(documents);
        self
    }

    pub fn with_ai(mut self, ai: Arc<AiService>) -> Self {
        self.ai = Some(ai);
        self
    }

    pub fn with_generations(mut self, generations: Arc<GenerationService>) -> Self {
        self.generations = Some(generations);
        self
    }

    pub fn with_learning(mut self, learning: Arc<LearningService>) -> Self {
        self.learning = Some(learning);
        self
    }

    pub fn with_jobs(mut self, jobs: Arc<JobService>) -> Self {
        self.jobs = Some(jobs);
        self
    }

    pub fn with_settings(mut self, settings: Arc<SettingsService>) -> Self {
        self.settings = Some(settings);
        self
    }

    pub fn with_backups(mut self, backups: Arc<dyn BackupApplication>) -> Self {
        self.backups = Some(backups);
        self
    }

    pub fn with_transfers(mut self, transfers: Arc<dyn TransferApplication>) -> Self {
        self.transfers = Some(transfers);
        self
    }

    pub fn with_gate(mut self, gate: OperationGate) -> Self {
        self.gate = gate;
        self
    }

    pub fn with_maintenance_flag(mut self, maintenance: Arc<AtomicBool>) -> Self {
        self.maintenance = maintenance;
        self
    }

    pub fn is_maintenance(&self) -> bool {
        self.maintenance.load(Ordering::SeqCst)
    }

    pub fn maintenance_flag(&self) -> Arc<AtomicBool> {
        self.maintenance.clone()
    }

    /// Request a coordinated server shutdown after the current response (used
    /// after a restore has been prepared and the process must restart).
    pub fn request_shutdown(&self) {
        self.shutdown_requested.store(true, Ordering::SeqCst);
        self.shutdown_notify.notify_waiters();
    }

    pub fn shutdown_requested(&self) -> bool {
        self.shutdown_requested.load(Ordering::SeqCst)
    }

    pub async fn wait_for_shutdown(&self) {
        loop {
            if self.shutdown_requested.load(Ordering::SeqCst) {
                return;
            }
            let notified = self.shutdown_notify.notified();
            if self.shutdown_requested.load(Ordering::SeqCst) {
                return;
            }
            notified.await;
        }
    }

    pub fn gate(&self) -> &OperationGate {
        &self.gate
    }

    pub fn info(&self) -> AppInfo {
        self.info.clone()
    }

    pub fn content(&self) -> Result<&ContentService, AppError> {
        self.content
            .as_deref()
            .ok_or_else(|| AppError::new(ErrorCode::Unavailable, "内容服务不可用"))
    }

    pub fn documents(&self) -> Result<&DocumentService, AppError> {
        self.documents
            .as_deref()
            .ok_or_else(|| AppError::new(ErrorCode::Unavailable, "文档服务不可用"))
    }

    pub fn ai(&self) -> Result<&AiService, AppError> {
        self.ai
            .as_deref()
            .ok_or_else(|| AppError::new(ErrorCode::Unavailable, "AI 服务不可用"))
    }

    pub fn generations(&self) -> Result<&GenerationService, AppError> {
        self.generations
            .as_deref()
            .ok_or_else(|| AppError::new(ErrorCode::Unavailable, "生成服务不可用"))
    }

    pub fn learning(&self) -> Result<&LearningService, AppError> {
        self.learning
            .as_deref()
            .ok_or_else(|| AppError::new(ErrorCode::Unavailable, "学习服务不可用"))
    }

    pub fn settings(&self) -> Result<&SettingsService, AppError> {
        self.settings
            .as_deref()
            .ok_or_else(|| AppError::new(ErrorCode::Unavailable, "设置服务不可用"))
    }

    pub fn backups(&self) -> Result<&dyn BackupApplication, AppError> {
        self.backups
            .as_deref()
            .ok_or_else(|| AppError::new(ErrorCode::Unavailable, "备份服务不可用"))
    }

    pub fn transfers(&self) -> Result<&dyn TransferApplication, AppError> {
        self.transfers
            .as_deref()
            .ok_or_else(|| AppError::new(ErrorCode::Unavailable, "传输服务不可用"))
    }

    pub fn jobs(&self) -> Result<&JobService, AppError> {
        self.jobs
            .as_deref()
            .ok_or_else(|| AppError::new(ErrorCode::Unavailable, "任务服务不可用"))
    }

    pub async fn health(&self) -> HealthReport {
        let status = match &self.storage {
            Some(storage) if storage.check().await.is_err() => HealthStatus::Degraded,
            _ => HealthStatus::Ok,
        };
        HealthReport {
            status,
            version: self.info.version.clone(),
        }
    }
}

impl Default for Application {
    fn default() -> Self {
        Self::new()
    }
}
