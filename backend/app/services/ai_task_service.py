"""AI task records, serialization, logs and usage summaries."""
from __future__ import annotations

import json
from typing import Any

from sqlalchemy import func, select, update
from sqlalchemy.orm import Session

from app.core.errors import NotFoundError
from app.db.base import now_ms
from app.models import (
    AiTask,
    AiTaskLog,
    AiUsageLog,
    BackgroundTask,
    BackgroundTaskLog,
)
from app.workers.context import PermanentTaskError, TaskCancelled, TaskContext


def _parse(raw: str | None) -> Any:
    if not raw:
        return None
    try:
        return json.loads(raw)
    except (TypeError, ValueError):
        return None


def serialize_ai_task(task: AiTask, *, detail: bool = False) -> dict[str, Any]:
    data: dict[str, Any] = {
        "id": task.id,
        "task_type": task.task_type,
        "status": task.status,
        "provider_id": task.provider_id,
        "model_id": task.model_id,
        "provider_name": task.provider_name,
        "model_name": task.model_name,
        "background_task_id": task.background_task_id,
        "document_id": task.document_id,
        "related_entity_type": task.related_entity_type,
        "related_entity_id": task.related_entity_id,
        "result_count": task.result_count,
        "error_code": task.error_code,
        "error_message": task.error_message,
        "created_at": task.created_at,
        "started_at": task.started_at,
        "finished_at": task.finished_at,
        "updated_at": task.updated_at,
    }
    if detail:
        data["params"] = _parse(task.params_json)
        data["result"] = _parse(task.result_json)
        data["params_json"] = task.params_json
        data["result_json"] = task.result_json
    return data


def get_ai_task_or_404(session: Session, task_id: str) -> AiTask:
    task = session.get(AiTask, task_id)
    if task is None:
        raise NotFoundError("AI 任务不存在")
    return task


def create_ai_task(
    session: Session,
    *,
    task_type: str,
    payload: dict[str, Any],
    provider: Any,
    model: Any,
    document_id: str | None = None,
    related_entity_type: str | None = None,
    related_entity_id: str | None = None,
    max_attempts: int = 1,
) -> tuple[BackgroundTask, AiTask]:
    now = now_ms()
    ai_task = AiTask(
        task_type=task_type,
        status="pending",
        provider_id=provider.id,
        model_id=model.id,
        provider_name=provider.name,
        model_name=model.model_name,
        document_id=document_id,
        related_entity_type=related_entity_type,
        related_entity_id=related_entity_id,
        params_json=json.dumps(payload, ensure_ascii=False),
        result_count=0,
        created_at=now,
        updated_at=now,
    )
    session.add(ai_task)
    session.flush()
    background = BackgroundTask(
        task_type=task_type,
        status="pending",
        payload_json=json.dumps(
            {"ai_task_id": ai_task.id, **payload}, ensure_ascii=False
        ),
        related_entity_type="ai_task",
        related_entity_id=ai_task.id,
        max_attempts=max(1, int(max_attempts)),
        created_at=now,
        updated_at=now,
    )
    session.add(background)
    session.flush()
    ai_task.background_task_id = background.id
    session.commit()
    return background, ai_task


def list_ai_tasks(
    session: Session,
    *,
    task_type: str | None = None,
    status: str | None = None,
    document_id: str | None = None,
    related_entity_type: str | None = None,
    related_entity_id: str | None = None,
    from_ts: int | None = None,
    to_ts: int | None = None,
    page: int = 1,
    page_size: int = 20,
) -> tuple[list[AiTask], int]:
    conditions = []
    if task_type:
        conditions.append(AiTask.task_type == task_type)
    if status:
        conditions.append(AiTask.status == status)
    if document_id:
        conditions.append(AiTask.document_id == document_id)
    if related_entity_type:
        conditions.append(AiTask.related_entity_type == related_entity_type)
    if related_entity_id:
        conditions.append(AiTask.related_entity_id == related_entity_id)
    if from_ts is not None:
        conditions.append(AiTask.created_at >= from_ts)
    if to_ts is not None:
        conditions.append(AiTask.created_at <= to_ts)
    total = int(
        session.scalar(select(func.count()).select_from(AiTask).where(*conditions)) or 0
    )
    rows = list(
        session.scalars(
            select(AiTask)
            .where(*conditions)
            .order_by(AiTask.created_at.desc(), AiTask.id.desc())
            .offset((page - 1) * page_size)
            .limit(page_size)
        ).all()
    )
    return rows, total


