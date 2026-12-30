"""Reconcile a document's visible state when its background task changes outside the handler."""
from __future__ import annotations

from typing import Any

from sqlalchemy import select
from sqlalchemy.orm import Session

from app.models import BackgroundTask, Document, DocumentPage

DOCUMENT_TASK_TYPES = ("document_parse", "ocr")


def summarize_pages(rows: list[DocumentPage], total_pages: int) -> dict[str, Any]:
    parsed = sum(1 for row in rows if row.status == "succeeded")
    failed_rows = [row for row in rows if row.status == "failed"]
    pending = max(0, total_pages - parsed - len(failed_rows))
    ocr_count = sum(
        1 for row in rows if row.status == "succeeded" and row.extraction_method == "ocr"
    )
    if total_pages <= 0:
        status = "failed"
        message = "没有可解析的页面"
    elif not failed_rows and pending == 0:
        status = "parsed"
        message = None
    elif parsed > 0:
        status = "partially_parsed"
        if failed_rows:
            first = failed_rows[0].error_message or "未知错误"
            message = f"{len(failed_rows)} 页解析失败: {first}"
        else:
            message = f"{pending} 页尚未解析"
    else:
        status = "failed"
        if failed_rows:
            message = f"{len(failed_rows)} 页解析失败: {failed_rows[0].error_message or '未知错误'}"
        else:
            message = f"{pending} 页尚未解析"
    return {
        "status": status,
        "page_count": total_pages,
        "parsed_page_count": parsed,
        "ocr_page_count": ocr_count,
        "failed_page_count": len(failed_rows),
        "pending_page_count": pending,
        "error_message": message,
        "failed_pages": [
            {"page_no": row.page_no, "error": row.error_message} for row in failed_rows
        ],
    }


def restore_document_from_pages(
    session: Session, document: Document, *, now: int
) -> dict[str, Any]:
    rows = list(
        session.scalars(
            select(DocumentPage)
            .where(DocumentPage.document_id == document.id)
            .order_by(DocumentPage.page_no)
        ).all()
    )
    total_pages = max(document.page_count or 0, len(rows))
    summary = summarize_pages(rows, total_pages)
    document.page_count = total_pages
    document.parsed_page_count = summary["parsed_page_count"]
    document.ocr_page_count = summary["ocr_page_count"]
    document.status = summary["status"]
    document.error_message = summary["error_message"]
    document.parse_finished_at = now
    document.updated_at = now
    return summary


def reconcile_document_task(
    session: Session,
    task: BackgroundTask,
    *,
    task_status: str,
    error_message: str | None,
    now: int,
) -> None:
    """Keep the document status coherent after non-handler task transitions."""
    if task.related_entity_type != "document" or task.task_type not in DOCUMENT_TASK_TYPES:
        return
    if not task.related_entity_id:
        return
    document = session.get(Document, task.related_entity_id)
    if (
        document is None
        or document.deleted_at is not None
        or document.latest_task_id != task.id
    ):
        return
    if task_status == "pending":
        document.status = "queued"
        document.parse_started_at = None
        document.parse_finished_at = None
        document.error_message = None
        document.updated_at = now
        return
    if task_status not in {"failed", "cancelled"}:
        return
    if task.task_type == "ocr":
        restore_document_from_pages(session, document, now=now)
        return
    document.status = task_status
    document.parse_finished_at = now
    document.error_message = error_message or (
        "任务已取消" if task_status == "cancelled" else "任务失败"
    )
    document.updated_at = now
