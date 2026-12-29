import json
import threading
import time

from sqlalchemy import select, text

from app.db.base import now_ms
from app.models import BackgroundTask, BackgroundTaskLog
from app.workers.context import (
    PermanentTaskError,
    TaskResult,
    TransientTaskError,
)
from app.workers.queue import claim_next_task, enqueue_task, reclaim_expired_tasks
from app.workers.registry import HandlerRegistry
from app.workers.runner import TaskWorker
from app.services.task_service import cancel_task


def _worker(session_factory, settings, handler, task_type="stats_rebuild"):
    registry = HandlerRegistry()
    registry.register(task_type, handler)
    return TaskWorker(session_factory, registry, settings, worker_id="worker-test")


def test_handler_success_logs_progress(session_factory, settings):
    def handler(ctx):
        ctx.log("info", "started")
        ctx.set_progress(50)
        return TaskResult(result={"x": 1})

    task_id = enqueue_task(
        session_factory, task_type="stats_rebuild", payload={"a": 1}
    )
    worker = _worker(session_factory, settings, handler)
    assert worker.run_once() is True
    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        assert task.status == "succeeded"
        assert task.progress == 100
        assert json.loads(task.result_json) == {"x": 1}
        logs = session.scalars(
            select(BackgroundTaskLog).where(BackgroundTaskLog.task_id == task_id)
        ).all()
        assert any(log.message == "started" for log in logs)
        assert any(log.message == "任务执行完成" for log in logs)
    assert settings.worker_heartbeat_path.exists()


def test_transient_retry_then_fail(session_factory, settings):
    calls = {"n": 0}

    def handler(ctx):
        calls["n"] += 1
        raise TransientTaskError("net")

    task_id = enqueue_task(
        session_factory, task_type="stats_rebuild", payload={}, max_attempts=2
    )
    worker = _worker(session_factory, settings, handler)
    assert worker.run_once() is True
    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        assert task.status == "pending"
        assert task.attempt == 2
        assert task.worker_id is None
        assert task.finished_at is None

    assert worker.run_once() is True
    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        assert task.status == "failed"
        assert task.attempt == 2
        assert "net" in task.error_message
    assert calls["n"] == 2


def test_permanent_and_unknown_errors_fail(session_factory, settings):
    def permanent(ctx):
        raise PermanentTaskError("bad input")

    def unknown(ctx):
        raise RuntimeError("unexpected")

    registry = HandlerRegistry()
    registry.register("backup", permanent)
    registry.register("stats_rebuild", unknown)
    worker = TaskWorker(session_factory, registry, settings, worker_id="worker-test")
    first = enqueue_task(session_factory, task_type="backup", payload={})
    second = enqueue_task(session_factory, task_type="stats_rebuild", payload={})
    assert worker.run_once() is True
    assert worker.run_once() is True
    with session_factory() as session:
        first_row = session.get(BackgroundTask, first)
        second_row = session.get(BackgroundTask, second)
        assert first_row.status == "failed"
        assert "bad input" in first_row.error_message
        assert second_row.status == "failed"
        assert "unexpected" in second_row.error_message


def test_missing_handler_fails(session_factory, settings):
    worker = TaskWorker(session_factory, HandlerRegistry(), settings, worker_id="w")
    task_id = enqueue_task(session_factory, task_type="backup", payload={})
    assert worker.run_once() is True
    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        assert task.status == "failed"
        assert task.error_code == "handler_missing"


def test_cancel_pending_and_running(session_factory, settings):
    pending_id = enqueue_task(session_factory, task_type="backup", payload={})
    with session_factory() as session:
        cancelled = cancel_task(session, pending_id)
        assert cancelled.status == "cancelled"

    started = threading.Event()

    def blocking(ctx):
        started.set()
        while True:
            ctx.check_cancelled()
            time.sleep(0.01)

    task_id = enqueue_task(session_factory, task_type="stats_rebuild", payload={})
    worker = _worker(session_factory, settings, blocking)
    thread = threading.Thread(target=worker.run_once)
    thread.start()
    assert started.wait(timeout=5)
    with session_factory() as session:
        cancel_task(session, task_id)
    thread.join(timeout=5)
    assert not thread.is_alive()
    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        assert task.status == "cancelled"


def test_expired_lease_reclaimed(session_factory):
    now = now_ms()
    pending = enqueue_task(
        session_factory, task_type="backup", payload={}, max_attempts=2
    )
    terminal = enqueue_task(
        session_factory, task_type="backup", payload={}, max_attempts=2
    )
    with session_factory() as session:
        row = session.get(BackgroundTask, pending)
        row.status = "running"
        row.attempt = 1
        row.worker_id = "dead-worker"
        row.lease_expires_at = now - 1000
        row.started_at = now - 5000
        row2 = session.get(BackgroundTask, terminal)
        row2.status = "running"
        row2.attempt = 2
        row2.worker_id = "dead-worker"
        row2.lease_expires_at = now - 1000
        row2.started_at = now - 5000
        session.commit()

    assert reclaim_expired_tasks(session_factory, now_ms=now) == 2
    with session_factory() as session:
        first = session.get(BackgroundTask, pending)
        assert first.status == "pending"
        assert first.attempt == 2
        assert first.worker_id is None
        second = session.get(BackgroundTask, terminal)
        assert second.status == "failed"
        assert second.error_code == "lease_expired"


