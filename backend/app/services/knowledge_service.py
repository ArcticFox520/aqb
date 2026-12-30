"""Knowledge point CRUD, hierarchy safety and AI extraction upserts."""
from __future__ import annotations

import json
from typing import Any

from sqlalchemy import func, select
from sqlalchemy.orm import Session

from app.core.errors import BusinessValidationError, ConflictError, NotFoundError
from app.services.ai_task_service import create_ai_task
from app.db.base import now_ms
from app.models import (
    Document,
    KnowledgePoint,
    QuestionBank,
    QuestionKnowledgePoint,
)


def get_knowledge_point_or_404(session: Session, point_id: str) -> KnowledgePoint:
    point = session.get(KnowledgePoint, point_id)
    if point is None or point.deleted_at is not None:
        raise NotFoundError("知识点不存在")
    return point


def _load_json(raw: str | None) -> Any:
    if not raw:
        return None
    try:
        return json.loads(raw)
    except (TypeError, ValueError):
        return None


def serialize_knowledge_point(
    point: KnowledgePoint, *, question_count: int | None = None
) -> dict[str, Any]:
    data = {
        "id": point.id,
        "bank_id": point.bank_id,
        "parent_id": point.parent_id,
        "name": point.name,
        "description": point.description,
        "origin": point.origin,
        "ai_task_id": point.ai_task_id,
        "source_document_id": point.source_document_id,
        "source_page_numbers": _load_json(point.source_page_numbers_json),
        "source_snapshot": _load_json(point.source_snapshot_json),
        "source_excerpt": point.source_excerpt,
        "status": point.status,
        "merged_into_id": point.merged_into_id,
        "sort_order": point.sort_order,
        "created_at": point.created_at,
        "updated_at": point.updated_at,
    }
    if question_count is not None:
        data["question_count"] = question_count
    return data


def get_bank_or_404(session: Session, bank_id: str) -> QuestionBank:
    bank = session.get(QuestionBank, bank_id)
    if bank is None or bank.deleted_at is not None:
        raise NotFoundError("题库不存在")
    return bank


def _parent_check(
    session: Session, bank_id: str, parent_id: str | None, *, moving_id: str | None = None
) -> None:
    if parent_id is None:
        return
    parent = get_knowledge_point_or_404(session, parent_id)
    if parent.bank_id != bank_id:
        raise BusinessValidationError("父知识点必须属于同一题库")
    if parent.status != "active":
        raise ConflictError("父知识点不可用")
    if moving_id:
        current: KnowledgePoint | None = parent
        seen: set[str] = set()
        while current is not None and current.id not in seen:
            if current.id == moving_id:
                raise ConflictError("不能将知识点移动到自身或其后代下")
            seen.add(current.id)
            current = (
                session.get(KnowledgePoint, current.parent_id)
                if current.parent_id
                else None
            )


def _name_taken(
    session: Session,
    *,
    bank_id: str,
    parent_id: str | None,
    name: str,
    exclude_id: str | None = None,
) -> bool:
    statement = select(KnowledgePoint.id).where(
        KnowledgePoint.bank_id == bank_id,
        KnowledgePoint.parent_id.is_(None)
        if parent_id is None
        else KnowledgePoint.parent_id == parent_id,
        KnowledgePoint.name == name,
        KnowledgePoint.deleted_at.is_(None),
        KnowledgePoint.status == "active",
    )
    if exclude_id:
        statement = statement.where(KnowledgePoint.id != exclude_id)
    return session.scalar(statement.limit(1)) is not None


