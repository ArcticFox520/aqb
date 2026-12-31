"""Practice session creation, lifecycle and detail endpoints."""
from __future__ import annotations

from typing import Any

from fastapi import APIRouter, Body, Depends, Query, Request
from pydantic import BaseModel
from sqlalchemy.orm import Session

from app.api.deps import get_db
from app.core.responses import success_response
from app.services import answer_service, practice_service

router = APIRouter(prefix="/practice", tags=["practice"])


class PracticeStartRequest(BaseModel):
    mode: str
    bank_id: str | None = None
    category_ids: list[str] = []
    knowledge_point_ids: list[str] = []
    types: list[str] = []
    difficulties: list[str] = []
    count: int = 20
    question_ids: list[str] = []
    random_seed: int | None = None
    title: str | None = None


class PracticeFinishRequest(BaseModel):
    auto_submit: bool = False


class AnswerSaveRequest(BaseModel):
    question_id: str
    answer_mode: str = "text"
    answer_text: str | None = None
    answer_json: Any = None
    time_spent_ms: int | None = None


class PracticeSubmitRequest(BaseModel):
    question_ids: list[str] | None = None


@router.post("/start", status_code=201)
def start_practice(
    request: Request,
    body: PracticeStartRequest,
    session: Session = Depends(get_db),
):
    practice_session = practice_service.create_session(
        session,
        mode=body.mode,
        bank_id=body.bank_id,
        category_ids=body.category_ids,
        knowledge_point_ids=body.knowledge_point_ids,
        types=body.types,
        difficulties=body.difficulties,
        count=body.count,
        question_ids=body.question_ids,
        random_seed=body.random_seed,
        title=body.title,
    )
    return success_response(
        request,
        practice_service.serialize_session(session, practice_session),
        status_code=201,
    )


@router.post("/preview")
def preview_practice(
    request: Request,
    body: PracticeStartRequest,
    session: Session = Depends(get_db),
):
    return success_response(
        request,
        practice_service.preview_session(
            session,
            mode=body.mode,
            bank_id=body.bank_id,
            category_ids=body.category_ids,
            knowledge_point_ids=body.knowledge_point_ids,
            types=body.types,
            difficulties=body.difficulties,
            count=body.count,
            question_ids=body.question_ids,
        ),
    )


@router.get("/sessions")
def list_practice_sessions(
    request: Request,
    session_type: str | None = None,
    status: str | None = None,
    from_ts: int | None = Query(default=None, alias="from"),
    to_ts: int | None = Query(default=None, alias="to"),
    page: int = Query(default=1, ge=1),
    page_size: int = Query(default=20, ge=1, le=200),
    session: Session = Depends(get_db),
):
    rows, total = practice_service.list_sessions(
        session,
        session_type=session_type,
        status=status,
        from_ts=from_ts,
        to_ts=to_ts,
        page=page,
        page_size=page_size,
    )
    return success_response(
        request,
        {
            "items": [
                practice_service.serialize_session(session, row, detail=False)
                for row in rows
            ],
            "total": total,
            "page": page,
            "page_size": page_size,
        },
    )


@router.get("/sessions/{session_id}")
def practice_session_detail(
    request: Request,
    session_id: str,
    session: Session = Depends(get_db),
):
    practice_session = practice_service.get_session_or_404(session, session_id)
    return success_response(
        request, practice_service.serialize_session(session, practice_session)
    )


@router.post("/sessions/{session_id}/answer")
def save_practice_answer(
    request: Request,
    session_id: str,
    body: AnswerSaveRequest,
    session: Session = Depends(get_db),
):
    practice_session = practice_service.get_session_or_404(session, session_id)
    answer = answer_service.save_answer(
        session,
        practice_session,
        question_id=body.question_id,
        answer_mode=body.answer_mode,
        answer_text=body.answer_text,
        answer_json=body.answer_json,
        time_spent_ms=body.time_spent_ms,
    )
    return success_response(
        request,
        {
            "answer_record_id": answer.id,
            "attempt_no": answer.attempt_no,
            "status": "draft",
        },
    )


@router.post("/sessions/{session_id}/submit")
def submit_practice_answers(
    request: Request,
    session_id: str,
    body: PracticeSubmitRequest | None = Body(default=None),
    session: Session = Depends(get_db),
):
    practice_session = practice_service.get_session_or_404(session, session_id)
    data = body or PracticeSubmitRequest()
    result = answer_service.submit_answers(
        session, practice_session, data.question_ids
    )
    has_tasks = any(item.get("task_id") for item in result.get("results", []))
    return success_response(request, result, status_code=202 if has_tasks else 200)


@router.post("/sessions/{session_id}/pause")
def pause_practice_session(
    request: Request,
    session_id: str,
    session: Session = Depends(get_db),
):
    practice_session = practice_service.get_session_or_404(session, session_id)
    practice_session = practice_service.pause_session(session, practice_session)
    return success_response(
        request, practice_service.serialize_session(session, practice_session)
    )


@router.post("/sessions/{session_id}/resume")
def resume_practice_session(
    request: Request,
    session_id: str,
    session: Session = Depends(get_db),
):
    practice_session = practice_service.get_session_or_404(session, session_id)
    practice_session = practice_service.resume_session(session, practice_session)
    return success_response(
        request, practice_service.serialize_session(session, practice_session)
    )


@router.post("/sessions/{session_id}/finish")
def finish_practice_session(
    request: Request,
    session_id: str,
    payload: PracticeFinishRequest | None = Body(default=None),
    session: Session = Depends(get_db),
):
    practice_session = practice_service.get_session_or_404(session, session_id)
    data = payload or PracticeFinishRequest()
    practice_session = practice_service.finish_session(
        session, practice_session, auto_submit=data.auto_submit
    )
    return success_response(
        request, practice_service.serialize_session(session, practice_session)
    )
