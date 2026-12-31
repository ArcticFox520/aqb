"""Confirmed-only statistics endpoints."""
from __future__ import annotations

from fastapi import APIRouter, Depends, Query, Request
from sqlalchemy.orm import Session

from app.api.deps import get_db
from app.core.responses import success_response
from app.services import statistics_service
from app.services.settings_service import get_settings_map

router = APIRouter(prefix="/statistics", tags=["statistics"])


@router.get("/overview")
def statistics_overview(
    request: Request,
    from_date: str | None = Query(default=None, alias="from"),
    to_date: str | None = Query(default=None, alias="to"),
    bank_id: str | None = None,
    session: Session = Depends(get_db),
):
    return success_response(
        request,
        statistics_service.get_overview(
            session,
            get_settings_map(session),
            bank_id=bank_id,
            from_date=from_date,
            to_date=to_date,
        ),
    )


@router.get("/trends")
def statistics_trends(
    request: Request,
    from_date: str | None = Query(default=None, alias="from"),
    to_date: str | None = Query(default=None, alias="to"),
    bank_id: str | None = None,
    granularity: str = "day",
    session: Session = Depends(get_db),
):
    return success_response(
        request,
        statistics_service.get_trends(
            session,
            get_settings_map(session),
            bank_id=bank_id,
            from_date=from_date,
            to_date=to_date,
            granularity=granularity,
        ),
    )


@router.get("/knowledge-points")
def statistics_knowledge_points(
    request: Request,
    from_date: str | None = Query(default=None, alias="from"),
    to_date: str | None = Query(default=None, alias="to"),
    bank_id: str | None = None,
    session: Session = Depends(get_db),
):
    return success_response(
        request,
        statistics_service.get_knowledge_points(
            session,
            get_settings_map(session),
            bank_id=bank_id,
            from_date=from_date,
            to_date=to_date,
        ),
    )


@router.get("/wrong-questions")
def statistics_wrong_questions(
    request: Request,
    from_date: str | None = Query(default=None, alias="from"),
    to_date: str | None = Query(default=None, alias="to"),
    bank_id: str | None = None,
    session: Session = Depends(get_db),
):
    return success_response(
        request,
        statistics_service.get_wrong_distribution(
            session,
            get_settings_map(session),
            bank_id=bank_id,
            from_date=from_date,
            to_date=to_date,
        ),
    )