def list_knowledge_points(
    session: Session,
    *,
    bank_id: str | None = None,
    document_id: str | None = None,
    parent_id: str | None = None,
    status: str | None = None,
    q: str | None = None,
    page: int = 1,
    page_size: int = 50,
    with_counts: bool = False,
) -> tuple[list[dict[str, Any]], int]:
    conditions = [KnowledgePoint.deleted_at.is_(None)]
    if bank_id:
        conditions.append(KnowledgePoint.bank_id == bank_id)
    if document_id:
        conditions.append(KnowledgePoint.source_document_id == document_id)
    if parent_id:
        conditions.append(KnowledgePoint.parent_id == parent_id)
    if status:
        conditions.append(KnowledgePoint.status == status)
    if q:
        conditions.append(KnowledgePoint.name.ilike(f"%{q}%"))
    total = int(
        session.scalar(
            select(func.count()).select_from(KnowledgePoint).where(*conditions)
        )
        or 0
    )
    rows = list(
        session.scalars(
            select(KnowledgePoint)
            .where(*conditions)
            .order_by(KnowledgePoint.sort_order, KnowledgePoint.name)
            .offset((page - 1) * page_size)
            .limit(page_size)
        ).all()
    )
    counts = {}
    if with_counts and rows:
        counts = {
            point_id: count
            for point_id, count in session.execute(
                select(
                    QuestionKnowledgePoint.knowledge_point_id,
                    func.count(QuestionKnowledgePoint.id),
                )
                .where(
                    QuestionKnowledgePoint.knowledge_point_id.in_(
                        [row.id for row in rows]
                    )
                )
                .group_by(QuestionKnowledgePoint.knowledge_point_id)
            ).all()
        }
    return [
        serialize_knowledge_point(row, question_count=counts.get(row.id, 0))
        for row in rows
    ], total


def create_knowledge_point(
    session: Session,
    *,
    bank_id: str,
    parent_id: str | None = None,
    name: str,
    description: str | None = None,
    sort_order: int = 0,
) -> KnowledgePoint:
    get_bank_or_404(session, bank_id)
    clean_name = str(name or "").strip()
    if not clean_name:
        raise BusinessValidationError("知识点名称不能为空")
    _parent_check(session, bank_id, parent_id)
    if _name_taken(session, bank_id=bank_id, parent_id=parent_id, name=clean_name):
        raise ConflictError("同一层级已存在同名知识点")
    now = now_ms()
    point = KnowledgePoint(
        bank_id=bank_id,
        parent_id=parent_id,
        name=clean_name,
        description=description,
        origin="manual",
        status="active",
        sort_order=int(sort_order or 0),
        created_at=now,
        updated_at=now,
    )
    session.add(point)
    session.commit()
    return point


def update_knowledge_point(
    session: Session,
    point: KnowledgePoint,
    *,
    name: str | None = None,
    description: str | None = None,
    parent_id: str | None = None,
    parent_provided: bool = False,
    sort_order: int | None = None,
) -> KnowledgePoint:
    if point.status == "merged":
        raise ConflictError("已合并的知识点不能编辑")
    next_parent = parent_id if parent_provided else point.parent_id
    if parent_provided:
        _parent_check(
            session, point.bank_id, next_parent, moving_id=point.id
        )
    next_name = str(name).strip() if name is not None else point.name
    if not next_name:
        raise BusinessValidationError("知识点名称不能为空")
    if _name_taken(
        session,
        bank_id=point.bank_id,
        parent_id=next_parent,
        name=next_name,
        exclude_id=point.id,
    ):
        raise ConflictError("同一层级已存在同名知识点")
    point.name = next_name
    if description is not None:
        point.description = description
    point.parent_id = next_parent
    if sort_order is not None:
        point.sort_order = int(sort_order)
    point.updated_at = now_ms()
    session.commit()
    return point


def delete_knowledge_point(session: Session, point: KnowledgePoint) -> None:
    has_children = session.scalar(
        select(KnowledgePoint.id)
        .where(
            KnowledgePoint.parent_id == point.id,
            KnowledgePoint.deleted_at.is_(None),
            KnowledgePoint.status == "active",
        )
        .limit(1)
    )
    if has_children is not None:
        raise ConflictError("知识点仍有子节点，不能删除")
    has_questions = session.scalar(
        select(QuestionKnowledgePoint.id)
        .where(QuestionKnowledgePoint.knowledge_point_id == point.id)
        .limit(1)
    )
    if has_questions is not None:
        raise ConflictError("知识点仍被题目引用，不能删除")
    now = now_ms()
    point.status = "archived"
    point.deleted_at = now
    point.updated_at = now
    session.commit()


