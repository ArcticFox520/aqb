"""Knowledge point CRUD and merge endpoints."""
from __future__ import annotations

from fastapi import APIRouter, Depends, Query, Request
from pydantic import BaseModel
from sqlalchemy.orm import Session

from app.api.deps import get_db
from app.core.responses import success_response
from app.services import knowledge_service

router = APIRouter(prefix="/knowledge-points", tags=["knowledge-points"])


class KnowledgeCreate(BaseModel):
    bank_id: str
    parent_id: str | None = None
    name: str
    description: str | None = None
    sort_order: int = 0


class KnowledgeUpdate(BaseModel):
    name: str | None = None
    description: str | None = None
    parent_id: str | None = None
    sort_order: int | None = None


class KnowledgeMerge(BaseModel):
    target_id: str
    note: str | None = None


@router.get("")
def list_knowledge_points(
    request: Request,
    bank_id: str | None = None,
    document_id: str | None = None,
    parent_id: str | None = None,
    status: str | None = None,
    q: str | None = Query(default=None, max_length=200),
    with_counts: bool = Query(default=False),
    page: int = Query(default=1, ge=1),
    page_size: int = Query(default=50, ge=1, le=200),
    session: Session = Depends(get_db),
):
    items, total = knowledge_service.list_knowledge_points(
        session,
        bank_id=bank_id,
        document_id=document_id,
        parent_id=parent_id,
        status=status,
        q=q,
        page=page,
        page_size=page_size,
        with_counts=with_counts,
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


@router.post("", status_code=201)
def create_knowledge_point(
    request: Request,
    body: KnowledgeCreate,
    session: Session = Depends(get_db),
):
    point = knowledge_service.create_knowledge_point(
        session,
        bank_id=body.bank_id,
        parent_id=body.parent_id,
        name=body.name,
        description=body.description,
        sort_order=body.sort_order,
    )
    return success_response(
        request,
        knowledge_service.serialize_knowledge_point(point),
        status_code=201,
    )


@router.put("/{point_id}")
def update_knowledge_point(
    request: Request,
    point_id: str,
    body: KnowledgeUpdate,
    session: Session = Depends(get_db),
):
    point = knowledge_service.get_knowledge_point_or_404(session, point_id)
    fields = body.model_dump(exclude_unset=True)
    point = knowledge_service.update_knowledge_point(
        session,
        point,
        name=fields.get("name"),
        description=fields.get("description"),
        parent_id=fields.get("parent_id"),
        parent_provided="parent_id" in fields,
        sort_order=fields.get("sort_order"),
    )
    return success_response(
        request, knowledge_service.serialize_knowledge_point(point)
    )


@router.delete("/{point_id}")
def delete_knowledge_point(
    request: Request, point_id: str, session: Session = Depends(get_db)
):
    point = knowledge_service.get_knowledge_point_or_404(session, point_id)
    knowledge_service.delete_knowledge_point(session, point)
    return success_response(request, {"deleted": True})


@router.post("/{point_id}/merge")
def merge_knowledge_point(
    request: Request,
    point_id: str,
    body: KnowledgeMerge,
    session: Session = Depends(get_db),
):
    source = knowledge_service.get_knowledge_point_or_404(session, point_id)
    target = knowledge_service.get_knowledge_point_or_404(session, body.target_id)
    merged = knowledge_service.merge_knowledge_point(session, source, target)
    return success_response(
        request, knowledge_service.serialize_knowledge_point(merged)
    )
