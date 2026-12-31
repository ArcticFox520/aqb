"""Practice session selection, question snapshots and lifecycle."""
from __future__ import annotations

import json
import random
from typing import Any

from sqlalchemy import func, select
from sqlalchemy.orm import Session

from app.core.errors import BusinessValidationError, ConflictError, NotFoundError
from app.core.settings_defs import QUESTION_TYPES
from app.db.base import now_ms
from app.models import (
    AnswerRecord,
    AnswerAttachment,
    Category,
    Favorite,
    GradingResult,
    PracticeSession,
    Question,
    QuestionKnowledgePoint,
    QuestionVersion,
    WrongQuestion,
)
from app.services import question_bank_service

PRACTICE_MODES = {
    "sequential",
    "random",
    "knowledge",
    "difficulty",
    "type",
    "wrong",
    "favorite",
    "custom",
}
DIFFICULTY_VALUES = {"easy", "medium", "hard"}


def _loads(raw: str | None) -> Any:
    if not raw:
        return None
    try:
        return json.loads(raw)
    except (TypeError, ValueError):
        return None


def _category_subtree(session: Session, category_ids: list[str]) -> list[str]:
    ids = set(category_ids)
    pending = list(category_ids)
    while pending:
        children = list(
            session.scalars(
                select(Category.id).where(
                    Category.parent_id.in_(pending),
                    Category.deleted_at.is_(None),
                )
            ).all()
        )
        fresh = [child for child in children if child not in ids]
        ids.update(fresh)
        pending = fresh
    return list(ids)


def _usable_conditions(bank_id: str | None = None):
    conditions = [
        Question.review_status == "approved",
        Question.status == "active",
        Question.deleted_at.is_(None),
    ]
    if bank_id:
        conditions.append(Question.bank_id == bank_id)
    return conditions


def _candidate_query(
    session: Session,
    *,
    bank_id: str | None,
    category_ids: list[str] | None,
    knowledge_point_ids: list[str] | None,
    types: list[str] | None,
    difficulties: list[str] | None,
    mode: str,
):
    conditions = _usable_conditions(bank_id)
    if category_ids:
        conditions.append(
            Question.category_id.in_(_category_subtree(session, category_ids))
        )
    if knowledge_point_ids:
        conditions.append(
            Question.id.in_(
                select(QuestionKnowledgePoint.question_id).where(
                    QuestionKnowledgePoint.knowledge_point_id.in_(knowledge_point_ids)
                )
            )
        )
    if types:
        conditions.append(Question.type.in_(types))
    if difficulties:
        conditions.append(Question.difficulty.in_(difficulties))
    if mode == "wrong":
        conditions.append(
            Question.id.in_(
                select(WrongQuestion.question_id).where(WrongQuestion.mastered == 0)
            )
        )
    elif mode == "favorite":
        conditions.append(Question.id.in_(select(Favorite.question_id)))
    return select(Question).where(*conditions)


def _validate_start(
    *,
    mode: str,
    count: int,
    question_ids: list[str],
    knowledge_point_ids: list[str],
    types: list[str],
    difficulties: list[str],
):
    if mode not in PRACTICE_MODES:
        raise BusinessValidationError("不支持的练习模式")
    if not 1 <= int(count) <= 500:
        raise BusinessValidationError("count 必须在 1 到 500 之间")
    if mode == "knowledge" and not knowledge_point_ids:
        raise BusinessValidationError("knowledge 模式必须提供知识点")
    if mode == "difficulty" and not difficulties:
        raise BusinessValidationError("difficulty 模式必须提供难度")
    if mode == "type" and not types:
        raise BusinessValidationError("type 模式必须提供题型")
    if mode == "custom" and not question_ids:
        raise BusinessValidationError("custom 模式必须提供 question_ids")
    if any(value not in QUESTION_TYPES for value in types):
        raise BusinessValidationError("types 包含非法题型")
    if any(value not in DIFFICULTY_VALUES for value in difficulties):
        raise BusinessValidationError("difficulties 包含非法难度")


