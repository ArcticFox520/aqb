"""Spaced-review scheduling, records, sessions and history."""
from __future__ import annotations

import json
from datetime import datetime, timedelta
from typing import Any
from zoneinfo import ZoneInfo

from sqlalchemy import func, select
from sqlalchemy.orm import Session

from app.core.errors import BusinessValidationError, ConflictError, NotFoundError
from app.db.base import now_ms
from app.models import (
    AnswerRecord,
    GradingResult,
    KnowledgePoint,
    PracticeSession,
    Question,
    QuestionKnowledgePoint,
    QuestionVersion,
    ReviewRecord,
)
from app.services import practice_service, review_strategy

CONFIG_DEFAULT = {
    "name": "sm2",
    "initial_interval_days": 1,
    "ease_default": 2.5,
    "min_ease": 1.3,
    "mastered_interval_days": 21,
    "quality_from_ratio": [
        {"min_ratio": 0.9, "quality": 5},
        {"min_ratio": 0.75, "quality": 4},
        {"min_ratio": 0.5, "quality": 3},
        {"min_ratio": 0.25, "quality": 2},
        {"min_ratio": 0.0, "quality": 1},
    ],
}


def _loads(raw: str | None) -> Any:
    if not raw:
        return None
    try:
        return json.loads(raw)
    except (TypeError, ValueError):
        return None


def _review_config(settings_map: dict[str, Any]) -> dict[str, Any]:
    config = settings_map.get("review.strategy")
    return config if isinstance(config, dict) else CONFIG_DEFAULT


def _include_exams(settings_map: dict[str, Any]) -> bool:
    return bool(settings_map.get("review.include_exams", False))


def _timezone(settings_map: dict[str, Any]) -> ZoneInfo:
    try:
        return ZoneInfo(str(settings_map.get("stats.timezone", "Asia/Shanghai")))
    except Exception:
        return ZoneInfo("Asia/Shanghai")


def _today_bounds(settings_map: dict[str, Any], now: int) -> tuple[int, int]:
    tz = _timezone(settings_map)
    current = datetime.fromtimestamp(now / 1000, tz)
    start = datetime(current.year, current.month, current.day, tzinfo=tz)
    end = start + timedelta(days=1)
    return int(start.timestamp() * 1000), int(end.timestamp() * 1000)


def get_review_or_404(session: Session, record_id: str) -> ReviewRecord:
    record = session.get(ReviewRecord, record_id)
    if record is None:
        raise NotFoundError("复习记录不存在")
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


def serialize_record(session: Session, record: ReviewRecord) -> dict[str, Any]:
    question = session.get(Question, record.question_id)
    return {
        "id": record.id,
        "question_id": record.question_id,
        "question": {
            "id": question.id if question is not None else None,
            "bank_id": question.bank_id if question is not None else None,
            "stem": question.stem if question is not None else None,
            "type": question.type if question is not None else None,
            "difficulty": question.difficulty if question is not None else None,
        },
        "knowledge_points": _knowledge_points(session, record.question_id),
        "due_at": record.due_at,
        "interval_days": record.interval_days,
        "ease_factor": record.ease_factor,
        "repetitions": record.repetitions,
        "lapses": record.lapses,
        "mastery_level": record.mastery_level,
        "last_reviewed_at": record.last_reviewed_at,
        "last_quality": record.last_quality,
        "last_answer_record_id": record.last_answer_record_id,
        "last_grading_result_id": record.last_grading_result_id,
        "strategy": record.strategy,
        "status": record.status,
    }


def apply_confirmed_grading(
    session: Session,
    grading: GradingResult,
    answer: AnswerRecord,
    snapshot: dict[str, Any],
    settings_map: dict[str, Any],
) -> ReviewRecord | None:
    if grading.status != "confirmed" or not grading.is_current:
        return None
    practice_session = session.get(PracticeSession, answer.session_id)
    if practice_session is None:
        return None
    if practice_session.session_type not in {"practice", "review", "exam"}:
        return None
    if practice_session.session_type == "exam" and not _include_exams(settings_map):
        return None
    record = session.scalar(
        select(ReviewRecord).where(ReviewRecord.question_id == answer.question_id)
    )
    if record is not None and record.last_grading_result_id == grading.id:
        return record
    if grading.final_score is None or grading.max_score <= 0:
        return record
    config = _review_config(settings_map)
    strategy = review_strategy.get_strategy(str(config.get("name", "sm2")))
    quality = review_strategy.quality_for_ratio(
        config, float(grading.final_score) / float(grading.max_score)
    )
    state = (
        review_strategy.ReviewState(
            interval_days=record.interval_days,
            ease_factor=record.ease_factor,
            repetitions=record.repetitions,
            lapses=record.lapses,
            mastery_level=record.mastery_level,
            status=record.status,
        )
        if record is not None
        else None
    )
    now = grading.confirmed_at or now_ms()
    result = strategy.schedule(state, quality=quality, now=now, config=config)
    if record is None:
        record = ReviewRecord(
            question_id=answer.question_id,
            due_at=result.due_at,
            interval_days=result.interval_days,
            ease_factor=result.ease_factor,
            repetitions=result.repetitions,
            lapses=result.lapses,
            mastery_level=result.mastery_level,
            last_reviewed_at=now,
            last_quality=quality,
            last_answer_record_id=answer.id,
            last_grading_result_id=grading.id,
            strategy=strategy.name,
            status=result.status,
            created_at=now,
            updated_at=now,
        )
        session.add(record)
    else:
        record.due_at = result.due_at
        record.interval_days = result.interval_days
        record.ease_factor = result.ease_factor
        record.repetitions = result.repetitions
        record.lapses = result.lapses
        record.mastery_level = result.mastery_level
        record.last_reviewed_at = now
        record.last_quality = quality
        record.last_answer_record_id = answer.id
        record.last_grading_result_id = grading.id
        record.strategy = strategy.name
        record.status = result.status
        record.updated_at = now
    session.flush()
    return record


