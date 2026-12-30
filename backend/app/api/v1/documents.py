"""Document upload, listing and deletion endpoints."""
from __future__ import annotations

import mimetypes

from fastapi import APIRouter, Body, Depends, File, Form, Query, Request, UploadFile
from fastapi.responses import FileResponse
from pydantic import BaseModel
from sqlalchemy.orm import Session

from app.api.deps import get_db
from app.api.v1.generation import GenerationRequest
from app.core.errors import BusinessValidationError, NotFoundError
from app.core.settings_defs import DEFAULT_SETTINGS
from app.core.responses import success_response
from app.services.document_service import (
    create_document_from_upload,
    delete_document,
    get_document_detail,
    get_document_page_or_404,
    list_documents,
    list_document_pages,
    resolve_page_image_path,
    serialize_document,
    serialize_page,
    trigger_document_ocr,
    trigger_document_parse,
)
from app.services.document_upload import remove_stored_upload, save_upload_file
from app.services import generation_service
from app.services.settings_service import get_settings_map

router = APIRouter(prefix="/documents", tags=["documents"])


class DocumentParseRequest(BaseModel):
    force: bool = False
    force_ocr: bool = False
    pages: list[int] | None = None
    ocr_languages: str | None = None


class DocumentOcrRequest(BaseModel):
    pages: list[int] | None = None
    ocr_languages: str | None = None


@router.post("", status_code=201)
def upload_document(
    request: Request,
    file: UploadFile = File(...),
    title: str | None = Form(default=None),
    bank_id: str | None = Form(default=None),
    auto_parse: bool = Form(default=False),
    session: Session = Depends(get_db),
):
    settings = request.app.state.settings
    settings_map = get_settings_map(session)
    allowed_extensions = settings_map.get(
        "security.allowed_extensions", DEFAULT_SETTINGS["security.allowed_extensions"]
    )
    max_mb = int(
        settings_map.get("security.upload_max_file_mb", DEFAULT_SETTINGS["security.upload_max_file_mb"])
    )
    stored = save_upload_file(
        file,
        settings=settings,
        allowed_extensions=allowed_extensions,
        max_bytes=max_mb * 1024 * 1024,
    )
    try:
        document, task = create_document_from_upload(
            session,
            stored,
            title=title,
            bank_id=bank_id,
            auto_parse=auto_parse,
            ocr_languages=str(
                settings_map.get("ocr.languages", DEFAULT_SETTINGS["ocr.languages"])
            ),
        )
    except Exception:
        remove_stored_upload(settings, stored.relative_path)
        raise
    return success_response(
        request,
        serialize_document(document, detail=True, latest_task=task),
        status_code=201,
    )


@router.get("")
def documents_list(
    request: Request,
    status: str | None = None,
    bank_id: str | None = None,
    q: str | None = Query(default=None, max_length=200),
    from_ts: int | None = Query(default=None, alias="from"),
    to_ts: int | None = Query(default=None, alias="to"),
    page: int = Query(default=1, ge=1),
    page_size: int = Query(default=20, ge=1, le=200),
    session: Session = Depends(get_db),
):
    documents, total = list_documents(
        session,
        status=status,
        bank_id=bank_id,
        q=q,
        from_ts=from_ts,
        to_ts=to_ts,
        page=page,
        page_size=page_size,
    )
    return success_response(
        request,
        {
            "items": [serialize_document(document) for document in documents],
            "total": total,
            "page": page,
            "page_size": page_size,
        },
    )


@router.get("/{document_id}")
def document_detail(
    request: Request,
    document_id: str,
    session: Session = Depends(get_db),
):
    return success_response(request, get_document_detail(session, document_id))


@router.delete("/{document_id}")
def document_delete(
    request: Request,
    document_id: str,
    session: Session = Depends(get_db),
):
    delete_document(session, document_id)
    return success_response(request, {"deleted": True})


@router.post("/{document_id}/parse")
def document_parse(
    request: Request,
    document_id: str,
    payload: DocumentParseRequest | None = Body(default=None),
    session: Session = Depends(get_db),
):
    data = payload or DocumentParseRequest()
    task = trigger_document_parse(
        session,
        document_id,
        force=data.force,
        force_ocr=data.force_ocr,
        pages=data.pages,
        ocr_languages=data.ocr_languages,
    )
    return success_response(request, {"task_id": task.id}, status_code=202)


@router.post("/{document_id}/ocr")
def document_ocr(
    request: Request,
    document_id: str,
    payload: DocumentOcrRequest | None = Body(default=None),
    session: Session = Depends(get_db),
):
    data = payload or DocumentOcrRequest()
    task = trigger_document_ocr(
        session,
        document_id,
        force=False,
        pages=data.pages,
        ocr_languages=data.ocr_languages,
    )
    return success_response(request, {"task_id": task.id}, status_code=202)


@router.get("/{document_id}/pages")
def document_pages(
    request: Request,
    document_id: str,
    page: int = Query(default=1, ge=1),
    page_size: int = Query(default=100, ge=1, le=200),
    session: Session = Depends(get_db),
):
    rows, total = list_document_pages(
        session, document_id, page=page, page_size=page_size
    )
    return success_response(
        request,
        {
            "items": [serialize_page(row, document_id) for row in rows],
            "total": total,
            "page": page,
            "page_size": page_size,
        },
    )


@router.get("/{document_id}/pages/{page_no}")
def document_page_detail(
    request: Request,
    document_id: str,
    page_no: int,
    session: Session = Depends(get_db),
):
    page = get_document_page_or_404(session, document_id, page_no)
    return success_response(request, serialize_page(page, document_id))


@router.get("/{document_id}/pages/{page_no}/image")
def document_page_image(
    request: Request,
    document_id: str,
    page_no: int,
    session: Session = Depends(get_db),
):
    page = get_document_page_or_404(session, document_id, page_no)
    path = resolve_page_image_path(request.app.state.settings, page)
    if path is None:
        raise NotFoundError("该页面没有可用的预览图")
    media_type = mimetypes.guess_type(path.name)[0] or "application/octet-stream"
    return FileResponse(path, media_type=media_type)


@router.post("/{document_id}/generate", status_code=202)
def document_generate(
    request: Request,
    document_id: str,
    body: GenerationRequest,
    session: Session = Depends(get_db),
):
    if body.document_id and body.document_id != document_id:
        raise BusinessValidationError("document_id 必须与路径一致")
    background, ai_task = generation_service.create_generation_task(
        session,
        bank_id=body.bank_id,
        document_id=document_id,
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
