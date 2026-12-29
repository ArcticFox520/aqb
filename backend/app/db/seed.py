"""Idempotent seeding of default application settings."""
from __future__ import annotations

import json

from sqlalchemy.dialects.sqlite import insert as sqlite_insert
from sqlalchemy.orm import Session

from app.core.settings_defs import DEFAULT_SETTINGS
from app.db.base import new_uuid, now_ms
from app.models import AppSetting


def seed_default_settings(session: Session) -> int:
    """Insert missing default keys atomically.

    The insert uses SQLite's ON CONFLICT DO NOTHING so the API and worker can
    seed concurrently without one of them failing on the unique key.
    """
    now = now_ms()
    rows = [
        {
            "id": new_uuid(),
            "key": key,
            "value_json": json.dumps(value, ensure_ascii=False),
            "category": key.split(".", 1)[0],
            "description": None,
            "created_at": now,
            "updated_at": now,
        }
        for key, value in DEFAULT_SETTINGS.items()
    ]
    statement = sqlite_insert(AppSetting).values(rows).on_conflict_do_nothing(index_elements=["key"])
    result = session.execute(statement)
    return int(result.rowcount or 0)
