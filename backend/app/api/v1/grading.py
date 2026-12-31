"""Grading review list, detail and actions."""
from __future__ import annotations

from fastapi import APIRouter, Depends, Query, Request
from pydantic import BaseModel
from sqlalchemy.orm import Session

from app.api.deps import get_db
from app.core.errors import NotFoundError
from app.core.responses import success_response
from app.models import AnswerRecord
from app.services import ai_grading_service, grading_service

router = APIRouter(tags=["grading"])


class GradingAdjustRequest(BaseModel):
    score: float
    reason: str


class GradingRejectRequest(BaseModel):
    reason: str


class GradingBatchConfirmRequest(BaseModel):
    ids: list[str]


@router.get("/grades")
def list_grades(
    request: Request,
    session_id: str | None = None,
    question_id: str | None = None,
    answer_record_id: str | None = None,
    status: str | None = None,
    method: str | None = None,
    question_type: str | None = None,
    from_: int | None = Query(default=None, alias="from"),
    to: int | None = None,
    page: int = 1,
    page_size: int = 20,
    session: Session = Depends(get_db),
):
    page = max(1, page)
    page_size = min(100, max(1, page_size))
    return success_response(
        request,
        grading_service.list_gradings(
            session,
            session_id=session_id,
            question_id=question_id,
            answer_record_id=answer_record_id,
            status=status,
            method=method,
            question_type=question_type,
            created_from=from_,
            created_to=to,
            page=page,
            page_size=page_size,
        ),
    )


@router.post("/grading/batch-confirm")
def batch_confirm_gradings(
    request: Request,
    body: GradingBatchConfirmRequest,
):
    return success_response(
        request,
        grading_service.batch_confirm(
            request.app.state.session_factory, body.ids
        ),
    )


@router.get("/grading/{grading_id}")
def grading_detail(
    request: Request,
    grading_id: str,
    session: Session = Depends(get_db),
):
    grading = grading_service.get_grading_or_404(session, grading_id)
    return success_response(
        request, grading_service.get_grading_detail(session, grading)
    )


@router.post("/grading/{grading_id}/confirm")
def confirm_grading(
    request: Request,
    grading_id: str,
    session: Session = Depends(get_db),
):
    grading = grading_service.get_grading_or_404(session, grading_id)
    return success_response(request, grading_service.confirm_grading(session, grading))


@router.post("/grading/{grading_id}/adjust")
def adjust_grading(
    request: Request,
    grading_id: str,
    body: GradingAdjustRequest,
    session: Session = Depends(get_db),
):
    grading = grading_service.get_grading_or_404(session, grading_id)
    return success_response(
        request,
        grading_service.adjust_grading(
            session, grading, score=body.score, reason=body.reason
        ),
    )


@router.post("/grading/{grading_id}/reject")
def reject_grading(
    request: Request,
    grading_id: str,
    body: GradingRejectRequest,
    session: Session = Depends(get_db),
):
    grading = grading_service.get_grading_or_404(session, grading_id)
    return success_response(
        request, grading_service.reject_grading(session, grading, reason=body.reason)
    )


@router.post("/grading/{grading_id}/regrade")
def regrade_grading(
    request: Request,
    grading_id: str,
    session: Session = Depends(get_db),
):
    grading = grading_service.get_grading_or_404(session, grading_id)
    grading_service.ensure_grading_current(grading)
    answer = session.get(AnswerRecord, grading.answer_record_id)
    if answer is None:
        raise NotFoundError("作答记录不存在")
    task, ai_task, purpose = ai_grading_service.trigger_grading(
        session, answer, force=True
    )
    return success_response(
        request,
        {"task_id": task.id, "ai_task_id": ai_task.id, "purpose": purpose},
        status_code=202,
    )
