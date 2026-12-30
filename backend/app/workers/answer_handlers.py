"""Worker handler for answer image recognition (OCR and vision AI)."""
from __future__ import annotations

import base64
import json
from typing import Any

from sqlalchemy import select
from sqlalchemy.orm import Session

from app.ai.client import AIClientError, OpenAICompatibleClient
from app.core.config import Settings
from app.core.errors import NotFoundError
from app.db.base import now_ms
from app.document_parser.ocr import OCRService
from app.models import (
    AiTask,
    AnswerAttachment,
    AnswerRecord,
    BackgroundTask,
)
from app.services.ai_task_service import (
    begin_ai_task,
    finish_ai_task,
    log_ai_task,
)
from app.services.settings_service import get_settings_map
from app.workers.ai_handlers import _model_context, _usage_sink
from app.workers.context import PermanentTaskError, TaskCancelled, TaskContext, TaskResult
from app.workers.registry import HandlerRegistry


def _mark_failed(
    session_factory,
    answer_id: str,
    attachment_ids: list[str],
    error: str,
    task_id: str,
) -> None:
    with session_factory() as session:
        answer = session.get(AnswerRecord, answer_id)
        if answer is not None:
            if answer.recognition_task_id != task_id:
                return
            answer.recognition_status = "failed"
            answer.updated_at = now_ms()
            for attachment in session.scalars(
                select(AnswerAttachment).where(
                    AnswerAttachment.id.in_(attachment_ids),
                    AnswerAttachment.deleted_at.is_(None),
                )
            ).all():
                attachment.recognition_status = "failed"
                attachment.updated_at = now_ms()
            session.commit()


def _load_answer(
    session: Session, answer_id: str, attachment_ids: list[str]
) -> tuple[AnswerRecord, list[AnswerAttachment]]:
    answer = session.get(AnswerRecord, answer_id)
    if answer is None:
        raise PermanentTaskError("作答记录不存在")
    if answer.status != "draft":
        raise PermanentTaskError("提交后的答案不可再识别")
    attachments = list(
        session.scalars(
            select(AnswerAttachment)
            .where(
                AnswerAttachment.answer_record_id == answer.id,
                AnswerAttachment.id.in_(attachment_ids),
                AnswerAttachment.deleted_at.is_(None),
            )
            .order_by(AnswerAttachment.sort_order, AnswerAttachment.created_at)
        ).all()
    )
    if not attachments:
        raise PermanentTaskError("识别图片不存在")
    return answer, attachments


def _image_path(settings: Settings, attachment: AnswerAttachment):
    base = settings.answers_dir.resolve()
    for relative in (
        attachment.processed_relative_path,
        attachment.original_relative_path,
    ):
        if not relative:
            continue
        path = (base / relative).resolve()
        if path.is_relative_to(base) and path.is_file():
            return path
    raise PermanentTaskError("答案图片文件不存在")


def _apply_results(
    session: Session,
    answer: AnswerRecord,
    attachments: list[AnswerAttachment],
    texts: list[str],
    *,
    source: str,
    task_id: str,
    confidences: list[float | None] | None = None,
) -> str:
    if answer.recognition_task_id != task_id:
        raise PermanentTaskError("识别任务已被更新的任务取代")
    now = now_ms()
    confidences = confidences or [None] * len(attachments)
    for attachment, text, confidence in zip(attachments, texts, confidences):
        attachment.ocr_text = text
        attachment.ocr_confidence = confidence
        attachment.recognition_status = "recognized"
        attachment.recognition_source = source
        attachment.recognition_task_id = task_id
        attachment.updated_at = now
    recognized = "\n".join(text for text in texts if text).strip()
    answer.recognized_text = recognized or None
    answer.recognition_status = "recognized"
    answer.recognition_task_id = task_id
    answer.updated_at = now
    session.commit()
    return recognized


def _handle_ocr(
    ctx: TaskContext, settings: Settings, answer_id: str, attachment_ids: list[str]
) -> TaskResult:
    with ctx.session_factory() as session:
        answer, attachments = _load_answer(session, answer_id, attachment_ids)
        settings_map = get_settings_map(session)
        paths = [(item, _image_path(settings, item)) for item in attachments]
    try:
        service = OCRService.from_settings(settings_map, settings)
        results = []
        for item, path in paths:
            ctx.check_cancelled()
            result = service.recognize_with_timeout(path)
            results.append(result)
    except TaskCancelled:
        raise
    except Exception as exc:
        _mark_failed(
            ctx.session_factory,
            answer_id,
            attachment_ids,
            str(exc) or "OCR 识别失败",
            ctx.task_id,
        )
        raise PermanentTaskError("OCR 识别失败，已保留旧文本") from exc
    with ctx.session_factory() as session:
        answer, attachments = _load_answer(session, answer_id, attachment_ids)
        recognized = _apply_results(
            session,
            answer,
            attachments,
            [result.text for result in results],
            source="ocr",
            task_id=ctx.task_id,
            confidences=[result.confidence for result in results],
        )
    ctx.log("info", "OCR 识别完成", {"answer_id": answer_id, "characters": len(recognized)})
    return TaskResult(status="succeeded", result={"method": "ocr", "characters": len(recognized)})


