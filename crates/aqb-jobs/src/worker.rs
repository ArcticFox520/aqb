use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use aqb_application::jobs::{JobContext, JobFence, JobOutcomeStatus};
use aqb_application::ops::OperationGate;
use aqb_application::repositories::{JobRepository, RepositoryError};
use aqb_common::now_ms;
use aqb_domain::{Job, JobLogLevel, JobStatus};
use serde_json::json;
use thiserror::Error;
use tokio::sync::{watch, Notify};
use uuid::Uuid;

use crate::dispatcher::JobDispatcher;

#[derive(Debug, Clone)]
pub struct WorkerConfig {
    pub worker_id: String,
    pub lease_duration_ms: i64,
    pub heartbeat_interval: Duration,
    pub cancel_poll_interval: Duration,
    pub poll_interval: Duration,
    pub reclaim_interval: Duration,
}

impl Default for WorkerConfig {
    fn default() -> Self {
        Self {
            worker_id: format!("worker-{}", Uuid::new_v4()),
            lease_duration_ms: 30_000,
            heartbeat_interval: Duration::from_secs(10),
            cancel_poll_interval: Duration::from_millis(500),
            poll_interval: Duration::from_millis(500),
            reclaim_interval: Duration::from_secs(30),
        }
    }
}

#[derive(Debug, Error)]
pub enum WorkerError {
    #[error(transparent)]
    Repository(#[from] RepositoryError),
}

pub struct JobWorker {
    repository: Arc<dyn JobRepository>,
    dispatcher: Arc<JobDispatcher>,
    config: WorkerConfig,
    gate: Option<OperationGate>,
    maintenance: Option<Arc<AtomicBool>>,
}

impl JobWorker {
    pub fn new(
        repository: Arc<dyn JobRepository>,
        dispatcher: Arc<JobDispatcher>,
        config: WorkerConfig,
    ) -> Self {
        Self {
            repository,
            dispatcher,
            config,
            gate: None,
            maintenance: None,
        }
    }

    pub fn with_gate(mut self, gate: OperationGate) -> Self {
        self.gate = Some(gate);
        self
    }

    pub fn with_maintenance(mut self, maintenance: Arc<AtomicBool>) -> Self {
        self.maintenance = Some(maintenance);
        self
    }

