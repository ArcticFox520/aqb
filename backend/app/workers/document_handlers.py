"""Background handlers for document parsing and page re-OCR."""
from __future__ import annotations

import logging
import shutil
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from sqlalchemy import delete, select, update
from sqlalchemy.orm import Session

from app.core.config import Settings
from app.core.settings_defs import DEFAULT_SETTINGS
from app.db.base import now_ms
from app.document_parser.ocr import OCRResult, OCRService
from app.document_parser.pipeline import parse_document
from app.document_parser.types import (
    DocumentParseError,
    ParseOptions,
    ParseOutcome,
    ParsedPage,
)
from app.models import BackgroundTask, Document, DocumentPage
from app.services.settings_service import get_settings_map
from app.workers.context import (
    PermanentTaskError,
    TaskCancelled,
    TaskContext,
    TaskResult,
)
from app.workers.registry import HandlerRegistry

logger = logging.getLogger("aqb.workers.document")

MAX_PARSE_SECONDS = 30 * 60
MAX_OCR_SECONDS = 30 * 60


@dataclass(frozen=True)
class _DocumentSnapshot:
    id: str
    file_ext: str
    relative_path: str


@dataclass(frozen=True)
class _OCRPageInput:
    id: str
    page_no: int
    image_relative_path: str


def _settings_map(session_factory) -> dict[str, Any]:
    with session_factory() as session:
        try:
            return get_settings_map(session)
        except Exception:
            logger.exception("could not load settings map for document task")
            return dict(DEFAULT_SETTINGS)


def _upload_path(settings: Settings, relative_path: str) -> Path | None:
    base = settings.uploads_dir.resolve()
    path = (base / relative_path).resolve()
    if not path.is_relative_to(base):
        return None
    return path


