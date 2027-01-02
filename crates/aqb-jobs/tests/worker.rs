use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aqb_application::jobs::{JobContext, JobFailure, JobFilter, JobHandler, JobOutcome};
use aqb_application::ops::OperationGate;
use aqb_application::repositories::{JobRepository, RepositoryError};
use aqb_domain::{Job, JobEvent, JobKind, JobLog, JobLogLevel, JobStatus, NewJob};
use aqb_jobs::{JobDispatcher, JobWorker, WorkerConfig};
use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::sync::{watch, Notify};

#[derive(Default)]
struct State {
    jobs: HashMap<String, Job>,
    logs: Vec<JobLog>,
    next_id: u64,
}

#[derive(Clone, Default)]
struct TestJobRepository {
    state: Arc<Mutex<State>>,
    heartbeats: Arc<AtomicUsize>,
    reclaims: Arc<AtomicUsize>,
}

impl TestJobRepository {
    fn job(&self, id: &str) -> Job {
        self.state.lock().unwrap().jobs.get(id).cloned().unwrap()
    }

    fn logs_for(&self, id: &str) -> Vec<JobLog> {
        self.state
            .lock()
            .unwrap()
            .logs
            .iter()
            .filter(|log| log.job_id == id)
            .cloned()
            .collect()
    }

    fn heartbeat_count(&self) -> usize {
        self.heartbeats.load(Ordering::SeqCst)
    }

    fn reclaim_count(&self) -> usize {
        self.reclaims.load(Ordering::SeqCst)
    }

    fn steal_job(&self, id: &str) {
        let mut state = self.state.lock().unwrap();
        let job = state.jobs.get_mut(id).expect("job");
        job.attempt += 1;
        job.worker_id = Some("other-worker".to_owned());
        job.status = JobStatus::Running;
    }
}

#[async_trait]
impl JobRepository for TestJobRepository {
    async fn enqueue(&self, job: &NewJob) -> Result<Job, RepositoryError> {
        let mut state = self.state.lock().unwrap();
        state.next_id += 1;
        let id = format!("job-{}", state.next_id);
        let now = 100;
        let stored = Job {
            id: id.clone(),
            kind: job.kind,
            status: JobStatus::Pending,
            priority: job.priority,
            payload: job.payload.clone(),
            result: None,
            progress: 0,
            attempt: 1,
            max_attempts: job.max_attempts,
            retry_of_job_id: None,
            cancel_requested: false,
            timeout_seconds: job.timeout_seconds,
            related_entity_type: job.related_entity_type.clone(),
            related_entity_id: job.related_entity_id.clone(),
            worker_id: None,
            lease_expires_at: None,
            heartbeat_at: None,
            error_code: None,
            error_message: None,
            created_at: now,
            updated_at: now,
            started_at: None,
            finished_at: None,
        };
        state.jobs.insert(id, stored.clone());
        Ok(stored)
    }

    async fn get(&self, id: &str) -> Result<Option<Job>, RepositoryError> {
        Ok(self.state.lock().unwrap().jobs.get(id).cloned())
    }

    async fn list_recent(&self, _limit: i64) -> Result<Vec<Job>, RepositoryError> {
        unimplemented!("not used by worker tests")
    }

    async fn list(
        &self,
        _filter: &JobFilter,
    ) -> Result<aqb_application::content::Page<Job>, RepositoryError> {
        unimplemented!("not used by worker tests")
    }

    async fn list_logs(
        &self,
        _job_id: &str,
        _page: i64,
        _page_size: i64,
    ) -> Result<aqb_application::content::Page<JobLog>, RepositoryError> {
        unimplemented!("not used by worker tests")
    }

    async fn list_job_events(
        &self,
        _job_id: &str,
        _after_id: i64,
        _limit: i64,
    ) -> Result<Vec<JobEvent>, RepositoryError> {
        unimplemented!("not used by worker tests")
    }

    async fn latest_job_event_id(&self, _job_id: &str) -> Result<Option<i64>, RepositoryError> {
        unimplemented!("not used by worker tests")
    }

