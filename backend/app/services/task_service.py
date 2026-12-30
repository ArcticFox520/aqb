"""Query, cancel and retry background tasks."""
from __future__ import annotations

import json
from typing import Any

from sqlalchemy import func, select, update
from sqlalchemy.orm import Session

from app.core.errors import ConflictError, NotFoundError
from app.db.base import now_ms
from app.models import AiTask, BackgroundTask, BackgroundTaskLog, Document
from app.services.ai_task_service import reconcile_ai_task_for_background
from app.services.document_state import reconcile_document_task


def _parse(raw: str | None) -> Any:
    if raw is None:
        return None
    try:
        return json.loads(raw)
    except json.JSONDecodeError:
        return None


def serialize_task(
    task: BackgroundTask, *, detail: bool = False, ai_task_id: str | None = None
) -> dict[str, Any]:
    data: dict[str, Any] = {
        "id": task.id,
        "task_type": task.task_type,
        "status": task.status,
        "progress": task.progress,
        "attempt": task.attempt,
        "max_attempts": task.max_attempts,
        "priority": task.priority,
        "related_entity_type": task.related_entity_type,
        "related_entity_id": task.related_entity_id,
        "created_at": task.created_at,
        "started_at": task.started_at,
        "finished_at": task.finished_at,
        "error_code": task.error_code,
        "error_message": task.error_message,
        "retry_of_task_id": task.retry_of_task_id,
        "worker_id": task.worker_id,
        "cancel_requested": bool(task.cancel_requested),
        "updated_at": task.updated_at,
    }
    if detail:
        data["payload"] = _parse(task.payload_json) or {}
        data["result"] = _parse(task.result_json)
        data["ai_task_id"] = ai_task_id
    return data


def get_task_or_404(session: Session, task_id: str) -> BackgroundTask:
    task = session.get(BackgroundTask, task_id)
    if task is None:
        raise NotFoundError("任务不存在")
    return task


def get_task_detail(session: Session, task_id: str) -> dict[str, Any]:
    task = get_task_or_404(session, task_id)
    ai_task_id = session.scalar(
        select(AiTask.id).where(AiTask.background_task_id == task.id).limit(1)
    )
    return serialize_task(task, detail=True, ai_task_id=ai_task_id)


def list_tasks(
    session: Session,
    *,
    status: str | None = None,
    task_type: str | None = None,
    related_entity_type: str | None = None,
    related_entity_id: str | None = None,
    from_ts: int | None = None,
    to_ts: int | None = None,
    page: int = 1,
    page_size: int = 20,
) -> tuple[list[dict[str, Any]], int]:
    conditions = []
    if status:
        conditions.append(BackgroundTask.status == status)
    if task_type:
        conditions.append(BackgroundTask.task_type == task_type)
    if related_entity_type:
        conditions.append(BackgroundTask.related_entity_type == related_entity_type)
    if related_entity_id:
        conditions.append(BackgroundTask.related_entity_id == related_entity_id)
    if from_ts is not None:
        conditions.append(BackgroundTask.created_at >= from_ts)
    if to_ts is not None:
        conditions.append(BackgroundTask.created_at <= to_ts)

    total = int(
        session.scalar(select(func.count()).select_from(BackgroundTask).where(*conditions)) or 0
    )
    tasks = session.scalars(
        select(BackgroundTask)
        .where(*conditions)
        .order_by(BackgroundTask.created_at.desc(), BackgroundTask.id.desc())
        .offset((page - 1) * page_size)
        .limit(page_size)
    ).all()
    return [serialize_task(task) for task in tasks], total


def list_task_logs(session: Session, task_id: str) -> list[dict[str, Any]]:
    get_task_or_404(session, task_id)
    logs = session.scalars(
        select(BackgroundTaskLog)
        .where(BackgroundTaskLog.task_id == task_id)
        .order_by(BackgroundTaskLog.created_at, BackgroundTaskLog.id)
    ).all()
    return [
        {
            "id": log.id,
            "level": log.level,
            "message": log.message,
            "details": _parse(log.details_json),
            "created_at": log.created_at,
        }
        for log in logs
    ]


