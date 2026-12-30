"""Persistence for every AI HTTP attempt."""
from __future__ import annotations

import json
from typing import Any

from sqlalchemy.orm import Session

from app.ai.client import UsageEvent
from app.models import AiUsageLog


def record_usage(
    session: Session,
    event: UsageEvent,
    *,
    ai_task_id: str | None = None,
    related_entity_type: str | None = None,
    related_entity_id: str | None = None,
    metadata: dict[str, Any] | None = None,
) -> AiUsageLog:
    log = AiUsageLog(
        ai_task_id=ai_task_id,
        provider_id=event.provider_id,
        model_id=event.model_id,
        provider_name=event.provider_name or "",
        model_name=event.model_name or "",
        request_type=event.request_type,
        status=event.status,
        request_at=event.request_at,
        response_at=event.response_at,
        latency_ms=event.latency_ms,
        http_status=event.http_status,
        prompt_tokens=event.prompt_tokens,
        completion_tokens=event.completion_tokens,
        total_tokens=event.total_tokens,
        error_code=event.error_code,
        error_message=event.error_message,
        upstream_request_id=event.upstream_request_id,
        related_entity_type=related_entity_type,
        related_entity_id=related_entity_id,
        metadata_json=json.dumps(metadata or event.metadata or {}, ensure_ascii=False),
    )
    session.add(log)
    session.commit()
    return log
