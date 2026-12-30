"""Worker handlers for AI knowledge extraction and content generation."""
from __future__ import annotations

import json
import logging
from typing import Any

from sqlalchemy import select
from sqlalchemy.orm import Session

from app.ai.client import AIClientError, OpenAICompatibleClient
from app.ai.prompts import (
    build_knowledge_chunks,
    knowledge_extraction_messages,
    parse_json_object,
)
from app.core.config import Settings
from app.core.settings_defs import DEFAULT_SETTINGS
from app.models import (
    AiProvider,
    AiTask,
    AiModel,
    Document,
    DocumentPage,
)
from app.services.ai_task_service import (
    begin_ai_task,
    finish_ai_task,
    log_ai_task,
)
from app.services.ai_usage_service import record_usage
from app.services.knowledge_service import upsert_extracted_knowledge_point
from app.services.settings_service import get_settings_map
from app.workers.context import (
    PermanentTaskError,
    TaskCancelled,
    TaskContext,
    TaskResult,
)
from app.workers.registry import HandlerRegistry

logger = logging.getLogger("aqb.workers.ai")


def _settings_map(ctx: TaskContext) -> dict[str, Any]:
    with ctx.session_factory() as session:
        try:
            return get_settings_map(session)
        except Exception:
            logger.exception("could not load settings map for AI task")
            return dict(DEFAULT_SETTINGS)


def _usage_sink(ctx: TaskContext, ai_task_id: str):
    def sink(event):
        with ctx.session_factory() as session:
            record_usage(
                session,
                event,
                ai_task_id=ai_task_id,
                related_entity_type="ai_task",
                related_entity_id=ai_task_id,
            )

    return sink


def _model_context(
    ctx: TaskContext, ai_task: AiTask
) -> tuple[AiProvider, AiModel]:
    with ctx.session_factory() as session:
        provider = session.get(AiProvider, ai_task.provider_id)
        model = session.get(AiModel, ai_task.model_id)
    if provider is None or provider.deleted_at is not None:
        raise PermanentTaskError("AI 服务商已删除或不存在")
    if model is None or model.deleted_at is not None:
        raise PermanentTaskError("AI 模型已删除或不存在")
    if not provider.enabled or not model.enabled:
        raise PermanentTaskError("AI 服务商或模型未启用")
    return provider, model


def _capabilities(model: AiModel) -> dict[str, Any]:
    try:
        value = json.loads(model.capabilities_json or "{}")
    except (TypeError, ValueError):
        return {}
    return value if isinstance(value, dict) else {}


def _response_format_for(model: AiModel) -> dict[str, Any] | None:
    capabilities = _capabilities(model)
    json_mode = capabilities.get("json_mode")
    if isinstance(json_mode, dict) and json_mode.get("supported") is True:
        return {"type": "json_object"}
    return None


