"""Favorite question management."""
from __future__ import annotations

from typing import Any

from sqlalchemy import func, select
from sqlalchemy.orm import Session

from app.core.errors import ConflictError, NotFoundError
from app.db.base import now_ms
from app.models import (
    Favorite,
    Question,
    QuestionBank,
    QuestionTagRelation,
)

VISIBLE_CONDITIONS = (
    Question.review_status == "approved",
    Question.status == "active",
    Question.deleted_at.is_(None),
)


def get_favorite_or_404(session: Session, favorite_id: str) -> Favorite:
    favorite = session.get(Favorite, favorite_id)
    if favorite is None:
        raise NotFoundError("收藏记录不存在")
    return favorite


def _question_or_404(session: Session, question_id: str) -> Question:
    question = session.scalar(
        select(Question).where(Question.id == question_id, *VISIBLE_CONDITIONS)
    )
    if question is None:
        raise NotFoundError("题目不存在或不可用")
    return question


def serialize_favorite(session: Session, favorite: Favorite) -> dict[str, Any]:
    question = session.get(Question, favorite.question_id)
    bank = session.get(QuestionBank, question.bank_id) if question is not None else None
    tags = (
        [
            {"id": relation.tag_id}
            for relation in session.scalars(
                select(QuestionTagRelation).where(
                    QuestionTagRelation.question_id == favorite.question_id
                )
            ).all()
        ]
        if question is not None
        else []
    )
    return {
        "id": favorite.id,
        "question_id": favorite.question_id,
        "note": favorite.note,
        "created_at": favorite.created_at,
        "updated_at": favorite.updated_at,
        "question": {
            "id": question.id if question is not None else None,
            "bank_id": question.bank_id if question is not None else None,
            "bank_name": bank.name if bank is not None else None,
            "stem": question.stem if question is not None else None,
            "type": question.type if question is not None else None,
            "difficulty": question.difficulty if question is not None else None,
        },
        "tags": tags,
    }


def add_favorite(
    session: Session, *, question_id: str, note: str | None = None
) -> dict[str, Any]:
    question = _question_or_404(session, question_id)
    existing = session.scalar(
        select(Favorite).where(Favorite.question_id == question.id)
    )
    if existing is not None:
        raise ConflictError("该题目已收藏")
    now = now_ms()
    favorite = Favorite(
        question_id=question.id,
        note=note,
        created_at=now,
        updated_at=now,
    )
    session.add(favorite)
    session.commit()
    return serialize_favorite(session, favorite)


def list_favorites(
    session: Session,
    *,
    tag_id: str | None = None,
    question_id: str | None = None,
    page: int = 1,
    page_size: int = 20,
) -> tuple[list[dict[str, Any]], int]:
    conditions = [
        *VISIBLE_CONDITIONS,
    ]
    if question_id:
        conditions.append(Favorite.question_id == question_id)
    if tag_id:
        conditions.append(
            Favorite.question_id.in_(
                select(QuestionTagRelation.question_id).where(
                    QuestionTagRelation.tag_id == tag_id
                )
            )
        )
    base = (
        select(Favorite)
        .join(Question, Question.id == Favorite.question_id)
        .where(*conditions)
    )
    total = int(
        session.scalar(select(func.count()).select_from(base.subquery())) or 0
    )
    rows = session.scalars(
        base.order_by(Favorite.created_at.desc(), Favorite.id.desc())
        .offset((page - 1) * page_size)
        .limit(page_size)
    ).all()
    return [serialize_favorite(session, row) for row in rows], total


def update_favorite(
    session: Session, favorite: Favorite, *, note: str | None
) -> dict[str, Any]:
    favorite.note = note
    favorite.updated_at = now_ms()
    session.commit()
    return serialize_favorite(session, favorite)


def delete_favorite(session: Session, favorite: Favorite) -> None:
    session.delete(favorite)
    session.commit()
