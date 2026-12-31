"""Wrong-question review endpoints."""
from __future__ import annotations

from fastapi import APIRouter, Depends, Query, Request
from pydantic import BaseModel
from sqlalchemy.orm import Session

from app.api.deps import get_db
from app.core.responses import success_response
from app.services import wrong_service

router = APIRouter(prefix="/wrong-questions", tags=["wrong-questions"])


class WrongQuestionPatch(BaseModel):
    mastered: bool | None = None
    user_note: str | None = None


@router.get("")
def list_wrong_questions(
    request: Request,
    knowledge_point_id: str | None = None,
    question_type: str | None = Query(default=None, alias="type"),
    mastered: bool = False,
    sort: str = "last_wrong_at",
    page: int = Query(default=1, ge=1),
    page_size: int = Query(default=20, ge=1, le=200),
    session: Session = Depends(get_db),
):
    items, total = wrong_service.list_wrong_questions(
        session,
        knowledge_point_id=knowledge_point_id,
        question_type=question_type,
        mastered=mastered,
        sort=sort,
        page=page,
        page_size=page_size,
    )
    return success_response(
        request,
        {"items": items, "total": total, "page": page, "page_size": page_size},
    )


@router.patch("/{wrong_id}")
def patch_wrong_question(
    request: Request,
    wrong_id: str,
    body: WrongQuestionPatch,
    session: Session = Depends(get_db),
):
    record = wrong_service.get_wrong_or_404(session, wrong_id)
    fields = body.model_dump(exclude_unset=True)
    note = fields["user_note"] if "user_note" in fields else record.user_note
    data = wrong_service.update_wrong_question(
        session,
        record,
        mastered=fields.get("mastered"),
        user_note=note,
    )
    return success_response(request, data)


@router.get("/{wrong_id}/history")
def wrong_question_history(
    request: Request,
    wrong_id: str,
    session: Session = Depends(get_db),
):
    record = wrong_service.get_wrong_or_404(session, wrong_id)
    return success_response(request, wrong_service.history(session, record))
