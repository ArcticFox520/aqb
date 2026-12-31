"""Answer detail, image attachments and processing endpoints."""
from __future__ import annotations

from typing import Any

from fastapi import APIRouter, Depends, File, Request, UploadFile
from fastapi.responses import FileResponse
from pydantic import BaseModel
from sqlalchemy.orm import Session

from app.api.deps import get_db
from app.core.errors import AppError, ConflictError, ErrorCode
from app.core.responses import success_response
from app.services import (
    ai_grading_service,
    answer_service,
    attachment_service,
    recognition_service,
)

router = APIRouter(prefix="/answers", tags=["answers"])


class AttachmentProcessRequest(BaseModel):
    rotation_degrees: int = 0
    crop: dict[str, Any] | None = None
    compress: dict[str, Any] | None = None


class AttachmentReorderRequest(BaseModel):
    attachment_ids: list[str]


class RecognizeRequest(BaseModel):
    attachment_ids: list[str] | None = None
    method: str = "auto"


class RecognitionConfirmRequest(BaseModel):
    text: str


class GradeRequest(BaseModel):
    force: bool = False


@router.get("/{answer_id}")
def answer_detail(
    request: Request,
    answer_id: str,
    session: Session = Depends(get_db),
):
    answer = attachment_service.get_answer_or_404(session, answer_id)
    return success_response(request, attachment_service.serialize_answer(session, answer))


@router.post("/{answer_id}/attachments", status_code=201)
async def upload_answer_attachments(
    request: Request,
    answer_id: str,
    files: list[UploadFile] = File(...),
    session: Session = Depends(get_db),
):
    answer = attachment_service.get_answer_or_404(session, answer_id)
    contents = []
    for file in files:
        contents.append((file.filename or "image", await file.read()))
    attachments = attachment_service.upload_attachments(
        session, answer, contents, request.app.state.settings
    )
    return success_response(
        request,
        [attachment_service.serialize_attachment(item) for item in attachments],
        status_code=201,
    )


@router.post("/{answer_id}/recognize", status_code=202)
def recognize_answer(
    request: Request,
    answer_id: str,
    body: RecognizeRequest,
    session: Session = Depends(get_db),
):
    answer = attachment_service.get_answer_or_404(session, answer_id)
    task, _ai_task, effective = recognition_service.recognize_answer(
        session,
        answer,
        attachment_ids=body.attachment_ids,
        method=body.method,
        settings=request.app.state.settings,
    )
    return success_response(
        request,
        {"task_id": task.id, "method": effective},
        status_code=202,
    )


@router.post("/{answer_id}/recognition/confirm")
def confirm_answer_recognition(
    request: Request,
    answer_id: str,
    body: RecognitionConfirmRequest,
    session: Session = Depends(get_db),
):
    answer = attachment_service.get_answer_or_404(session, answer_id)
    answer = recognition_service.confirm_recognition(session, answer, text=body.text)
    return success_response(
        request, attachment_service.serialize_answer(session, answer)
    )


@router.post("/{answer_id}/grade", status_code=202)
def grade_answer(
    request: Request,
    answer_id: str,
    body: GradeRequest | None = None,
    session: Session = Depends(get_db),
):
    answer = attachment_service.get_answer_or_404(session, answer_id)
    data = body or GradeRequest()
    snapshot = answer_service.snapshot_for_answer(session, answer)
    if snapshot.get("type") in answer_service.OBJECTIVE_TYPES:
        if answer.status == "draft":
            raise ConflictError("请先提交答案再判分")
        current = answer_service.current_grading(session, answer.id)
        if current is not None:
            if current.status == "confirmed":
                raise AppError(
                    "已确认的评分不能重新判分，只能人工改分",
                    code=ErrorCode.GRADING_CONFIRMED,
                    http_status=409,
                )
            raise ConflictError("客观题已有待处理评分，不能重新判分")
        result = answer_service.grade_rule_answer(session, answer)
        return success_response(
            request,
            {
                "grading_result_id": result.id,
                "task_id": None,
                "purpose": "rule",
                "status": "confirmed",
            },
            status_code=200,
        )
    task, ai_task, purpose = ai_grading_service.trigger_grading(
        session, answer, force=data.force
    )
    return success_response(
        request,
        {"task_id": task.id, "ai_task_id": ai_task.id, "purpose": purpose},
        status_code=202,
    )


@router.put("/{answer_id}/attachments/reorder")
def reorder_answer_attachments(
    request: Request,
    answer_id: str,
    body: AttachmentReorderRequest,
    session: Session = Depends(get_db),
):
    answer = attachment_service.get_answer_or_404(session, answer_id)
    attachment_service.reorder_attachments(session, answer, body.attachment_ids)
    return success_response(request, {"reordered": True})


@router.put("/{answer_id}/attachments/{attachment_id}")
def process_answer_attachment(
    request: Request,
    answer_id: str,
    attachment_id: str,
    body: AttachmentProcessRequest,
    session: Session = Depends(get_db),
):
    answer = attachment_service.get_answer_or_404(session, answer_id)
    attachment = attachment_service.get_attachment_or_404(
        session, answer_id, attachment_id
    )
    attachment = attachment_service.process_attachment(
        session,
        answer,
        attachment,
        settings=request.app.state.settings,
        rotation_degrees=body.rotation_degrees,
        crop=body.crop,
        compress=body.compress,
    )
    return success_response(request, attachment_service.serialize_attachment(attachment))


@router.delete("/{answer_id}/attachments/{attachment_id}")
def delete_answer_attachment(
    request: Request,
    answer_id: str,
    attachment_id: str,
    session: Session = Depends(get_db),
):
    answer = attachment_service.get_answer_or_404(session, answer_id)
    attachment = attachment_service.get_attachment_or_404(
        session, answer_id, attachment_id
    )
    attachment_service.delete_attachment(session, answer, attachment)
    return success_response(request, {"deleted": True})


@router.get("/{answer_id}/attachments/{attachment_id}/file")
def answer_attachment_file(
    request: Request,
    answer_id: str,
    attachment_id: str,
    variant: str = "original",
    session: Session = Depends(get_db),
):
    attachment = attachment_service.get_attachment_or_404(
        session, answer_id, attachment_id
    )
    path = attachment_service.file_path(
        request.app.state.settings, attachment, variant
    )
    return FileResponse(path, media_type=attachment_service.media_type_for(path))
