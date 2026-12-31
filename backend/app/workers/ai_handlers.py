"""Worker handlers for AI knowledge extraction and content generation."""
from __future__ import annotations

import json
import logging
import base64
from typing import Any

from sqlalchemy import func, select
from sqlalchemy.orm import Session

from app.ai.client import AIClientError, OpenAICompatibleClient
from app.ai.prompts import (
    build_knowledge_chunks,
    build_generation_source,
    generation_messages,
    knowledge_extraction_messages,
    parse_json_object,
)
from app.ai.grading_prompts import build_grading_messages
from app.core.config import Settings
from app.core.settings_defs import DEFAULT_SETTINGS
from app.db.base import now_ms
from app.models import (
    AiProvider,
    AiTask,
    AiModel,
    AnswerAttachment,
    AnswerRecord,
    Document,
    DocumentPage,
    GradingResult,
    KnowledgePoint,
    PracticeSession,
    QuestionVersion,
)
from app.services import exam_service, practice_service, question_service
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


def _source_pages(raw: str | None) -> list[int]:
    if not raw:
        return []
    try:
        value = json.loads(raw)
    except (TypeError, ValueError):
        return []
    return [item for item in value if isinstance(item, int)] if isinstance(value, list) else []


def _auto_extract_knowledge_ids(
    ctx: TaskContext,
    client: OpenAICompatibleClient,
    *,
    bank_id: str,
    document_id: str,
    ai_task_id: str,
    chunk_limit: int,
    response_format: dict[str, Any] | None,
) -> list[str]:
    with ctx.session_factory() as session:
        if session.get(Document, document_id) is None:
            return []
        pages = [
            (page.page_no, page.content_text or "")
            for page in session.scalars(
                select(DocumentPage)
                .where(
                    DocumentPage.document_id == document_id,
                    DocumentPage.status == "succeeded",
                    DocumentPage.content_text.is_not(None),
                )
                .order_by(DocumentPage.page_no)
            ).all()
        ]
    chunks = build_knowledge_chunks(pages, chunk_limit)
    ids: list[str] = []
    for index, chunk in enumerate(chunks, start=1):
        ctx.check_cancelled()
        kwargs: dict[str, Any] = {
            "temperature": 0.2,
            "request_type": "knowledge_extraction",
        }
        if response_format is not None:
            kwargs["response_format"] = response_format
        try:
            result = client.chat(
                knowledge_extraction_messages(chunk, None), **kwargs
            )
        except AIClientError as exc:
            log_ai_task(
                ctx,
                ai_task_id,
                "warning",
                f"自动知识点提取第 {index} 个分块失败，将直接基于资料正文生成",
                {"error": exc.message},
            )
            continue
        try:
            payload = parse_json_object(result.text)
        except ValueError:
            log_ai_task(
                ctx,
                ai_task_id,
                "warning",
                f"自动知识点提取第 {index} 个分块返回无效 JSON",
            )
            continue
        raw_points = payload.get("knowledge_points")
        if not isinstance(raw_points, list):
            continue
        chunk_pages = set(chunk.page_numbers)
        with ctx.session_factory() as session:
            document = session.get(Document, document_id)
            if document is None or document.deleted_at is not None:
                return ids
            for item in raw_points:
                if not isinstance(item, dict):
                    continue
                name = str(item.get("name") or "").strip()
                if not name:
                    continue
                page_numbers = item.get("page_numbers")
                if page_numbers is None or page_numbers == []:
                    page_numbers = sorted(chunk_pages)
                if not isinstance(page_numbers, list) or not all(
                    isinstance(value, int) and value in chunk_pages
                    for value in page_numbers
                ):
                    continue
                point, _created = upsert_extracted_knowledge_point(
                    session,
                    bank_id=bank_id,
                    ai_task_id=ai_task_id,
                    document=document,
                    name=name,
                    description=item.get("description"),
                    page_numbers=sorted(set(page_numbers)),
                    source_excerpt=item.get("source_excerpt"),
                )
                ids.append(point.id)
    return list(dict.fromkeys(ids))


