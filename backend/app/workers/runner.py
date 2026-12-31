"""Task worker execution loop."""
from __future__ import annotations

import json
import logging
import os
import threading
import time
import uuid
from typing import Any

from sqlalchemy import select, update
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
        self._heartbeat_lock = threading.Lock()

    def _write_heartbeat(self) -> None:
        with self._heartbeat_lock:
            try:
                path = self.settings.worker_heartbeat_path
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(str(now_ms()), encoding="utf-8")
            except OSError:
                logger.exception("failed to write worker heartbeat")

    def _dispose_connections(self) -> None:
        bind = getattr(self.session_factory, "kw", {}).get("bind")
        if bind is not None:
            bind.dispose()

    def _heartbeat_loop(
        self,
        task_id: str,
        attempt: int,
        stop_event: threading.Event,
        cancel_event: threading.Event,
    ) -> None:
        while not stop_event.wait(self.heartbeat_interval):
            try:
                with self.session_factory() as session:
                    row = session.execute(
                        select(BackgroundTask.cancel_requested).where(
                            BackgroundTask.id == task_id,
                            BackgroundTask.status == "running",
                            BackgroundTask.worker_id == self.worker_id,
                            BackgroundTask.attempt == attempt,
                        )
                    ).first()
                    if row is None:
                        self._write_heartbeat()
                        return
                    now = now_ms()
                    result = session.execute(
                        update(BackgroundTask)
                        .where(
                            BackgroundTask.id == task_id,
                            BackgroundTask.status == "running",
                            BackgroundTask.worker_id == self.worker_id,
                            BackgroundTask.attempt == attempt,
                        )
                        .values(
                            heartbeat_at=now,
                            lease_expires_at=now + self.settings.worker_lease_seconds * 1000,
                        )
                    )
                    session.commit()
                if result.rowcount == 0:
                    self._write_heartbeat()
                    return
                if row[0]:
                    cancel_event.set()
            except Exception:
                logger.exception("task heartbeat failed for %s", task_id)
            self._write_heartbeat()

    def _owned_update(
        self,
        session: Session,
        task_id: str,
        attempt: int,
        values: dict[str, Any],
        *,
        not_cancelled: bool = False,
    ) -> int:
        conditions = [
            BackgroundTask.id == task_id,
            BackgroundTask.status == "running",
            BackgroundTask.worker_id == self.worker_id,
            BackgroundTask.attempt == attempt,
        ]
        if not_cancelled:
            conditions.append(BackgroundTask.cancel_requested == 0)
        result = session.execute(
            update(BackgroundTask).where(*conditions).values(**values)
        )
        return int(result.rowcount or 0)

    def _stale(self, task_id: str, attempt: int, reason: str) -> None:
        logger.warning(
            "stale task completion ignored: task=%s worker=%s attempt=%s reason=%s",
            task_id,
            self.worker_id,
            attempt,
            reason,
        )

    def _cancel_if_requested(self, task_id: str, attempt: int, message: str) -> bool:
        with self.session_factory() as session:
            result = session.execute(
                update(BackgroundTask)
                .where(
                    BackgroundTask.id == task_id,
                    BackgroundTask.status == "running",
                    BackgroundTask.worker_id == self.worker_id,
                    BackgroundTask.attempt == attempt,
                    BackgroundTask.cancel_requested == 1,
                )
                .values(
                    status="cancelled",
                    finished_at=now_ms(),
                    error_code="cancelled",
                    error_message=message,
                    lease_expires_at=None,
                    heartbeat_at=None,
                )
            )
            if result.rowcount == 1:
                session.add(
                    BackgroundTaskLog(task_id=task_id, level="warning", message=message)
                )
                session.commit()
                return True
            session.rollback()
        return False

    def _finish_failed(
        self,
        task_id: str,
        attempt: int,
        *,
        error_code: str,
        error_message: str,
        status: str = "failed",
        max_attempts: int | None = None,
    ) -> None:
        now = now_ms()
        values: dict[str, Any] = {
            "status": status,
            "error_code": error_code,
            "error_message": error_message,
            "lease_expires_at": None,
            "heartbeat_at": None,
        }
        if status == "failed":
            values["finished_at"] = now
        with self.session_factory() as session:
            updated = self._owned_update(
                session, task_id, attempt, values, not_cancelled=True
            )
            if updated == 1:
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
                return
            session.rollback()
        if not self._cancel_if_requested(task_id, attempt, "任务已取消"):
            self._stale(task_id, attempt, "finished failed on a task no longer owned")

    def _finish_transient(
        self, task_id: str, attempt: int, max_attempts: int, exc: TransientTaskError
    ) -> None:
        now = now_ms()
        if attempt < max_attempts:
            next_attempt = attempt + 1
            values = {
                "status": "pending",
                "attempt": next_attempt,
                "worker_id": None,
                "lease_expires_at": None,
                "heartbeat_at": None,
                "started_at": None,
                "error_code": "transient_error",
                "error_message": str(exc),
                "finished_at": None,
            }
            level = "warning"
            message = f"临时错误，重新排队（第 {next_attempt}/{max_attempts} 次）: {exc}"
        else:
            values = {
                "status": "failed",
                "finished_at": now,
                "lease_expires_at": None,
                "heartbeat_at": None,
                "error_code": "transient_error",
                "error_message": str(exc),
            }
            level = "error"
            message = f"临时错误且已达到最大尝试次数: {exc}"
        with self.session_factory() as session:
            updated = self._owned_update(
                session, task_id, attempt, values, not_cancelled=True
            )
            if updated == 1:
                session.add(
                    BackgroundTaskLog(
                        task_id=task_id,
                        level=level,
                        message=message,
                        details_json=json.dumps(
                            {"attempt": attempt, "max_attempts": max_attempts}
                        ),
                    )
                )
                session.commit()
                return
            session.rollback()
        if not self._cancel_if_requested(task_id, attempt, "任务已取消"):
            self._stale(task_id, attempt, "finished transient failure on a task no longer owned")

    def _finish_cancelled(
        self, task_id: str, attempt: int, message: str = "任务已取消"
    ) -> None:
        with self.session_factory() as session:
            updated = self._owned_update(
                session,
                task_id,
                attempt,
                {
                    "status": "cancelled",
                    "finished_at": now_ms(),
                    "error_code": "cancelled",
                    "error_message": message,
                    "lease_expires_at": None,
                    "heartbeat_at": None,
                },
            )
            if updated == 1:
                session.add(
                    BackgroundTaskLog(task_id=task_id, level="warning", message=message)
                )
                session.commit()
                return
            session.rollback()
        self._stale(task_id, attempt, "finished cancelled on a task no longer owned")

    def _finish_success(
        self,
        task_id: str,
        attempt: int,
        status: str,
        progress: int,
        result: Any,
    ) -> None:
        with self.session_factory() as session:
            updated = self._owned_update(
                session,
                task_id,
                attempt,
                {
                    "status": status,
                    "progress": max(0, min(100, int(progress))),
                    "result_json": json.dumps(result or {}, ensure_ascii=False),
                    "error_code": None,
                    "error_message": None,
                    "finished_at": now_ms(),
                    "lease_expires_at": None,
                    "heartbeat_at": None,
                },
                not_cancelled=True,
            )
            if updated == 1:
                session.add(
                    BackgroundTaskLog(
                        task_id=task_id,
                        level="info",
                        message="任务执行完成" if status == "succeeded" else "任务部分完成",
                    )
                )
                session.commit()
                return
            session.rollback()
        if not self._cancel_if_requested(task_id, attempt, "任务已取消"):
            self._stale(task_id, attempt, "finished success on a task no longer owned")

    def run_once(self) -> bool:
        self._write_heartbeat()
        from app.services import maintenance

        if maintenance.is_maintenance(self.settings):
            self._dispose_connections()
            return False
        reclaim_expired_tasks(self.session_factory)
        task = claim_next_task(
            self.session_factory,
            worker_id=self.worker_id,
            lease_seconds=self.settings.worker_lease_seconds,
            blocked=lambda: maintenance.is_maintenance(self.settings),
        )
        if task is None:
            self._write_heartbeat()
            return False

        handler = self.registry.get(task.task_type)
        if handler is None:
            message = f"没有注册任务处理器: {task.task_type}"
            self._finish_failed(
                task.id,
                task.attempt,
                error_code="handler_missing",
                error_message=message,
            )
            self._write_heartbeat()
            return True

        cancel_event = threading.Event()
        context = TaskContext(
            task_id=task.id,
            payload=task.payload,
            session_factory=self.session_factory,
            worker_id=self.worker_id,
            lease_seconds=self.settings.worker_lease_seconds,
            attempt=task.attempt,
            cancel_event=cancel_event,
        )
        stop_heartbeat = threading.Event()
        heartbeat_thread = threading.Thread(
            target=self._heartbeat_loop,
            args=(task.id, task.attempt, stop_heartbeat, cancel_event),
            daemon=True,
        )
        heartbeat_thread.start()

        try:
            result = handler(context)
            if result is None:
                result = TaskResult()
            if not isinstance(result, TaskResult):
                raise PermanentTaskError("任务处理器返回值必须是 TaskResult 或 None")
            if result.status not in {"succeeded", "partial"}:
                raise PermanentTaskError(f"未知任务结果状态: {result.status}")
            self._finish_success(
                task.id, task.attempt, result.status, result.progress, result.result
            )
        except TaskCancelled:
            self._finish_cancelled(task.id, task.attempt)
        except TransientTaskError as exc:
            self._finish_transient(task.id, task.attempt, task.max_attempts, exc)
        except PermanentTaskError as exc:
            self._finish_failed(
                task.id,
                task.attempt,
                error_code="permanent_error",
                error_message=str(exc),
                status="failed",
            )
        except Exception as exc:  # unexpected handler bug -> failed, not infinite retry
            logger.exception("task handler crashed for %s", task.id)
            self._finish_failed(
                task.id,
                task.attempt,
                error_code="exception",
                error_message=str(exc),
                status="failed",
            )
        finally:
            stop_heartbeat.set()
            heartbeat_thread.join(timeout=2.0)
        self._write_heartbeat()
        return True

    def run_forever(self, stop_event: threading.Event | None = None) -> None:
        stop_event = stop_event or threading.Event()
        last_exam_sweep = 0.0
        last_backup_sweep = 0.0
        while not stop_event.is_set():
            try:
                from app.services import maintenance

                if maintenance.is_maintenance(self.settings):
                    self._dispose_connections()
                    self._write_heartbeat()
                    stop_event.wait(float(self.settings.worker_poll_interval_ms) / 1000)
                    continue
                now = time.monotonic()
                if now - last_exam_sweep >= 5.0:
                    last_exam_sweep = now
                    from app.services import exam_service

                    try:
                        exam_service.sweep_expired_exams(
                            self.session_factory, self.settings
                        )
                    except Exception:
                        logger.exception("exam timeout sweep failed")
                if now - last_backup_sweep >= 60.0:
                    last_backup_sweep = now
                    from app.services import backup_service

                    try:
                        backup_service.enqueue_auto_backup_if_due(
                            self.session_factory, self.settings
                        )
                    except Exception:
                        logger.exception("auto backup scheduling failed")
                processed = self.run_once()
            except Exception:
                logger.exception("worker loop error")
                processed = False
            if not processed:
                stop_event.wait(float(self.settings.worker_poll_interval_ms) / 1000)