def merge_knowledge_point(
    session: Session, source: KnowledgePoint, target: KnowledgePoint
) -> KnowledgePoint:
    if source.id == target.id:
        raise BusinessValidationError("不能合并到自身")
    if source.status != "active":
        raise ConflictError("源知识点不可用")
    if target.status != "active":
        raise ConflictError("目标知识点不可用")
    if source.bank_id != target.bank_id:
        raise BusinessValidationError("只能在同一题库内合并知识点")
    _parent_check(session, target.bank_id, target.id, moving_id=source.id)
    source_child_names = set(
        session.scalars(
            select(KnowledgePoint.name).where(
                KnowledgePoint.parent_id == source.id,
                KnowledgePoint.deleted_at.is_(None),
                KnowledgePoint.status == "active",
            )
        ).all()
    )
    target_child_names = set(
        session.scalars(
            select(KnowledgePoint.name).where(
                KnowledgePoint.parent_id == target.id,
                KnowledgePoint.deleted_at.is_(None),
                KnowledgePoint.status == "active",
            )
        ).all()
    )
    conflicts = sorted(source_child_names & target_child_names)
    if conflicts:
        raise ConflictError(
            "合并后同一层级存在同名知识点: " + "、".join(conflicts)
        )

    for link in session.scalars(
        select(QuestionKnowledgePoint).where(
            QuestionKnowledgePoint.knowledge_point_id == source.id
        )
    ).all():
        existing = session.scalar(
            select(QuestionKnowledgePoint).where(
                QuestionKnowledgePoint.question_id == link.question_id,
                QuestionKnowledgePoint.knowledge_point_id == target.id,
            )
        )
        if existing is not None:
            if link.is_primary:
                existing.is_primary = 1
            session.delete(link)
        else:
            link.knowledge_point_id = target.id
    for child in session.scalars(
        select(KnowledgePoint).where(KnowledgePoint.parent_id == source.id)
    ).all():
        child.parent_id = target.id
        child.updated_at = now_ms()
    now = now_ms()
    source.status = "merged"
    source.merged_into_id = target.id
    source.updated_at = now
    target.updated_at = now
    session.commit()
    return target


def upsert_extracted_knowledge_point(
    session: Session,
    *,
    bank_id: str,
    ai_task_id: str,
    document: Document,
    name: str,
    description: str | None,
    page_numbers: list[int],
    source_excerpt: str | None,
) -> tuple[KnowledgePoint, bool]:
    clean_name = str(name or "").strip()
    if not clean_name:
        raise BusinessValidationError("知识点名称不能为空")
    existing = session.scalar(
        select(KnowledgePoint).where(
            KnowledgePoint.bank_id == bank_id,
            KnowledgePoint.parent_id.is_(None),
            KnowledgePoint.name == clean_name,
            KnowledgePoint.deleted_at.is_(None),
            KnowledgePoint.status == "active",
        )
    )
    if existing is not None:
        if not existing.description and description:
            existing.description = description
            existing.updated_at = now_ms()
        return existing, False
    now = now_ms()
    snapshot = {
        "document_id": document.id,
        "title": document.title,
        "original_filename": document.original_filename,
        "page_numbers": page_numbers,
    }
    point = KnowledgePoint(
        bank_id=bank_id,
        parent_id=None,
        name=clean_name,
        description=description,
        origin="ai",
        ai_task_id=ai_task_id,
        source_document_id=document.id,
        source_page_numbers_json=json.dumps(page_numbers),
        source_snapshot_json=json.dumps(snapshot, ensure_ascii=False),
        source_excerpt=(source_excerpt or "")[:2000] or None,
        status="active",
        created_at=now,
        updated_at=now,
    )
    session.add(point)
    session.commit()
    return point, True


def create_knowledge_extraction_task(
    session: Session,
    *,
    document: Document,
    bank_id: str,
    provider: Any,
    model: Any,
    instructions: str | None,
    page_from: int | None,
    page_to: int | None,
) -> tuple[Any, Any]:
    get_bank_or_404(session, bank_id)
    payload = {
        "document_id": document.id,
        "bank_id": bank_id,
        "instructions": instructions,
        "page_from": page_from,
        "page_to": page_to,
    }
    return create_ai_task(
        session,
        task_type="knowledge_extraction",
        payload=payload,
        provider=provider,
        model=model,
        document_id=document.id,
        related_entity_type="document",
        related_entity_id=document.id,
    )