def list_ai_task_logs(
    session: Session, task_id: str, *, page: int = 1, page_size: int = 100
) -> tuple[list[dict[str, Any]], int]:
    get_ai_task_or_404(session, task_id)
    total = int(
        session.scalar(
            select(func.count())
            .select_from(AiTaskLog)
            .where(AiTaskLog.ai_task_id == task_id)
        )
        or 0
    )
    rows = list(
        session.scalars(
            select(AiTaskLog)
            .where(AiTaskLog.ai_task_id == task_id)
            .order_by(AiTaskLog.created_at, AiTaskLog.id)
            .offset((page - 1) * page_size)
            .limit(page_size)
        ).all()
    )
    return [
        {
            "id": row.id,
            "level": row.level,
            "message": row.message,
            "details": _parse(row.details_json),
            "details_json": row.details_json,
            "created_at": row.created_at,
        }
        for row in rows
    ], total


def _usage_conditions(
    provider_id: str | None,
    model_id: str | None,
    request_type: str | None,
    status: str | None,
    from_ts: int | None,
    to_ts: int | None,
) -> list[Any]:
    conditions = []
    if provider_id:
        conditions.append(AiUsageLog.provider_id == provider_id)
    if model_id:
        conditions.append(AiUsageLog.model_id == model_id)
    if request_type:
        conditions.append(AiUsageLog.request_type == request_type)
    if status:
        conditions.append(AiUsageLog.status == status)
    if from_ts is not None:
        conditions.append(AiUsageLog.request_at >= from_ts)
    if to_ts is not None:
        conditions.append(AiUsageLog.request_at <= to_ts)
    return conditions


def list_ai_usage(
    session: Session,
    *,
    provider_id: str | None = None,
    model_id: str | None = None,
    request_type: str | None = None,
    status: str | None = None,
    from_ts: int | None = None,
    to_ts: int | None = None,
    page: int = 1,
    page_size: int = 20,
) -> dict[str, Any]:
    conditions = _usage_conditions(
        provider_id, model_id, request_type, status, from_ts, to_ts
    )
    total = int(
        session.scalar(
            select(func.count()).select_from(AiUsageLog).where(*conditions)
        )
        or 0
    )
    rows = list(
        session.scalars(
            select(AiUsageLog)
            .where(*conditions)
            .order_by(AiUsageLog.request_at.desc(), AiUsageLog.id.desc())
            .offset((page - 1) * page_size)
            .limit(page_size)
        ).all()
    )
    summary = session.execute(
        select(
            func.count(AiUsageLog.id),
            func.sum(
                func.iif(AiUsageLog.status == "success", 1, 0)
            ),
            func.sum(
                func.iif(AiUsageLog.status == "error", 1, 0)
            ),
            func.coalesce(func.sum(AiUsageLog.prompt_tokens), 0),
            func.coalesce(func.sum(AiUsageLog.completion_tokens), 0),
            func.coalesce(func.sum(AiUsageLog.total_tokens), 0),
            func.avg(AiUsageLog.latency_ms),
        ).where(*conditions)
    ).one()
    return {
        "items": [
            {
                "id": row.id,
                "ai_task_id": row.ai_task_id,
                "provider_id": row.provider_id,
                "model_id": row.model_id,
                "provider_name": row.provider_name,
                "model_name": row.model_name,
                "request_type": row.request_type,
                "status": row.status,
                "request_at": row.request_at,
                "response_at": row.response_at,
                "latency_ms": row.latency_ms,
                "http_status": row.http_status,
                "prompt_tokens": row.prompt_tokens,
                "completion_tokens": row.completion_tokens,
                "total_tokens": row.total_tokens,
                "error_code": row.error_code,
                "error_message": row.error_message,
                "related_entity_type": row.related_entity_type,
                "related_entity_id": row.related_entity_id,
                "created_at": row.created_at,
            }
            for row in rows
        ],
        "total": total,
        "page": page,
        "page_size": page_size,
        "summary": {
            "requests": int(summary[0] or 0),
            "success": int(summary[1] or 0),
            "errors": int(summary[2] or 0),
            "prompt_tokens": int(summary[3] or 0),
            "completion_tokens": int(summary[4] or 0),
            "total_tokens": int(summary[5] or 0),
            "avg_latency_ms": float(summary[6]) if summary[6] is not None else None,
        },
    }


