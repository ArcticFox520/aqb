"""Phase 4 grading review, confirmation, adjustment and rejection."""
from __future__ import annotations

import json
from typing import Any

from sqlalchemy import func, select
from sqlalchemy.orm import Session

from app.core.errors import AppError, BusinessValidationError, ConflictError, NotFoundError
from app.db.base import now_ms
from app.models import (
    AnswerRecord,
    GradingAdjustment,
    GradingResult,
    Question,
    QuestionVersion,
)
from app.services import attachment_service, learning_service, practice_service


def _loads(raw: str | None) -> Any:
    if not raw:
        return None
    try:
        return json.loads(raw)
    except (TypeError, ValueError):
        return None


def get_grading_or_404(session: Session, grading_id: str) -> GradingResult:
    grading = session.get(GradingResult, grading_id)
    if grading is None:
        raise NotFoundError("评分结果不存在")
    return grading


def _answer(session: Session, grading: GradingResult) -> AnswerRecord:
    answer = session.get(AnswerRecord, grading.answer_record_id)
    if answer is None:
        raise NotFoundError("作答记录不存在")
    return answer


def _snapshot(session: Session, answer: AnswerRecord) -> dict[str, Any]:
    version = session.get(QuestionVersion, answer.question_version_id)
    if version is None:
        return {}
    return _loads(version.snapshot_json) or {}


def serialize_grading(grading: GradingResult) -> dict[str, Any]:
    return {
        "id": grading.id,
        "answer_record_id": grading.answer_record_id,
        "question_id": grading.question_id,
        "attempt_no": grading.attempt_no,
        "is_current": bool(grading.is_current),
        "method": grading.method,
        "status": grading.status,
        "raw_score": grading.raw_score,
        "final_score": grading.final_score,
        "max_score": grading.max_score,
        "scoring_points": _loads(grading.scoring_points_json),
        "reason": grading.reason,
        "loss_reason": grading.loss_reason,
        "reference_answer": grading.reference_answer,
        "suggestions": grading.suggestions,
        "confidence": grading.confidence,
        "provider_id": grading.provider_id,
        "provider_name": grading.provider_name,
        "model_id": grading.model_id,
        "model_name": grading.model_name,
        "ai_task_id": grading.ai_task_id,
        "confirmed_at": grading.confirmed_at,
        "rejected_at": grading.rejected_at,
        "reject_reason": grading.reject_reason,
        "created_at": grading.created_at,
        "updated_at": grading.updated_at,
    }


def _adjustment(item: GradingAdjustment) -> dict[str, Any]:
    return {
        "id": item.id,
        "grading_result_id": item.grading_result_id,
        "answer_record_id": item.answer_record_id,
        "before_score": item.before_score,
        "after_score": item.after_score,
        "reason": item.reason,
        "adjusted_at": item.adjusted_at,
    }


def _answer_detail(session: Session, grading: GradingResult) -> dict[str, Any]:
    answer = _answer(session, grading)
    detail = attachment_service.serialize_answer(session, answer)
    snapshot = _snapshot(session, answer)
    detail["question"].update(
        {
            "reference_answer": snapshot.get("reference_answer"),
            "explanation": snapshot.get("explanation"),
            "scoring_rubric": snapshot.get("scoring_rubric"),
        }
    )
    detail["grading"] = serialize_grading(grading)
    detail["linked"] = learning_service.linkage_for_grading(session, grading)
    return detail


def list_gradings(
    session: Session,
    *,
    session_id: str | None = None,
    question_id: str | None = None,
    answer_record_id: str | None = None,
    status: str | None = None,
    method: str | None = None,
    question_type: str | None = None,
    created_from: int | None = None,
    created_to: int | None = None,
    page: int = 1,
    page_size: int = 20,
) -> dict[str, Any]:
    conditions = []
    if session_id:
        conditions.append(
            GradingResult.answer_record_id.in_(
                select(AnswerRecord.id).where(AnswerRecord.session_id == session_id)
            )
        )
    if question_id:
        conditions.append(GradingResult.question_id == question_id)
    if answer_record_id:
        conditions.append(GradingResult.answer_record_id == answer_record_id)
    if status:
        conditions.append(GradingResult.status == status)
    if method:
        conditions.append(GradingResult.method == method)
    if question_type:
        conditions.append(
            GradingResult.question_id.in_(
                select(Question.id).where(Question.type == question_type)
            )
        )
    if created_from is not None:
        conditions.append(GradingResult.created_at >= created_from)
    if created_to is not None:
        conditions.append(GradingResult.created_at <= created_to)
    base = select(GradingResult)
    if conditions:
        base = base.where(*conditions)
    total = session.scalar(
        select(func.count()).select_from(base.subquery())
    ) or 0
    rows = session.scalars(
        base.order_by(GradingResult.created_at.desc(), GradingResult.id.desc())
        .offset((page - 1) * page_size)
        .limit(page_size)
    ).all()
    items = []
    for grading in rows:
        answer = session.get(AnswerRecord, grading.answer_record_id)
        snapshot = _snapshot(session, answer) if answer is not None else {}
        items.append(
            {
                "id": grading.id,
                "answer_record_id": grading.answer_record_id,
                "question_id": grading.question_id,
                "session_id": answer.session_id if answer is not None else None,
                "answer_mode": answer.answer_mode if answer is not None else None,
                "question": {
                    "stem": snapshot.get("stem"),
                    "type": snapshot.get("type"),
                },
                "status": grading.status,
                "is_current": bool(grading.is_current),
                "method": grading.method,
                "raw_score": grading.raw_score,
                "final_score": grading.final_score,
                "max_score": grading.max_score,
                "confidence": grading.confidence,
                "provider_name": grading.provider_name,
                "model_name": grading.model_name,
                "created_at": grading.created_at,
                "confirmed_at": grading.confirmed_at,
                "rejected_at": grading.rejected_at,
                "reject_reason": grading.reject_reason,
            }
        )
    return {
        "items": items,
        "total": total,
        "page": page,
        "page_size": page_size,
    }


