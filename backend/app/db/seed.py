"""Idempotent seeding of default application settings."""
from __future__ import annotations

import json

from sqlalchemy import select
from sqlalchemy.orm import Session

from app.core.settings_defs import DEFAULT_SETTINGS
from app.models import AppSetting


def seed_default_settings(session: Session) -> int:
    existing = set(session.scalars(select(AppSetting.key)).all())
    added = 0
    for key, value in DEFAULT_SETTINGS.items():
        if key in existing:
            continue
        session.add(
            AppSetting(
                key=key,
                value_json=json.dumps(value, ensure_ascii=False),
                category=key.split(".", 1)[0],
            )
        )
        added += 1
    if added:
        session.flush()
    return added