def log_ai_task(
    ctx: TaskContext,
    ai_task_id: str,
    level: str,
    message: str,
    details: Any = None,
) -> None:
    ctx.log(level, message, details)
    with ctx.session_factory() as session:
        session.add(
            AiTaskLog(
                ai_task_id=ai_task_id,
                level=level if level in {"debug", "info", "warning", "error"} else "info",
                message=message,
                details_json=json.dumps(details, ensure_ascii=False)
                if details is not None
                else None,
            )
        )
        session.commit()


def _guard(
    session: Session,
    ctx: TaskContext,
    now: int,
    *,
    require_no_cancel: bool = False,
) -> bool:
    conditions = [
        BackgroundTask.id == ctx.task_id,
        BackgroundTask.status == "running",
        BackgroundTask.worker_id == ctx.worker_id,
        BackgroundTask.attempt == ctx.attempt,
    ]
    if require_no_cancel:
        conditions.append(BackgroundTask.cancel_requested == 0)
    result = session.execute(
        update(BackgroundTask).where(*conditions).values(updated_at=now)
    )
    return result.rowcount == 1


def begin_ai_task(ctx: TaskContext, ai_task_id: str) -> AiTask:
    now = now_ms()
    with ctx.session_factory() as session:
        if not _guard(session, ctx, now):
            session.rollback()
            raise TaskCancelled()
        task = session.get(AiTask, ai_task_id)
        if task is None or task.background_task_id != ctx.task_id:
            session.rollback()
            raise PermanentTaskError("AI 任务记录不存在或与后台任务不匹配")
        task.status = "running"
        task.started_at = now
        task.finished_at = None
        task.error_code = None
        task.error_message = None
        task.updated_at = now
        session.commit()
        return task


def finish_ai_task(
    ctx: TaskContext,
    ai_task_id: str,
    *,
    status: str,
    result: dict[str, Any] | None = None,
    result_count: int = 0,
    error_code: str | None = None,
    error_message: str | None = None,
) -> bool:
    now = now_ms()
    with ctx.session_factory() as session:
        if not _guard(
            session,
            ctx,
            now,
            require_no_cancel=status in {"succeeded", "partial"},
        ):
            session.rollback()
            return False
        task = session.get(AiTask, ai_task_id)
        if task is None or task.background_task_id != ctx.task_id:
            session.rollback()
            return False
        task.status = status
        task.finished_at = now
        task.result_json = json.dumps(result or {}, ensure_ascii=False)
        task.result_count = int(result_count or 0)
        task.error_code = error_code
        task.error_message = error_message
        task.updated_at = now
        session.commit()
        return True


def reconcile_ai_task_for_background(
    session: Session,
    background: BackgroundTask,
    *,
    task_status: str,
    error_message: str | None,
    now: int,
) -> None:
    task = session.scalar(
        select(AiTask).where(AiTask.background_task_id == background.id)
    )
    if task is None:
        return
    if task_status == "pending":
        task.status = "pending"
        task.started_at = None
        task.finished_at = None
        task.error_code = None
        task.error_message = None
    elif task_status in {"failed", "cancelled"}:
        task.status = task_status
        task.finished_at = now
        task.error_code = "cancelled" if task_status == "cancelled" else "failed"
        task.error_message = error_message or (
            "任务已取消" if task_status == "cancelled" else "任务失败"
        )
    else:
        return
    task.updated_at = now
