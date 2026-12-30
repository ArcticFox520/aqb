"""Document service: upload records, listing, deletion and parse task creation."""
from __future__ import annotations

import json
from typing import Any

from sqlalchemy import func, or_, select
from sqlalchemy.orm import Session

from app.core.errors import ConflictError, NotFoundError
from app.db.base import now_ms
from app.models import BackgroundTask, Document, QuestionBank
from app.services.document_upload import StoredUpload
from app.services.task_service import cancel_task, serialize_task

ACTIVE_TASK_STATUSES = ("pending", "running")
DOCUMENT_TASK_TYPES = ("document_parse", "ocr")


def get_document_or_404(session: Session, document_id: str) -> Document:
    document = session.get(Document, document_id)
    if document is None or document.deleted_at is not None:
        raise NotFoundError("资料不存在")
    return document


def _parse_json(raw: str | None) -> Any:
    if raw is None:
        return None
    try:
        return json.loads(raw)
    except json.JSONDecodeError:
        return None


def serialize_document(
    document: Document,
    *,
    latest_task: BackgroundTask | None = None,
    detail: bool = False,
) -> dict[str, Any]:
    data: dict[str, Any] = {
        "id": document.id,
        "bank_id": document.bank_id,
        "title": document.title,
        "original_filename": document.original_filename,
        "file_ext": document.file_ext,
        "mime_type": document.mime_type,
        "size_bytes": document.size_bytes,
        "status": document.status,
        "page_count": document.page_count,
        "parsed_page_count": document.parsed_page_count,
        "ocr_page_count": document.ocr_page_count,
        "error_message": document.error_message,
        "latest_task_id": document.latest_task_id,
        "parse_started_at": document.parse_started_at,
        "parse_finished_at": document.parse_finished_at,
        "created_at": document.created_at,
        "updated_at": document.updated_at,
    }
    if detail:
        data["sha256"] = document.sha256
        data["parse_config"] = _parse_json(document.parse_config_json)
        data["latest_task"] = serialize_task(latest_task) if latest_task else None
    return data


def list_documents(
    session: Session,
    *,
    status: str | None = None,
    bank_id: str | None = None,
    q: str | None = None,
    from_ts: int | None = None,
    to_ts: int | None = None,
    page: int = 1,
    page_size: int = 20,
) -> tuple[list[Document], int]:
    conditions = [Document.deleted_at.is_(None)]
    if status:
        conditions.append(Document.status == status)
    if bank_id:
        conditions.append(Document.bank_id == bank_id)
    if q:
        escaped = q.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_")
        pattern = f"%{escaped}%"
        conditions.append(
            or_(
                Document.title.ilike(pattern, escape="\\"),
                Document.original_filename.ilike(pattern, escape="\\"),
            )
        )
    if from_ts is not None:
        conditions.append(Document.created_at >= from_ts)
    if to_ts is not None:
        conditions.append(Document.created_at <= to_ts)

    total = int(
        session.scalar(select(func.count()).select_from(Document).where(*conditions)) or 0
    )
    documents = session.scalars(
        select(Document)
        .where(*conditions)
        .order_by(Document.created_at.desc(), Document.id.desc())
        .offset((page - 1) * page_size)
        .limit(page_size)
    ).all()
    return list(documents), total


def get_document_detail(session: Session, document_id: str) -> dict[str, Any]:
    document = get_document_or_404(session, document_id)
    latest_task = (
        session.get(BackgroundTask, document.latest_task_id)
        if document.latest_task_id
        else None
    )
    return serialize_document(document, detail=True, latest_task=latest_task)


def active_document_tasks(session: Session, document_id: str) -> list[BackgroundTask]:
    return list(
        session.scalars(
            select(BackgroundTask)
            .where(
                BackgroundTask.related_entity_type == "document",
                BackgroundTask.related_entity_id == document_id,
                BackgroundTask.task_type.in_(DOCUMENT_TASK_TYPES),
                BackgroundTask.status.in_(ACTIVE_TASK_STATUSES),
            )
            .order_by(BackgroundTask.created_at, BackgroundTask.id)
        ).all()
    )


def create_document_task(
    session: Session,
    document: Document,
    *,
    task_type: str,
    config: dict[str, Any],
) -> BackgroundTask:
    if task_type not in DOCUMENT_TASK_TYPES:
        raise ValueError(f"unsupported document task: {task_type}")
    task = BackgroundTask(
        task_type=task_type,
        status="pending",
        payload_json=json.dumps(
            {"document_id": document.id, **config}, ensure_ascii=False
        ),
        related_entity_type="document",
        related_entity_id=document.id,
    )
    session.add(task)
    session.flush()
    document.latest_task_id = task.id
    document.status = "queued"
    document.parse_config_json = json.dumps(config, ensure_ascii=False)
    document.error_message = None
    document.parse_started_at = None
    document.parse_finished_at = None
    document.updated_at = now_ms()
    return task


def create_document_from_upload(
    session: Session,
    stored: StoredUpload,
    *,
    title: str | None,
    bank_id: str | None,
    auto_parse: bool,
    ocr_languages: str,
) -> tuple[Document, BackgroundTask | None]:
    clean_bank_id = bank_id.strip() if isinstance(bank_id, str) else None
    if clean_bank_id:
        bank = session.get(QuestionBank, clean_bank_id)
        if bank is None or bank.deleted_at is not None:
            raise NotFoundError("题库不存在")
    else:
        clean_bank_id = None

    if title and title.strip():
        clean_title = title.strip()[:255]
    else:
        clean_title = (stored.original_filename.rsplit(".", 1)[0] or stored.original_filename)[:255]
        if not clean_title:
            clean_title = "未命名资料"

    document = Document(
        bank_id=clean_bank_id,
        title=clean_title,
        original_filename=stored.original_filename,
        stored_filename=stored.stored_filename,
        relative_path=stored.relative_path,
        file_ext=stored.file_ext,
        mime_type=stored.mime_type,
        size_bytes=stored.size_bytes,
        sha256=stored.sha256,
        status="uploaded",
    )
    session.add(document)
    session.flush()

    task: BackgroundTask | None = None
    if auto_parse:
        task = create_document_task(
            session,
            document,
            task_type="document_parse",
            config={
                "force": False,
                "force_ocr": False,
                "pages": None,
                "ocr_languages": ocr_languages,
            },
        )
    try:
        session.commit()
    except Exception:
        session.rollback()
        raise
    return document, task


def delete_document(session: Session, document_id: str) -> None:
    document = get_document_or_404(session, document_id)
    active_tasks = active_document_tasks(session, document_id)
    for task in active_tasks:
        try:
            cancel_task(session, task.id)
        except ConflictError:
            pass
    session.expire_all()
    document = get_document_or_404(session, document_id)
    document.deleted_at = now_ms()
    if document.status in {"queued", "parsing"}:
        document.status = "cancelled"
    session.commit()
