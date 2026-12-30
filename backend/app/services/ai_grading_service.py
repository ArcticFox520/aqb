"""Create AI grading tasks for submitted text/image answers."""
from __future__ import annotations

import json
from typing import Any

from sqlalchemy import select
from sqlalchemy.orm import Session

from app.core.errors import AppError, ConflictError, ErrorCode
from app.models import AnswerAttachment, AnswerRecord, GradingResult
from app.services import ai_service
from app.services.ai_task_service import create_ai_task


def _capabilities(model) -> dict:
    try:
        value = json.loads(model.capabilities_json or "{}")
    except (TypeError, ValueError):
        return {}
    return value if isinstance(value, dict) else {}


def _current_grading(session: Session, answer_id: str) -> GradingResult | None:
    return session.scalar(
        select(GradingResult).where(
            GradingResult.answer_record_id == answer_id,
            GradingResult.is_current == 1,
        )
    )


def trigger_grading(
    session: Session,
    answer: AnswerRecord,
    *,
    force: bool = False,
) -> tuple[Any, Any, str]:
    if answer.status == "draft":
        raise ConflictError("请先提交答案再判分")
    current = _current_grading(session, answer.id)
    if current is not None:
        if current.status == "confirmed":
            raise AppError(
                "已确认的评分不能重新判分，只能人工改分",
                code=ErrorCode.GRADING_CONFIRMED,
                http_status=409,
            )
        if current.status in {"pending_confirmation", "rejected"} and not force:
            raise ConflictError("已有待确认或已驳回评分，需要 force=true 才能重新判分")
    attachments = list(
        session.scalars(
            select(AnswerAttachment).where(
                AnswerAttachment.answer_record_id == answer.id,
                AnswerAttachment.deleted_at.is_(None),
            )
        ).all()
    )
    has_images = bool(attachments) or answer.answer_mode in {"image", "mixed"}
    purpose = "image_grading" if has_images else "text_grading"
    provider, model = ai_service.resolve_model_for_purpose(session, purpose)
    if purpose == "image_grading":
        vision = _capabilities(model).get("vision")
        if not isinstance(vision, dict) or vision.get("supported") is not True:
            raise AppError(
                "图片判分用途模型未声明支持视觉，请先完成视觉能力检测或更换模型",
                code=ErrorCode.MODEL_CAPABILITY,
                http_status=409,
                data={"purpose": purpose, "capability": "vision"},
            )
    payload = {
        "answer_id": answer.id,
        "question_id": answer.question_id,
        "purpose": purpose,
    }
    background, ai_task = create_ai_task(
        session,
        task_type=purpose,
        payload=payload,
        provider=provider,
        model=model,
        related_entity_type="answer_record",
        related_entity_id=answer.id,
        max_attempts=1,
    )
    return background, ai_task, purpose