def _image_message(path, mime_type: str) -> dict[str, Any]:
    data = base64.b64encode(path.read_bytes()).decode("ascii")
    return {
        "role": "user",
        "content": [
            {
                "type": "text",
                "text": "请准确识别这张图片中的全部文字。只返回识别文本，不要解释。",
            },
            {
                "type": "image_url",
                "image_url": {"url": f"data:{mime_type};base64,{data}"},
            },
        ],
    }


def _handle_vision(
    ctx: TaskContext, settings: Settings, answer_id: str, attachment_ids: list[str]
) -> TaskResult:
    ai_task_id = ctx.payload.get("ai_task_id")
    if not isinstance(ai_task_id, str):
        raise PermanentTaskError("视觉识别缺少 ai_task_id")
    with ctx.session_factory() as session:
        ai_task = session.get(AiTask, ai_task_id)
        if ai_task is None:
            raise PermanentTaskError("AI 任务记录不存在")
        provider, model = _model_context(ctx, ai_task)
    begin_ai_task(ctx, ai_task_id)
    usage_sink = _usage_sink(ctx, ai_task_id)
    client = OpenAICompatibleClient(
        provider,
        model,
        settings=settings,
        usage_sink=usage_sink,
        request_type="image_recognition",
    )
    try:
        with ctx.session_factory() as session:
            answer, attachments = _load_answer(session, answer_id, attachment_ids)
            paths = [(item, _image_path(settings, item)) for item in attachments]
        texts = []
        for index, (attachment, path) in enumerate(paths, start=1):
            ctx.check_cancelled()
            result = client.chat(
                [_image_message(path, attachment.mime_type)],
                temperature=0,
                request_type="image_recognition",
            )
            texts.append(result.text.strip())
            ctx.set_progress(min(95, int(index / len(paths) * 95)))
        with ctx.session_factory() as session:
            answer, attachments = _load_answer(session, answer_id, attachment_ids)
            recognized = _apply_results(
                session,
                answer,
                attachments,
                texts,
                source="vision_ai",
                task_id=ctx.task_id,
            )
    except TaskCancelled:
        raise
    except (AIClientError, NotFoundError, PermanentTaskError) as exc:
        _mark_failed(
            ctx.session_factory, answer_id, attachment_ids, str(exc), ctx.task_id
        )
        raise PermanentTaskError(
            getattr(exc, "message", None) or str(exc) or "视觉识别失败"
        ) from exc
    except Exception as exc:
        _mark_failed(
            ctx.session_factory, answer_id, attachment_ids, str(exc), ctx.task_id
        )
        raise PermanentTaskError("视觉识别失败，已保留旧文本") from exc
    summary = {"method": "vision", "characters": len(recognized)}
    if not finish_ai_task(
        ctx,
        ai_task_id,
        status="succeeded",
        result=summary,
    ):
        raise TaskCancelled()
    log_ai_task(ctx, ai_task_id, "info", "视觉识别完成", summary)
    ctx.log("info", "视觉识别完成", {"answer_id": answer_id, "characters": len(recognized)})
    return TaskResult(status="succeeded", result=summary)


def handle_image_recognition(ctx: TaskContext, settings: Settings) -> TaskResult:
    answer_id = ctx.payload.get("answer_id")
    attachment_ids = ctx.payload.get("attachment_ids") or []
    method = ctx.payload.get("method")
    if not isinstance(answer_id, str) or not isinstance(attachment_ids, list):
        raise PermanentTaskError("识别任务缺少答案或图片")
    if method == "vision":
        ai_task_id = ctx.payload.get("ai_task_id")
        try:
            return _handle_vision(ctx, settings, answer_id, [str(item) for item in attachment_ids])
        except TaskCancelled:
            if isinstance(ai_task_id, str):
                finish_ai_task(
                    ctx,
                    ai_task_id,
                    status="cancelled",
                    error_code="cancelled",
                    error_message="任务已取消",
                )
            raise
        except PermanentTaskError as exc:
            if isinstance(ai_task_id, str):
                finish_ai_task(
                    ctx,
                    ai_task_id,
                    status="failed",
                    error_code="failed",
                    error_message=str(exc),
                )
            raise
    try:
        return _handle_ocr(ctx, settings, answer_id, [str(item) for item in attachment_ids])
    except TaskCancelled:
        raise
    except PermanentTaskError:
        raise


def register_answer_handlers(registry: HandlerRegistry, settings: Settings) -> None:
    registry.register(
        "image_recognition",
        lambda ctx: handle_image_recognition(ctx, settings),
    )
