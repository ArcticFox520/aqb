"""Confirmed-grading linkage to Phase 5 learning records.

Task 1 starts with wrong questions; review, statistics and exam reconciliation
are added by their owning Phase 5 tasks. The function is intentionally the
single place a confirmed grading fans out to learning side effects.
"""
from __future__ import annotations

import json
from typing import Any

from sqlalchemy import select
from sqlalchemy.orm import Session

from app.models import (
    AnswerRecord,
    GradingResult,
    QuestionVersion,
    ReviewRecord,
    WrongQuestion,
)
from app.services import review_service, wrong_service
from app.services.settings_service import get_settings_map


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
        return {}
    return _loads(version.snapshot_json) or {}


def _wrong_link(session: Session, answer: AnswerRecord) -> dict[str, Any] | None:
    record = session.scalar(
        select(WrongQuestion).where(WrongQuestion.question_id == answer.question_id)
    )
    if record is None:
        return None
    return {
        "id": record.id,
        "question_id": record.question_id,
        "wrong_count": record.wrong_count,
        "mastered": bool(record.mastered),
    }


def _review_link(session: Session, answer: AnswerRecord) -> dict[str, Any] | None:
    record = session.scalar(
        select(ReviewRecord).where(ReviewRecord.question_id == answer.question_id)
    )
    if record is None:
        return None
    return {
        "id": record.id,
        "status": record.status,
        "due_at": record.due_at,
        "mastery_level": record.mastery_level,
    }


def linkage_for_grading(
    session: Session, grading: GradingResult
) -> dict[str, Any]:
    answer = session.get(AnswerRecord, grading.answer_record_id)
    return {
        "wrong_questions": _wrong_link(session, answer) if answer is not None else None,
        "review_records": _review_link(session, answer) if answer is not None else None,
        "statistics": None,
        "exam_record": None,
    }


def apply_confirmed_grading(
    session: Session, grading: GradingResult
) -> dict[str, Any]:
    if grading.status != "confirmed" or not grading.is_current:
        return linkage_for_grading(session, grading)
    answer = session.get(AnswerRecord, grading.answer_record_id)
    if answer is None:
        return linkage_for_grading(session, grading)
    snapshot = _snapshot(session, answer)
    wrong_service.upsert_from_grading(session, grading, answer, snapshot)
    review_service.apply_confirmed_grading(
        session,
        grading,
        answer,
        snapshot,
        get_settings_map(session),
    )
    return linkage_for_grading(session, grading)
