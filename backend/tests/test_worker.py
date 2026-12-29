import json
import threading
import time

from sqlalchemy import select

from app.db.base import now_ms
from app.models import BackgroundTask, BackgroundTaskLog
from app.workers.context import (
    PermanentTaskError,
    TaskResult,
    TransientTaskError,
)
from app.workers.queue import enqueue_task, reclaim_expired_tasks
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