def confirm_grading(session: Session, grading: GradingResult) -> dict[str, Any]:
    ensure_grading_current(grading)
    if grading.status != "pending_confirmation":
        raise ConflictError("只有待确认评分可以确认")
    if grading.raw_score is None:
        raise ConflictError("评分缺少分数，不能确认")
    now = now_ms()
    grading.final_score = grading.raw_score
    grading.status = "confirmed"
    grading.confirmed_at = now
    grading.updated_at = now
    answer = _answer(session, grading)
    answer.status = "graded"
    answer.graded_at = answer.graded_at or now
    answer.updated_at = now
    session.flush()
    linkage = learning_service.apply_confirmed_grading(session, grading)
    session.commit()
    practice_service.refresh_finished_summary(session, answer.session_id)
    return {
        "grading": serialize_grading(grading),
        "adjustments": [
            _adjustment(item)
            for item in session.scalars(
                select(GradingAdjustment)
                .where(GradingAdjustment.answer_record_id == answer.id)
                .order_by(GradingAdjustment.adjusted_at, GradingAdjustment.id)
            ).all()
        ],
        "linked": linkage,
    }


def adjust_grading(
    session: Session, grading: GradingResult, *, score: float, reason: str
) -> dict[str, Any]:
    ensure_grading_current(grading)
    if grading.status == "superseded":
        raise ConflictError("已作废的评分不能改分")
    if not str(reason or "").strip():
        raise BusinessValidationError("改分原因不能为空")
    if score < 0 or score > grading.max_score:
        raise BusinessValidationError("分数必须在 0 到满分之间")
    before = (
        grading.final_score
        if grading.status == "confirmed" and grading.final_score is not None
        else grading.raw_score
    )
    if before is None:
        raise ConflictError("评分缺少原始分数")
    now = now_ms()
    grading.final_score = float(score)
    grading.status = "confirmed"
    grading.confirmed_at = grading.confirmed_at or now
    grading.updated_at = now
    adjustment = GradingAdjustment(
        grading_result_id=grading.id,
        answer_record_id=grading.answer_record_id,
        before_score=float(before),
        after_score=float(score),
        reason=str(reason).strip(),
        adjusted_at=now,
        created_at=now,
    )
    session.add(adjustment)
    answer = _answer(session, grading)
    answer.status = "graded"
    answer.graded_at = answer.graded_at or now
    answer.updated_at = now
    session.flush()
    linkage = learning_service.apply_confirmed_grading(session, grading)
    session.commit()
    practice_service.refresh_finished_summary(session, answer.session_id)
    return {
        "grading": serialize_grading(grading),
        "adjustments": [
            _adjustment(item)
            for item in session.scalars(
                select(GradingAdjustment)
                .where(GradingAdjustment.answer_record_id == answer.id)
                .order_by(GradingAdjustment.adjusted_at, GradingAdjustment.id)
            ).all()
        ],
        "linked": linkage,
    }


def reject_grading(
    session: Session, grading: GradingResult, *, reason: str
) -> dict[str, Any]:
    ensure_grading_current(grading)
    if grading.status != "pending_confirmation":
        raise ConflictError("只有待确认评分可以驳回")
    if not str(reason or "").strip():
        raise BusinessValidationError("驳回原因不能为空")
    now = now_ms()
    grading.status = "rejected"
    grading.final_score = None
    grading.rejected_at = now
    grading.reject_reason = str(reason).strip()
    grading.updated_at = now
    answer = _answer(session, grading)
    answer.updated_at = now
    session.commit()
    from app.services import exam_service

    exam_service.reconcile_exam_record(session, answer.session_id)
    practice_service.refresh_finished_summary(session, answer.session_id)
    return {
        "grading": serialize_grading(grading),
        "linked": learning_service.linkage_for_grading(session, grading),
    }


def get_grading_detail(session: Session, grading: GradingResult) -> dict[str, Any]:
    return _answer_detail(session, grading)


def batch_confirm(session_factory, ids: list[str]) -> dict[str, Any]:
    succeeded = []
    failed = []
    for grading_id in dict.fromkeys(str(item) for item in ids):
        with session_factory() as session:
            try:
                grading = get_grading_or_404(session, grading_id)
                result = confirm_grading(session, grading)
                succeeded.append({"id": grading_id, **result})
            except AppError as exc:
                session.rollback()
                failed.append({"id": grading_id, "reason": exc.message})
    return {"succeeded": succeeded, "failed": failed}


def ensure_grading_current(grading: GradingResult) -> None:
    if grading.status == "superseded" or not grading.is_current:
        raise ConflictError("评分结果不是当前版本")