    async fn append_log(
        &self,
        job_id: &str,
        level: JobLogLevel,
        message: &str,
        details: Option<&Value>,
        now: i64,
    ) -> Result<JobLog, RepositoryError> {
        let mut state = self.state.lock().unwrap();
        let log = JobLog {
            id: format!("log-{}", state.logs.len()),
            job_id: job_id.to_owned(),
            level,
            message: message.to_owned(),
            details: details.cloned(),
            created_at: now,
        };
        state.logs.push(log.clone());
        Ok(log)
    }

    async fn update_progress(
        &self,
        id: &str,
        worker_id: &str,
        attempt: i32,
        progress: i32,
        now: i64,
    ) -> Result<bool, RepositoryError> {
        let mut state = self.state.lock().unwrap();
        let Some(job) = state.jobs.get_mut(id) else {
            return Ok(false);
        };
        if job.status != JobStatus::Running
            || job.worker_id.as_deref() != Some(worker_id)
            || job.attempt != attempt
        {
            return Ok(false);
        }
        job.progress = progress.clamp(0, 100);
        job.updated_at = now;
        Ok(true)
    }

    async fn retry_or_fail(
        &self,
        id: &str,
        worker_id: &str,
        attempt: i32,
        retryable: bool,
        error_code: &str,
        error_message: &str,
        now: i64,
    ) -> Result<Option<aqb_application::jobs::JobFailureOutcome>, RepositoryError> {
        let mut state = self.state.lock().unwrap();
        let Some(job) = state.jobs.get_mut(id) else {
            return Ok(None);
        };
        if job.status != JobStatus::Running
            || job.worker_id.as_deref() != Some(worker_id)
            || job.attempt != attempt
            || job.cancel_requested
        {
            return Ok(None);
        }
        if retryable && job.attempt < job.max_attempts {
            job.status = JobStatus::Pending;
            job.attempt += 1;
            job.worker_id = None;
            job.lease_expires_at = None;
            job.heartbeat_at = None;
            job.progress = 0;
            job.result = None;
            job.error_code = None;
            job.error_message = None;
            job.finished_at = None;
            job.updated_at = now;
            return Ok(Some(aqb_application::jobs::JobFailureOutcome::Retried));
        }
        job.status = JobStatus::Failed;
        job.error_code = Some(error_code.to_owned());
        job.error_message = Some(error_message.to_owned());
        job.finished_at = Some(now);
        job.updated_at = now;
        job.worker_id = None;
        job.lease_expires_at = None;
        job.heartbeat_at = None;
        Ok(Some(aqb_application::jobs::JobFailureOutcome::Failed))
    }

    async fn finish_cancelled(
        &self,
        id: &str,
        worker_id: &str,
        attempt: i32,
        now: i64,
    ) -> Result<bool, RepositoryError> {
        let mut state = self.state.lock().unwrap();
        let Some(job) = state.jobs.get_mut(id) else {
            return Ok(false);
        };
        if job.status != JobStatus::Running
            || job.worker_id.as_deref() != Some(worker_id)
            || job.attempt != attempt
            || !job.cancel_requested
        {
            return Ok(false);
        }
        job.status = JobStatus::Cancelled;
        job.finished_at = Some(now);
        job.error_code = Some("cancelled".to_owned());
        job.error_message = Some("job cancelled".to_owned());
        job.updated_at = now;
        job.lease_expires_at = None;
        job.heartbeat_at = None;
        Ok(true)
    }

    async fn claim_next(
        &self,
        worker_id: &str,
        lease_expires_at: i64,
        now: i64,
    ) -> Result<Option<Job>, RepositoryError> {
        let mut state = self.state.lock().unwrap();
        let mut candidates: Vec<String> = state
            .jobs
            .values()
            .filter(|job| job.status == JobStatus::Pending)
            .map(|job| job.id.clone())
            .collect();
        candidates.sort_by(|left, right| {
            let left = &state.jobs[left];
            let right = &state.jobs[right];
            right
                .priority
                .cmp(&left.priority)
                .then(left.created_at.cmp(&right.created_at))
                .then(left.id.cmp(&right.id))
        });
        let Some(id) = candidates.first().cloned() else {
            return Ok(None);
        };
        let job = state.jobs.get_mut(&id).unwrap();
        job.status = JobStatus::Running;
        job.worker_id = Some(worker_id.to_owned());
        job.lease_expires_at = Some(lease_expires_at);
        job.heartbeat_at = Some(now);
        job.updated_at = now;
        if job.started_at.is_none() {
            job.started_at = Some(now);
        }
        Ok(Some(job.clone()))
    }