    fn is_maintenance(&self) -> bool {
        self.maintenance
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst))
    }

    pub async fn reclaim_expired(&self) -> Result<Vec<Job>, WorkerError> {
        Ok(self.repository.reclaim_expired(now_ms()).await?)
    }

    pub async fn run_once(&self) -> Result<Option<Job>, WorkerError> {
        if self.is_maintenance() {
            return Ok(None);
        }
        let _gate_guard = match &self.gate {
            Some(gate) => match gate.try_shared() {
                Some(guard) => Some(guard),
                None => return Ok(None),
            },
            None => None,
        };
        if self.is_maintenance() {
            return Ok(None);
        }
        let now = now_ms();
        let Some(job) = self
            .repository
            .claim_next(
                &self.config.worker_id,
                now + self.config.lease_duration_ms,
                now,
            )
            .await?
        else {
            return Ok(None);
        };
        self.process_job(job.clone()).await?;
        let updated = self.repository.get(&job.id).await?.unwrap_or(job);
        Ok(Some(updated))
    }

    pub async fn run(&self) {
        let (_shutdown_sender, shutdown_receiver) = watch::channel(false);
        self.run_with_shutdown(shutdown_receiver).await;
    }

    pub async fn run_with_shutdown(&self, mut shutdown: watch::Receiver<bool>) {
        let mut next_reclaim = tokio::time::Instant::now();
        loop {
            if *shutdown.borrow() {
                break;
            }
            if self.is_maintenance() {
                if wait_for_shutdown(&mut shutdown, self.config.poll_interval).await {
                    break;
                }
                continue;
            }
            let now = tokio::time::Instant::now();
            if now >= next_reclaim {
                let reclaim_guard = match &self.gate {
                    Some(gate) => gate.try_shared(),
                    None => None,
                };
                let gate_available = self.gate.is_none() || reclaim_guard.is_some();
                if gate_available && !self.is_maintenance() {
                    if let Err(error) = self.reclaim_expired().await {
                        tracing::error!(%error, "reclaim expired jobs failed");
                    }
                }
                next_reclaim = now + self.config.reclaim_interval;
            }
            match self.run_once().await {
                Ok(Some(_)) => {}
                Ok(None) => {
                    if wait_for_shutdown(&mut shutdown, self.config.poll_interval).await {
                        break;
                    }
                }
                Err(error) => {
                    tracing::error!(%error, "job worker iteration failed");
                    if wait_for_shutdown(&mut shutdown, self.config.poll_interval).await {
                        break;
                    }
                }
            }
        }
    }

    async fn process_job(&self, job: Job) -> Result<(), WorkerError> {
        let Some(handler) = self.dispatcher.handler(job.kind) else {
            let now = now_ms();
            let _ = self
                .repository
                .append_log(
                    &job.id,
                    JobLogLevel::Error,
                    "handler_missing",
                    Some(&json!({"kind": job.kind.as_str()})),
                    now,
                )
                .await;
            self.repository
                .retry_or_fail(
                    &job.id,
                    &self.config.worker_id,
                    job.attempt,
                    false,
                    "handler_missing",
                    "未注册任务处理器",
                    now,
                )
                .await?;
            return Ok(());
        };

        let cancel = Arc::new(AtomicBool::new(false));
        let fence = JobFence {
            job_id: job.id.clone(),
            worker_id: self.config.worker_id.clone(),
            attempt: job.attempt,
        };
        let context = JobContext::new(fence, self.repository.clone(), cancel.clone());
        let stop = Arc::new(Notify::new());
        let watcher = self.spawn_watcher(&job, cancel.clone(), stop.clone());

        let result = handler.handle(&job, &context).await;
        stop.notify_one();
        let _ = watcher.await;
        let now = now_ms();

        match result {
            Ok(outcome) => match outcome.status {
                JobOutcomeStatus::Succeeded => {
                    self.repository
                        .complete(
                            &job.id,
                            &self.config.worker_id,
                            job.attempt,
                            JobStatus::Succeeded,
                            outcome.result.as_ref(),
                            now,
                        )
                        .await?;
                }
                JobOutcomeStatus::Partial => {
                    self.repository
                        .complete(
                            &job.id,
                            &self.config.worker_id,
                            job.attempt,
                            JobStatus::Partial,
                            outcome.result.as_ref(),
                            now,
                        )
                        .await?;
                }
                JobOutcomeStatus::Cancelled => {
                    self.repository
                        .finish_cancelled(&job.id, &self.config.worker_id, job.attempt, now)
                        .await?;
                }
            },
            Err(failure) => {
                if context.is_cancelled() {
                    self.repository
                        .finish_cancelled(&job.id, &self.config.worker_id, job.attempt, now)
                        .await?;
                } else {
                    let _ = self
                        .repository
                        .append_log(
                            &job.id,
                            JobLogLevel::Error,
                            &format!("任务失败: {}", failure.message),
                            Some(&json!({
                                "code": failure.code,
                                "retryable": failure.retryable,
                            })),
                            now,
                        )
                        .await;
                    self.repository
                        .retry_or_fail(
                            &job.id,
                            &self.config.worker_id,
                            job.attempt,
                            failure.retryable,
                            &failure.code,
                            &failure.message,
                            now,
                        )
                        .await?;
                }
            }
        }
        Ok(())
    }

    fn spawn_watcher(
        &self,
        job: &Job,
        cancel: Arc<AtomicBool>,
        stop: Arc<Notify>,
    ) -> tokio::task::JoinHandle<()> {
        let repository = self.repository.clone();
        let worker_id = self.config.worker_id.clone();
        let lease_duration_ms = self.config.lease_duration_ms;
        let heartbeat_period = non_zero(self.config.heartbeat_interval);
        let cancel_period = non_zero(self.config.cancel_poll_interval);
        let job_id = job.id.clone();
        let attempt = job.attempt;
        tokio::spawn(async move {
            let mut heartbeat = tokio::time::interval(heartbeat_period);
            let mut cancel_poll = tokio::time::interval(cancel_period);
            heartbeat.tick().await;
            cancel_poll.tick().await;
            loop {
                tokio::select! {
                    _ = stop.notified() => break,
                    _ = heartbeat.tick() => {
                        let now = now_ms();
                        match repository
                            .heartbeat(
                                &job_id,
                                &worker_id,
                                attempt,
                                now + lease_duration_ms,
                                now,
                            )
                            .await
                        {
                            Ok(true) => {}
                            _ => {
                                cancel.store(true, Ordering::SeqCst);
                                break;
                            }
                        }
                    }
                    _ = cancel_poll.tick() => {
                        match repository.get(&job_id).await {
                            Ok(Some(current))
                                if current.status == JobStatus::Running
                                    && !current.cancel_requested => {}
                            _ => {
                                cancel.store(true, Ordering::SeqCst);
                                break;
                            }
                        }
                    }
                }
            }
        })
    }
}

fn non_zero(duration: Duration) -> Duration {
    if duration.is_zero() {
        Duration::from_millis(1)
    } else {
        duration
    }
}

async fn wait_for_shutdown(shutdown: &mut watch::Receiver<bool>, duration: Duration) -> bool {
    if *shutdown.borrow() {
        return true;
    }
    tokio::select! {
        _ = tokio::time::sleep(duration) => false,
        changed = shutdown.changed() => changed.is_err() || *shutdown.borrow(),
    }
}