def cancel_task(session: Session, task_id: str) -> BackgroundTask:
    # Cancel is a standalone command; discard any stale read snapshot so the
    # conditional updates below observe the current task state.
    session.rollback()
    now = now_ms()
    for _ in range(3):
        result = session.execute(
            update(BackgroundTask)
            .where(
                BackgroundTask.id == task_id,
                BackgroundTask.status == "pending",
            )
            .values(
                status="cancelled",
                finished_at=now,
                error_code="cancelled",
                error_message="任务已取消",
            )
        )
        if result.rowcount == 1:
            task = session.get(BackgroundTask, task_id)
            if task is not None:
                reconcile_document_task(
                    session,
                    task,
                    task_status="cancelled",
                    error_message="任务已取消",
                    now=now,
                )
                reconcile_ai_task_for_background(
                    session,
                    task,
                    task_status="cancelled",
                    error_message="任务已取消",
                    now=now,
                )
            session.add(
                BackgroundTaskLog(task_id=task_id, level="warning", message="任务已取消")
            )
            session.commit()
            return session.get(BackgroundTask, task_id, populate_existing=True)
        session.rollback()

        status = session.scalar(
            select(BackgroundTask.status).where(BackgroundTask.id == task_id)
        )
        if status is None:
            raise NotFoundError("任务不存在")
        if status == "running":
            result = session.execute(
                update(BackgroundTask)
                .where(
                    BackgroundTask.id == task_id,
                    BackgroundTask.status == "running",
                )
                .values(cancel_requested=1)
            )
            if result.rowcount == 1:
                session.add(
                    BackgroundTaskLog(
                        task_id=task_id,
                        level="info",
                        message="已请求取消运行中的任务",
                    )
                )
                session.commit()
                return session.get(BackgroundTask, task_id, populate_existing=True)
            session.rollback()
            continue
        raise ConflictError("任务已结束，不能取消", data={"status": status})
    raise ConflictError("任务状态正在变化，请稍后重试")


def retry_task(session: Session, task_id: str) -> BackgroundTask:
    old = get_task_or_404(session, task_id)
    if old.status not in {"failed", "cancelled"}:
        raise ConflictError(
            "只有失败或已取消的任务可以重试", data={"status": old.status}
        )
    document = None
    if old.related_entity_type == "document" and old.task_type in {"document_parse", "ocr"}:
        document = (
            session.get(Document, old.related_entity_id)
            if old.related_entity_id
            else None
        )
        if document is None or document.deleted_at is not None:
            raise ConflictError("资料不存在或已删除，不能重试", data={"task_id": old.id})
        if document.latest_task_id != old.id:
            raise ConflictError(
                "该资料已有更新的任务，请使用资料解析接口重试",
                data={"latest_task_id": document.latest_task_id},
            )
    old_ai = session.scalar(
        select(AiTask).where(AiTask.background_task_id == old.id)
    )
    if old_ai is not None:
        new_ai = AiTask(
            task_type=old_ai.task_type,
            status="pending",
            provider_id=old_ai.provider_id,
            model_id=old_ai.model_id,
            provider_name=old_ai.provider_name,
            model_name=old_ai.model_name,
            document_id=old_ai.document_id,
            related_entity_type=old_ai.related_entity_type,
            related_entity_id=old_ai.related_entity_id,
            params_json=old_ai.params_json,
            result_count=0,
        )
        session.add(new_ai)
        session.flush()
        old_payload = _parse(old.payload_json) or {}
        old_payload.pop("ai_task_id", None)
        new = BackgroundTask(
            task_type=old.task_type,
            payload_json=json.dumps(
                {"ai_task_id": new_ai.id, **old_payload},
                ensure_ascii=False,
            ),
            related_entity_type="ai_task",
            related_entity_id=new_ai.id,
            priority=old.priority,
            max_attempts=old.max_attempts,
            timeout_seconds=old.timeout_seconds,
            retry_of_task_id=old.id,
        )
        session.add(new)
        session.flush()
        new_ai.background_task_id = new.id
        session.add(
            BackgroundTaskLog(
                task_id=old.id,
                level="info",
                message="已创建重试任务",
                details_json=json.dumps(
                    {"new_task_id": new.id, "new_ai_task_id": new_ai.id},
                    ensure_ascii=False,
                ),
            )
        )
        session.commit()
        return new
    new = BackgroundTask(
        task_type=old.task_type,
        payload_json=old.payload_json,
        related_entity_type=old.related_entity_type,
        related_entity_id=old.related_entity_id,
        priority=old.priority,
        max_attempts=old.max_attempts,
        timeout_seconds=old.timeout_seconds,
        retry_of_task_id=old.id,
    )
    session.add(new)
    session.flush()
    if document is not None:
        document.latest_task_id = new.id
        document.status = "queued"
        document.error_message = None
        document.parse_started_at = None
        document.parse_finished_at = None
    session.add(
        BackgroundTaskLog(
            task_id=old.id,
            level="info",
            message="已创建重试任务",
            details_json=json.dumps({"new_task_id": new.id}),
        )
    )
    session.commit()
    return new
