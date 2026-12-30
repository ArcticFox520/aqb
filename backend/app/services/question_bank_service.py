"""Question bank, category and tag CRUD."""
from __future__ import annotations

from typing import Any

from sqlalchemy import func, select
from sqlalchemy.orm import Session

from app.core.errors import BusinessValidationError, ConflictError, NotFoundError
from app.db.base import now_ms
from app.models import (
    Category,
    Question,
    QuestionBank,
    QuestionTag,
    QuestionTagRelation,
)


def serialize_bank(bank: QuestionBank) -> dict[str, Any]:
    return {
        "id": bank.id,
        "name": bank.name,
        "description": bank.description,
        "sort_order": bank.sort_order,
        "status": bank.status,
        "created_at": bank.created_at,
        "updated_at": bank.updated_at,
    }


def serialize_category(category: Category) -> dict[str, Any]:
    return {
        "id": category.id,
        "bank_id": category.bank_id,
        "parent_id": category.parent_id,
        "name": category.name,
        "description": category.description,
        "sort_order": category.sort_order,
        "created_at": category.created_at,
        "updated_at": category.updated_at,
    }


def serialize_tag(tag: QuestionTag, *, usage_count: int | None = None) -> dict[str, Any]:
    data = {
        "id": tag.id,
        "name": tag.name,
        "created_at": tag.created_at,
        "updated_at": tag.updated_at,
    }
    if usage_count is not None:
        data["usage_count"] = usage_count
    return data


def get_bank_or_404(session: Session, bank_id: str) -> QuestionBank:
    bank = session.get(QuestionBank, bank_id)
    if bank is None or bank.deleted_at is not None:
        raise NotFoundError("题库不存在")
    return bank


def list_banks(session: Session, *, status: str | None = None) -> list[QuestionBank]:
    statement = select(QuestionBank).where(QuestionBank.deleted_at.is_(None))
    if status:
        statement = statement.where(QuestionBank.status == status)
    return list(
        session.scalars(
            statement.order_by(QuestionBank.sort_order, QuestionBank.name)
        ).all()
    )


def _bank_name_taken(
    session: Session, name: str, *, exclude_id: str | None = None
) -> bool:
    statement = select(QuestionBank.id).where(
        QuestionBank.name == name, QuestionBank.deleted_at.is_(None)
    )
    if exclude_id:
        statement = statement.where(QuestionBank.id != exclude_id)
    return session.scalar(statement.limit(1)) is not None


def create_bank(
    session: Session, *, name: str, description: str | None = None, sort_order: int = 0
) -> QuestionBank:
    clean_name = str(name or "").strip()
    if not clean_name:
        raise BusinessValidationError("题库名称不能为空")
    if _bank_name_taken(session, clean_name):
        raise ConflictError("题库名称已存在")
    now = now_ms()
    bank = QuestionBank(
        name=clean_name,
        description=description,
        sort_order=int(sort_order or 0),
        status="active",
        created_at=now,
        updated_at=now,
    )
    session.add(bank)
    session.commit()
    return bank


def update_bank(
    session: Session,
    bank: QuestionBank,
    *,
    fields: dict[str, Any],
) -> QuestionBank:
    if "name" in fields and fields["name"] is not None:
        clean_name = str(fields["name"]).strip()
        if not clean_name:
            raise BusinessValidationError("题库名称不能为空")
        if _bank_name_taken(session, clean_name, exclude_id=bank.id):
            raise ConflictError("题库名称已存在")
        bank.name = clean_name
    if "description" in fields:
        bank.description = fields["description"]
    if "sort_order" in fields and fields["sort_order"] is not None:
        bank.sort_order = int(fields["sort_order"])
    if "status" in fields and fields["status"] is not None:
        if fields["status"] not in {"active", "archived"}:
            raise BusinessValidationError("题库状态必须是 active 或 archived")
        bank.status = fields["status"]
    bank.updated_at = now_ms()
    session.commit()
    return bank


def delete_bank(session: Session, bank: QuestionBank) -> None:
    has_categories = session.scalar(
        select(Category.id)
        .where(Category.bank_id == bank.id, Category.deleted_at.is_(None))
        .limit(1)
    )
    if has_categories is not None:
        raise ConflictError("题库仍有分类，不能删除")
    has_questions = session.scalar(
        select(Question.id)
        .where(Question.bank_id == bank.id, Question.deleted_at.is_(None))
        .limit(1)
    )
    if has_questions is not None:
        raise ConflictError("题库仍有题目，不能删除")
    now = now_ms()
    bank.deleted_at = now
    bank.status = "archived"
    bank.updated_at = now
    session.commit()


def get_category_or_404(session: Session, category_id: str) -> Category:
    category = session.get(Category, category_id)
    if category is None or category.deleted_at is not None:
        raise NotFoundError("分类不存在")
    return category


def list_categories(
    session: Session,
    *,
    bank_id: str | None = None,
    parent_id: str | None = None,
) -> list[Category]:
    statement = select(Category).where(Category.deleted_at.is_(None))
    if bank_id:
        statement = statement.where(Category.bank_id == bank_id)
    if parent_id:
        statement = statement.where(Category.parent_id == parent_id)
    return list(
        session.scalars(
            statement.order_by(Category.sort_order, Category.name)
        ).all()
    )


def _category_parent_check(
    session: Session,
    bank_id: str,
    parent_id: str | None,
    *,
    moving_id: str | None = None,
) -> None:
    if parent_id is None:
        return
    parent = get_category_or_404(session, parent_id)
    if parent.bank_id != bank_id:
        raise BusinessValidationError("父分类必须属于同一题库")
    if moving_id:
        current: Category | None = parent
        seen: set[str] = set()
        while current is not None and current.id not in seen:
            if current.id == moving_id:
                raise ConflictError("不能将分类移动到自身或其后代下")
            seen.add(current.id)
            current = (
                session.get(Category, current.parent_id)
                if current.parent_id
                else None
            )


