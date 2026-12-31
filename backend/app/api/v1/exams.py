"""Mock exam paper endpoints (attempt endpoints are added later in Phase 5)."""
from __future__ import annotations

from fastapi import APIRouter, Depends, Query, Request
from pydantic import BaseModel
from sqlalchemy.orm import Session

from app.api.deps import get_db
from app.core.responses import success_response
from app.services import exam_service

router = APIRouter(prefix="/exams", tags=["exams"])


class ExamQuestionInput(BaseModel):
    question_id: str
    score: float


class ExamGroupInput(BaseModel):
    count: int
    score_each: float
    bank_ids: list[str] = []
    category_ids: list[str] = []
    knowledge_point_ids: list[str] = []
    types: list[str] = []
    difficulties: list[str] = []


class ExamPaperInput(BaseModel):
    title: str
    description: str | None = None
    bank_ids: list[str] = []
    publish: bool = True
    duration_minutes: int = 60
    total_score: float
    questions: list[ExamQuestionInput] | None = None
    groups: list[ExamGroupInput] | None = None


@router.get("")
def list_exams(
    request: Request,
    status: str | None = None,
    page: int = Query(default=1, ge=1),
    page_size: int = Query(default=20, ge=1, le=200),
    session: Session = Depends(get_db),
):
    rows, total = exam_service.list_papers(
        session, status=status, page=page, page_size=page_size
    )
    return success_response(
        request,
        {
            "items": [
                exam_service.serialize_paper(session, paper, detail=False)
                for paper in rows
            ],
            "total": total,
            "page": page,
            "page_size": page_size,
        },
    )


@router.post("", status_code=201)
def create_exam(
    request: Request,
    body: ExamPaperInput,
    session: Session = Depends(get_db),
):
    paper = exam_service.create_paper(
        session,
        title=body.title,
        description=body.description,
        bank_ids=body.bank_ids,
        publish=body.publish,
        duration_minutes=body.duration_minutes,
        total_score=body.total_score,
        questions=(
            [item.model_dump() for item in body.questions]
            if body.questions is not None
            else None
        ),
        groups=(
            [item.model_dump() for item in body.groups]
            if body.groups is not None
            else None
        ),
    )
    return success_response(
        request, exam_service.serialize_paper(session, paper), status_code=201
    )


@router.get("/{paper_id}")
def get_exam(
    request: Request,
    paper_id: str,
    session: Session = Depends(get_db),
):
    paper = exam_service.get_paper_or_404(session, paper_id)
    return success_response(
        request, exam_service.serialize_paper(session, paper, detail=True)
    )


@router.put("/{paper_id}")
def update_exam(
    request: Request,
    paper_id: str,
    body: ExamPaperInput,
    session: Session = Depends(get_db),
):
    paper = exam_service.get_paper_or_404(session, paper_id)
    paper = exam_service.update_paper(
        session,
        paper,
        title=body.title,
        description=body.description,
        bank_ids=body.bank_ids,
        publish=body.publish,
        duration_minutes=body.duration_minutes,
        total_score=body.total_score,
        questions=(
            [item.model_dump() for item in body.questions]
            if body.questions is not None
            else None
        ),
        groups=(
            [item.model_dump() for item in body.groups]
            if body.groups is not None
            else None
        ),
    )
    return success_response(
        request, exam_service.serialize_paper(session, paper, detail=True)
    )


@router.delete("/{paper_id}")
def delete_exam(
    request: Request,
    paper_id: str,
    session: Session = Depends(get_db),
):
    paper = exam_service.get_paper_or_404(session, paper_id)
    paper = exam_service.archive_paper(session, paper)
    return success_response(
        request, exam_service.serialize_paper(session, paper, detail=True)
    )
