"""Settings persistence and validation."""
from __future__ import annotations

import json
from typing import Any

from sqlalchemy import select
from sqlalchemy.orm import Session

from app.core.errors import RequestValidationFailed
from app.core.settings_defs import DEFAULT_SETTINGS, SETTING_SPECS, validate_setting
from app.db.base import now_ms
from app.models import AppSetting


def get_settings_map(session: Session) -> dict[str, Any]:
    rows = session.scalars(select(AppSetting).order_by(AppSetting.key)).all()
    result: dict[str, Any] = {}
    for row in rows:
        try:
            result[row.key] = json.loads(row.value_json)
        except json.JSONDecodeError as exc:
            raise RequestValidationFailed(
                f"设置项数据损坏: {row.key}",
                data={"errors": [{"key": row.key, "message": "JSON 无法解析"}]},
            ) from exc
    return result


def list_settings(session: Session) -> list[dict[str, Any]]:
    rows = session.scalars(select(AppSetting).order_by(AppSetting.key)).all()
    items: list[dict[str, Any]] = []
    for row in rows:
        spec = SETTING_SPECS.get(row.key)
        try:
            value = json.loads(row.value_json)
        except json.JSONDecodeError:
            value = None
        items.append(
            {
                "key": row.key,
                "value": value,
                "category": spec.category if spec else row.category,
                "description": spec.description if spec else row.description,
                "default": DEFAULT_SETTINGS.get(row.key),
                "updated_at": row.updated_at,
            }
        )
    return items


def update_settings(session: Session, changes: dict[str, Any]) -> dict[str, Any]:
    if not isinstance(changes, dict):
        raise RequestValidationFailed(
            "settings 必须是对象",
            data={"errors": [{"key": "settings", "message": "必须是对象"}]},
        )

    normalized: dict[str, Any] = {}
    for key, value in changes.items():
        normalized[key] = validate_setting(key, value)

    try:
        existing = {
            row.key: row
            for row in session.scalars(
                select(AppSetting).where(AppSetting.key.in_(list(normalized)))
            ).all()
        }
        for key, value in normalized.items():
            spec = SETTING_SPECS[key]
            payload = json.dumps(value, ensure_ascii=False)
            row = existing.get(key)
            if row is None:
                session.add(
                    AppSetting(
                        key=key,
                        value_json=payload,
                        category=spec.category,
                        description=spec.description,
                    )
                )
            else:
                row.value_json = payload
                row.category = spec.category
                row.description = spec.description
                row.updated_at = now_ms()
        session.commit()
    except Exception:
        session.rollback()
        raise

    return get_settings_map(session)