def create_session(
    session: Session,
    *,
    mode: str,
    bank_id: str | None = None,
    category_ids: list[str] | None = None,
    knowledge_point_ids: list[str] | None = None,
    types: list[str] | None = None,
    difficulties: list[str] | None = None,
    count: int = 20,
    question_ids: list[str] | None = None,
    random_seed: int | None = None,
    title: str | None = None,
) -> PracticeSession:
    category_ids = [str(item) for item in category_ids or []]
    knowledge_point_ids = [str(item) for item in knowledge_point_ids or []]
    types = [str(item) for item in types or []]
    difficulties = [str(item) for item in difficulties or []]
    requested_ids = list(dict.fromkeys(str(item) for item in question_ids or []))
    _validate_start(
        mode=mode,
        count=count,
        question_ids=requested_ids,
        knowledge_point_ids=knowledge_point_ids,
        types=types,
        difficulties=difficulties,
    )
    if bank_id:
        question_bank_service.get_bank_or_404(session, bank_id)
    query = _candidate_query(
        session,
        bank_id=bank_id,
        category_ids=category_ids,
        knowledge_point_ids=knowledge_point_ids,
        types=types,
        difficulties=difficulties,
        mode=mode,
    )
    if mode == "custom":
        available = {
            question.id: question
            for question in session.scalars(
                query.where(Question.id.in_(requested_ids))
            ).all()
        }
        if len(available) != len(requested_ids):
            raise BusinessValidationError("custom 包含不存在或不可用的题目")
        selected = [available[item] for item in requested_ids]
    else:
        if mode == "sequential":
            query = query.outerjoin(Category, Question.category_id == Category.id).order_by(
                Question.bank_id,
                Category.sort_order,
                Category.id,
                Question.created_at,
                Question.id,
            )
        else:
            query = query.order_by(Question.created_at, Question.id)
        candidates = list(session.scalars(query).all())
        if len(candidates) < int(count):
            raise ConflictError(
                "可用题目不足", data={"available": len(candidates), "requested": int(count)}
            )
        if mode == "random":
            random.Random(random_seed).shuffle(candidates)
        selected = candidates[: int(count)]
    refs = []
    for question in selected:
        version = session.scalar(
            select(QuestionVersion).where(
                QuestionVersion.question_id == question.id,
                QuestionVersion.version_no == question.current_version_no,
            )
        )
        if version is None:
            raise ConflictError(f"题目 {question.id} 缺少当前版本")
        refs.append(
            {
                "question_id": question.id,
                "question_version_id": version.id,
                "version_no": version.version_no,
                "score": question.default_score,
            }
        )
    now = now_ms()
    practice_session = PracticeSession(
        session_type="practice",
        mode=mode,
        title=title,
        bank_id=bank_id,
        status="in_progress",
        config_json=json.dumps(
            {
                "mode": mode,
                "bank_id": bank_id,
                "category_ids": category_ids,
                "knowledge_point_ids": knowledge_point_ids,
                "types": types,
                "difficulties": difficulties,
                "count": int(count),
                "question_ids": requested_ids,
                "random_seed": random_seed,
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


def preview_session(
    session: Session,
    *,
    mode: str,
    bank_id: str | None = None,
    category_ids: list[str] | None = None,
    knowledge_point_ids: list[str] | None = None,
    types: list[str] | None = None,
    difficulties: list[str] | None = None,
    count: int = 20,
    question_ids: list[str] | None = None,
) -> dict[str, Any]:
    """Return real candidate counts without creating a session."""
    if mode not in PRACTICE_MODES:
        raise BusinessValidationError("不支持的练习模式")
    if not 1 <= int(count) <= 500:
        raise BusinessValidationError("count 必须在 1 到 500 之间")
    if bank_id:
        question_bank_service.get_bank_or_404(session, bank_id)
    requested_ids = list(dict.fromkeys(str(item) for item in question_ids or []))
    category_ids = [str(item) for item in category_ids or []]
    knowledge_point_ids = [str(item) for item in knowledge_point_ids or []]
    types = [str(item) for item in types or []]
    difficulties = [str(item) for item in difficulties or []]

    def unavailable(reason: str, requested: int = 0) -> dict[str, Any]:
        return {
            "mode": mode,
            "available": 0,
            "requested": requested,
            "missing": 0,
            "enabled": False,
            "reason": reason,
        }

    if mode == "knowledge" and not knowledge_point_ids:
        return unavailable("请选择知识点")
    if mode == "difficulty" and not difficulties:
        return unavailable("请选择难度")
    if mode == "type" and not types:
        return unavailable("请选择题型")
    if mode == "custom" and not requested_ids:
        return unavailable("请选择题目")
    query = _candidate_query(
        session,
        bank_id=bank_id,
        category_ids=category_ids,
        knowledge_point_ids=knowledge_point_ids,
        types=types,
        difficulties=difficulties,
        mode=mode,
    )
    if mode == "custom":
        available = int(
            session.scalar(
                select(func.count()).select_from(
                    query.where(Question.id.in_(requested_ids)).subquery()
                )
            )
            or 0
        )
        missing = len(requested_ids) - available
        reason = None
        if available == 0:
            reason = "所选题目均不可用"
        elif missing:
            reason = f"有 {missing} 道题不可用，请重新选择"
        return {
            "mode": mode,
            "available": available,
            "requested": len(requested_ids),
            "missing": missing,
            "enabled": missing == 0,
            "reason": reason,
        }
    available = int(
        session.scalar(
            select(func.count()).select_from(query.subquery())
        )
        or 0
    )
    reason = None
    if available == 0:
        if mode == "wrong":
            reason = "暂无未掌握的错题"
        elif mode == "favorite":
            reason = "暂无收藏题目"
        else:
            reason = "当前条件下没有可用题目"
    elif available < int(count):
        reason = f"可用 {available} 题，请将数量调整为不超过 {available}"
    return {
        "mode": mode,
        "available": available,
        "requested": int(count),
        "missing": 0,
        "enabled": available >= int(count) and available > 0,
        "reason": reason,
    }


def get_session_or_404(session: Session, session_id: str) -> PracticeSession:
    practice_session = session.get(PracticeSession, session_id)
    if practice_session is None:
        raise NotFoundError("练习会话不存在")
    return practice_session


def list_sessions(
    session: Session,
    *,
    session_type: str | None = None,
    status: str | None = None,
    from_ts: int | None = None,
    to_ts: int | None = None,
    page: int = 1,
    page_size: int = 20,
):
    conditions = []
    if session_type:
        conditions.append(PracticeSession.session_type == session_type)
    if status:
        conditions.append(PracticeSession.status == status)
    if from_ts is not None:
        conditions.append(PracticeSession.started_at >= from_ts)
    if to_ts is not None:
        conditions.append(PracticeSession.started_at <= to_ts)
    total = int(
        session.scalar(
            select(func.count()).select_from(PracticeSession).where(*conditions)
        )
        or 0
    )
    rows = list(
        session.scalars(
            select(PracticeSession)
            .where(*conditions)
            .order_by(PracticeSession.created_at.desc(), PracticeSession.id.desc())
            .offset((page - 1) * page_size)
            .limit(page_size)
        ).all()
    )
    return rows, total


def serialize_session(
    session: Session, practice_session: PracticeSession, *, detail: bool = True
) -> dict[str, Any]:
    config = _loads(practice_session.config_json) or {}
    summary = (
        _summary(session, practice_session)
        if practice_session.status == "finished"
        else _loads(practice_session.summary_json)
    )
    data: dict[str, Any] = {
        "id": practice_session.id,
        "session_type": practice_session.session_type,
        "mode": practice_session.mode,
        "title": practice_session.title,
        "bank_id": practice_session.bank_id,
        "exam_paper_id": practice_session.exam_paper_id,
        "status": practice_session.status,
        "config": config,
        "question_count": practice_session.question_count,
        "current_index": practice_session.current_index,
        "started_at": practice_session.started_at,
        "last_activity_at": practice_session.last_activity_at,
        "paused_at": practice_session.paused_at,
        "finished_at": practice_session.finished_at,
        "active_duration_ms": practice_session.active_duration_ms,
        "summary": summary,
        "created_at": practice_session.created_at,
        "updated_at": practice_session.updated_at,
    }
    if not detail:
        return data
    refs = _loads(practice_session.question_refs_json) or []
    version_ids = [ref.get("question_version_id") for ref in refs if ref.get("question_version_id")]
    versions = {
        version.id: version
        for version in session.scalars(
            select(QuestionVersion).where(QuestionVersion.id.in_(version_ids))
        ).all()
    }
    answers = {
        answer.question_id: answer
        for answer in session.scalars(
            select(AnswerRecord).where(
                AnswerRecord.session_id == practice_session.id,
                AnswerRecord.is_latest == 1,
            )
        ).all()
    }
    answer_ids = [answer.id for answer in answers.values()]
    attachments: dict[str, list[Any]] = {}
    if answer_ids:
        for attachment in session.scalars(
            select(AnswerAttachment)
            .where(
                AnswerAttachment.answer_record_id.in_(answer_ids),
                AnswerAttachment.deleted_at.is_(None),
            )
            .order_by(AnswerAttachment.sort_order, AnswerAttachment.created_at)
        ).all():
            attachments.setdefault(attachment.answer_record_id, []).append(attachment)
    current_gradings = {
        grading.answer_record_id: grading
        for grading in (
            session.scalars(
                select(GradingResult).where(
                    GradingResult.answer_record_id.in_(answer_ids),
                    GradingResult.is_current == 1,
                )
            ).all()
            if answer_ids
            else []
        )
    }
    items = []
    for index, ref in enumerate(refs):
        version = versions.get(ref.get("question_version_id"))
        snapshot = _loads(version.snapshot_json) if version is not None else {}
        answer = answers.get(ref.get("question_id"))
        reveal = None
        if (
            answer is not None
            and practice_session.session_type in {"practice", "review"}
            and answer.status in {"submitted", "graded", "grading_failed"}
        ):
            from app.services import answer_service

            reveal = answer_service.serialize_reveal(
                snapshot, answer, current_gradings.get(answer.id)
            )
        item = {
            "index": index,
            "question_id": ref.get("question_id"),
            "question_version_id": ref.get("question_version_id"),
            "version_no": ref.get("version_no"),
            "score": ref.get("score"),
            "type": snapshot.get("type"),
            "stem": snapshot.get("stem"),
            "options": snapshot.get("options"),
            "difficulty": snapshot.get("difficulty"),
            "user": {
                "answer_record_id": answer.id if answer else None,
                "status": answer.status if answer else None,
                "answer_mode": answer.answer_mode if answer else "text",
                "answer_text": answer.answer_text if answer else None,
                "answer_json": _loads(answer.answer_json) if answer else None,
                "recognition_status": answer.recognition_status if answer else "none",
                "attachments": (
                    [
                        {
                            "id": attachment.id,
                            "sort_order": attachment.sort_order,
                            "original_filename": attachment.original_filename,
                            "recognition_status": attachment.recognition_status,
                            "processed": attachment.processed_relative_path is not None,
                        }
                        for attachment in attachments.get(answer.id, [])
                    ]
                    if answer
                    else []
                ),
            },
            "reveal": reveal,
        }
        items.append(item)
    data["questions"] = items
    return data


def _touch(practice_session: PracticeSession, now: int) -> None:
    practice_session.last_activity_at = now
    practice_session.updated_at = now


def pause_session(session: Session, practice_session: PracticeSession) -> PracticeSession:
    if practice_session.session_type == "exam":
        raise ConflictError("考试会话不能通过练习接口暂停")
    if practice_session.status != "in_progress":
        raise ConflictError("当前会话不可暂停")
    now = now_ms()
    if practice_session.active_since is not None:
        practice_session.active_duration_ms += max(
            0, now - practice_session.active_since
        )
    practice_session.active_since = None
    practice_session.paused_at = now
    practice_session.status = "paused"
    _touch(practice_session, now)
    session.commit()
    return practice_session


def resume_session(session: Session, practice_session: PracticeSession) -> PracticeSession:
    if practice_session.session_type == "exam":
        raise ConflictError("考试会话不能通过练习接口恢复")
    if practice_session.status != "paused":
        raise ConflictError("当前会话不可恢复")
    now = now_ms()
    practice_session.active_since = now
    practice_session.paused_at = None
    practice_session.status = "in_progress"
    _touch(practice_session, now)
    session.commit()
    return practice_session


def _summary(session: Session, practice_session: PracticeSession) -> dict[str, Any]:
    answers = list(
        session.scalars(
            select(AnswerRecord).where(
                AnswerRecord.session_id == practice_session.id,
                AnswerRecord.is_latest == 1,
            )
        ).all()
    )
    answer_ids = [answer.id for answer in answers]
    grades = (
        list(
            session.scalars(
                select(GradingResult).where(
                    GradingResult.answer_record_id.in_(answer_ids),
                    GradingResult.is_current == 1,
                )
            ).all()
        )
        if answer_ids
        else []
    )
    grade_by_answer = {grade.answer_record_id: grade for grade in grades}
    confirmed = [grade for grade in grades if grade.status == "confirmed"]
    pending_count = 0
    for answer in answers:
        if answer.status == "draft":
            continue
        grade = grade_by_answer.get(answer.id)
        if grade is not None:
            if grade.status == "pending_confirmation":
                pending_count += 1
        elif answer.status in {"submitted", "graded", "grading_failed"}:
            pending_count += 1
    return {
        "question_count": practice_session.question_count,
        "answered": len([answer for answer in answers if answer.status != "draft"]),
        "confirmed": len(confirmed),
        "pending_confirmation": pending_count,
        "score": round(sum((grade.final_score or 0) for grade in confirmed), 6),
        "max_score": round(sum(grade.max_score for grade in confirmed), 6),
    }


def refresh_finished_summary(session: Session, session_id: str) -> None:
    practice_session = session.get(PracticeSession, session_id)
    if practice_session is None or practice_session.status != "finished":
        return
    practice_session.summary_json = json.dumps(
        _summary(session, practice_session), ensure_ascii=False
    )
    practice_session.updated_at = now_ms()
    session.commit()


def finish_session(
    session: Session, practice_session: PracticeSession, *, auto_submit: bool = False
) -> PracticeSession:
    if practice_session.session_type == "exam":
        raise ConflictError("考试会话由考试接口结束")
    if practice_session.status not in {"in_progress", "paused"}:
        raise ConflictError("当前会话已结束")
    drafts = list(
        session.scalars(
            select(AnswerRecord).where(
                AnswerRecord.session_id == practice_session.id,
                AnswerRecord.status == "draft",
                AnswerRecord.is_latest == 1,
            )
        ).all()
    )
    if drafts:
        if not auto_submit:
            raise ConflictError("存在未提交草稿，请提交或选择自动提交")
        from app.services.answer_service import submit_answers

        submit_answers(session, practice_session, None)
    now = now_ms()
    if practice_session.active_since is not None:
        practice_session.active_duration_ms += max(
            0, now - practice_session.active_since
        )
    practice_session.active_since = None
    practice_session.paused_at = None
    practice_session.finished_at = now
    practice_session.status = "finished"
    practice_session.summary_json = json.dumps(
        _summary(session, practice_session), ensure_ascii=False
    )
    _touch(practice_session, now)
    session.commit()
    from app.services import statistics_service
    from app.services.settings_service import get_settings_map

    statistics_service.refresh_for_session(
        session, get_settings_map(session), practice_session
    )
    return practice_session
