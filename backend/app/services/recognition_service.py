"""Answer image recognition task creation and confirmation."""
from __future__ import annotations

import json
from typing import Any

from sqlalchemy import select
from sqlalchemy.orm import Session

from app.core.config import Settings
from app.core.errors import AppError, BusinessValidationError, ConflictError, NotFoundError
from app.core.errors import ErrorCode
from app.db.base import now_ms
from app.models import AnswerAttachment, AnswerRecord, BackgroundTask
from app.document_parser.ocr import OCRService
from app.services import ai_service
from app.services.ai_task_service import create_ai_task
from app.services.settings_service import get_settings_map


def _capabilities(model) -> dict[str, Any]:
    try:
        value = json.loads(model.capabilities_json or "{}")
    except (TypeError, ValueError):
        return {}
    return value if isinstance(value, dict) else {}


def _ensure_draft(answer: AnswerRecord) -> None:
    if answer.status != "draft":
        raise ConflictError("提交后的答案不可重新识别或确认文本")


def _attachments(
    session: Session, answer: AnswerRecord, attachment_ids: list[str] | None
) -> list[AnswerAttachment]:
    current = list(
        session.scalars(
            select(AnswerAttachment)
            .where(
                AnswerAttachment.answer_record_id == answer.id,
                AnswerAttachment.deleted_at.is_(None),
            )
            .order_by(AnswerAttachment.sort_order, AnswerAttachment.created_at)
        ).all()
    )
    if not attachment_ids:
        if not current:
            raise BusinessValidationError("请先上传答案图片")
        return current
    by_id = {item.id: item for item in current}
    requested = list(dict.fromkeys(str(item) for item in attachment_ids))
    if any(item not in by_id for item in requested):
        raise NotFoundError("识别图片不存在")
    return [by_id[item] for item in requested]


def _require_vision(session: Session) -> tuple[Any, Any]:
    provider, model = ai_service.resolve_model_for_purpose(
        session, "image_recognition"
    )
    vision = _capabilities(model).get("vision")
    supported = vision.get("supported") if isinstance(vision, dict) else None
    if supported is not True:
        raise AppError(
            "识别用途模型未声明支持视觉，请先执行视觉能力检测或更换模型",
            code=ErrorCode.MODEL_CAPABILITY,
            http_status=409,
            data={"purpose": "image_recognition", "capability": "vision"},
        )
    return provider, model


def recognize_answer(
    session: Session,
    answer: AnswerRecord,
    *,
    attachment_ids: list[str] | None,
    method: str,
    settings: Settings,
) -> tuple[BackgroundTask, Any | None, str]:
    _ensure_draft(answer)
    if method not in {"auto", "ocr", "vision"}:
        raise BusinessValidationError("识别方式只能是 auto/ocr/vision")
    if answer.recognition_status == "pending" and answer.recognition_task_id:
        active = session.get(BackgroundTask, answer.recognition_task_id)
        if active is not None and active.status in {"pending", "running"}:
            raise ConflictError("已有识别任务正在进行，请等待完成或先取消")
    attachments = _attachments(session, answer, attachment_ids)
    settings_map = get_settings_map(session)
    ocr_available = False
    try:
        ocr_available = bool(
            OCRService.from_settings(settings_map, settings).diagnose().ok
        )
    except Exception:
        ocr_available = False
    provider = model = None
    if method == "ocr":
        if not ocr_available:
            raise ConflictError("OCR 当前不可用，请使用视觉识别或检查 OCR 配置")
        effective = "ocr"
    elif method == "vision":
        provider, model = _require_vision(session)
        effective = "vision"
    elif ocr_available:
        effective = "ocr"
    else:
        provider, model = _require_vision(session)
        effective = "vision"
    payload = {
        "answer_id": answer.id,
        "attachment_ids": [item.id for item in attachments],
        "method": effective,
    }
    now = now_ms()
    if effective == "ocr":
        background = BackgroundTask(
            task_type="image_recognition",
            status="pending",
            payload_json=json.dumps(payload, ensure_ascii=False),
            related_entity_type="answer_record",
            related_entity_id=answer.id,
            max_attempts=1,
            created_at=now,
            updated_at=now,
        )
        session.add(background)
        session.flush()
        ai_task = None
    else:
        background, ai_task = create_ai_task(
            session,
            task_type="image_recognition",
            payload=payload,
            provider=provider,
            model=model,
            related_entity_type="answer_record",
            related_entity_id=answer.id,
            max_attempts=1,
        )
    answer.recognition_task_id = background.id
    answer.recognition_status = "pending"
    answer.updated_at = now
    for attachment in attachments:
        attachment.recognition_status = "pending"
        attachment.updated_at = now
    session.commit()
    return background, ai_task, effective


def confirm_recognition(
    session: Session, answer: AnswerRecord, *, text: str
) -> AnswerRecord:
    _ensure_draft(answer)
    now = now_ms()
    answer.answer_text = text
    answer.recognition_status = "confirmed"
    answer.recognition_confirmed_at = now
    answer.updated_at = now
    session.commit()
    return answer
