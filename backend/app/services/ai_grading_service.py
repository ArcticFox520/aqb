"""Create AI grading tasks for submitted text/image answers."""
from __future__ import annotations

import json
from typing import Any

from sqlalchemy import select
from sqlalchemy.orm import Session

from app.core.errors import (
    AppError,
    BusinessValidationError,
    ConflictError,
    ErrorCode,
)
from app.db.base import now_ms
from app.models import (
    AiTask,
    AnswerAttachment,
    AnswerRecord,
    GradingResult,
    QuestionVersion,
)
from app.services import ai_service, practice_service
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


def _loads(raw: str | None) -> Any:
    if not raw:
        return None
    try:
        return json.loads(raw)
    except (TypeError, ValueError):
        return None


def _snapshot(session: Session, answer: AnswerRecord) -> dict[str, Any]:
    version = session.get(QuestionVersion, answer.question_version_id)
    if version is None:
        raise ConflictError("作答对应的题目版本不存在")
    return _loads(version.snapshot_json) or {}


def _active_grading_task(session: Session, answer_id: str) -> AiTask | None:
    return session.scalar(
        select(AiTask).where(
            AiTask.related_entity_type == "answer_record",
            AiTask.related_entity_id == answer_id,
            AiTask.task_type.in_(["text_grading", "image_grading"]),
            AiTask.status.in_(["pending", "running"]),
        ).limit(1)
    )


def trigger_grading(
    session: Session,
    answer: AnswerRecord,
    *,
    force: bool = False,
) -> tuple[Any, Any, str]:
    if answer.status == "draft":
        raise ConflictError("请先提交答案再判分")
    snapshot = _snapshot(session, answer)
    question_type = snapshot.get("type")
    if question_type in {
        "single_choice",
        "multiple_choice",
        "true_false",
        "fill_blank",
    }:
        if _loads(answer.answer_json) is None:
            raise BusinessValidationError("客观题图片作答需要填写结构化答案后再提交")
        raise BusinessValidationError("客观题使用规则判分，不创建 AI 判分任务")
    if _active_grading_task(session, answer.id) is not None:
        raise ConflictError("该作答已有判分任务正在进行")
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
    if current is not None:
        now = now_ms()
        current.is_current = 0
        if current.status == "pending_confirmation":
            current.status = "superseded"
        current.updated_at = now
        answer.status = "submitted"
        answer.graded_at = None
        answer.updated_at = now
        session.flush()
    from app.services import exam_service

    exam_service.reconcile_exam_record(session, answer.session_id)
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
    practice_service.refresh_finished_summary(session, answer.session_id)
    return background, ai_task, purpose
