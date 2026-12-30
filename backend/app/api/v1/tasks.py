"""Generic background task endpoints."""
from __future__ import annotations

import json

from fastapi import APIRouter, Depends, Query, Request
from fastapi.responses import FileResponse
from sqlalchemy.orm import Session

from app.api.deps import get_db
from app.core.errors import NotFoundError
from app.core.responses import success_response
from app.services.task_service import (
    cancel_task,
    get_task_detail,
    list_task_logs,
    list_tasks,
    retry_task,
)

router = APIRouter(tags=["tasks"])


@router.get("/tasks")
def tasks_list(
    request: Request,
    status: str | None = None,
    task_type: str | None = None,
    related_entity_type: str | None = None,
    related_entity_id: str | None = None,
    from_ts: int | None = Query(default=None, alias="from"),
    to_ts: int | None = Query(default=None, alias="to"),
    page: int = Query(default=1, ge=1),
    page_size: int = Query(default=20, ge=1, le=200),
    session: Session = Depends(get_db),
):
    items, total = list_tasks(
        session,
        status=status,
        task_type=task_type,
        related_entity_type=related_entity_type,
        related_entity_id=related_entity_id,
        from_ts=from_ts,
        to_ts=to_ts,
        page=page,
        page_size=page_size,
    )
    return success_response(
        request,
        {"items": items, "total": total, "page": page, "page_size": page_size},
    )


@router.get("/tasks/{task_id}")
def task_detail(request: Request, task_id: str, session: Session = Depends(get_db)):
    return success_response(request, get_task_detail(session, task_id))


@router.get("/tasks/{task_id}/logs")
def task_logs(request: Request, task_id: str, session: Session = Depends(get_db)):
    return success_response(request, {"items": list_task_logs(session, task_id)})


@router.post("/tasks/{task_id}/cancel")
def task_cancel(request: Request, task_id: str, session: Session = Depends(get_db)):
    from app.services.task_service import serialize_task

    task = cancel_task(session, task_id)
    return success_response(request, serialize_task(task))


@router.post("/tasks/{task_id}/retry")
def task_retry(request: Request, task_id: str, session: Session = Depends(get_db)):
    task = retry_task(session, task_id)
    return success_response(
        request,
        {
            "task_id": task.id,
            "retry_of_task_id": task.retry_of_task_id,
            "status": task.status,
        },
        status_code=202,
    )


@router.get("/tasks/{task_id}/download")
def task_download(request: Request, task_id: str, session: Session = Depends(get_db)):
    from app.services.task_service import get_task_or_404

    task = get_task_or_404(session, task_id)
    if task.task_type != "question_export" or not task.result_json:
        raise NotFoundError("该任务没有可下载的结果文件")
    try:
        result = json.loads(task.result_json)
    except (TypeError, ValueError):
        raise NotFoundError("该任务没有可下载的结果文件")
    relative = result.get("file_path") if isinstance(result, dict) else None
    if not isinstance(relative, str) or not relative:
        raise NotFoundError("该任务没有可下载的结果文件")
    exports = request.app.state.settings.exports_dir.resolve()
    path = (exports / relative).resolve()
    if not path.is_relative_to(exports) or not path.is_file():
        raise NotFoundError("导出文件不存在")
    return FileResponse(
        path,
        filename=str(result.get("file_name") or path.name),
        media_type="application/octet-stream",
    )
