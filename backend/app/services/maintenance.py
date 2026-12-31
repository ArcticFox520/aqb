"""Cross-process maintenance lock used by restore."""
from __future__ import annotations

import json
import os
from typing import Any

from app.core.config import Settings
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


def enter_maintenance(
    settings: Settings, reason: str, *, request_id: str | None = None
) -> None:
    path = maintenance_path(settings)
    path.parent.mkdir(parents=True, exist_ok=True)
    temp = path.with_suffix(".json.tmp")
    temp.write_text(
        json.dumps(
            {
                "reason": reason,
                "started_at": now_ms(),
                "request_id": request_id,
            },
            ensure_ascii=False,
        ),
        encoding="utf-8",
    )
    os.replace(temp, path)


def leave_maintenance(settings: Settings) -> None:
    maintenance_path(settings).unlink(missing_ok=True)
