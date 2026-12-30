"""AI generation task, result and review endpoints."""
from __future__ import annotations

from typing import Any

from fastapi import APIRouter, Depends, Query, Request
from pydantic import BaseModel, Field
from sqlalchemy import func, select
from sqlalchemy.orm import Session

from app.api.deps import get_db
from app.core.errors import BusinessValidationError, NotFoundError
from app.core.responses import success_response
from app.db.base import now_ms
from app.models import AiTask, BackgroundTask, Question
from app.services import ai_task_service, generation_service, question_service

router = APIRouter(prefix="/ai/generation", tags=["generation"])


class GenerationRequest(BaseModel):
    bank_id: str
    document_id: str | None = None
    knowledge_point_ids: list[str] | None = None
    category_id: str | None = None
    count: int | None = None
    question_types: list[str] | None = None
    difficulty: str | None = None
    model_id: str | None = None
    instructions: str | None = None
    auto_extract_knowledge: bool = True


class ReviewRequest(BaseModel):
    question_ids: list[str] | None = None
    confirm_all: bool = False
    reject_all: bool = False
    reason: str | None = None


def _generation_or_404(session: Session, generation_id: str) -> AiTask:
    task = session.get(AiTask, generation_id)
    if task is None or task.task_type != "question_generation":
        raise NotFoundError("生成任务不存在")
    return task


def _counts(session: Session, generation_id: str) -> dict[str, int]:
    rows = session.execute(
        select(Question.review_status, func.count(Question.id))
        .where(
            Question.ai_task_id == generation_id,
            Question.deleted_at.is_(None),
        )
        .group_by(Question.review_status)
    ).all()
    counts = {
        "generated": 0,
        "validated": 0,
        "pending_review": 0,
        "approved": 0,
        "rejected": 0,
    }
    for status, count in rows:
        counts[status] = int(count or 0)
        counts["generated"] += int(count or 0)
        counts["validated"] += int(count or 0)
    return counts


def _serialize_generation(session: Session, task: AiTask, *, detail: bool = False) -> dict[str, Any]:
    data = ai_task_service.serialize_ai_task(task, detail=detail)
    data["counts"] = _counts(session, task.id)
    background = (
        session.get(BackgroundTask, task.background_task_id)
        if task.background_task_id
        else None
    )
    if background is not None:
        data["progress"] = background.progress
        data["task_id"] = background.id
        data["task_status"] = background.status
    return data


@router.post("", status_code=202)
def create_generation(
    request: Request,
    body: GenerationRequest,
    session: Session = Depends(get_db),
):
    background, ai_task = generation_service.create_generation_task(
        session,
        bank_id=body.bank_id,
        document_id=body.document_id,
        knowledge_point_ids=body.knowledge_point_ids,
        category_id=body.category_id,
        count=body.count,
        question_types=body.question_types,
        difficulty=body.difficulty,
        model_id=body.model_id,
        instructions=body.instructions,
        auto_extract_knowledge=body.auto_extract_knowledge,
    )
    return success_response(
        request,
        {"generation_id": ai_task.id, "task_id": background.id},
        status_code=202,
    )


@router.get("")
def list_generations(
    request: Request,
    status: str | None = None,
    document_id: str | None = None,
    from_ts: int | None = Query(default=None, alias="from"),
    to_ts: int | None = Query(default=None, alias="to"),
    page: int = Query(default=1, ge=1),
    page_size: int = Query(default=20, ge=1, le=200),
    session: Session = Depends(get_db),
):
    tasks, total = ai_task_service.list_ai_tasks(
        session,
        task_type="question_generation",
        status=status,
        document_id=document_id,
        from_ts=from_ts,
        to_ts=to_ts,
        page=page,
        page_size=page_size,
    )
    return success_response(
        request,
        {
            "items": [
                _serialize_generation(session, task, detail=False) for task in tasks
            ],
            "total": total,
            "page": page,
            "page_size": page_size,
        },
    )


@router.get("/{generation_id}")
def generation_detail(
    request: Request, generation_id: str, session: Session = Depends(get_db)
):
    task = _generation_or_404(session, generation_id)
    return success_response(
        request, _serialize_generation(session, task, detail=True)
    )