def _handle_question_generation(
    ctx: TaskContext, settings: Settings, ai_task_id: str
) -> TaskResult:
    with ctx.session_factory() as session:
        ai_task = session.get(AiTask, ai_task_id)
        if ai_task is None or ai_task.background_task_id != ctx.task_id:
            raise PermanentTaskError("AI 任务记录不存在")
    payload = ctx.payload
    bank_id = payload.get("bank_id")
    if not isinstance(bank_id, str) or not bank_id:
        raise PermanentTaskError("题目生成缺少 bank_id")
    requested = int(payload.get("count") or 10)
    types = [str(item) for item in (payload.get("question_types") or [])]
    difficulty = str(payload.get("difficulty") or "medium")
    selected_kp_ids = [
        str(item) for item in (payload.get("knowledge_point_ids") or [])
    ]
    document_id = payload.get("document_id")
    document_id = document_id if isinstance(document_id, str) else None
    provider, model = _model_context(ctx, ai_task)
    begin_ai_task(ctx, ai_task_id)
    usage_sink = _usage_sink(ctx, ai_task_id)
    client = OpenAICompatibleClient(
        provider,
        model,
        settings=settings,
        usage_sink=usage_sink,
        request_type="question_generation",
    )
    settings_map = _settings_map(ctx)
    max_chars = int(
        settings_map.get("ai.chunk_max_chars", DEFAULT_SETTINGS["ai.chunk_max_chars"])
    )
    response_format = _response_format_for(model)
    auto_extracted_ids: list[str] = []
    if payload.get("auto_extract_knowledge") and not selected_kp_ids and document_id:
        auto_extracted_ids = _auto_extract_knowledge_ids(
            ctx,
            client,
            bank_id=bank_id,
            document_id=document_id,
            ai_task_id=ai_task_id,
            chunk_limit=max_chars,
            response_format=response_format,
        )
        if auto_extracted_ids:
            selected_kp_ids = auto_extracted_ids
            log_ai_task(
                ctx,
                ai_task_id,
                "info",
                "已自动提取知识点，将基于知识点生成题目",
                {"knowledge_point_ids": auto_extracted_ids},
            )
    with ctx.session_factory() as session:
        document = session.get(Document, document_id) if document_id else None
        if document_id and (document is None or document.deleted_at is not None):
            raise PermanentTaskError("资料不存在或已删除")
        kp_rows: list[KnowledgePoint] = []
        if selected_kp_ids:
            kp_rows = list(
                session.scalars(
                    select(KnowledgePoint)
                    .where(KnowledgePoint.id.in_(selected_kp_ids))
                    .order_by(KnowledgePoint.name)
                ).all()
            )
            if len(kp_rows) != len(set(selected_kp_ids)):
                raise PermanentTaskError("所选知识点不存在")
            if any(row.deleted_at is not None or row.status != "active" for row in kp_rows):
                raise PermanentTaskError("所选知识点不可用")
        source_document_id = document_id
        if not source_document_id and kp_rows:
            document_ids = {
                row.source_document_id
                for row in kp_rows
                if row.source_document_id
            }
            if len(document_ids) == 1:
                candidate = session.get(Document, next(iter(document_ids)))
                if candidate is not None and candidate.deleted_at is None:
                    source_document_id = candidate.id
        knowledge_points = [
            {
                "id": row.id,
                "name": row.name,
                "description": row.description,
                "source_page_numbers": _source_pages(row.source_page_numbers_json),
                "source_excerpt": row.source_excerpt,
            }
            for row in kp_rows
        ]
        pages: list[tuple[int, str]] = []
        if not knowledge_points and document is not None:
            pages = [
                (page.page_no, page.content_text or "")
                for page in session.scalars(
                    select(DocumentPage)
                    .where(
                        DocumentPage.document_id == document.id,
                        DocumentPage.status == "succeeded",
                        DocumentPage.content_text.is_not(None),
                    )
                    .order_by(DocumentPage.page_no)
                ).all()
            ]
    source_text, allowed_pages, truncated = build_generation_source(
        pages=pages,
        knowledge_points=knowledge_points,
        max_chars=max_chars,
    )
    if not source_text:
        raise PermanentTaskError("没有可用于生成的来源内容")
    messages = generation_messages(
        source_text=source_text,
        allowed_pages=allowed_pages,
        knowledge_point_ids=selected_kp_ids,
        count=requested,
        question_types=types,
        difficulty=difficulty,
        instructions=payload.get("instructions"),
        truncated=truncated,
    )
    log_ai_task(
        ctx,
        ai_task_id,
        "info",
        "开始生成题目",
        {
            "requested": requested,
            "bank_id": bank_id,
            "document_id": document_id,
            "knowledge_point_ids": selected_kp_ids,
            "question_types": types,
            "difficulty": difficulty,
            "allowed_pages": allowed_pages,
            "truncated": truncated,
            "response_format": response_format,
        },
    )
    kwargs: dict[str, Any] = {
        "temperature": 0.3,
        "request_type": "question_generation",
    }
    if response_format is not None:
        kwargs["response_format"] = response_format
    try:
        result = client.chat(messages, **kwargs)
    except AIClientError as exc:
        raise PermanentTaskError(exc.message) from exc
    ctx.check_cancelled()
    try:
        parsed = parse_json_object(result.text)
    except ValueError as exc:
        raise PermanentTaskError(str(exc)) from exc
    raw_questions = parsed.get("questions")
    if not isinstance(raw_questions, list):
        raise PermanentTaskError("AI 返回缺少 questions 数组")

    created = 0
    skipped: list[dict[str, Any]] = []
    seen_stems: set[str] = set()
    for index, item in enumerate(raw_questions, start=1):
        ctx.check_cancelled()
        if created >= requested:
            break
        if not isinstance(item, dict):
            skipped.append({"index": index, "reason": "题目不是对象"})
            continue
        question_type = str(item.get("type") or "")
        if question_type not in types:
            skipped.append(
                {"index": index, "reason": f"题型不在请求范围内: {question_type}"}
            )
            continue
        stem = str(item.get("stem") or "").strip()
        if not stem:
            skipped.append({"index": index, "reason": "题干为空"})
            continue
        stem_key = " ".join(stem.split()).casefold()
        if stem_key in seen_stems:
            skipped.append({"index": index, "reason": "题干重复"})
            continue
        raw_kp_ids = item.get("knowledge_point_ids") or []
        if not isinstance(raw_kp_ids, list):
            skipped.append({"index": index, "reason": "knowledge_point_ids 不是数组"})
            continue
        returned_ids = [str(value) for value in raw_kp_ids]
        if not selected_kp_ids:
            if returned_ids:
                skipped.append(
                    {"index": index, "reason": "未提供知识点时不能引用知识点"}
                )
                continue
        elif any(value not in selected_kp_ids for value in returned_ids):
            skipped.append({"index": index, "reason": "引用了未选择的知识点"})
            continue
        raw_pages = item.get("page_numbers", item.get("source_page_numbers", []))
        if raw_pages is None:
            raw_pages = []
        if not isinstance(raw_pages, list) or not all(
            isinstance(value, int) and not isinstance(value, bool)
            for value in raw_pages
        ):
            skipped.append({"index": index, "reason": "来源页码不是整数数组"})
            continue
        if any(value not in allowed_pages for value in raw_pages):
            skipped.append({"index": index, "reason": "来源页码不在允许范围内"})
            continue
        payload_for_question = {
            "bank_id": bank_id,
            "category_id": payload.get("category_id"),
            "type": question_type,
            "stem": stem,
            "options": item.get("options"),
            "answer_json": item.get("answer_json"),
            "reference_answer": item.get("reference_answer"),
            "explanation": item.get("explanation"),
            "difficulty": item.get("difficulty") or difficulty,
            "default_score": item.get("default_score", 1.0),
            "scoring_rubric": item.get("scoring_rubric"),
            "knowledge_point_ids": returned_ids,
            "primary_knowledge_point_id": returned_ids[0] if returned_ids else None,
            "tag_ids": [],
            "source_document_id": source_document_id,
            "source_page_numbers": raw_pages,
            "source_excerpt": item.get("source_excerpt"),
        }
        try:
            with ctx.session_factory() as session:
                question_service.create_question(
                    session,
                    payload_for_question,
                    review_status="pending_review",
                    created_via="ai",
                    ai_generated=True,
                    ai_task_id=ai_task_id,
                    change_type="ai_generate",
                )
        except Exception as exc:
            skipped.append(
                {
                    "index": index,
                    "reason": getattr(exc, "message", None) or str(exc) or "校验失败",
                }
            )
            continue
        created += 1
        seen_stems.add(stem_key)
        ctx.set_progress(max(1, min(95, int(created / max(1, requested) * 95))))
    if created == 0:
        raise PermanentTaskError(
            skipped[0]["reason"] if skipped else "AI 未返回有效题目"
        )
    status = "succeeded" if created >= requested else "partial"
    summary = {
        "requested": requested,
        "generated": created,
        "skipped": skipped,
        "auto_extract_knowledge": bool(payload.get("auto_extract_knowledge")),
        "auto_extracted": len(auto_extracted_ids),
        "truncated_source": truncated,
    }
    if not finish_ai_task(
        ctx,
        ai_task_id,
        status=status,
        result=summary,
        result_count=created,
    ):
        raise TaskCancelled()
    log_ai_task(ctx, ai_task_id, "info", "题目生成完成", summary)
    return TaskResult(status=status, result=summary, progress=100)


