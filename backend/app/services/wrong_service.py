"""Wrong-question collection and the wrong-question read API."""
from __future__ import annotations

import json
from typing import Any

from sqlalchemy import func, select
from sqlalchemy.orm import Session

from app.core.errors import BusinessValidationError, NotFoundError
from app.db.base import now_ms
from app.models import (
    AnswerRecord,
    GradingResult,
    KnowledgePoint,
    PracticeSession,
    Question,
    QuestionBank,
    QuestionKnowledgePoint,
    WrongQuestion,
)

SORT_FIELDS = {
    "last_wrong_at": (WrongQuestion.last_wrong_at, "desc"),
    "wrong_count": (WrongQuestion.wrong_count, "desc"),
    "first_wrong_at": (WrongQuestion.first_wrong_at, "asc"),
}


def _loads(raw: str | None) -> Any:
    if not raw:
        return None
    try:
        return json.loads(raw)
    except (TypeError, ValueError):
        return None


def get_wrong_or_404(session: Session, wrong_id: str) -> WrongQuestion:
    record = session.get(WrongQuestion, wrong_id)
    if record is None:
        raise NotFoundError("错题记录不存在")
    return record


def _knowledge_points(session: Session, question_id: str) -> list[dict[str, Any]]:
    rows = session.execute(
        select(QuestionKnowledgePoint, KnowledgePoint)
        .join(
            KnowledgePoint,
            KnowledgePoint.id == QuestionKnowledgePoint.knowledge_point_id,
        )
        .where(
            QuestionKnowledgePoint.question_id == question_id,
            KnowledgePoint.deleted_at.is_(None),
        )
        .order_by(QuestionKnowledgePoint.is_primary.desc(), KnowledgePoint.sort_order)
    ).all()
    return [
        {
            "id": point.id,
            "name": point.name,
            "is_primary": bool(relation.is_primary),
        }
        for relation, point in rows
    ]


def serialize_wrong(session: Session, record: WrongQuestion) -> dict[str, Any]:
    question = session.get(Question, record.question_id)
    bank = session.get(QuestionBank, question.bank_id) if question is not None else None
    return {
        "id": record.id,
        "question_id": record.question_id,
        "question": {
            "id": question.id if question is not None else None,
            "bank_id": question.bank_id if question is not None else None,
            "bank_name": bank.name if bank is not None else None,
            "stem": question.stem if question is not None else None,
            "type": question.type if question is not None else None,
            "difficulty": question.difficulty if question is not None else None,
        },
        "wrong_count": record.wrong_count,
        "first_wrong_at": record.first_wrong_at,
        "last_wrong_at": record.last_wrong_at,
        "wrong_reason": record.wrong_reason,
        "user_note": record.user_note,
        "mastered": bool(record.mastered),
        "mastered_at": record.mastered_at,
        "knowledge_points": _knowledge_points(session, record.question_id),
        "last_answer_record_id": record.last_answer_record_id,
        "last_grading_result_id": record.last_grading_result_id,
        "last_session_id": record.last_session_id,
    }


def upsert_from_grading(
    session: Session,
    grading: GradingResult,
    answer: AnswerRecord,
    snapshot: dict[str, Any] | None = None,
) -> WrongQuestion | None:
    """Record a confirmed wrong result; never count the same grading twice."""
    if grading.status != "confirmed" or not grading.is_current:
        return None
    if grading.final_score is None or grading.max_score <= 0:
        return None
    if grading.final_score >= grading.max_score:
        return None
    record = session.scalar(
        select(WrongQuestion).where(WrongQuestion.question_id == answer.question_id)
    )
    if record is not None and record.last_grading_result_id == grading.id:
        return record
    now = grading.confirmed_at or now_ms()
    reason = grading.loss_reason or grading.reason
    if record is None:
        record = WrongQuestion(
            question_id=answer.question_id,
            question_version_id=answer.question_version_id,
            wrong_count=1,
            first_wrong_at=now,
            last_wrong_at=now,
            last_answer_record_id=answer.id,
            last_grading_result_id=grading.id,
            last_session_id=answer.session_id,
            wrong_reason=reason,
            mastered=0,
            created_at=now,
            updated_at=now,
        )
        session.add(record)
    else:
        record.question_version_id = answer.question_version_id
        record.wrong_count += 1
        record.last_wrong_at = now
        record.last_answer_record_id = answer.id
        record.last_grading_result_id = grading.id
        record.last_session_id = answer.session_id
        record.wrong_reason = reason
        record.mastered = 0
        record.mastered_at = None
        record.updated_at = now
    session.flush()
    return record