@router.get("/{generation_id}/results")
def generation_results(
    request: Request,
    generation_id: str,
    review_status: str | None = None,
    page: int = Query(default=1, ge=1),
    page_size: int = Query(default=20, ge=1, le=200),
    session: Session = Depends(get_db),
):
    _generation_or_404(session, generation_id)
    conditions = [
        Question.ai_task_id == generation_id,
        Question.deleted_at.is_(None),
    ]
    if review_status:
        conditions.append(Question.review_status == review_status)
    total = int(
        session.scalar(
            select(func.count()).select_from(Question).where(*conditions)
        )
        or 0
    )
    rows = list(
        session.scalars(
            select(Question)
            .where(*conditions)
            .order_by(Question.created_at, Question.id)
            .offset((page - 1) * page_size)
            .limit(page_size)
        ).all()
    )
    items = question_service.serialize_questions(session, rows, detail=True)
    for item in items:
        item["validation_warnings"] = []
    return success_response(
        request,
        {
            "items": items,
            "total": total,
            "page": page,
            "page_size": page_size,
        },
    )


def _review_targets(
    session: Session,
    generation_id: str,
    *,
    question_ids: list[str] | None,
    review_all: bool,
) -> tuple[list[Question], list[dict[str, Any]]]:
    skipped: list[dict[str, Any]] = []
    if question_ids:
        targets = []
        for question_id in dict.fromkeys(question_ids):
            question = session.get(Question, question_id)
            if question is None or question.deleted_at is not None:
                skipped.append({"question_id": question_id, "reason": "题目不存在"})
            elif question.ai_task_id != generation_id:
                skipped.append({"question_id": question_id, "reason": "题目不属于该生成批次"})
            else:
                targets.append(question)
        return targets, skipped
    if review_all:
        return list(
            session.scalars(
                select(Question).where(
                    Question.ai_task_id == generation_id,
                    Question.deleted_at.is_(None),
                )
            ).all()
        ), skipped
    raise BusinessValidationError("必须提供 question_ids 或 all 标志")


@router.post("/{generation_id}/confirm")
def confirm_generation(
    request: Request,
    generation_id: str,
    body: ReviewRequest,
    session: Session = Depends(get_db),
):
    _generation_or_404(session, generation_id)
    targets, skipped = _review_targets(
        session,
        generation_id,
        question_ids=body.question_ids,
        review_all=body.confirm_all,
    )
    approved = 0
    for question in targets:
        if question.review_status != "pending_review":
            skipped.append(
                {
                    "question_id": question.id,
                    "reason": f"当前审核状态为 {question.review_status}",
                }
            )
            continue
        try:
            question_service.validate_existing_question(session, question)
        except Exception as exc:
            skipped.append(
                {
                    "question_id": question.id,
                    "reason": getattr(exc, "message", None) or str(exc) or "校验失败",
                }
            )
            continue
        question.review_status = "approved"
        question.reviewed_at = now_ms()
        question.rejected_reason = None
        question.updated_at = now_ms()
        approved += 1
    session.commit()
    return success_response(
        request,
        {"approved": approved, "skipped": skipped, "counts": _counts(session, generation_id)},
    )


@router.post("/{generation_id}/reject")
def reject_generation(
    request: Request,
    generation_id: str,
    body: ReviewRequest,
    session: Session = Depends(get_db),
):
    _generation_or_404(session, generation_id)
    reason = str(body.reason or "").strip()
    if not reason:
        raise BusinessValidationError("驳回原因不能为空")
    targets, skipped = _review_targets(
        session,
        generation_id,
        question_ids=body.question_ids,
        review_all=body.reject_all,
    )
    rejected = 0
    for question in targets:
        if question.review_status != "pending_review":
            skipped.append(
                {
                    "question_id": question.id,
                    "reason": f"当前审核状态为 {question.review_status}",
                }
            )
            continue
        question.review_status = "rejected"
        question.rejected_reason = reason[:2000]
        question.reviewed_at = now_ms()
        question.updated_at = now_ms()
        rejected += 1
    session.commit()
    return success_response(
        request,
        {"rejected": rejected, "skipped": skipped, "counts": _counts(session, generation_id)},
    )
