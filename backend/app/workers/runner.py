"""Task worker execution loop."""
from __future__ import annotations

import json
import logging
import os
import threading
import uuid
from typing import Any

from sqlalchemy import select
from sqlalchemy.orm import Session, sessionmaker

from app.db.base import now_ms
from app.models import BackgroundTask, BackgroundTaskLog
from app.workers.context import (
    PermanentTaskError,
    TaskCancelled,
    TaskContext,
    TaskResult,
    TransientTaskError,
)
from app.workers.queue import claim_next_task, reclaim_expired_tasks
from app.workers.registry import HandlerRegistry

logger = logging.getLogger("aqb.worker")


class TaskWorker:
    def __init__(
        self,
        session_factory: sessionmaker[Session],
        registry: HandlerRegistry,
        settings,
        worker_id: str | None = None,
    ) -> None:
        self.session_factory = session_factory
        self.registry = registry
        self.settings = settings
        self.worker_id = worker_id or f"worker-{os.getpid()}-{uuid.uuid4().hex[:8]}"
        self.heartbeat_interval = max(1.0, float(settings.worker_lease_seconds) / 3)

    def _write_heartbeat(self) -> None:
        try:
            path = self.settings.worker_heartbeat_path
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(str(now_ms()), encoding="utf-8")
        except OSError:
            logger.exception("failed to write worker heartbeat")

    def _heartbeat_loop(
        self, task_id: str, stop_event: threading.Event, cancel_event: threading.Event
    ) -> None:
        while not stop_event.wait(self.heartbeat_interval):
            try:
                with self.session_factory() as session:
                    task = session.get(BackgroundTask, task_id)
                    if task is None or task.status != "running":
                        return
                    now = now_ms()
                    task.heartbeat_at = now
                    task.lease_expires_at = now + self.settings.worker_lease_seconds * 1000
                    if task.cancel_requested:
                        cancel_event.set()
                    session.commit()
            except Exception:
                logger.exception("task heartbeat failed for %s", task_id)

    def _finish_failed(
        self,
        task_id: str,
        *,
        error_code: str,
        error_message: str,
        status: str = "failed",
        attempt: int | None = None,
        max_attempts: int | None = None,
    ) -> None:
        now = now_ms()
        with self.session_factory() as session:
            task = session.get(BackgroundTask, task_id)
            if task is None:
                return
            task.status = status
            task.error_code = error_code
            task.error_message = error_message
            task.lease_expires_at = None
            task.heartbeat_at = None
            if status == "failed":
                task.finished_at = now
            session.add(
                BackgroundTaskLog(
                    task_id=task_id,
                    level="error" if status == "failed" else "warning",
                    message=error_message,
                    details_json=json.dumps(
                        {"error_code": error_code, "attempt": attempt, "max_attempts": max_attempts},
                        ensure_ascii=False,
                    ),
                )
            )
            session.commit()

    def _finish_transient(self, task_id: str, exc: TransientTaskError) -> None:
        with self.session_factory() as session:
            task = session.get(BackgroundTask, task_id)
            if task is None:
                return
            if task.attempt < task.max_attempts:
                task.status = "pending"
                task.attempt += 1
                task.worker_id = None
                task.lease_expires_at = None
                task.heartbeat_at = None
                task.started_at = None
                task.error_code = "transient_error"
                task.error_message = str(exc)
                task.finished_at = None
                level = "warning"
                message = f"临时错误，重新排队（第 {task.attempt}/{task.max_attempts} 次）: {exc}"
            else:
                task.status = "failed"
                task.finished_at = now_ms()
                task.lease_expires_at = None
                task.heartbeat_at = None
                task.error_code = "transient_error"
                task.error_message = str(exc)
                level = "error"
                message = f"临时错误且已达到最大尝试次数: {exc}"
            session.add(
                BackgroundTaskLog(
                    task_id=task_id,
                    level=level,
                    message=message,
                    details_json=json.dumps({"attempt": task.attempt, "max_attempts": task.max_attempts}),
                )
            )
            session.commit()

    def _finish_cancelled(self, task_id: str, message: str = "任务已取消") -> None:
        with self.session_factory() as session:
            task = session.get(BackgroundTask, task_id)
            if task is None:
                return
            task.status = "cancelled"
            task.finished_at = now_ms()
            task.error_code = "cancelled"
            task.error_message = message
            task.lease_expires_at = None
            task.heartbeat_at = None
            session.add(
                BackgroundTaskLog(task_id=task_id, level="warning", message=message)
            )
            session.commit()

    def _finish_success(self, task_id: str, status: str, progress: int, result: Any) -> None:
        with self.session_factory() as session:
            task = session.get(BackgroundTask, task_id)
            if task is None:
                return
            task.status = status
            task.progress = max(0, min(100, int(progress)))
            task.result_json = json.dumps(result or {}, ensure_ascii=False)
            task.error_code = None
            task.error_message = None
            task.finished_at = now_ms()
            task.lease_expires_at = None
            task.heartbeat_at = None
            session.add(
                BackgroundTaskLog(
                    task_id=task_id,
                    level="info",
                    message="任务执行完成" if status == "succeeded" else "任务部分完成",
                )
            )
            session.commit()

    def _cancel_requested(self, task_id: str) -> bool:
        with self.session_factory() as session:
            value = session.scalar(
                select(BackgroundTask.cancel_requested).where(BackgroundTask.id == task_id)
            )
            return bool(value)

    def run_once(self) -> bool:
        self._write_heartbeat()
        reclaim_expired_tasks(self.session_factory)
        task = claim_next_task(
            self.session_factory,
            worker_id=self.worker_id,
            lease_seconds=self.settings.worker_lease_seconds,
        )
        if task is None:
            self._write_heartbeat()
            return False

        handler = self.registry.get(task.task_type)
        if handler is None:
            message = f"没有注册任务处理器: {task.task_type}"
            self._finish_failed(task.id, error_code="handler_missing", error_message=message)
            self._write_heartbeat()
            return True

        cancel_event = threading.Event()
        context = TaskContext(
            task_id=task.id,
            payload=task.payload,
            session_factory=self.session_factory,
            worker_id=self.worker_id,
            lease_seconds=self.settings.worker_lease_seconds,
            cancel_event=cancel_event,
        )
        stop_heartbeat = threading.Event()
        heartbeat_thread = threading.Thread(
            target=self._heartbeat_loop,
            args=(task.id, stop_heartbeat, cancel_event),
            daemon=True,
        )
        heartbeat_thread.start()

        try:
            result = handler(context)
            if self._cancel_requested(task.id) or cancel_event.is_set():
                self._finish_cancelled(task.id)
            else:
                if result is None:
                    result = TaskResult()
                if not isinstance(result, TaskResult):
                    raise PermanentTaskError("任务处理器返回值必须是 TaskResult 或 None")
                if result.status not in {"succeeded", "partial"}:
                    raise PermanentTaskError(f"未知任务结果状态: {result.status}")
                self._finish_success(task.id, result.status, result.progress, result.result)
        except TaskCancelled:
            self._finish_cancelled(task.id)
        except TransientTaskError as exc:
            self._finish_transient(task.id, exc)
        except PermanentTaskError as exc:
            self._finish_failed(
                task.id, error_code="permanent_error", error_message=str(exc), status="failed"
            )
        except Exception as exc:  # unexpected handler bug -> failed, not infinite retry
            logger.exception("task handler crashed for %s", task.id)
            self._finish_failed(
                task.id, error_code="exception", error_message=str(exc), status="failed"
            )
        finally:
            stop_heartbeat.set()
            heartbeat_thread.join(timeout=2.0)
        self._write_heartbeat()
        return True

    def run_forever(self, stop_event: threading.Event | None = None) -> None:
        stop_event = stop_event or threading.Event()
        while not stop_event.is_set():
            try:
                processed = self.run_once()
            except Exception:
                logger.exception("worker loop error")
                processed = False
            if not processed:
                stop_event.wait(float(self.settings.worker_poll_interval_ms) / 1000)
