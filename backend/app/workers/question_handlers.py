"""Worker handlers for question import and export tasks."""
from __future__ import annotations

import logging
from pathlib import Path

from app.core.config import Settings
from app.services import question_io, question_service
from app.workers.context import (
    PermanentTaskError,
    TaskCancelled,
    TaskContext,
    TaskResult,
)
from app.workers.registry import HandlerRegistry

logger = logging.getLogger("aqb.workers.questions")


def _upload_file(settings: Settings, relative_path: str) -> Path:
    base = settings.uploads_dir.resolve()
    path = (base / relative_path).resolve()
    if not path.is_relative_to(base) or not path.is_file():
        raise PermanentTaskError("导入文件不存在")
    return path


def handle_question_import(ctx: TaskContext, settings: Settings) -> TaskResult:
    bank_id = ctx.payload.get("bank_id")
    relative_path = ctx.payload.get("relative_path")
    filename = ctx.payload.get("filename") or relative_path
    if not isinstance(bank_id, str) or not isinstance(relative_path, str):
        raise PermanentTaskError("导入任务缺少 bank_id 或文件路径")
    path = _upload_file(settings, relative_path)
    try:
        content = path.read_bytes()
    except OSError as exc:
        raise PermanentTaskError("无法读取导入文件") from exc
    try:
        with ctx.session_factory() as session:
            result = question_io.import_questions(
                session,
                bank_id=bank_id,
                filename=str(filename),
                content=content,
                check_cancelled=ctx.check_cancelled,
            )
    except TaskCancelled:
        raise
    except Exception as exc:
        logger.exception("question import failed")
        message = str(exc) or exc.__class__.__name__
        raise PermanentTaskError(message) from exc
    for error in result["errors"]:
        ctx.log(
            "warning",
            f"第 {error.get('row')} 行导入失败",
            {"error": error.get("message")},
        )
    if result["failed"] and result["imported"] == 0:
        raise PermanentTaskError(
            result["errors"][0]["message"]
            if result["errors"]
            else "所有行导入失败"
        )
    ctx.log("info", "题目导入完成", result)
    return TaskResult(
        status="partial" if result["failed"] else "succeeded",
        result=result,
        progress=100,
    )


def handle_question_export(ctx: TaskContext, settings: Settings) -> TaskResult:
    fmt = str(ctx.payload.get("format") or "xlsx").lower()
    filters = ctx.payload.get("filters") or {}
    if not isinstance(filters, dict):
        raise PermanentTaskError("导出过滤器无效")
    try:
        with ctx.session_factory() as session:
            content, filename, _media_type = question_io.export_questions(
                session, filters, fmt
            )
            _rows, count = question_service.list_questions(
                session, page=1, page_size=1, **filters
            )
    except Exception as exc:
        logger.exception("question export failed")
        raise PermanentTaskError(str(exc) or "导出失败") from exc
    export_dir = settings.exports_dir
    export_dir.mkdir(parents=True, exist_ok=True)
    suffix = Path(filename).suffix or f".{fmt}"
    relative_name = f"{ctx.task_id}{suffix}"
    target = export_dir / relative_name
    target.write_bytes(content)
    result = {
        "file_name": filename,
        "file_path": relative_name,
        "format": fmt,
        "count": count,
    }
    ctx.log("info", "题目导出完成", result)
    return TaskResult(status="succeeded", result=result, progress=100)


def register_question_handlers(registry: HandlerRegistry, settings: Settings) -> None:
    registry.register(
        "question_import",
        lambda ctx: handle_question_import(ctx, settings),
    )
    registry.register(
        "question_export",
        lambda ctx: handle_question_export(ctx, settings),
    )
