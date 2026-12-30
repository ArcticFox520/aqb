"""Document upload, listing and deletion endpoints."""
from __future__ import annotations

from fastapi import APIRouter, Depends, File, Form, Query, Request, UploadFile
from sqlalchemy.orm import Session

from app.api.deps import get_db
from app.core.settings_defs import DEFAULT_SETTINGS
from app.core.responses import success_response
from app.services.document_service import (
    create_document_from_upload,
    delete_document,
    get_document_detail,
    list_documents,
    serialize_document,
)
from app.services.document_upload import remove_stored_upload, save_upload_file
from app.services.settings_service import get_settings_map

router = APIRouter(prefix="/documents", tags=["documents"])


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
