"""Dashboard aggregation queries."""
from __future__ import annotations

from sqlalchemy import func, select
from sqlalchemy.orm import Session

from app.db.base import now_ms
from app.models import (
    AnswerRecord,
    BackgroundTask,
    Document,
    GradingResult,
    PracticeSession,
    Question,
    QuestionBank,
    ReviewRecord,
    WrongQuestion,
)


def _count(session: Session, stmt) -> int:
    value = session.scalar(stmt)
    return int(value or 0)


def get_dashboard(session: Session) -> dict:
    now = now_ms()
    day_ago = now - 24 * 60 * 60 * 1000

    counts = {
        "banks": _count(
            session,
            select(func.count()).select_from(QuestionBank).where(QuestionBank.deleted_at.is_(None)),
        ),
        "questions_approved": _count(
            session,
            select(func.count())
            .select_from(Question)
            .where(
                Question.review_status == "approved",
                Question.status == "active",
                Question.deleted_at.is_(None),
            ),
        ),
        "questions_pending_review": _count(
            session,
            select(func.count())
            .select_from(Question)
            .where(
                Question.review_status == "pending_review",
                Question.status == "active",
                Question.deleted_at.is_(None),
            ),
        ),
        "documents": _count(
            session,
            select(func.count()).select_from(Document).where(Document.deleted_at.is_(None)),
        ),
        "documents_parsing": _count(
            session,
            select(func.count())
            .select_from(Document)
            .where(Document.deleted_at.is_(None), Document.status.in_(("queued", "parsing"))),
        ),
        "documents_failed": _count(
            session,
            select(func.count())
            .select_from(Document)
            .where(Document.deleted_at.is_(None), Document.status == "failed"),
        ),
        "wrong_active": _count(
            session,
            select(func.count()).select_from(WrongQuestion).where(WrongQuestion.mastered == 0),
        ),
        "due_reviews": _count(
            session,
            select(func.count())
            .select_from(ReviewRecord)
            .where(ReviewRecord.status == "active", ReviewRecord.due_at <= now),
        ),
        "pending_confirmations": _count(
            session,
            select(func.count())
            .select_from(GradingResult)
            .where(
                GradingResult.is_current == 1,
                GradingResult.status == "pending_confirmation",
            ),
        ),
        "background_pending": _count(
            session,
            select(func.count())
            .select_from(BackgroundTask)
            .where(BackgroundTask.status == "pending"),
        ),
        "background_failed_24h": _count(
            session,
            select(func.count())
            .select_from(BackgroundTask)
            .where(
                BackgroundTask.status == "failed",
                BackgroundTask.finished_at.is_not(None),
                BackgroundTask.finished_at >= day_ago,
            ),
        ),
    }

    sessions = session.scalars(
        select(PracticeSession).order_by(PracticeSession.started_at.desc()).limit(5)
    ).all()
    recent_sessions = []
    for item in sessions:
        answer_count = _count(
            session,
            select(func.count())
            .select_from(AnswerRecord)
            .where(AnswerRecord.session_id == item.id),
        )
        confirmed_count = _count(
            session,
            select(func.count())
            .select_from(GradingResult)
            .join(AnswerRecord, GradingResult.answer_record_id == AnswerRecord.id)
            .where(
                AnswerRecord.session_id == item.id,
                GradingResult.is_current == 1,
                GradingResult.status == "confirmed",
            ),
        )
        recent_sessions.append(
            {
                "id": item.id,
                "session_type": item.session_type,
                "title": item.title,
                "status": item.status,
                "started_at": item.started_at,
                "answer_count": answer_count,
                "confirmed_count": confirmed_count,
            }
        )

    tasks = session.scalars(
        select(BackgroundTask).order_by(BackgroundTask.created_at.desc()).limit(10)
    ).all()
    recent_tasks = [
        {
            "id": item.id,
            "task_type": item.task_type,
            "status": item.status,
            "progress": item.progress,
            "created_at": item.created_at,
        }
        for item in tasks
    ]

    return {
        "counts": counts,
        "recent_sessions": recent_sessions,
        "recent_tasks": recent_tasks,
        "generated_at": now,
    }