def _handle_knowledge_extraction(
    ctx: TaskContext, settings: Settings, ai_task_id: str
) -> TaskResult:
    with ctx.session_factory() as session:
        ai_task = session.get(AiTask, ai_task_id)
        if ai_task is None or ai_task.background_task_id != ctx.task_id:
            raise PermanentTaskError("AI 任务记录不存在")
        bank_id = ctx.payload.get("bank_id")
        document_id = ctx.payload.get("document_id")
    if not isinstance(bank_id, str) or not bank_id:
        raise PermanentTaskError("知识点提取缺少 bank_id")
    if not isinstance(document_id, str) or not document_id:
        raise PermanentTaskError("知识点提取缺少 document_id")

    provider, model = _model_context(ctx, ai_task)
    begin_ai_task(ctx, ai_task_id)
    usage_sink = _usage_sink(ctx, ai_task_id)
    client = OpenAICompatibleClient(
        provider,
        model,
        settings=settings,
        usage_sink=usage_sink,
        request_type="knowledge_extraction",
    )
    settings_map = _settings_map(ctx)
    chunk_limit = int(
        settings_map.get("ai.chunk_max_chars", DEFAULT_SETTINGS["ai.chunk_max_chars"])
    )
    page_from = ctx.payload.get("page_from")
    page_to = ctx.payload.get("page_to")
    instructions = ctx.payload.get("instructions")

    with ctx.session_factory() as session:
        document = session.get(Document, document_id)
        if document is None or document.deleted_at is not None:
            raise PermanentTaskError("资料不存在或已删除")
        page_statement = (
            select(DocumentPage)
            .where(
                DocumentPage.document_id == document_id,
                DocumentPage.status == "succeeded",
                DocumentPage.content_text.is_not(None),
            )
            .order_by(DocumentPage.page_no)
        )
        if isinstance(page_from, int):
            page_statement = page_statement.where(DocumentPage.page_no >= page_from)
        if isinstance(page_to, int):
            page_statement = page_statement.where(DocumentPage.page_no <= page_to)
        pages = list(session.scalars(page_statement).all())
    if not pages:
        raise PermanentTaskError("没有可用于提取的已解析页面")
    chunks = build_knowledge_chunks(
        [(page.page_no, page.content_text or "") for page in pages], chunk_limit
    )
    if not chunks:
        log_ai_task(ctx, ai_task_id, "info", "资料没有可提取的文本内容")
        finish_ai_task(
            ctx,
            ai_task_id,
            status="succeeded",
            result={"chunks": 0, "created": 0, "merged": 0, "extracted": 0},
            result_count=0,
        )
        return TaskResult(
            status="succeeded",
            result={"chunks": 0, "created": 0, "merged": 0, "extracted": 0},
            progress=100,
        )

    response_format = _response_format_for(model)
    log_ai_task(
        ctx,
        ai_task_id,
        "info",
        "开始知识点提取",
        {
            "chunks": len(chunks),
            "page_from": page_from,
            "page_to": page_to,
            "document_id": document_id,
            "bank_id": bank_id,
            "response_format": response_format,
        },
    )
    created = 0
    merged = 0
    extracted = 0
    chunk_errors: list[dict[str, Any]] = []
    invalid_items: list[dict[str, Any]] = []
    completed_chunks = 0

    for index, chunk in enumerate(chunks, start=1):
        ctx.check_cancelled()
        messages = knowledge_extraction_messages(chunk, instructions)
        kwargs: dict[str, Any] = {
            "temperature": 0.2,
            "request_type": "knowledge_extraction",
        }
        if response_format is not None:
            kwargs["response_format"] = response_format
        try:
            result = client.chat(messages, **kwargs)
        except AIClientError as exc:
            chunk_errors.append(
                {"chunk": index, "error": exc.message, "kind": exc.kind}
            )
            log_ai_task(
                ctx,
                ai_task_id,
                "warning",
                f"第 {index} 个分块知识点提取失败",
                {"error": exc.message, "kind": exc.kind},
            )
            ctx.check_cancelled()
            continue
        ctx.check_cancelled()
        try:
            payload = parse_json_object(result.text)
        except ValueError as exc:
            chunk_errors.append({"chunk": index, "error": str(exc)})
            log_ai_task(
                ctx,
                ai_task_id,
                "warning",
                f"第 {index} 个分块返回了无效 JSON",
                {"error": str(exc)},
            )
            continue
        raw_points = payload.get("knowledge_points")
        if not isinstance(raw_points, list):
            chunk_errors.append(
                {"chunk": index, "error": "返回缺少 knowledge_points 数组"}
            )
            log_ai_task(
                ctx,
                ai_task_id,
                "warning",
                f"第 {index} 个分块缺少知识点数组",
            )
            continue
        completed_chunks += 1
        chunk_pages = set(chunk.page_numbers)
        with ctx.session_factory() as session:
            document = session.get(Document, document_id)
            if document is None:
                raise PermanentTaskError("资料已被删除")
            for item in raw_points:
                if not isinstance(item, dict):
                    invalid_items.append({"chunk": index, "reason": "知识点不是对象"})
                    continue
                name = str(item.get("name") or "").strip()
                if not name:
                    invalid_items.append({"chunk": index, "reason": "知识点名称为空"})
                    continue
                page_numbers = item.get("page_numbers")
                if page_numbers is None or page_numbers == []:
                    page_numbers = sorted(chunk_pages)
                if not isinstance(page_numbers, list) or not all(
                    isinstance(value, int) and value in chunk_pages
                    for value in page_numbers
                ):
                    invalid_items.append(
                        {
                            "chunk": index,
                            "name": name,
                            "reason": "来源页码不在分块页面范围内",
                        }
                    )
                    continue
                page_numbers = sorted(set(page_numbers))
                description = item.get("description")
                if description is not None and not isinstance(description, str):
                    description = str(description)
                excerpt = item.get("source_excerpt")
                if excerpt is not None and not isinstance(excerpt, str):
                    excerpt = str(excerpt)
                point, was_created = upsert_extracted_knowledge_point(
                    session,
                    bank_id=bank_id,
                    ai_task_id=ai_task_id,
                    document=document,
                    name=name,
                    description=description,
                    page_numbers=page_numbers,
                    source_excerpt=excerpt,
                )
                extracted += 1
                if was_created:
                    created += 1
                else:
                    merged += 1
                    log_ai_task(
                        ctx,
                        ai_task_id,
                        "info",
                        "知识点已存在，合并到已有点",
                        {"name": point.name, "knowledge_point_id": point.id},
                    )
                log_ai_task(
                    ctx,
                    ai_task_id,
                    "info",
                    "知识点提取结果",
                    {
                        "name": point.name,
                        "created": was_created,
                        "page_numbers": page_numbers,
                        "knowledge_point_id": point.id,
                    },
                )
        ctx.set_progress(max(1, min(95, int(index / len(chunks) * 95))))

    if completed_chunks == 0:
        message = chunk_errors[0]["error"] if chunk_errors else "知识点提取失败"
        raise PermanentTaskError(message)
    summary = {
        "chunks": len(chunks),
        "completed_chunks": completed_chunks,
        "created": created,
        "merged": merged,
        "extracted": extracted,
        "chunk_errors": chunk_errors,
        "invalid_items": invalid_items,
    }
    status = "partial" if chunk_errors or invalid_items else "succeeded"
    if not finish_ai_task(
        ctx,
        ai_task_id,
        status=status,
        result=summary,
        result_count=created,
    ):
        raise TaskCancelled()
    log_ai_task(ctx, ai_task_id, "info", "知识点提取完成", summary)
    return TaskResult(status=status, result=summary, progress=100)


def handle_knowledge_extraction(ctx: TaskContext, settings: Settings) -> TaskResult:
    ai_task_id = ctx.payload.get("ai_task_id")
    if not isinstance(ai_task_id, str) or not ai_task_id:
        raise PermanentTaskError("AI 任务缺少 ai_task_id")
    try:
        return _handle_knowledge_extraction(ctx, settings, ai_task_id)
    except TaskCancelled:
        finish_ai_task(
            ctx,
            ai_task_id,
            status="cancelled",
            error_code="cancelled",
            error_message="任务已取消",
        )
        raise
    except PermanentTaskError as exc:
        finish_ai_task(
            ctx,
            ai_task_id,
            status="failed",
            error_code="failed",
            error_message=str(exc),
        )
        raise
    except Exception as exc:
        logger.exception("knowledge extraction failed")
        message = str(exc) or exc.__class__.__name__
        finish_ai_task(
            ctx,
            ai_task_id,
            status="failed",
            error_code="failed",
            error_message=message,
        )
        raise PermanentTaskError(message) from exc


def register_ai_handlers(registry: HandlerRegistry, settings: Settings) -> None:
    registry.register(
        "knowledge_extraction",
        lambda ctx: handle_knowledge_extraction(ctx, settings),
    )