def test_worker_writes_heartbeat_without_tasks(session_factory, settings):
    worker = _worker(session_factory, settings, lambda ctx: None, task_type="stats_rebuild")
    assert worker.run_once() is False
    assert settings.worker_heartbeat_path.exists()
    assert int(settings.worker_heartbeat_path.read_text(encoding="utf-8")) > 0


def test_worker_sessions_apply_pragmas(session_factory, settings):
    def handler(ctx):
        with ctx.session_factory() as session:
            return TaskResult(
                result={
                    "foreign_keys": session.execute(text("PRAGMA foreign_keys")).scalar(),
                    "busy_timeout": session.execute(text("PRAGMA busy_timeout")).scalar(),
                    "journal_mode": str(session.execute(text("PRAGMA journal_mode")).scalar()).lower(),
                    "synchronous": session.execute(text("PRAGMA synchronous")).scalar(),
                }
            )

    task_id = enqueue_task(session_factory, task_type="stats_rebuild", payload={})
    _worker(session_factory, settings, handler).run_once()
    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        result = json.loads(task.result_json)
    assert result == {
        "foreign_keys": 1,
        "busy_timeout": 5000,
        "journal_mode": "wal",
        "synchronous": 1,
    }


def test_worker_heartbeat_file_is_refreshed_during_long_handler(
    session_factory, settings, monkeypatch
):
    from app.services import system_service

    monkeypatch.setattr(system_service, "WORKER_STALE_MS", 800)
    started = threading.Event()
    release = threading.Event()

    def handler(ctx):
        started.set()
        release.wait(timeout=5)
        return TaskResult()

    enqueue_task(session_factory, task_type="stats_rebuild", payload={})
    worker = _worker(session_factory, settings, handler)
    worker.heartbeat_interval = 0.2
    thread = threading.Thread(target=worker.run_once)
    thread.start()
    try:
        assert started.wait(timeout=5)
        time.sleep(1.2)
        with session_factory() as session:
            checks = system_service._worker_checks(session, settings, now_ms())
        assert checks["ok"] is True
    finally:
        release.set()
        thread.join(timeout=5)
    assert not thread.is_alive()


def test_stale_worker_completion_does_not_overwrite(session_factory, settings):
    started = threading.Event()
    release = threading.Event()

    def blocking(ctx):
        started.set()
        release.wait(timeout=5)
        return TaskResult(result={"stale": True})

    def failing(ctx):
        raise PermanentTaskError("newer attempt failed")

    registry_a = HandlerRegistry()
    registry_a.register("stats_rebuild", blocking)
    registry_b = HandlerRegistry()
    registry_b.register("stats_rebuild", failing)
    worker_a = TaskWorker(session_factory, registry_a, settings, worker_id="worker-a")
    worker_b = TaskWorker(session_factory, registry_b, settings, worker_id="worker-b")
    worker_a.heartbeat_interval = 3600
    worker_b.heartbeat_interval = 3600

    task_id = enqueue_task(
        session_factory, task_type="stats_rebuild", payload={}, max_attempts=3
    )
    thread = threading.Thread(target=worker_a.run_once)
    thread.start()
    try:
        assert started.wait(timeout=5)
        with session_factory() as session:
            task = session.get(BackgroundTask, task_id)
            task.lease_expires_at = now_ms() - 1000
            session.commit()

        assert worker_b.run_once() is True
        with session_factory() as session:
            task = session.get(BackgroundTask, task_id)
            assert task.status == "failed"
            assert task.attempt == 2

        release.set()
        thread.join(timeout=5)
        assert not thread.is_alive()
        with session_factory() as session:
            task = session.get(BackgroundTask, task_id)
            assert task.status == "failed"
            assert task.attempt == 2
            assert task.worker_id == "worker-b"
            assert task.result_json is None
    finally:
        release.set()
        thread.join(timeout=5)


def test_cancel_task_stale_session_does_not_overwrite_running(session_factory):
    task_id = enqueue_task(session_factory, task_type="backup", payload={})
    stale = session_factory()
    try:
        cached = stale.get(BackgroundTask, task_id)
        assert cached.status == "pending"

        claimed = claim_next_task(
            session_factory, worker_id="worker-b", lease_seconds=30
        )
        assert claimed is not None and claimed.id == task_id

        result = cancel_task(stale, task_id)
        assert result.status == "running"
        assert result.cancel_requested == 1
    finally:
        stale.close()

    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        assert task.status == "running"
        assert task.cancel_requested == 1
