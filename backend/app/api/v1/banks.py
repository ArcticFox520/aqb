"""Question bank, category and tag endpoints."""
from __future__ import annotations

from fastapi import APIRouter, Depends, Query, Request
from pydantic import BaseModel
from sqlalchemy.orm import Session

from app.api.deps import get_db
from app.core.responses import success_response
from app.services import question_bank_service

router = APIRouter(tags=["question-banks"])


class BankCreate(BaseModel):
    name: str
    description: str | None = None
    sort_order: int = 0


class BankUpdate(BaseModel):
    name: str | None = None
    description: str | None = None
    sort_order: int | None = None
    status: str | None = None


class CategoryCreate(BaseModel):
    bank_id: str
    parent_id: str | None = None
    name: str
    description: str | None = None
    sort_order: int = 0


class CategoryUpdate(BaseModel):
    name: str | None = None
    description: str | None = None
    parent_id: str | None = None
    sort_order: int | None = None


class TagCreate(BaseModel):
    name: str


class TagUpdate(BaseModel):
    name: str


@router.get("/banks")
def list_banks(
    request: Request,
    status: str | None = None,
    session: Session = Depends(get_db),
):
    banks = question_bank_service.list_banks(session, status=status)
    return success_response(
        request,
        {
            "items": [question_bank_service.serialize_bank(bank) for bank in banks],
            "total": len(banks),
        },
    )


@router.post("/banks", status_code=201)
def create_bank(
    request: Request, body: BankCreate, session: Session = Depends(get_db)
):
    bank = question_bank_service.create_bank(
        session,
        name=body.name,
        description=body.description,
        sort_order=body.sort_order,
    )
    return success_response(
        request,
        question_bank_service.serialize_bank(bank),
        status_code=201,
    )


@router.put("/banks/{bank_id}")
def update_bank(
    request: Request,
    bank_id: str,
    body: BankUpdate,
    session: Session = Depends(get_db),
):
    bank = question_bank_service.get_bank_or_404(session, bank_id)
    bank = question_bank_service.update_bank(
        session, bank, fields=body.model_dump(exclude_unset=True)
    )
    return success_response(request, question_bank_service.serialize_bank(bank))


@router.delete("/banks/{bank_id}")
def delete_bank(
    request: Request, bank_id: str, session: Session = Depends(get_db)
):
    bank = question_bank_service.get_bank_or_404(session, bank_id)
    question_bank_service.delete_bank(session, bank)
    return success_response(request, {"deleted": True})


@router.get("/categories")
def list_categories(
    request: Request,
    bank_id: str | None = None,
    parent_id: str | None = None,
    session: Session = Depends(get_db),
):
    categories = question_bank_service.list_categories(
        session, bank_id=bank_id, parent_id=parent_id
    )
    return success_response(
        request,
        {
            "items": [
                question_bank_service.serialize_category(category)
                for category in categories
            ],
            "total": len(categories),
        },
    )


@router.post("/categories", status_code=201)
def create_category(
    request: Request, body: CategoryCreate, session: Session = Depends(get_db)
):
    category = question_bank_service.create_category(
        session,
        bank_id=body.bank_id,
        parent_id=body.parent_id,
        name=body.name,
        description=body.description,
        sort_order=body.sort_order,
    )
    return success_response(
        request,
        question_bank_service.serialize_category(category),
        status_code=201,
    )


@router.put("/categories/{category_id}")
def update_category(
    request: Request,
    category_id: str,
    body: CategoryUpdate,
    session: Session = Depends(get_db),
):
    category = question_bank_service.get_category_or_404(session, category_id)
    fields = body.model_dump(exclude_unset=True)
    category = question_bank_service.update_category(
        session,
        category,
        fields=fields,
        parent_provided="parent_id" in fields,
    )
    return success_response(
        request, question_bank_service.serialize_category(category)
    )


@router.delete("/categories/{category_id}")
def delete_category(
    request: Request, category_id: str, session: Session = Depends(get_db)
):
    category = question_bank_service.get_category_or_404(session, category_id)
    question_bank_service.delete_category(session, category)
    return success_response(request, {"deleted": True})


@router.get("/tags")
def list_tags(request: Request, session: Session = Depends(get_db)):
    items = question_bank_service.list_tags(session)
    return success_response(request, {"items": items, "total": len(items)})


@router.post("/tags", status_code=201)
def create_tag(request: Request, body: TagCreate, session: Session = Depends(get_db)):
    tag = question_bank_service.create_tag(session, name=body.name)
    return success_response(
        request,
        question_bank_service.serialize_tag(tag, usage_count=0),
        status_code=201,
    )


@router.put("/tags/{tag_id}")
def update_tag(
    request: Request,
    tag_id: str,
    body: TagUpdate,
    session: Session = Depends(get_db),
):
    tag = question_bank_service.get_tag_or_404(session, tag_id)
    tag = question_bank_service.update_tag(session, tag, name=body.name)
    return success_response(request, question_bank_service.serialize_tag(tag))


@router.delete("/tags/{tag_id}")
def delete_tag(
    request: Request, tag_id: str, session: Session = Depends(get_db)
):
    tag = question_bank_service.get_tag_or_404(session, tag_id)
    question_bank_service.delete_tag(session, tag)
    return success_response(request, {"deleted": True})