def handle_question_generation(ctx: TaskContext, settings: Settings) -> TaskResult:
    ai_task_id = ctx.payload.get("ai_task_id")
    if not isinstance(ai_task_id, str) or not ai_task_id:
        raise PermanentTaskError("AI 任务缺少 ai_task_id")
    try:
        return _handle_question_generation(ctx, settings, ai_task_id)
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
        logger.exception("question generation failed")
        message = str(exc) or exc.__class__.__name__
        finish_ai_task(
            ctx,
            ai_task_id,
            status="failed",
            error_code="failed",
            error_message=message,
        )
        raise PermanentTaskError(message) from exc


def _image_data_url(settings: Settings, attachment: AnswerAttachment) -> str:
    base = settings.answers_dir.resolve()
    path = None
    for relative in (
        attachment.processed_relative_path,
        attachment.original_relative_path,
    ):
        if not relative:
            continue
        candidate = (base / relative).resolve()
        if candidate.is_relative_to(base) and candidate.is_file():
            path = candidate
            break
    if path is None:
        raise PermanentTaskError("答案图片不存在")
    data = base64.b64encode(path.read_bytes()).decode("ascii")
    return f"data:{attachment.mime_type};base64,{data}"


def _validate_grading_json(
    data: dict[str, Any],
    snapshot: dict[str, Any],
    *,
    max_score: float | None = None,
) -> dict[str, Any]:
    try:
        raw_score = float(data["raw_score"])
    except (KeyError, TypeError, ValueError) as exc:
        raise PermanentTaskError("AI 评分缺少合法的 raw_score") from exc
    if max_score is None:
        max_score = float(snapshot.get("default_score") or 1.0)
    max_score = float(max_score)
    if raw_score < 0 or raw_score > max_score:
        raise PermanentTaskError("AI 评分超出满分范围")
    points = data.get("scoring_points")
    if not isinstance(points, list) or any(not isinstance(item, dict) for item in points):
        raise PermanentTaskError("AI 评分缺少 scoring_points 数组")
    reason = str(data.get("reason") or "").strip()
    if not reason:
        raise PermanentTaskError("AI 评分缺少得分理由")
    confidence = data.get("confidence")
    if confidence is not None:
        try:
            confidence = float(confidence)
        except (TypeError, ValueError) as exc:
            raise PermanentTaskError("AI 评分置信度格式错误") from exc
        if not 0 <= confidence <= 1:
            raise PermanentTaskError("AI 评分置信度超出范围")
    return {
        "raw_score": raw_score,
        "max_score": max_score,
        "scoring_points": points,
        "reason": reason,
        "loss_reason": data.get("loss_reason"),
        "reference_answer": data.get("reference_answer"),
        "suggestions": data.get("suggestions"),
        "confidence": confidence,
    }


