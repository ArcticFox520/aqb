"""Cross-process maintenance lock used by restore."""
from __future__ import annotations

import json
import os
from typing import Any
from uuid import uuid4

from app.core.config import Settings
from app.core.errors import ConflictError
from app.db.base import now_ms

FILENAME = "maintenance.json"


def maintenance_path(settings: Settings):
    return settings.resolved_data_dir / FILENAME


def is_maintenance(settings: Settings) -> bool:
    return maintenance_path(settings).is_file()


def read_maintenance(settings: Settings) -> dict[str, Any]:
    path = maintenance_path(settings)
    try:
        payload = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}
    return payload if isinstance(payload, dict) else {}


def acquire_maintenance(
    settings: Settings,
    reason: str,
    owner: str,
    *,
    request_id: str | None = None,
) -> bool:
    path = maintenance_path(settings)
    path.parent.mkdir(parents=True, exist_ok=True)
    try:
        descriptor = os.open(
            path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600
        )
    except FileExistsError:
        return False
    try:
        payload = json.dumps(
            {
                "reason": reason,
                "owner": owner,
                "started_at": now_ms(),
                "request_id": request_id,
            },
            ensure_ascii=False,
        ).encode("utf-8")
        with os.fdopen(descriptor, "wb") as handle:
            handle.write(payload)
    except Exception:
        path.unlink(missing_ok=True)
        raise
    return True


def release_maintenance(settings: Settings, owner: str) -> bool:
    payload = read_maintenance(settings)
    if payload.get("owner") != owner:
        return False
    maintenance_path(settings).unlink(missing_ok=True)
    return True


def enter_maintenance(
    settings: Settings, reason: str, *, request_id: str | None = None
) -> None:
    owner = uuid4().hex
    if not acquire_maintenance(
        settings, reason, owner, request_id=request_id
    ):
        raise ConflictError("系统已有维护或恢复操作进行中")


def leave_maintenance(settings: Settings) -> None:
    maintenance_path(settings).unlink(missing_ok=True)