def _owns_task(
    session: Session, ctx: TaskContext, now: int, *, require_no_cancel: bool = False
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


def _begin_task(ctx: TaskContext, document_id: str) -> _DocumentSnapshot:
    now = now_ms()
    with ctx.session_factory() as session:
        if not _owns_task(session, ctx, now):
            session.rollback()
            raise TaskCancelled()
        result = session.execute(
            update(Document)
            .where(
                Document.id == document_id,
                Document.latest_task_id == ctx.task_id,
                Document.deleted_at.is_(None),
            )
            .values(
                status="parsing",
                parse_started_at=now,
                parse_finished_at=None,
                error_message=None,
                updated_at=now,
            )
        )
        if result.rowcount != 1:
            session.rollback()
            raise TaskCancelled()
        document = session.get(Document, document_id)
        if document is None:
            session.rollback()
            raise TaskCancelled()
        snapshot = _DocumentSnapshot(
            id=document.id,
            file_ext=document.file_ext,
            relative_path=document.relative_path,
        )
        session.commit()
    return snapshot


def _mark_document_failed(ctx: TaskContext, message: str) -> None:
    now = now_ms()
    with ctx.session_factory() as session:
        if not _owns_task(session, ctx, now):
            session.rollback()
            return
        session.execute(
            update(Document)
            .where(
                Document.id == ctx.payload.get("document_id"),
                Document.latest_task_id == ctx.task_id,
                Document.deleted_at.is_(None),
            )
            .values(
                status="failed",
                parse_finished_at=now,
                error_message=message,
                updated_at=now,
            )
        )
        session.commit()


def _mark_document_cancelled(ctx: TaskContext) -> None:
    now = now_ms()
    with ctx.session_factory() as session:
        if not _owns_task(session, ctx, now):
            session.rollback()
            return
        session.execute(
            update(Document)
            .where(
                Document.id == ctx.payload.get("document_id"),
                Document.latest_task_id == ctx.task_id,
                Document.deleted_at.is_(None),
            )
            .values(
                status="cancelled",
                parse_finished_at=now,
                error_message="任务已取消",
                updated_at=now,
            )
        )
        session.commit()


def _task_dir_identity(name: str) -> tuple[str, int | None]:
    task_id, separator, suffix = name.rpartition("-")
    if separator and suffix.isdigit() and len(task_id) == 36:
        return task_id, int(suffix)
    return name, None


def _cleanup_page_dirs(ctx: TaskContext, settings: Settings, document_id: str) -> None:
    root = settings.pages_dir / document_id
    if not root.is_dir():
        return
    try:
        children = list(root.iterdir())
    except OSError:
        return
    candidates: list[tuple[Path, str, int | None]] = []
    with ctx.session_factory() as session:
        image_paths = [
            value
            for value in session.scalars(
                select(DocumentPage.image_relative_path).where(
                    DocumentPage.document_id == document_id
                )
            ).all()
            if value
        ]
        referenced: set[str] = set()
        for relative_path in image_paths:
            parts = Path(relative_path).parts
            if len(parts) >= 3 and parts[0] == "pages" and parts[1] == document_id:
                referenced.add(parts[2])
        for child in children:
            if child.is_dir() and child.name not in referenced:
                task_id, attempt = _task_dir_identity(child.name)
                candidates.append((child, task_id, attempt))
        task_ids = {task_id for _child, task_id, _attempt in candidates}
        task_states: dict[str, tuple[str, int]] = {}
        if task_ids:
            rows = session.scalars(
                select(BackgroundTask).where(BackgroundTask.id.in_(task_ids))
            ).all()
            task_states = {
                row.id: (row.status, row.attempt) for row in rows
            }
    for child, task_id, attempt in candidates:
        if task_id == ctx.task_id and attempt == ctx.attempt:
            shutil.rmtree(child, ignore_errors=True)
            continue
        state = task_states.get(task_id)
        if state is None:
            shutil.rmtree(child, ignore_errors=True)
            continue
        status, current_attempt = state
        if status in {"pending", "running"}:
            if attempt is not None and attempt < current_attempt:
                shutil.rmtree(child, ignore_errors=True)
            continue
        shutil.rmtree(child, ignore_errors=True)


def _parse_options(payload: dict[str, Any], settings_map: dict[str, Any]) -> ParseOptions:
    raw_pages = payload.get("pages")
    if raw_pages is None:
        pages = None
    elif isinstance(raw_pages, list):
        pages = [int(page) for page in raw_pages]
    else:
        raise ValueError("pages 必须是页面编号数组")
    languages = (
        payload.get("ocr_languages")
        or settings_map.get("ocr.languages")
        or DEFAULT_SETTINGS["ocr.languages"]
    )
    threshold = int(
        settings_map.get("ocr.text_threshold_chars", DEFAULT_SETTINGS["ocr.text_threshold_chars"])
    )
    max_side = int(
        settings_map.get("ocr.max_image_side", DEFAULT_SETTINGS["ocr.max_image_side"])
    )
    return ParseOptions(
        force_ocr=bool(payload.get("force_ocr", False)),
        pages=pages,
        ocr_languages=str(languages),
        text_threshold_chars=threshold,
        max_image_side=max_side,
        pdf_render_dpi=150,
    )


def _summarize_pages(rows: list[DocumentPage], total_pages: int) -> dict[str, Any]:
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


def _persist_parsed_pages(
    ctx: TaskContext,
    settings: Settings,
    outcome: ParseOutcome,
    *,
    full_parse: bool,
) -> dict[str, Any]:
    now = now_ms()
    with ctx.session_factory() as session:
        if not _owns_task(session, ctx, now, require_no_cancel=True):
            session.rollback()
            raise TaskCancelled()
        guard = session.execute(
            update(Document)
            .where(
                Document.id == ctx.payload["document_id"],
                Document.latest_task_id == ctx.task_id,
                Document.deleted_at.is_(None),
            )
            .values(updated_at=now)
        )
        if guard.rowcount != 1:
            session.rollback()
            raise TaskCancelled()
        if full_parse:
            session.execute(
                delete(DocumentPage).where(
                    DocumentPage.document_id == ctx.payload["document_id"]
                )
            )
        else:
            selected_numbers = [page.page_no for page in outcome.pages]
            if selected_numbers:
                session.execute(
                    delete(DocumentPage).where(
                        DocumentPage.document_id == ctx.payload["document_id"],
                        DocumentPage.page_no.in_(selected_numbers),
                    )
                )
        for parsed in outcome.pages:
            session.add(
                DocumentPage(
                    document_id=ctx.payload["document_id"],
                    page_no=parsed.page_no,
                    status=parsed.status,
                    extraction_method=parsed.extraction_method,
                    content_text=parsed.content_text,
                    ocr_confidence=parsed.ocr_confidence,
                    image_relative_path=parsed.image_relative_path,
                    width=parsed.width,
                    height=parsed.height,
                    char_count=parsed.char_count,
                    error_message=parsed.error_message,
                )
            )
        session.flush()
        existing_numbers = set(
            session.scalars(
                select(DocumentPage.page_no).where(
                    DocumentPage.document_id == ctx.payload["document_id"]
                )
            ).all()
        )
        for page_no in range(1, outcome.total_pages + 1):
            if page_no not in existing_numbers:
                session.add(
                    DocumentPage(
                        document_id=ctx.payload["document_id"],
                        page_no=page_no,
                        status="pending",
                    )
                )
        session.flush()
        rows = list(
            session.scalars(
                select(DocumentPage)
                .where(DocumentPage.document_id == ctx.payload["document_id"])
                .order_by(DocumentPage.page_no)
            ).all()
        )
        summary = _summarize_pages(rows, outcome.total_pages)
        document = session.get(Document, ctx.payload["document_id"])
        if document is None:
            session.rollback()
            raise TaskCancelled()
        document.page_count = summary["page_count"]
        document.parsed_page_count = summary["parsed_page_count"]
        document.ocr_page_count = summary["ocr_page_count"]
        document.status = summary["status"]
        document.error_message = summary["error_message"]
        document.parse_finished_at = now
        document.updated_at = now
        session.commit()
    return summary


def _log_page_failures(ctx: TaskContext, pages: list[ParsedPage]) -> None:
    failed = [page for page in pages if page.status == "failed"]
    if not failed:
        return
    ctx.log(
        "warning",
        f"{len(failed)} 页解析失败",
        {
            "pages": [page.page_no for page in failed],
            "errors": [page.error_message for page in failed],
        },
    )


def _task_result(outcome: ParseOutcome, summary: dict[str, Any]) -> TaskResult:
    failed = [page for page in outcome.pages if page.status == "failed"]
    if failed and len(failed) == len(outcome.pages):
        raise PermanentTaskError(summary["error_message"] or "全部页面解析失败")
    return TaskResult(
        status="partial" if failed else "succeeded",
        result=summary,
        progress=100,
    )


def handle_document_parse(ctx: TaskContext, settings: Settings) -> TaskResult:
    document_id = ctx.payload.get("document_id")
    if not isinstance(document_id, str) or not document_id:
        raise PermanentTaskError("解析任务缺少 document_id")
    snapshot: _DocumentSnapshot | None = None
    try:
        settings_map = _settings_map(ctx.session_factory)
        snapshot = _begin_task(ctx, document_id)
        options = _parse_options(ctx.payload, settings_map)
        ctx.log(
            "info",
            "开始解析资料",
            {
                "file_ext": snapshot.file_ext,
                "force_ocr": options.force_ocr,
                "pages": options.pages,
            },
        )
        ocr = OCRService.from_settings(settings_map, settings)
        source_path = _upload_path(settings, snapshot.relative_path)
        if source_path is None or not source_path.is_file():
            raise DocumentParseError("原始文件不存在")
        images_dir = settings.pages_dir / snapshot.id / f"{ctx.task_id}-{ctx.attempt}"
        images_rel_prefix = f"pages/{snapshot.id}/{ctx.task_id}-{ctx.attempt}"
        deadline = time.monotonic() + MAX_PARSE_SECONDS

        def on_page(processed: int, total: int) -> None:
            ctx.check_cancelled()
            if time.monotonic() > deadline:
                raise DocumentParseError("解析超过 30 分钟上限，任务已终止")
            if total:
                ctx.set_progress(max(1, min(95, int(processed / total * 95))))

        outcome = parse_document(
            snapshot,
            source_path=source_path,
            images_dir=images_dir,
            images_rel_prefix=images_rel_prefix,
            options=options,
            ocr=ocr,
            on_page=on_page,
        )
        ctx.check_cancelled()
        summary = _persist_parsed_pages(
            ctx, settings, outcome, full_parse=options.pages is None
        )
        _log_page_failures(ctx, outcome.pages)
        ctx.log("info", "资料解析完成", summary)
        return _task_result(outcome, summary)
    except TaskCancelled:
        if snapshot is not None:
            _mark_document_cancelled(ctx)
        raise
    except PermanentTaskError:
        raise
    except Exception as exc:
        message = str(exc) or exc.__class__.__name__
        if snapshot is not None:
            _mark_document_failed(ctx, message)
        raise PermanentTaskError(message) from exc
    finally:
        if snapshot is not None:
            _cleanup_page_dirs(ctx, settings, snapshot.id)


def _load_ocr_pages(
    ctx: TaskContext, settings_map: dict[str, Any], payload: dict[str, Any]
) -> list[_OCRPageInput]:
    raw_pages = payload.get("pages")
    if raw_pages is not None and not isinstance(raw_pages, list):
        raise ValueError("pages 必须是页面编号数组")
    if raw_pages is None:
        requested = None
    else:
        if not raw_pages:
            raise ValueError("pages 不能为空")
        requested = sorted({int(page) for page in raw_pages})
    with ctx.session_factory() as session:
        if requested is None:
            rows = list(
                session.scalars(
                    select(DocumentPage)
                    .where(
                        DocumentPage.document_id == payload["document_id"],
                        DocumentPage.image_relative_path.is_not(None),
                    )
                    .order_by(DocumentPage.page_no)
                ).all()
            )
        else:
            rows = list(
                session.scalars(
                    select(DocumentPage)
                    .where(
                        DocumentPage.document_id == payload["document_id"],
                        DocumentPage.page_no.in_(requested),
                    )
                    .order_by(DocumentPage.page_no)
                ).all()
            )
            if len(rows) != len(requested):
                raise DocumentParseError("指定的页面不存在")
        if not rows:
            raise DocumentParseError("没有可 OCR 的页面图片")
        missing = [row.page_no for row in rows if not row.image_relative_path]
        if missing:
            raise DocumentParseError(
                "以下页面没有可 OCR 的页面图片: " + ", ".join(str(page) for page in missing)
            )
        return [
            _OCRPageInput(
                id=row.id,
                page_no=row.page_no,
                image_relative_path=row.image_relative_path or "",
            )
            for row in rows
        ]


def _persist_ocr_pages(
    ctx: TaskContext,
    settings: Settings,
    updates: list[tuple[_OCRPageInput, OCRResult | None, str | None]],
) -> tuple[dict[str, Any], list[_OCRPageInput]]:
    now = now_ms()
    failed_inputs: list[_OCRPageInput] = []
    with ctx.session_factory() as session:
        if not _owns_task(session, ctx, now, require_no_cancel=True):
            session.rollback()
            raise TaskCancelled()
        guard = session.execute(
            update(Document)
            .where(
                Document.id == ctx.payload["document_id"],
                Document.latest_task_id == ctx.task_id,
                Document.deleted_at.is_(None),
            )
            .values(updated_at=now)
        )
        if guard.rowcount != 1:
            session.rollback()
            raise TaskCancelled()
        for page_input, result, error in updates:
            page = session.get(DocumentPage, page_input.id)
            if page is None:
                failed_inputs.append(page_input)
                continue
            if result is None:
                failed_inputs.append(page_input)
            else:
                text = result.text.strip()
                page.status = "succeeded"
                page.extraction_method = "ocr"
                page.content_text = text
                page.ocr_confidence = result.confidence
                page.char_count = len(text)
                page.error_message = None
        session.flush()
        rows = list(
            session.scalars(
                select(DocumentPage)
                .where(DocumentPage.document_id == ctx.payload["document_id"])
                .order_by(DocumentPage.page_no)
            ).all()
        )
        document = session.get(Document, ctx.payload["document_id"])
        if document is None:
            session.rollback()
            raise TaskCancelled()
        total_pages = max(document.page_count, len(rows))
        summary = _summarize_pages(rows, total_pages)
        document.page_count = total_pages
        document.parsed_page_count = summary["parsed_page_count"]
        document.ocr_page_count = summary["ocr_page_count"]
        document.status = summary["status"]
        document.error_message = summary["error_message"]
        document.parse_finished_at = now
        document.updated_at = now
        session.commit()
    return summary, failed_inputs


def handle_document_ocr(ctx: TaskContext, settings: Settings) -> TaskResult:
    document_id = ctx.payload.get("document_id")
    if not isinstance(document_id, str) or not document_id:
        raise PermanentTaskError("OCR 任务缺少 document_id")
    snapshot: _DocumentSnapshot | None = None
    try:
        settings_map = _settings_map(ctx.session_factory)
        snapshot = _begin_task(ctx, document_id)
        pages = _load_ocr_pages(ctx, settings_map, ctx.payload)
        ctx.log("info", "开始重新 OCR", {"pages": [page.page_no for page in pages]})
        ocr = OCRService.from_settings(settings_map, settings)
        updates: list[tuple[_OCRPageInput, OCRResult | None, str | None]] = []
        deadline = time.monotonic() + MAX_OCR_SECONDS
        for processed, page_input in enumerate(pages, start=1):
            ctx.check_cancelled()
            if time.monotonic() > deadline:
                for remaining in pages[processed - 1 :]:
                    updates.append((remaining, None, "OCR 超过 30 分钟上限"))
                ctx.log("error", "OCR 超过 30 分钟上限，剩余页面未处理")
                break
            result: OCRResult | None = None
            error: str | None = None
            try:
                image_path = _upload_path(settings, page_input.image_relative_path)
                if image_path is None or not image_path.is_file():
                    raise DocumentParseError("页面图片不存在")
                result = ocr.recognize_with_timeout(image_path)
            except Exception as exc:
                error = str(exc) or "OCR 失败"
            updates.append((page_input, result, error))
            ctx.set_progress(max(1, min(95, int(processed / len(pages) * 95))))
            ctx.check_cancelled()
        summary, failed_inputs = _persist_ocr_pages(ctx, settings, updates)
        if failed_inputs:
            ctx.log(
                "warning",
                f"{len(failed_inputs)} 页 OCR 失败",
                {"pages": [page.page_no for page in failed_inputs]},
            )
        ctx.log("info", "重新 OCR 完成", summary)
        failed = [page_input for page_input, result, error in updates if result is None]
        if failed and len(failed) == len(updates):
            raise PermanentTaskError("所选页面 OCR 均失败")
        result_payload = dict(summary)
        if failed:
            result_payload["ocr_failures"] = [
                {"page_no": page_input.page_no, "error": error or "OCR 失败"}
                for page_input, result, error in updates
                if result is None
            ]
        return TaskResult(
            status="partial" if failed else "succeeded",
            result=result_payload,
            progress=100,
        )
    except TaskCancelled:
        if snapshot is not None:
            _mark_document_cancelled(ctx)
        raise
    except PermanentTaskError:
        raise
    except Exception as exc:
        message = str(exc) or exc.__class__.__name__
        if snapshot is not None:
            _mark_document_failed(ctx, message)
        raise PermanentTaskError(message) from exc


def register_document_handlers(registry: HandlerRegistry, settings: Settings) -> None:
    registry.register(
        "document_parse", lambda ctx: handle_document_parse(ctx, settings)
    )
    registry.register("ocr", lambda ctx: handle_document_ocr(ctx, settings))