def _category_name_taken(
    session: Session,
    *,
    bank_id: str,
    parent_id: str | None,
    name: str,
    exclude_id: str | None = None,
) -> bool:
    statement = select(Category.id).where(
        Category.bank_id == bank_id,
        Category.parent_id.is_(None)
        if parent_id is None
        else Category.parent_id == parent_id,
        Category.name == name,
        Category.deleted_at.is_(None),
    )
    if exclude_id:
        statement = statement.where(Category.id != exclude_id)
    return session.scalar(statement.limit(1)) is not None


def create_category(
    session: Session,
    *,
    bank_id: str,
    parent_id: str | None = None,
    name: str,
    description: str | None = None,
    sort_order: int = 0,
) -> Category:
    get_bank_or_404(session, bank_id)
    clean_name = str(name or "").strip()
    if not clean_name:
        raise BusinessValidationError("分类名称不能为空")
    _category_parent_check(session, bank_id, parent_id)
    if _category_name_taken(
        session, bank_id=bank_id, parent_id=parent_id, name=clean_name
    ):
        raise ConflictError("同一层级已存在同名分类")
    now = now_ms()
    category = Category(
        bank_id=bank_id,
        parent_id=parent_id,
        name=clean_name,
        description=description,
        sort_order=int(sort_order or 0),
        created_at=now,
        updated_at=now,
    )
    session.add(category)
    session.commit()
    return category


def update_category(
    session: Session,
    category: Category,
    *,
    fields: dict[str, Any],
    parent_provided: bool = False,
) -> Category:
    next_parent = (
        fields.get("parent_id") if parent_provided else category.parent_id
    )
    if parent_provided:
        _category_parent_check(
            session, category.bank_id, next_parent, moving_id=category.id
        )
    if "name" in fields and fields["name"] is not None:
        clean_name = str(fields["name"]).strip()
        if not clean_name:
            raise BusinessValidationError("分类名称不能为空")
        category.name = clean_name
    if "name" in fields or parent_provided:
        if _category_name_taken(
            session,
            bank_id=category.bank_id,
            parent_id=next_parent,
            name=category.name,
            exclude_id=category.id,
        ):
            raise ConflictError("同一层级已存在同名分类")
    if "description" in fields:
        category.description = fields["description"]
    category.parent_id = next_parent
    if "sort_order" in fields and fields["sort_order"] is not None:
        category.sort_order = int(fields["sort_order"])
    category.updated_at = now_ms()
    session.commit()
    return category


def delete_category(session: Session, category: Category) -> None:
    has_children = session.scalar(
        select(Category.id)
        .where(
            Category.parent_id == category.id,
            Category.deleted_at.is_(None),
        )
        .limit(1)
    )
    if has_children is not None:
        raise ConflictError("分类仍有子分类，不能删除")
    has_questions = session.scalar(
        select(Question.id)
        .where(
            Question.category_id == category.id,
            Question.deleted_at.is_(None),
        )
        .limit(1)
    )
    if has_questions is not None:
        raise ConflictError("分类仍有题目，不能删除")
    now = now_ms()
    category.deleted_at = now
    category.updated_at = now
    session.commit()


def list_tags(
    session: Session, *, include_counts: bool = True
) -> list[dict[str, Any]]:
    tags = list(
        session.scalars(select(QuestionTag).order_by(QuestionTag.name)).all()
    )
    counts: dict[str, int] = {}
    if include_counts and tags:
        counts = {
            tag_id: count
            for tag_id, count in session.execute(
                select(
                    QuestionTagRelation.tag_id,
                    func.count(QuestionTagRelation.id),
                )
                .group_by(QuestionTagRelation.tag_id)
            ).all()
        }
    return [
        serialize_tag(tag, usage_count=counts.get(tag.id, 0))
        for tag in tags
    ]


def get_tag_or_404(session: Session, tag_id: str) -> QuestionTag:
    tag = session.get(QuestionTag, tag_id)
    if tag is None:
        raise NotFoundError("标签不存在")
    return tag


def _tag_name_taken(
    session: Session, name: str, *, exclude_id: str | None = None
) -> bool:
    statement = select(QuestionTag.id).where(
        func.lower(QuestionTag.name) == name.lower()
    )
    if exclude_id:
        statement = statement.where(QuestionTag.id != exclude_id)
    return session.scalar(statement.limit(1)) is not None


def create_tag(session: Session, *, name: str) -> QuestionTag:
    clean_name = str(name or "").strip()
    if not clean_name:
        raise BusinessValidationError("标签名称不能为空")
    if _tag_name_taken(session, clean_name):
        raise ConflictError("标签名称已存在")
    now = now_ms()
    tag = QuestionTag(name=clean_name, created_at=now, updated_at=now)
    session.add(tag)
    session.commit()
    return tag


def update_tag(session: Session, tag: QuestionTag, *, name: str) -> QuestionTag:
    clean_name = str(name or "").strip()
    if not clean_name:
        raise BusinessValidationError("标签名称不能为空")
    if _tag_name_taken(session, clean_name, exclude_id=tag.id):
        raise ConflictError("标签名称已存在")
    tag.name = clean_name
    tag.updated_at = now_ms()
    session.commit()
    return tag


def delete_tag(session: Session, tag: QuestionTag) -> None:
    session.query(QuestionTagRelation).filter(
        QuestionTagRelation.tag_id == tag.id
    ).delete(synchronize_session=False)
    session.delete(tag)
    session.commit()
