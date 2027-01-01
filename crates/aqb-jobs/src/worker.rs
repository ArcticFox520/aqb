use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use aqb_application::jobs::{JobContext, JobFence, JobOutcomeStatus};
use aqb_application::repositories::{JobRepository, RepositoryError};
use aqb_common::now_ms;
use aqb_domain::{Job, JobLogLevel, JobStatus};
use serde_json::json;
use thiserror::Error;
use tokio::sync::Notify;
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
        }
    }

    pub async fn reclaim_expired(&self) -> Result<Vec<Job>, WorkerError> {
        Ok(self.repository.reclaim_expired(now_ms()).await?)
    }

    pub async fn run_once(&self) -> Result<Option<Job>, WorkerError> {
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
        let mut next_reclaim = tokio::time::Instant::now();
        loop {
            let now = tokio::time::Instant::now();
            if now >= next_reclaim {
                if let Err(error) = self.reclaim_expired().await {
                    tracing::error!(%error, "reclaim expired jobs failed");
                }
                next_reclaim = now + self.config.reclaim_interval;
            }
            match self.run_once().await {
                Ok(Some(_)) => {}
                Ok(None) => tokio::time::sleep(self.config.poll_interval).await,
                Err(error) => {
                    tracing::error!(%error, "job worker iteration failed");
                    tokio::time::sleep(self.config.poll_interval).await;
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