def _handle_ai_grading(
    ctx: TaskContext, settings: Settings, ai_task_id: str
) -> TaskResult:
    with ctx.session_factory() as session:
        ai_task = session.get(AiTask, ai_task_id)
        if ai_task is None:
            raise PermanentTaskError("AI 任务记录不存在")
        answer_id = ai_task.related_entity_id
        answer = session.get(AnswerRecord, answer_id) if answer_id else None
        if answer is None:
            raise PermanentTaskError("作答记录不存在")
        version = session.get(QuestionVersion, answer.question_version_id)
        if version is None:
            raise PermanentTaskError("作答对应的题目版本不存在")
        snapshot = json.loads(version.snapshot_json or "{}")
        max_score = float(snapshot.get("default_score") or 1.0)
        practice_session = session.get(PracticeSession, answer.session_id)
        if practice_session is not None:
            try:
                refs = json.loads(practice_session.question_refs_json or "[]")
            except (TypeError, ValueError):
                refs = []
            for ref in refs if isinstance(refs, list) else []:
                if ref.get("question_id") == answer.question_id and ref.get("score"):
                    max_score = float(ref["score"])
                    break
        attachments = list(
            session.scalars(
                select(AnswerAttachment).where(
                    AnswerAttachment.answer_record_id == answer.id,
                    AnswerAttachment.deleted_at.is_(None),
                )
            ).all()
        )
        answer_text = answer.answer_text
    provider, model = _model_context(ctx, ai_task)
    begin_ai_task(ctx, ai_task_id)
    usage_sink = _usage_sink(ctx, ai_task_id)
    client = OpenAICompatibleClient(
        provider,
        model,
        settings=settings,
        usage_sink=usage_sink,
        request_type="text_grading",
    )
    image_urls = [_image_data_url(settings, attachment) for attachment in attachments]
    messages = build_grading_messages(
        snapshot,
        answer_text=answer_text,
        image_data_urls=image_urls,
        max_score=max_score,
    )
    response_format = _response_format_for(model)
    kwargs: dict[str, Any] = {"temperature": 0.1, "request_type": ai_task.task_type}
    if response_format is not None:
        kwargs["response_format"] = response_format
    try:
        result = client.chat(messages, **kwargs)
    except AIClientError as exc:
        raise PermanentTaskError(exc.message) from exc
    ctx.check_cancelled()
    try:
        parsed = parse_json_object(result.text)
    except ValueError as exc:
        raise PermanentTaskError(str(exc)) from exc
    values = _validate_grading_json(parsed, snapshot, max_score=max_score)
    with ctx.session_factory() as session:
        answer = session.get(AnswerRecord, answer_id)
        if answer is None:
            raise PermanentTaskError("作答记录不存在")
        latest_task = session.scalar(
            select(AiTask)
            .where(
                AiTask.related_entity_type == "answer_record",
                AiTask.related_entity_id == answer.id,
                AiTask.task_type.in_(["text_grading", "image_grading"]),
            )
            .order_by(AiTask.created_at.desc(), AiTask.id.desc())
            .limit(1)
        )
        if latest_task is not None and latest_task.id != ai_task_id:
            raise PermanentTaskError("判分任务已被更新的任务取代")
        old = session.scalar(
            select(GradingResult).where(
                GradingResult.answer_record_id == answer.id,
                GradingResult.is_current == 1,
            )
        )
        if old is not None:
            if old.status == "confirmed":
                raise PermanentTaskError("已确认的评分不能被后台判分覆盖")
            old.is_current = 0
            if old.status == "pending_confirmation":
                old.status = "superseded"
            session.flush()
        attempt_no = int(
            session.scalar(
                select(func.max(GradingResult.attempt_no)).where(
                    GradingResult.answer_record_id == answer.id
                )
            )
            or 0
        ) + 1
        now = now_ms()
        grading = GradingResult(
            answer_record_id=answer.id,
            question_id=answer.question_id,
            attempt_no=attempt_no,
            is_current=1,
            method="ai",
            status="pending_confirmation",
            raw_score=values["raw_score"],
            max_score=values["max_score"],
            final_score=None,
            scoring_points_json=json.dumps(
                values["scoring_points"], ensure_ascii=False
            ),
            reason=values["reason"],
            loss_reason=values["loss_reason"],
            reference_answer=values["reference_answer"]
            or snapshot.get("reference_answer"),
            suggestions=values["suggestions"],
            confidence=values["confidence"],
            provider_id=ai_task.provider_id,
            model_id=ai_task.model_id,
            provider_name=ai_task.provider_name,
            model_name=ai_task.model_name,
            ai_task_id=ai_task_id,
            created_at=now,
            updated_at=now,
        )
        session.add(grading)
        answer.status = "graded"
        answer.graded_at = now
        answer.updated_at = now
        session.flush()
        practice_session = session.get(PracticeSession, answer.session_id)
        if practice_session is not None and practice_session.status == "finished":
            practice_session.summary_json = json.dumps(
                practice_service._summary(session, practice_session),
                ensure_ascii=False,
            )
        exam_service.reconcile_exam_record(session, answer.session_id)
        session.commit()
    summary = {
        "answer_id": answer_id,
        "grading_result_id": grading.id,
        "raw_score": values["raw_score"],
        "max_score": values["max_score"],
    }
    if not finish_ai_task(ctx, ai_task_id, status="succeeded", result=summary):
        raise TaskCancelled()
    log_ai_task(ctx, ai_task_id, "info", "AI 评分完成", summary)
    return TaskResult(status="succeeded", result=summary, progress=100)


