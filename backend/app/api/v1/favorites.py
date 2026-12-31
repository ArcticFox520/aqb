"""Favorite question endpoints."""
from __future__ import annotations

from fastapi import APIRouter, Depends, Query, Request
from pydantic import BaseModel
from sqlalchemy.orm import Session

from app.api.deps import get_db
from app.core.responses import success_response
from app.services import favorite_service

router = APIRouter(prefix="/favorites", tags=["favorites"])


class FavoriteCreate(BaseModel):
    question_id: str
    note: str | None = None


class FavoritePatch(BaseModel):
    note: str | None = None


@router.get("")
def list_favorites(
    request: Request,
    tag_id: str | None = None,
    question_id: str | None = None,
    page: int = Query(default=1, ge=1),
    page_size: int = Query(default=20, ge=1, le=200),
    session: Session = Depends(get_db),
):
    items, total = favorite_service.list_favorites(
        session,
        tag_id=tag_id,
        question_id=question_id,
        page=page,
        page_size=page_size,
    )
    return success_response(
        request,
        {"items": items, "total": total, "page": page, "page_size": page_size},
    )


@router.post("", status_code=201)
def create_favorite(
    request: Request,
    body: FavoriteCreate,
    session: Session = Depends(get_db),
):
    data = favorite_service.add_favorite(
        session, question_id=body.question_id, note=body.note
    )
    return success_response(request, data, status_code=201)


@router.patch("/{favorite_id}")
def patch_favorite(
    request: Request,
    favorite_id: str,
    body: FavoritePatch,
    session: Session = Depends(get_db),
):
    favorite = favorite_service.get_favorite_or_404(session, favorite_id)
    fields = body.model_dump(exclude_unset=True)
    note = fields["note"] if "note" in fields else favorite.note
    return success_response(
        request, favorite_service.update_favorite(session, favorite, note=note)
    )


@router.delete("/{favorite_id}")
def delete_favorite(
    request: Request,
    favorite_id: str,
    session: Session = Depends(get_db),
):
    favorite = favorite_service.get_favorite_or_404(session, favorite_id)
    favorite_service.delete_favorite(session, favorite)
    return success_response(request, {"deleted": True})
