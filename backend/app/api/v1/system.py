"""System, dashboard and settings endpoints."""
from __future__ import annotations

from typing import Any

from fastapi import APIRouter, Depends, Request
from pydantic import BaseModel
from sqlalchemy.exc import SQLAlchemyError
from sqlalchemy.orm import Session

from app.api.deps import get_db
from app.core.errors import UnavailableError
from app.core.responses import success_response
from app.services.dashboard_service import get_dashboard
from app.services.settings_service import (
    get_settings_map,
    list_settings,
    update_settings,
)
from app.workers.queue import enqueue_task
from app.services.system_service import get_health, get_info

router = APIRouter(tags=["system"])


class SettingsUpdate(BaseModel):
    settings: dict[str, Any]


@router.get("/system/health")
def system_health(request: Request, session: Session = Depends(get_db)):
    try:
        data = get_health(session, request.app.state.settings)
    except SQLAlchemyError as exc:
        raise UnavailableError("数据库不可用") from exc
    return success_response(request, data)


@router.get("/system/info")
def system_info(request: Request, session: Session = Depends(get_db)):
    data = get_info(session, request.app.state.settings)
    return success_response(request, data)


@router.get("/dashboard")
def dashboard(request: Request, session: Session = Depends(get_db)):
    return success_response(request, get_dashboard(session))


@router.get("/settings")
def get_settings(request: Request, session: Session = Depends(get_db)):
    return success_response(request, {"items": list_settings(session)})


@router.put("/settings")
def put_settings(
    request: Request,
    payload: SettingsUpdate,
    session: Session = Depends(get_db),
):
    before = get_settings_map(session)
    after = update_settings(session, payload.settings)
    cache = getattr(request.app.state, "settings_cache", None)
    if cache is not None:
        cache.invalidate()
    if before.get("stats.timezone") != after.get("stats.timezone"):
        factory = getattr(request.app.state, "session_factory", None)
        if factory is not None:
            enqueue_task(
                factory,
                task_type="stats_rebuild",
                payload={"reason": "stats.timezone"},
                max_attempts=1,
            )
    return success_response(request, {"items": list_settings(session)})