    async fn complete(
        &self,
        id: &str,
        worker_id: &str,
        attempt: i32,
        status: JobStatus,
        result: Option<&Value>,
        now: i64,
    ) -> Result<bool, RepositoryError> {
        let mut state = self.state.lock().unwrap();
        let Some(job) = state.jobs.get_mut(id) else {
            return Ok(false);
        };
        if job.status != JobStatus::Running
            || job.worker_id.as_deref() != Some(worker_id)
            || job.attempt != attempt
        {
            return Ok(false);
        }
        job.status = status;
        job.result = result.cloned();
        job.progress = 100;
        job.error_code = None;
        job.error_message = None;
        job.finished_at = Some(now);
        job.updated_at = now;
        job.lease_expires_at = None;
        job.heartbeat_at = None;
        Ok(true)
    }

    async fn fail(
        &self,
        _id: &str,
        _worker_id: &str,
        _attempt: i32,
        _error_code: &str,
        _error_message: &str,
        _now: i64,
    ) -> Result<bool, RepositoryError> {
        unimplemented!("not used by worker tests")
    }

    async fn heartbeat(
        &self,
        id: &str,
        worker_id: &str,
        attempt: i32,
        lease_expires_at: i64,
        now: i64,
    ) -> Result<bool, RepositoryError> {
        let mut state = self.state.lock().unwrap();
        let Some(job) = state.jobs.get_mut(id) else {
            return Ok(false);
        };
        if job.status != JobStatus::Running
            || job.worker_id.as_deref() != Some(worker_id)
            || job.attempt != attempt
            || job.cancel_requested
        {
            return Ok(false);
        }
        job.lease_expires_at = Some(lease_expires_at);
        job.heartbeat_at = Some(now);
        job.updated_at = now;
        self.heartbeats.fetch_add(1, Ordering::SeqCst);
        Ok(true)
    }

    async fn reclaim_expired(&self, _now: i64) -> Result<Vec<Job>, RepositoryError> {
        self.reclaims.fetch_add(1, Ordering::SeqCst);
        Ok(Vec::new())
    }

    async fn cancel(&self, id: &str, now: i64) -> Result<Option<Job>, RepositoryError> {
        let mut state = self.state.lock().unwrap();
        let Some(job) = state.jobs.get_mut(id) else {
            return Ok(None);
        };
        match job.status {
            JobStatus::Pending => {
                job.status = JobStatus::Cancelled;
                job.cancel_requested = true;
                job.finished_at = Some(now);
                job.error_code = Some("cancelled".to_owned());
                job.error_message = Some("job cancelled".to_owned());
                job.updated_at = now;
            }
            JobStatus::Running => {
                job.cancel_requested = true;
                job.updated_at = now;
            }
            _ => {}
        }
        Ok(Some(job.clone()))
    }
}

fn config() -> WorkerConfig {
    WorkerConfig {
        worker_id: "test-worker".to_owned(),
        lease_duration_ms: 1_000,
        heartbeat_interval: Duration::from_millis(5),
        cancel_poll_interval: Duration::from_millis(5),
        poll_interval: Duration::from_millis(5),
        reclaim_interval: Duration::from_secs(1),
    }
}

struct SuccessHandler;

#[async_trait]
impl JobHandler for SuccessHandler {
    async fn handle(&self, _job: &Job, ctx: &JobContext) -> Result<JobOutcome, JobFailure> {
        ctx.progress(50).await.expect("progress");
        ctx.log(JobLogLevel::Info, "working", Some(json!({"step": 1})))
            .await
            .expect("log");
        Ok(JobOutcome::succeeded(Some(json!({"ok": true}))))
    }
}