def list_wrong_questions(
    session: Session,
    *,
    knowledge_point_id: str | None = None,
    question_type: str | None = None,
    mastered: bool = False,
    sort: str = "last_wrong_at",
    page: int = 1,
    page_size: int = 20,
) -> tuple[list[dict[str, Any]], int]:
    if sort not in SORT_FIELDS:
        raise BusinessValidationError("sort 只能是 last_wrong_at、wrong_count 或 first_wrong_at")
    conditions = [
        Question.deleted_at.is_(None),
        WrongQuestion.mastered == (1 if mastered else 0),
    ]
    if question_type:
        conditions.append(Question.type == question_type)
    if knowledge_point_id:
        conditions.append(
            WrongQuestion.question_id.in_(
                select(QuestionKnowledgePoint.question_id).where(
                    QuestionKnowledgePoint.knowledge_point_id == knowledge_point_id
                )
            )
        )
    base = (
        select(WrongQuestion)
        .join(Question, Question.id == WrongQuestion.question_id)
        .where(*conditions)
    )
    total = int(
        session.scalar(select(func.count()).select_from(base.subquery())) or 0
    )
    column, direction = SORT_FIELDS[sort]
    order = column.desc() if direction == "desc" else column.asc()
    rows = session.scalars(
        base.order_by(order, WrongQuestion.id.asc())
        .offset((page - 1) * page_size)
        .limit(page_size)
    ).all()
    return [serialize_wrong(session, row) for row in rows], total


def update_wrong_question(
    session: Session,
    record: WrongQuestion,
    *,
    mastered: bool | None,
    user_note: str | None,
) -> dict[str, Any]:
    now = now_ms()
    if mastered is not None:
        record.mastered = 1 if mastered else 0
        record.mastered_at = now if mastered else None
    record.user_note = user_note
    record.updated_at = now
    session.commit()
    return serialize_wrong(session, record)


def history(session: Session, record: WrongQuestion) -> dict[str, Any]:
    answers = list(
        session.scalars(
            select(AnswerRecord)
            .where(
                AnswerRecord.question_id == record.question_id,
                AnswerRecord.status != "draft",
            )
            .order_by(AnswerRecord.submitted_at.desc(), AnswerRecord.created_at.desc())
        ).all()
    )
    items = []
    for answer in answers:
        practice_session = session.get(PracticeSession, answer.session_id)
        gradings = list(
            session.scalars(
                select(GradingResult)
                .where(GradingResult.answer_record_id == answer.id)
                .order_by(GradingResult.attempt_no.asc(), GradingResult.id.asc())
            ).all()
        )
        current = next((item for item in gradings if item.is_current), None)
        items.append(
            {
                "answer_record_id": answer.id,
                "session_id": answer.session_id,
                "session_type": practice_session.session_type
                if practice_session is not None
                else None,
                "question_id": answer.question_id,
                "question_version_id": answer.question_version_id,
                "attempt_no": answer.attempt_no,
                "status": answer.status,
                "answer_mode": answer.answer_mode,
                "answer_text": answer.answer_text,
                "answer_json": _loads(answer.answer_json),
                "is_latest": bool(answer.is_latest),
                "submitted_at": answer.submitted_at,
                "current_grading": _grading(current),
                "gradings": [_grading(item) for item in gradings],
            }
        )
    return {
        "wrong_question": serialize_wrong(session, record),
        "items": items,
    }


def _grading(grading: GradingResult | None) -> dict[str, Any] | None:
    if grading is None:
        return None
    return {
        "id": grading.id,
        "attempt_no": grading.attempt_no,
        "is_current": bool(grading.is_current),
        "status": grading.status,
        "method": grading.method,
        "raw_score": grading.raw_score,
        "final_score": grading.final_score,
        "max_score": grading.max_score,
        "confirmed_at": grading.confirmed_at,
        "rejected_at": grading.rejected_at,
        "reject_reason": grading.reject_reason,
        "provider_name": grading.provider_name,
        "model_name": grading.model_name,
        "created_at": grading.created_at,
    }
