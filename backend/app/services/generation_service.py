"""AI question-generation request validation and task creation."""
from __future__ import annotations

from typing import Any

from sqlalchemy import select
from sqlalchemy.orm import Session

from app.core.errors import BusinessValidationError, ConflictError
from app.core.settings_defs import DEFAULT_SETTINGS, QUESTION_TYPES
from app.models import KnowledgePoint
from app.services import ai_service
from app.services.ai_task_service import create_ai_task
from app.services.document_service import get_document_or_404
from app.services.question_bank_service import (
    get_bank_or_404,
    get_category_or_404,
)
from app.services.settings_service import get_settings_map


def _defaults(session: Session) -> dict[str, Any]:
    try:
        value = get_settings_map(session).get(
            "generation.defaults", DEFAULT_SETTINGS["generation.defaults"]
        )
    except Exception:
        value = DEFAULT_SETTINGS["generation.defaults"]
    return value if isinstance(value, dict) else dict(DEFAULT_SETTINGS["generation.defaults"])


def _knowledge_points(
    session: Session, bank_id: str, ids: list[str] | None
) -> list[str]:
    if not ids:
        return []
    unique = list(dict.fromkeys(str(item) for item in ids))
    rows = {
        point.id: point
        for point in session.scalars(
            select(KnowledgePoint).where(KnowledgePoint.id.in_(unique))
        ).all()
    }
    if len(rows) != len(unique):
        raise BusinessValidationError("知识点不存在")
    for point in rows.values():
        if (
            point.bank_id != bank_id
            or point.deleted_at is not None
            or point.status != "active"
        ):
            raise BusinessValidationError("知识点必须属于该题库且可用")
    return unique


def create_generation_task(
    session: Session,
    *,
    bank_id: str,
    document_id: str | None = None,
    knowledge_point_ids: list[str] | None = None,
    category_id: str | None = None,
    count: int | None = None,
    question_types: list[str] | None = None,
    difficulty: str | None = None,
    model_id: str | None = None,
    instructions: str | None = None,
    auto_extract_knowledge: bool = True,
) -> tuple[Any, Any]:
    get_bank_or_404(session, bank_id)
    defaults = _defaults(session)
    if count is None:
        count = int(defaults.get("count", 10))
    if question_types is None:
        question_types = list(defaults.get("types") or [])
    if difficulty is None:
        difficulty = str(defaults.get("difficulty", "medium"))
    if not 1 <= int(count) <= 50:
        raise BusinessValidationError("count 必须在 1 到 50 之间")
    question_types = [str(item) for item in question_types]
    if not question_types or any(item not in QUESTION_TYPES for item in question_types):
        raise BusinessValidationError("question_types 包含非法题型")
    if difficulty not in {"easy", "medium", "hard"}:
        raise BusinessValidationError("难度必须是 easy、medium 或 hard")
    if not document_id and not knowledge_point_ids:
        raise BusinessValidationError("document_id 与 knowledge_point_ids 至少提供一个")
    document = None
    if document_id:
        document = get_document_or_404(session, document_id)
        if document.parsed_page_count <= 0:
            raise ConflictError("资料尚未解析，至少需要一页成功解析")
    points = _knowledge_points(session, bank_id, knowledge_point_ids)
    if category_id:
        category = get_category_or_404(session, category_id)
        if category.bank_id != bank_id:
            raise BusinessValidationError("分类必须属于该题库")
    provider, model = ai_service.resolve_model_for_purpose(
        session, "question_generation", model_id
    )
    payload = {
        "bank_id": bank_id,
        "document_id": document_id,
        "knowledge_point_ids": points,
        "category_id": category_id,
        "count": int(count),
        "question_types": question_types,
        "difficulty": difficulty,
        "model_id": model.id,
        "instructions": instructions,
        "auto_extract_knowledge": bool(auto_extract_knowledge),
    }
    background, ai_task = create_ai_task(
        session,
        task_type="question_generation",
        payload=payload,
        provider=provider,
        model=model,
        document_id=document_id,
        related_entity_type="generation",
        related_entity_id=None,
    )
    ai_task.related_entity_type = "generation"
    ai_task.related_entity_id = ai_task.id
    session.commit()
    return background, ai_task