def _mark_grading_failed(
    ctx: TaskContext, answer_id: str | None, ai_task_id: str
) -> None:
    if not answer_id:
        return
    with ctx.session_factory() as session:
        answer = session.get(AnswerRecord, answer_id)
        if answer is None:
            return
        latest_task = session.scalar(
            select(AiTask)
            .where(
                AiTask.related_entity_type == "answer_record",
                AiTask.related_entity_id == answer.id,
                AiTask.task_type.in_(["text_grading", "image_grading"]),
            )
            .order_by(AiTask.created_at.desc(), AiTask.id.desc())
            .limit(1)
        )
        if latest_task is not None and latest_task.id != ai_task_id:
            return
        current = session.scalar(
            select(GradingResult).where(
                GradingResult.answer_record_id == answer.id,
                GradingResult.is_current == 1,
            )
        )
        if current is None:
            answer.status = "grading_failed"
            answer.updated_at = now_ms()
            exam_service.reconcile_exam_record(session, answer.session_id)
            session.commit()


def handle_ai_grading(ctx: TaskContext, settings: Settings) -> TaskResult:
    ai_task_id = ctx.payload.get("ai_task_id")
    if not isinstance(ai_task_id, str) or not ai_task_id:
        raise PermanentTaskError("AI 评分任务缺少 ai_task_id")
    try:
        return _handle_ai_grading(ctx, settings, ai_task_id)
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
        _mark_grading_failed(ctx, ctx.payload.get("answer_id"), ai_task_id)
        finish_ai_task(
            ctx,
            ai_task_id,
            status="failed",
            error_code="failed",
            error_message=str(exc),
        )
        raise
    except Exception as exc:
        logger.exception("AI grading failed")
        _mark_grading_failed(ctx, ctx.payload.get("answer_id"), ai_task_id)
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
    registry.register(
        "question_generation",
        lambda ctx: handle_question_generation(ctx, settings),
    )
    registry.register(
        "text_grading",
        lambda ctx: handle_ai_grading(ctx, settings),
    )
    registry.register(
        "image_grading",
        lambda ctx: handle_ai_grading(ctx, settings),
    )