def list_records(
    session: Session,
    *,
    due_before: int | None = None,
    due_after: int | None = None,
    status: str | None = None,
    mastery_level: int | None = None,
    knowledge_point_id: str | None = None,
    question_id: str | None = None,
    due_only: bool = False,
    page: int = 1,
    page_size: int = 20,
) -> tuple[list[dict[str, Any]], int]:
    conditions = [Question.deleted_at.is_(None)]
    if due_only:
        conditions.append(ReviewRecord.status == "active")
        conditions.append(ReviewRecord.due_at <= now_ms())
    if due_before is not None:
        conditions.append(ReviewRecord.due_at <= due_before)
    if due_after is not None:
        conditions.append(ReviewRecord.due_at >= due_after)
    if status:
        conditions.append(ReviewRecord.status == status)
    if mastery_level is not None:
        conditions.append(ReviewRecord.mastery_level == mastery_level)
    if question_id:
        conditions.append(ReviewRecord.question_id == question_id)
    if knowledge_point_id:
        conditions.append(
            ReviewRecord.question_id.in_(
                select(QuestionKnowledgePoint.question_id).where(
                    QuestionKnowledgePoint.knowledge_point_id == knowledge_point_id
                )
            )
        )
    base = (
        select(ReviewRecord)
        .join(Question, Question.id == ReviewRecord.question_id)
        .where(*conditions)
    )
    total = int(
        session.scalar(select(func.count()).select_from(base.subquery())) or 0
    )
    rows = session.scalars(
        base.order_by(ReviewRecord.due_at.asc(), ReviewRecord.id.asc())
        .offset((page - 1) * page_size)
        .limit(page_size)
    ).all()
    return [serialize_record(session, row) for row in rows], total


def update_record(
    session: Session, record: ReviewRecord, *, status: str
) -> dict[str, Any]:
    if status not in {"active", "paused", "mastered"}:
        raise BusinessValidationError("status 只能是 active、paused 或 mastered")
    record.status = status
    record.updated_at = now_ms()
    session.commit()
    return serialize_record(session, record)


def summary(session: Session, settings_map: dict[str, Any]) -> dict[str, Any]:
    now = now_ms()
    start, end = _today_bounds(settings_map, now)
    active = list(
        session.scalars(
            select(ReviewRecord).where(ReviewRecord.status == "active")
        ).all()
    )
    due_now = [item for item in active if item.due_at <= now]
    due_today = [item for item in active if start <= item.due_at < end]
    overdue = [item for item in active if item.due_at < start]
    future = [item.due_at for item in active if item.due_at >= now]
    counts = {
        "active": len(active),
        "due_now": len(due_now),
        "due_today": len(due_today),
        "overdue": len(overdue),
        "paused": int(
            session.scalar(
                select(func.count())
                .select_from(ReviewRecord)
                .where(ReviewRecord.status == "paused")
            )
            or 0
        ),
        "mastered": int(
            session.scalar(
                select(func.count())
                .select_from(ReviewRecord)
                .where(ReviewRecord.status == "mastered")
            )
            or 0
        ),
        "next_due_at": min(future) if future else None,
    }
    config = _review_config(settings_map)
    return {
        **counts,
        "strategy": {
            "name": config.get("name", "sm2"),
            "initial_interval_days": config.get("initial_interval_days"),
            "ease_default": config.get("ease_default"),
            "min_ease": config.get("min_ease"),
            "mastered_interval_days": config.get("mastered_interval_days"),
            "quality_from_ratio": config.get("quality_from_ratio"),
            "include_exams": _include_exams(settings_map),
        },
    }


