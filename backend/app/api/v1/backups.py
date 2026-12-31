"""Backup list/create/download/delete endpoints."""
from __future__ import annotations

from fastapi import APIRouter, Depends, Query, Request
from fastapi.responses import FileResponse
from pydantic import BaseModel
from sqlalchemy.orm import Session

from app.api.deps import get_db
from app.core.errors import BusinessValidationError, ConflictError, NotFoundError
from app.core.responses import success_response
from app.services import backup_service

router = APIRouter(tags=["backups"])


class BackupCreateRequest(BaseModel):
    include_uploads: bool | None = None
    note: str = ""


class BackupRestoreRequest(BaseModel):
    confirm: bool = False
    restore_uploads: bool = False


@router.get("/backups")
def list_backups(
    request: Request,
    page: int = Query(default=1, ge=1),
    page_size: int = Query(default=20, ge=1, le=200),
    session: Session = Depends(get_db),
):
    return success_response(
        request, backup_service.list_backups(session, page=page, page_size=page_size)
    )


@router.get("/backups/{backup_id}")
def get_backup(
    request: Request, backup_id: str, session: Session = Depends(get_db)
):
    record = backup_service.get_backup_or_404(session, backup_id)
    return success_response(request, backup_service.serialize_backup(record))


@router.post("/backups", status_code=202)
def create_backup(
    request: Request,
    payload: BackupCreateRequest | None = None,
):
    payload = payload or BackupCreateRequest()
    data = backup_service.create_backup_task(
        request.app.state.session_factory,
        include_uploads=payload.include_uploads,
        note=payload.note,
        backup_type="manual",
    )
    return success_response(request, data, status_code=202)


@router.get("/backups/{backup_id}/download")
def download_backup(
    request: Request, backup_id: str, session: Session = Depends(get_db)
):
    record = backup_service.get_backup_or_404(session, backup_id)
    if record.deleted_at is not None:
        raise NotFoundError("备份文件不存在")
    if record.status != "succeeded":
        raise ConflictError("备份尚未完成", data={"status": record.status})
    path = backup_service.safe_backup_path(request.app.state.settings, record)
    if not path.is_file():
        raise NotFoundError("备份文件不存在")
    return FileResponse(
        path,
        filename=record.filename,
        media_type="application/zip",
    )


@router.delete("/backups/{backup_id}")
def delete_backup(
    request: Request, backup_id: str, session: Session = Depends(get_db)
):
    record = backup_service.get_backup_or_404(session, backup_id)
    record = backup_service.delete_backup(
        session, request.app.state.settings, record
    )
    return success_response(request, backup_service.serialize_backup(record))


@router.post("/backups/{backup_id}/restore")
def restore_backup(
    request: Request,
    backup_id: str,
    payload: BackupRestoreRequest,
):
    if not payload.confirm:
        raise BusinessValidationError("恢复会覆盖当前数据，必须明确确认")
    cache = getattr(request.app.state, "settings_cache", None)
    try:
        data = backup_service.restore_backup(
            request.app.state.session_factory,
            request.app.state.settings,
            request.app.state.engine,
            backup_id,
            restore_uploads=payload.restore_uploads,
        )
    finally:
        if cache is not None:
            cache.invalidate()
    return success_response(request, data)
