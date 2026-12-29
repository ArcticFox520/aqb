"""Worker task execution context and exceptions."""
from __future__ import annotations

import json
import threading
from dataclasses import dataclass, field
from typing import Any

from sqlalchemy import select, update
from sqlalchemy.orm import Session, sessionmaker

from app.db.base import now_ms
from app.models import BackgroundTask, BackgroundTaskLog


class TransientTaskError(Exception):
    """A temporary failure; the worker may retry the task."""


class PermanentTaskError(Exception):
    """A failure that retrying will not fix."""


class TaskCancelled(Exception):
    """Raised by a handler when it observes a cancellation request."""


@dataclass
class TaskResult:
    status: str = "succeeded"
    result: dict[str, Any] | None = None
    progress: int = 100


@dataclass
class TaskContext:
    task_id: str
    payload: dict[str, Any]
    session_factory: sessionmaker[Session]
    worker_id: str | None = None
    lease_seconds: int = 60
    attempt: int = 1
    cancel_event: threading.Event = field(default_factory=threading.Event)

    def _owned(self):
        return (
            BackgroundTask.id == self.task_id,
            BackgroundTask.status == "running",
            BackgroundTask.worker_id == self.worker_id,
            BackgroundTask.attempt == self.attempt,
        )

    def log(self, level: str, message: str, details: Any = None) -> None:
        if level not in {"debug", "info", "warning", "error"}:
            level = "info"
        with self.session_factory() as session:
            session.add(
                BackgroundTaskLog(
                    task_id=self.task_id,
                    level=level,
                    message=message,
                    details_json=json.dumps(details, ensure_ascii=False) if details is not None else None,
                )
            )
            session.commit()

    def set_progress(self, value: int) -> None:
        progress = max(0, min(100, int(value)))
        with self.session_factory() as session:
            session.execute(
                update(BackgroundTask)
                .where(*self._owned())
                .values(progress=progress)
            )
            session.commit()

    def heartbeat(self) -> None:
        now = now_ms()
        with self.session_factory() as session:
            session.execute(
                update(BackgroundTask)
                .where(*self._owned())
                .values(
                    heartbeat_at=now,
                    lease_expires_at=now + self.lease_seconds * 1000,
                )
            )
            session.commit()

    def check_cancelled(self) -> None:
        if self.cancel_event.is_set():
            raise TaskCancelled()
        with self.session_factory() as session:
            row = session.execute(
                select(
                    BackgroundTask.status,
                    BackgroundTask.worker_id,
                    BackgroundTask.attempt,
                    BackgroundTask.cancel_requested,
                ).where(BackgroundTask.id == self.task_id)
            ).first()
            if row is None:
                raise TaskCancelled()
            status, worker_id, attempt, cancel_requested = row
            if (
                status != "running"
                or worker_id != self.worker_id
                or attempt != self.attempt
            ):
                raise TaskCancelled()
            if cancel_requested or status == "cancelled":
                self.cancel_event.set()
                raise TaskCancelled()

    @property
    def is_cancelled(self) -> bool:
        return self.cancel_event.is_set()
