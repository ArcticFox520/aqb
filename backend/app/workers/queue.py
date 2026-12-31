"""Persistent SQLite task queue primitives."""
from __future__ import annotations

import json
from dataclasses import dataclass
from typing import Any, Callable

from sqlalchemy import or_, select, update
from sqlalchemy.orm import Session, sessionmaker

from app.db.base import now_ms as current_ms
from app.models import BackgroundTask, BackgroundTaskLog
from app.services.ai_task_service import reconcile_ai_task_for_background
from app.services.document_state import reconcile_document_task

VALID_TASK_TYPES = {
    "document_parse",
    "ocr",
    "document_analysis",
    "knowledge_extraction",
    "question_generation",
    "question_import",
    "question_export",
    "text_grading",
    "image_recognition",
    "image_grading",
    "backup",
    "stats_rebuild",
}


@dataclass(frozen=True)
class TaskRow:
    id: str
    task_type: str
    status: str
    payload: dict[str, Any]
    priority: int
    attempt: int
    max_attempts: int
    timeout_seconds: int | None
    related_entity_type: str | None
    related_entity_id: str | None
    created_at: int
    started_at: int | None
    worker_id: str | None


def _parse_payload(raw: str | None) -> dict[str, Any]:
    if not raw:
        return {}
    try:
        value = json.loads(raw)
    except json.JSONDecodeError:
        return {}
    return value if isinstance(value, dict) else {}


def _row_from_task(task: BackgroundTask) -> TaskRow:
    return TaskRow(
        id=task.id,
        task_type=task.task_type,
        status=task.status,
        payload=_parse_payload(task.payload_json),
        priority=task.priority,
        attempt=task.attempt,
        max_attempts=task.max_attempts,
        timeout_seconds=task.timeout_seconds,
        related_entity_type=task.related_entity_type,
        related_entity_id=task.related_entity_id,
        created_at=task.created_at,
        started_at=task.started_at,
        worker_id=task.worker_id,
    )


def enqueue_task(
    session_factory: sessionmaker[Session],
    *,
    task_type: str,
    payload: dict[str, Any] | None = None,
    related_entity_type: str | None = None,
    related_entity_id: str | None = None,
    priority: int = 0,
    max_attempts: int = 3,
    timeout_seconds: int | None = None,
    retry_of_task_id: str | None = None,
) -> str:
    if task_type not in VALID_TASK_TYPES:
        raise ValueError(f"unknown task type: {task_type}")
    if payload is not None and not isinstance(payload, dict):
        raise ValueError("payload must be a dict")
    with session_factory() as session:
        task = BackgroundTask(
            task_type=task_type,
            payload_json=json.dumps(payload or {}, ensure_ascii=False),
            related_entity_type=related_entity_type,
            related_entity_id=related_entity_id,
            priority=priority,
            max_attempts=max_attempts,
            timeout_seconds=timeout_seconds,
            retry_of_task_id=retry_of_task_id,
        )
        session.add(task)
        session.commit()
        return task.id


def claim_next_task(
    session_factory: sessionmaker[Session],
    *,
    worker_id: str,
    lease_seconds: int,
    now_ms: int | None = None,
    blocked: Callable[[], bool] | None = None,
) -> TaskRow | None:
    now = now_ms if now_ms is not None else current_ms()
    with session_factory() as session:
        for _ in range(5):
            candidate_id = session.scalar(
                select(BackgroundTask.id)
                .where(BackgroundTask.status == "pending")
                .order_by(BackgroundTask.priority.desc(), BackgroundTask.created_at.asc())
                .limit(1)
            )
            if candidate_id is None:
                return None
            if blocked is not None and blocked():
                return None
            result = session.execute(
                update(BackgroundTask)
                .where(
                    BackgroundTask.id == candidate_id,
                    BackgroundTask.status == "pending",
                )
                .values(
                    status="running",
                    worker_id=worker_id,
                    lease_expires_at=now + lease_seconds * 1000,
                    heartbeat_at=now,
                    started_at=now,
                )
            )
            session.commit()
            if result.rowcount == 1:
                task = session.get(BackgroundTask, candidate_id)
                return _row_from_task(task) if task is not None else None
        return None


def reclaim_expired_tasks(
    session_factory: sessionmaker[Session], now_ms: int | None = None
) -> int:
    now = now_ms if now_ms is not None else current_ms()
    reclaimed = 0
    with session_factory() as session:
        candidates = session.scalars(
            select(BackgroundTask).where(
                BackgroundTask.status == "running",
                or_(
                    BackgroundTask.lease_expires_at.is_(None),
                    BackgroundTask.lease_expires_at < now,
                ),
            )
        ).all()
        for task in candidates:
            if task.cancel_requested:
                new_status = "cancelled"
                new_message = "执行租约已过期且任务已请求取消"
                statement = (
                    update(BackgroundTask)
                    .where(
                        BackgroundTask.id == task.id,
                        BackgroundTask.status == "running",
                        or_(
                            BackgroundTask.lease_expires_at.is_(None),
                            BackgroundTask.lease_expires_at < now,
                        ),
                    )
                    .values(
                        status="cancelled",
                        finished_at=now,
                        worker_id=None,
                        lease_expires_at=None,
                        heartbeat_at=None,
                        error_code="lease_expired",
                        error_message=new_message,
                    )
                )
                log_message = "租约过期，任务已取消"
                level = "warning"
            elif task.attempt < task.max_attempts:
                new_status = "pending"
                new_message = "执行租约已过期，任务已重新排队"
                statement = (
                    update(BackgroundTask)
                    .where(
                        BackgroundTask.id == task.id,
                        BackgroundTask.status == "running",
                        or_(
                            BackgroundTask.lease_expires_at.is_(None),
                            BackgroundTask.lease_expires_at < now,
                        ),
                    )
                    .values(
                        status="pending",
                        attempt=BackgroundTask.attempt + 1,
                        worker_id=None,
                        lease_expires_at=None,
                        heartbeat_at=None,
                        started_at=None,
                        error_code="lease_expired",
                        error_message=new_message,
                    )
                )
                log_message = "租约过期，任务重新排队"
                level = "warning"
            else:
                new_status = "failed"
                new_message = "执行租约已过期且已达到最大尝试次数"
                statement = (
                    update(BackgroundTask)
                    .where(
                        BackgroundTask.id == task.id,
                        BackgroundTask.status == "running",
                        or_(
                            BackgroundTask.lease_expires_at.is_(None),
                            BackgroundTask.lease_expires_at < now,
                        ),
                    )
                    .values(
                        status="failed",
                        finished_at=now,
                        worker_id=None,
                        lease_expires_at=None,
                        heartbeat_at=None,
                        error_code="lease_expired",
                        error_message=new_message,
                    )
                )
                log_message = "租约过期且达到最大尝试次数，任务失败"
                level = "error"
            result = session.execute(statement)
            if result.rowcount == 1:
                reconcile_document_task(
                    session,
                    task,
                    task_status=new_status,
                    error_message=new_message,
                    now=now,
                )
                reconcile_ai_task_for_background(
                    session,
                    task,
                    task_status=new_status,
                    error_message=new_message,
                    now=now,
                )
                session.add(
                    BackgroundTaskLog(
                        task_id=task.id,
                        level=level,
                        message=log_message,
                        details_json=json.dumps(
                            {"attempt": task.attempt, "max_attempts": task.max_attempts},
                            ensure_ascii=False,
                        ),
                    )
                )
                reclaimed += 1
        session.commit()
    return reclaimed