def start_session(
    session: Session,
    *,
    mode: str,
    question_ids: list[str] | None,
    knowledge_point_ids: list[str] | None,
    limit: int,
    include_overdue: bool,
    settings_map: dict[str, Any],
) -> PracticeSession:
    if mode not in {"due", "manual"}:
        raise BusinessValidationError("mode 只能是 due 或 manual")
    if not 1 <= int(limit) <= 100:
        raise BusinessValidationError("limit 必须在 1 到 100 之间")
    requested = list(dict.fromkeys(str(item) for item in question_ids or []))
    points = [str(item) for item in knowledge_point_ids or []]
    if mode == "manual" and not requested and not points:
        raise BusinessValidationError("手动复习必须提供 question_ids 或 knowledge_point_ids")
    now = now_ms()
    start, _end = _today_bounds(settings_map, now)
    conditions = [
        Question.review_status == "approved",
        Question.status == "active",
        Question.deleted_at.is_(None),
    ]
    if mode == "due":
        conditions.extend(
            [ReviewRecord.status == "active", ReviewRecord.due_at <= now]
        )
        if not include_overdue:
            conditions.append(ReviewRecord.due_at >= start)
    else:
        conditions.append(ReviewRecord.status.in_(["active", "mastered"]))
    if requested:
        conditions.append(ReviewRecord.question_id.in_(requested))
    if points:
        conditions.append(
            ReviewRecord.question_id.in_(
                select(QuestionKnowledgePoint.question_id).where(
                    QuestionKnowledgePoint.knowledge_point_id.in_(points)
                )
            )
        )
    selected = list(
        session.scalars(
            select(ReviewRecord)
            .join(Question, Question.id == ReviewRecord.question_id)
            .where(*conditions)
            .order_by(ReviewRecord.due_at.asc(), ReviewRecord.id.asc())
            .limit(int(limit))
        ).all()
    )
    if not selected:
        raise ConflictError(
            "当前没有到期题目" if mode == "due" else "当前没有可复习题目",
            data={"available": 0},
        )
    refs = []
    for record in selected:
        question = session.get(Question, record.question_id)
        if question is None:
            continue
        version = session.scalar(
            select(QuestionVersion).where(
                QuestionVersion.question_id == question.id,
                QuestionVersion.version_no == question.current_version_no,
            )
        )
        if version is None:
            continue
        refs.append(
            {
                "question_id": question.id,
                "question_version_id": version.id,
                "version_no": version.version_no,
                "score": question.default_score,
            }
        )
    if not refs:
        raise ConflictError("当前没有可复习题目", data={"available": 0})
    practice_session = PracticeSession(
        session_type="review",
        mode=mode,
        title="间隔复习" if mode == "due" else "手动复习",
        status="in_progress",
        config_json=json.dumps(
            {
                "mode": mode,
                "question_ids": requested,
                "knowledge_point_ids": points,
                "limit": int(limit),
                "include_overdue": bool(include_overdue),
            },
            ensure_ascii=False,
        ),
        question_refs_json=json.dumps(refs, ensure_ascii=False),
        question_count=len(refs),
        current_index=0,
        started_at=now,
        last_activity_at=now,
        active_duration_ms=0,
        active_since=now,
        created_at=now,
        updated_at=now,
    )
    session.add(practice_session)
    session.commit()
    return practice_session


def history(
    session: Session,
    *,
    from_date: str | None = None,
    to_date: str | None = None,
    settings_map: dict[str, Any] | None = None,
    page: int = 1,
    page_size: int = 20,
) -> dict[str, Any]:
    settings_map = settings_map or {}
    tz = _timezone(settings_map)
    today = datetime.now(tz).date()

    def parse(value: str | None, label: str):
        if value is None:
            return today
        try:
            return datetime.strptime(value, "%Y-%m-%d").date()
        except (TypeError, ValueError) as exc:
            raise BusinessValidationError(f"{label} 必须是 YYYY-MM-DD") from exc

    start_date = parse(from_date, "from")
    end_date = parse(to_date, "to")
    if start_date > end_date:
        raise BusinessValidationError("from 不能晚于 to")
    start = datetime(start_date.year, start_date.month, start_date.day, tzinfo=tz)
    end = datetime(end_date.year, end_date.month, end_date.day, tzinfo=tz) + timedelta(
        days=1
    )
    rows, total = practice_service.list_sessions(
        session,
        session_type="review",
        from_ts=int(start.timestamp() * 1000),
        to_ts=int(end.timestamp() * 1000) - 1,
        page=page,
        page_size=page_size,
    )
    return {
        "items": [
            practice_service.serialize_session(session, row, detail=False)
            for row in rows
        ],
        "total": total,
        "page": page,
        "page_size": page_size,
    }
