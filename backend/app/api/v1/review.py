"""Spaced-review endpoints."""
from __future__ import annotations

from fastapi import APIRouter, Depends, Query, Request
from pydantic import BaseModel
from sqlalchemy.orm import Session

from app.api.deps import get_db
from app.core.responses import success_response
from app.services import practice_service, review_service
from app.services.settings_service import get_settings_map

router = APIRouter(prefix="/review", tags=["review"])


class ReviewStartRequest(BaseModel):
    mode: str = "due"
    question_ids: list[str] = []
    knowledge_point_ids: list[str] = []
    limit: int = 20
    include_overdue: bool = True


class ReviewRecordPatch(BaseModel):
    status: str


@router.post("/start", status_code=201)
def start_review(
    request: Request,
    body: ReviewStartRequest,
    session: Session = Depends(get_db),
):
    practice_session = review_service.start_session(
        session,
        mode=body.mode,
        question_ids=body.question_ids,
        knowledge_point_ids=body.knowledge_point_ids,
        limit=body.limit,
        include_overdue=body.include_overdue,
        settings_map=get_settings_map(session),
    )
    return success_response(
        request,
        practice_service.serialize_session(session, practice_session),
        status_code=201,
    )


@router.get("/records")
def list_review_records(
    request: Request,
    due_before: int | None = None,
    due_after: int | None = None,
    status: str | None = None,
    mastery_level: int | None = None,
    knowledge_point_id: str | None = None,
    question_id: str | None = None,
    due_only: bool = False,
    page: int = Query(default=1, ge=1),
    page_size: int = Query(default=20, ge=1, le=200),
    session: Session = Depends(get_db),
):
    items, total = review_service.list_records(
        session,
        due_before=due_before,
        due_after=due_after,
        status=status,
        mastery_level=mastery_level,
        knowledge_point_id=knowledge_point_id,
        question_id=question_id,
        due_only=due_only,
        page=page,
        page_size=page_size,
    )
    return success_response(
        request,
        {"items": items, "total": total, "page": page, "page_size": page_size},
    )


@router.patch("/records/{record_id}")
def patch_review_record(
    request: Request,
    record_id: str,
    body: ReviewRecordPatch,
    session: Session = Depends(get_db),
):
    record = review_service.get_review_or_404(session, record_id)
    return success_response(
        request,
        review_service.update_record(session, record, status=body.status),
    )


@router.get("/summary")
def review_summary(request: Request, session: Session = Depends(get_db)):
    return success_response(
        request, review_service.summary(session, get_settings_map(session))
    )


@router.get("/history")
def review_history(
    request: Request,
    from_date: str | None = Query(default=None, alias="from"),
    to_date: str | None = Query(default=None, alias="to"),
    page: int = Query(default=1, ge=1),
    page_size: int = Query(default=20, ge=1, le=200),
    session: Session = Depends(get_db),
):
    return success_response(
        request,
        review_service.history(
            session,
            from_date=from_date,
            to_date=to_date,
            settings_map=get_settings_map(session),
            page=page,
            page_size=page_size,
        ),
    )