struct FlakyHandler {
    calls: AtomicUsize,
}

#[async_trait]
impl JobHandler for FlakyHandler {
    async fn handle(&self, _job: &Job, _ctx: &JobContext) -> Result<JobOutcome, JobFailure> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        if call == 0 {
            Err(JobFailure::retryable("transient", "try again"))
        } else {
            Ok(JobOutcome::succeeded(Some(json!({"ok": true}))))
        }
    }
}

struct PermanentHandler;

#[async_trait]
impl JobHandler for PermanentHandler {
    async fn handle(&self, _job: &Job, _ctx: &JobContext) -> Result<JobOutcome, JobFailure> {
        Err(JobFailure::permanent("bad", "broken"))
    }
}

struct CancelHandler {
    started: Arc<Notify>,
}

#[async_trait]
impl JobHandler for CancelHandler {
    async fn handle(&self, _job: &Job, ctx: &JobContext) -> Result<JobOutcome, JobFailure> {
        self.started.notify_one();
        for _ in 0..200 {
            if ctx.is_cancelled() {
                return Ok(JobOutcome::cancelled());
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        Err(JobFailure::permanent(
            "cancel_not_observed",
            "cancel was not observed",
        ))
    }
}

struct SleepHandler {
    delay: Duration,
}

#[async_trait]
impl JobHandler for SleepHandler {
    async fn handle(&self, _job: &Job, _ctx: &JobContext) -> Result<JobOutcome, JobFailure> {
        tokio::time::sleep(self.delay).await;
        Ok(JobOutcome::succeeded(None))
    }
}

struct StealHandler {
    repo: Arc<TestJobRepository>,
}

#[async_trait]
impl JobHandler for StealHandler {
    async fn handle(&self, job: &Job, _ctx: &JobContext) -> Result<JobOutcome, JobFailure> {
        self.repo.steal_job(&job.id);
        Ok(JobOutcome::succeeded(Some(json!({"stale": true}))))
    }
}

#[tokio::test]
async fn worker_runs_success_handler_and_completes() {
    let repo = Arc::new(TestJobRepository::default());
    let job = repo
        .enqueue(&NewJob::new(JobKind::Backup, json!({})))
        .await
        .unwrap();
    let mut dispatcher = JobDispatcher::new();
    dispatcher.register(JobKind::Backup, Arc::new(SuccessHandler));
    let worker = JobWorker::new(repo.clone(), Arc::new(dispatcher), config());
    let processed = worker.run_once().await.unwrap().expect("processed job");
    assert_eq!(processed.id, job.id);
    assert_eq!(processed.status, JobStatus::Succeeded);
    assert_eq!(processed.result, Some(json!({"ok": true})));
    assert_eq!(processed.progress, 100);
    let logs = repo.logs_for(&job.id);
    assert!(logs
        .iter()
        .any(|log| log.level == JobLogLevel::Info && log.message == "working"));
}

#[tokio::test]
async fn worker_retries_retryable_failure_then_succeeds() {
    let repo = Arc::new(TestJobRepository::default());
    let _ = repo
        .enqueue(&NewJob::new(JobKind::Backup, json!({})))
        .await
        .unwrap();
    let handler = Arc::new(FlakyHandler {
        calls: AtomicUsize::new(0),
    });
    let mut dispatcher = JobDispatcher::new();
    dispatcher.register(JobKind::Backup, handler.clone());
    let worker = JobWorker::new(repo.clone(), Arc::new(dispatcher), config());
    let first = worker.run_once().await.unwrap().expect("first run");
    assert_eq!(first.status, JobStatus::Pending);
    assert_eq!(first.attempt, 2);
    let second = worker.run_once().await.unwrap().expect("second run");
    assert_eq!(second.status, JobStatus::Succeeded);
    assert_eq!(second.result, Some(json!({"ok": true})));
    assert_eq!(handler.calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn worker_marks_permanent_failure() {
    let repo = Arc::new(TestJobRepository::default());
    let job = repo
        .enqueue(&NewJob::new(JobKind::Backup, json!({})))
        .await
        .unwrap();
    let mut dispatcher = JobDispatcher::new();
    dispatcher.register(JobKind::Backup, Arc::new(PermanentHandler));
    let worker = JobWorker::new(repo.clone(), Arc::new(dispatcher), config());
    let processed = worker.run_once().await.unwrap().expect("processed");
    assert_eq!(processed.status, JobStatus::Failed);
    assert_eq!(processed.error_code.as_deref(), Some("bad"));
    assert_eq!(processed.error_message.as_deref(), Some("broken"));
    assert_eq!(repo.job(&job.id).status, JobStatus::Failed);
}

#[tokio::test]
async fn worker_cancels_running_handler_cooperatively() {
    let repo = Arc::new(TestJobRepository::default());
    let job = repo
        .enqueue(&NewJob::new(JobKind::Ocr, json!({})))
        .await
        .unwrap();
    let started = Arc::new(Notify::new());
    let mut dispatcher = JobDispatcher::new();
    dispatcher.register(
        JobKind::Ocr,
        Arc::new(CancelHandler {
            started: started.clone(),
        }),
    );
    let worker = Arc::new(JobWorker::new(repo.clone(), Arc::new(dispatcher), config()));
    let handle = tokio::spawn({
        let worker = worker.clone();
        async move { worker.run_once().await }
    });
    started.notified().await;
    let requested = repo.cancel(&job.id, 2_000).await.unwrap().unwrap();
    assert_eq!(requested.status, JobStatus::Running);
    assert!(requested.cancel_requested);
    let processed = handle.await.unwrap().unwrap().expect("processed");
    assert_eq!(processed.status, JobStatus::Cancelled);
    assert_eq!(processed.error_code.as_deref(), Some("cancelled"));
}

#[tokio::test]
async fn worker_fails_when_handler_missing() {
    let repo = Arc::new(TestJobRepository::default());
    let job = repo
        .enqueue(&NewJob::new(JobKind::Backup, json!({})))
        .await
        .unwrap();
    let worker = JobWorker::new(repo.clone(), Arc::new(JobDispatcher::new()), config());
    let processed = worker.run_once().await.unwrap().expect("processed");
    assert_eq!(processed.status, JobStatus::Failed);
    assert_eq!(processed.error_code.as_deref(), Some("handler_missing"));
    assert!(repo
        .logs_for(&job.id)
        .iter()
        .any(|log| { log.level == JobLogLevel::Error && log.message.contains("handler_missing") }));
}

#[tokio::test]
async fn worker_heartbeats_during_long_handler() {
    let repo = Arc::new(TestJobRepository::default());
    let _ = repo
        .enqueue(&NewJob::new(JobKind::Backup, json!({})))
        .await
        .unwrap();
    let mut dispatcher = JobDispatcher::new();
    dispatcher.register(
        JobKind::Backup,
        Arc::new(SleepHandler {
            delay: Duration::from_millis(40),
        }),
    );
    let worker = JobWorker::new(repo.clone(), Arc::new(dispatcher), config());
    let processed = worker.run_once().await.unwrap().expect("processed");
    assert_eq!(processed.status, JobStatus::Succeeded);
    assert!(repo.heartbeat_count() > 0);
}

#[tokio::test]
async fn worker_attempt_fence_rejects_stale_handler_writes() {
    let repo = Arc::new(TestJobRepository::default());
    let job = repo
        .enqueue(&NewJob::new(JobKind::Backup, json!({})))
        .await
        .unwrap();
    let mut dispatcher = JobDispatcher::new();
    dispatcher.register(
        JobKind::Backup,
        Arc::new(StealHandler { repo: repo.clone() }),
    );
    let worker = JobWorker::new(repo.clone(), Arc::new(dispatcher), config());
    let processed = worker.run_once().await.unwrap().expect("processed");
    let stolen = repo.job(&job.id);
    assert_eq!(stolen.status, JobStatus::Running);
    assert_eq!(stolen.worker_id.as_deref(), Some("other-worker"));
    assert_eq!(stolen.attempt, 2);
    assert_eq!(processed.worker_id.as_deref(), Some("other-worker"));
}

struct StartedSleepHandler {
    started: Arc<Notify>,
    delay: Duration,
}

#[async_trait]
impl JobHandler for StartedSleepHandler {
    async fn handle(&self, _job: &Job, _ctx: &JobContext) -> Result<JobOutcome, JobFailure> {
        self.started.notify_one();
        tokio::time::sleep(self.delay).await;
        Ok(JobOutcome::succeeded(None))
    }
}

#[tokio::test]
async fn worker_skips_claiming_during_maintenance_and_exclusive_gate() {
    let repo = Arc::new(TestJobRepository::default());
    let job = repo
        .enqueue(&NewJob::new(JobKind::Backup, json!({})))
        .await
        .unwrap();
    let gate = OperationGate::new();
    let maintenance = Arc::new(AtomicBool::new(false));
    let mut dispatcher = JobDispatcher::new();
    dispatcher.register(JobKind::Backup, Arc::new(SuccessHandler));
    let worker = JobWorker::new(repo.clone(), Arc::new(dispatcher), config())
        .with_gate(gate.clone())
        .with_maintenance(maintenance.clone());

    let guard = gate.clone().acquire_exclusive().await;
    assert!(worker.run_once().await.unwrap().is_none());
    assert_eq!(repo.job(&job.id).status, JobStatus::Pending);
    drop(guard);

    maintenance.store(true, Ordering::SeqCst);
    assert!(worker.run_once().await.unwrap().is_none());
    assert_eq!(repo.job(&job.id).status, JobStatus::Pending);
    maintenance.store(false, Ordering::SeqCst);

    let processed = worker.run_once().await.unwrap().expect("processed");
    assert_eq!(processed.status, JobStatus::Succeeded);
}

#[tokio::test]
async fn worker_shutdown_waits_for_in_flight_job_and_stops_claiming() {
    let repo = Arc::new(TestJobRepository::default());
    let job = repo
        .enqueue(&NewJob::new(JobKind::Backup, json!({})))
        .await
        .unwrap();
    let started = Arc::new(Notify::new());
    let mut dispatcher = JobDispatcher::new();
    dispatcher.register(
        JobKind::Backup,
        Arc::new(StartedSleepHandler {
            started: started.clone(),
            delay: Duration::from_millis(60),
        }),
    );
    let worker = Arc::new(JobWorker::new(repo.clone(), Arc::new(dispatcher), config()));
    let (shutdown, receiver) = watch::channel(false);
    let task = tokio::spawn({
        let worker = worker.clone();
        async move { worker.run_with_shutdown(receiver).await }
    });
    started.notified().await;
    shutdown.send(true).unwrap();
    let second = repo
        .enqueue(&NewJob::new(JobKind::Backup, json!({})))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .expect("shutdown waits for in-flight job")
        .expect("worker task");
    assert_eq!(repo.job(&job.id).status, JobStatus::Succeeded);
    assert_eq!(repo.job(&second.id).status, JobStatus::Pending);
}

#[tokio::test]
async fn worker_reclaim_skips_while_exclusive_permit_is_held() {
    let repo = Arc::new(TestJobRepository::default());
    let gate = OperationGate::new();
    let mut dispatcher = JobDispatcher::new();
    dispatcher.register(JobKind::Backup, Arc::new(SuccessHandler));
    let mut worker_config = config();
    worker_config.reclaim_interval = Duration::from_millis(20);
    let worker = Arc::new(
        JobWorker::new(repo.clone(), Arc::new(dispatcher), worker_config).with_gate(gate.clone()),
    );
    let guard = gate.clone().acquire_exclusive().await;
    let (shutdown, receiver) = watch::channel(false);
    let task = tokio::spawn({
        let worker = worker.clone();
        async move { worker.run_with_shutdown(receiver).await }
    });
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(repo.reclaim_count(), 0);
    drop(guard);
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(repo.reclaim_count() > 0);
    shutdown.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .expect("worker stopped")
        .expect("worker task");
}
