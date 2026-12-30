"""Question CRUD, versions and (later) import/export endpoints."""
from __future__ import annotations

from typing import Any

from fastapi import APIRouter, Depends, Query, Request
from pydantic import BaseModel, Field
from sqlalchemy.orm import Session

from app.api.deps import get_db
from app.core.responses import success_response
from app.services import question_service

router = APIRouter(prefix="/questions", tags=["questions"])


class QuestionCreate(BaseModel):
    bank_id: str
    category_id: str | None = None
    type: str
    stem: str
    options: list[dict[str, str]] | None = None
    answer_json: Any = None
    reference_answer: str | None = None
    explanation: str | None = None
    difficulty: str = "medium"
    default_score: float = 1.0
    scoring_rubric: list[dict[str, Any]] | None = None
    knowledge_point_ids: list[str] | None = None
    primary_knowledge_point_id: str | None = None
    tag_ids: list[str] | None = None
    source_document_id: str | None = None
    source_page_numbers: list[int] | None = None
    source_excerpt: str | None = None


class QuestionUpdate(BaseModel):
    bank_id: str | None = None
    category_id: str | None = None
    type: str | None = None
    stem: str | None = None
    options: list[dict[str, str]] | None = None
    answer_json: Any = None
    reference_answer: str | None = None
    explanation: str | None = None
    difficulty: str | None = None
    default_score: float | None = None
    scoring_rubric: list[dict[str, Any]] | None = None
    knowledge_point_ids: list[str] | None = None
    primary_knowledge_point_id: str | None = None
    tag_ids: list[str] | None = None


def _detail(session: Session, question) -> dict[str, Any]:
    return question_service.serialize_questions(session, [question], detail=True)[0]


@router.get("")
def list_questions(
    request: Request,
    bank_id: str | None = None,
    category_id: str | None = None,
    include_subcategories: bool = Query(default=True),
    knowledge_point_id: str | None = None,
    tag_id: str | None = None,
    type: str | None = None,
    difficulty: str | None = None,
    review_status: str | None = None,
    status: str | None = None,
    created_via: str | None = None,
    ai_generated: bool | None = Query(default=None),
    source_document_id: str | None = None,
    q: str | None = Query(default=None, max_length=200),
    from_ts: int | None = Query(default=None, alias="from"),
    to_ts: int | None = Query(default=None, alias="to"),
    sort: str = Query(default="created_at"),
    order: str = Query(default="desc"),
    page: int = Query(default=1, ge=1),
    page_size: int = Query(default=20, ge=1, le=200),
    session: Session = Depends(get_db),
):
    rows, total = question_service.list_questions(
        session,
        bank_id=bank_id,
        category_id=category_id,
        include_subcategories=include_subcategories,
        knowledge_point_id=knowledge_point_id,
        tag_id=tag_id,
        question_type=type,
        difficulty=difficulty,
        review_status=review_status,
        status=status,
        created_via=created_via,
        ai_generated=ai_generated,
        source_document_id=source_document_id,
        q=q,
        from_ts=from_ts,
        to_ts=to_ts,
        sort=sort,
        order=order,
        page=page,
        page_size=page_size,
    )
    return success_response(
        request,
        {
            "items": question_service.serialize_questions(session, rows),
            "total": total,
            "page": page,
            "page_size": page_size,
        },
    )


@router.post("", status_code=201)
def create_question(
    request: Request, body: QuestionCreate, session: Session = Depends(get_db)
):
    question = question_service.create_question(
        session,
        body.model_dump(),
        review_status="approved",
        created_via="manual",
    )
    return success_response(request, _detail(session, question), status_code=201)


@router.get("/{question_id}")
def get_question(
    request: Request, question_id: str, session: Session = Depends(get_db)
):
    question = question_service.get_question_or_404(session, question_id)
    return success_response(request, _detail(session, question))


@router.put("/{question_id}")
def update_question(
    request: Request,
    question_id: str,
    body: QuestionUpdate,
    session: Session = Depends(get_db),
):
    question = question_service.get_question_or_404(session, question_id)
    fields = body.model_dump(exclude_unset=True)
    question = question_service.update_question(session, question, fields)
    return success_response(request, _detail(session, question))


@router.delete("/{question_id}")
def delete_question(
    request: Request, question_id: str, session: Session = Depends(get_db)
):
    question = question_service.get_question_or_404(session, question_id)
    question_service.delete_question(session, question)
    return success_response(request, {"deleted": True})


@router.post("/{question_id}/restore")
def restore_question(
    request: Request, question_id: str, session: Session = Depends(get_db)
):
    question = question_service.get_question_for_restore(session, question_id)
    question = question_service.restore_question(session, question)
    return success_response(request, _detail(session, question))


@router.get("/{question_id}/versions")
def question_versions(
    request: Request,
    question_id: str,
    page: int = Query(default=1, ge=1),
    page_size: int = Query(default=20, ge=1, le=200),
    session: Session = Depends(get_db),
):
    question_service.get_question_or_404(session, question_id)
    items, total = question_service.list_question_versions(
        session, question_id, page=page, page_size=page_size
    )
    return success_response(
        request,
        {
            "items": items,
            "total": total,
            "page": page,
            "page_size": page_size,
        },
    )


@router.get("/{question_id}/versions/{version_no}")
def question_version(
    request: Request,
    question_id: str,
    version_no: int,
    session: Session = Depends(get_db),
):
    question_service.get_question_or_404(session, question_id)
    version = question_service.get_question_version(
        session, question_id, version_no
    )
    return success_response(request, question_service.serialize_question_version(version))


@router.post("/{question_id}/versions/{version_no}/restore")
def restore_question_version(
    request: Request,
    question_id: str,
    version_no: int,
    session: Session = Depends(get_db),
):
    question = question_service.get_question_or_404(session, question_id)
    version = question_service.get_question_version(
        session, question_id, version_no
    )
    question = question_service.restore_question_version(session, question, version)
    return success_response(request, _detail(session, question))
