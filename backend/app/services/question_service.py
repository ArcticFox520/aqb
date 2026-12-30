"""Question content validation, CRUD, versions and relation synchronization."""
from __future__ import annotations

import json
from typing import Any

from sqlalchemy import func, or_, select
from sqlalchemy.orm import Session

from app.core.errors import BusinessValidationError, ConflictError, NotFoundError
from app.core.settings_defs import QUESTION_TYPES
from app.db.base import now_ms
from app.models import (
    Category,
    Document,
    KnowledgePoint,
    Question,
    QuestionKnowledgePoint,
    QuestionTag,
    QuestionTagRelation,
    QuestionVersion,
)
from app.services.document_service import get_document_or_404
from app.services.question_bank_service import (
    get_bank_or_404,
    get_category_or_404,
)

_MISSING = object()


def _loads(raw: str | None) -> Any:
    if raw is None:
        return None
    try:
        return json.loads(raw)
    except (TypeError, ValueError):
        return None


def _text(value: Any, *, field: str, required: bool = False) -> str | None:
    if value is None:
        if required:
            raise BusinessValidationError(f"{field} 不能为空")
        return None
    cleaned = str(value).strip()
    if required and not cleaned:
        raise BusinessValidationError(f"{field} 不能为空")
    return cleaned or None


def _options(value: Any) -> list[dict[str, str]] | None:
    if value is None:
        return None
    if not isinstance(value, list):
        raise BusinessValidationError("options 必须是数组")
    result: list[dict[str, str]] = []
    keys: set[str] = set()
    for item in value:
        if not isinstance(item, dict):
            raise BusinessValidationError("选项必须是对象")
        key = str(item.get("key") or "").strip()
        text = str(item.get("text") or "").strip()
        if not key or not text:
            raise BusinessValidationError("选项必须包含非空 key 和 text")
        if key in keys:
            raise BusinessValidationError("选项 key 不能重复")
        keys.add(key)
        result.append({"key": key, "text": text})
    return result


def _rubric(value: Any) -> list[dict[str, Any]] | None:
    if value is None:
        return None
    if not isinstance(value, list):
        raise BusinessValidationError("scoring_rubric 必须是数组")
    result = []
    for item in value:
        if not isinstance(item, dict):
            raise BusinessValidationError("评分标准项必须是对象")
        point = str(item.get("point") or "").strip()
        if not point:
            raise BusinessValidationError("评分标准必须包含 point")
        try:
            score = float(item.get("score", 0))
        except (TypeError, ValueError) as exc:
            raise BusinessValidationError("评分标准 score 必须是数字") from exc
        if score < 0:
            raise BusinessValidationError("评分标准 score 不能小于 0")
        description = item.get("description")
        result.append(
            {
                "point": point,
                "score": score,
                "description": str(description) if description is not None else None,
            }
        )
    return result


def _validate_type_and_answer(
    question_type: str,
    options: list[dict[str, str]] | None,
    answer: Any,
    reference_answer: str | None,
) -> None:
    keys = {option["key"] for option in options or []}
    if question_type in {"single_choice", "multiple_choice"}:
        if not options or len(options) < 2:
            raise BusinessValidationError("选择题至少需要两个选项")
        if answer is None:
            raise BusinessValidationError("选择题必须提供答案")
        if question_type == "single_choice":
            if not isinstance(answer, str) or answer not in keys:
                raise BusinessValidationError("单选题答案必须是选项 key")
        else:
            if not isinstance(answer, list) or not answer:
                raise BusinessValidationError("多选题答案必须是选项 key 数组")
            if any(not isinstance(value, str) or value not in keys for value in answer):
                raise BusinessValidationError("多选题答案包含无效选项")
            if len(set(answer)) != len(answer):
                raise BusinessValidationError("多选题答案不能重复")
        return
    if options:
        raise BusinessValidationError("非选择题不能设置选项")
    if question_type == "true_false":
        if not isinstance(answer, bool):
            raise BusinessValidationError("判断题答案必须是布尔值")
        return
    if question_type == "fill_blank":
        if isinstance(answer, list):
            if not answer or any(
                not isinstance(value, str) or not value.strip() for value in answer
            ):
                raise BusinessValidationError("填空题答案必须是非空字符串数组")
            return
        if not reference_answer:
            raise BusinessValidationError("填空题至少需要答案数组或参考答案")
        return
    if not reference_answer:
        raise BusinessValidationError("主观题必须提供参考答案")


def _knowledge_points(
    session: Session, ids: list[str] | None
) -> list[str]:
    if not ids:
        return []
    unique = list(dict.fromkeys(str(value) for value in ids))
    rows = {
        row.id: row
        for row in session.scalars(
            select(KnowledgePoint).where(KnowledgePoint.id.in_(unique))
        ).all()
    }
    if len(rows) != len(unique):
        raise BusinessValidationError("知识点不存在")
    for point in rows.values():
        if (
            point.deleted_at is not None
            or point.status != "active"
        ):
            raise BusinessValidationError("知识点不可用")
    return unique


def _tags(session: Session, ids: list[str] | None) -> list[str]:
    if not ids:
        return []
    unique = list(dict.fromkeys(str(value) for value in ids))
    rows = {
        row.id: row
        for row in session.scalars(
            select(QuestionTag).where(QuestionTag.id.in_(unique))
        ).all()
    }
    if len(rows) != len(unique):
        raise BusinessValidationError("标签不存在")
    return unique


def _page_numbers(value: Any) -> list[int] | None:
    if value is None:
        return None
    if not isinstance(value, list):
        raise BusinessValidationError("source_page_numbers 必须是整数数组")
    numbers = []
    for item in value:
        if isinstance(item, bool) or not isinstance(item, int) or item < 1:
            raise BusinessValidationError("来源页码必须是正整数")
        numbers.append(item)
    return sorted(set(numbers))


def _source_snapshot(
    session: Session,
    *,
    source_document_id: str | None,
    page_numbers: list[int] | None,
) -> tuple[dict[str, Any] | None, str | None]:
    if not source_document_id:
        return None, None
    document = get_document_or_404(session, source_document_id)
    snapshot = {
        "document_id": document.id,
        "title": document.title,
        "original_filename": document.original_filename,
        "page_numbers": page_numbers or [],
    }
    return snapshot, source_document_id


def _normalize(
    session: Session,
    *,
    bank_id: str,
    category_id: str | None,
    question_type: str,
    stem: Any,
    options: Any,
    answer: Any,
    reference_answer: Any,
    explanation: Any,
    difficulty: str,
    default_score: Any,
    scoring_rubric: Any,
    knowledge_point_ids: list[str] | None,
    primary_knowledge_point_id: str | None,
    tag_ids: list[str] | None,
    source_document_id: str | None,
    source_page_numbers: Any,
    source_excerpt: Any,
    source_snapshot: Any = _MISSING,
) -> dict[str, Any]:
    get_bank_or_404(session, bank_id)
    if question_type not in QUESTION_TYPES:
        raise BusinessValidationError("非法题型")
    normalized_options = _options(options)
    normalized_stem = _text(stem, field="stem", required=True)
    normalized_reference = _text(reference_answer, field="reference_answer")
    normalized_answer = answer
    _validate_type_and_answer(
        question_type, normalized_options, normalized_answer, normalized_reference
    )
    if difficulty not in {"easy", "medium", "hard"}:
        raise BusinessValidationError("难度必须是 easy、medium 或 hard")
    if isinstance(default_score, bool):
        raise BusinessValidationError("default_score 必须是正数")
    try:
        score = float(default_score)
    except (TypeError, ValueError) as exc:
        raise BusinessValidationError("default_score 必须是正数") from exc
    if score <= 0:
        raise BusinessValidationError("default_score 必须大于 0")
    if category_id:
        category = get_category_or_404(session, category_id)
        if category.bank_id != bank_id:
            raise BusinessValidationError("分类必须属于该题库")
    objects = _knowledge_points(session, knowledge_point_ids)
    for point_id in objects:
        point = session.get(KnowledgePoint, point_id)
        if point is None or point.bank_id != bank_id:
            raise BusinessValidationError("知识点必须属于该题库")
    if primary_knowledge_point_id:
        if primary_knowledge_point_id not in objects:
            raise BusinessValidationError("主知识点必须在知识点列表中")
    tags = _tags(session, tag_ids)
    page_numbers = _page_numbers(source_page_numbers)
    if source_snapshot is _MISSING:
        snapshot, source_document_id = _source_snapshot(
            session,
            source_document_id=source_document_id,
            page_numbers=page_numbers,
        )
    else:
        snapshot = source_snapshot
    return {
        "bank_id": bank_id,
        "category_id": category_id or None,
        "type": question_type,
        "stem": normalized_stem,
        "options": normalized_options,
        "answer_json": normalized_answer,
        "reference_answer": normalized_reference,
        "explanation": _text(explanation, field="explanation"),
        "difficulty": difficulty,
        "default_score": score,
        "scoring_rubric": _rubric(scoring_rubric),
        "knowledge_point_ids": objects,
        "primary_knowledge_point_id": primary_knowledge_point_id,
        "tag_ids": tags,
        "source_document_id": source_document_id,
        "source_page_numbers": page_numbers,
        "source_snapshot": snapshot,
        "source_excerpt": _text(source_excerpt, field="source_excerpt"),
    }


def _snapshot_from_values(values: dict[str, Any]) -> dict[str, Any]:
    return {
        "bank_id": values["bank_id"],
        "category_id": values["category_id"],
        "type": values["type"],
        "stem": values["stem"],
        "options": values["options"],
        "answer_json": values["answer_json"],
        "reference_answer": values["reference_answer"],
        "explanation": values["explanation"],
        "difficulty": values["difficulty"],
        "default_score": values["default_score"],
        "scoring_rubric": values["scoring_rubric"],
        "knowledge_point_ids": values["knowledge_point_ids"],
        "primary_knowledge_point_id": values["primary_knowledge_point_id"],
        "tag_ids": values["tag_ids"],
        "source_document_id": values["source_document_id"],
        "source_page_numbers": values["source_page_numbers"],
        "source_snapshot": values["source_snapshot"],
        "source_excerpt": values["source_excerpt"],
    }


def _question_values(session: Session, question: Question) -> dict[str, Any]:
    return {
        "bank_id": question.bank_id,
        "category_id": question.category_id,
        "type": question.type,
        "stem": question.stem,
        "options": _loads(question.options_json),
        "answer_json": _loads(question.answer_json),
        "reference_answer": question.reference_answer,
        "explanation": question.explanation,
        "difficulty": question.difficulty,
        "default_score": question.default_score,
        "scoring_rubric": _loads(question.scoring_rubric_json),
        "knowledge_point_ids": _question_knowledge_ids(session, question.id),
        "primary_knowledge_point_id": _question_primary_knowledge_id(
            session, question.id
        ),
        "tag_ids": _question_tag_ids(session, question.id),
        "source_document_id": question.source_document_id,
        "source_page_numbers": _loads(question.source_page_numbers_json),
        "source_snapshot": _loads(question.source_snapshot_json),
        "source_excerpt": question.source_excerpt,
    }


def _question_knowledge_ids(session: Session, question_id: str) -> list[str]:
    return list(
        session.scalars(
            select(QuestionKnowledgePoint.knowledge_point_id)
            .where(QuestionKnowledgePoint.question_id == question_id)
            .order_by(QuestionKnowledgePoint.created_at, QuestionKnowledgePoint.id)
        ).all()
    )


def _question_primary_knowledge_id(
    session: Session, question_id: str
) -> str | None:
    return session.scalar(
        select(QuestionKnowledgePoint.knowledge_point_id)
        .where(
            QuestionKnowledgePoint.question_id == question_id,
            QuestionKnowledgePoint.is_primary == 1,
        )
        .limit(1)
    )


def _question_tag_ids(session: Session, question_id: str) -> list[str]:
    return list(
        session.scalars(
            select(QuestionTagRelation.tag_id)
            .where(QuestionTagRelation.question_id == question_id)
            .order_by(QuestionTagRelation.created_at, QuestionTagRelation.id)
        ).all()
    )


def _sync_relations(
    session: Session,
    question_id: str,
    knowledge_point_ids: list[str],
    primary_knowledge_point_id: str | None,
    tag_ids: list[str],
) -> None:
    session.query(QuestionKnowledgePoint).filter(
        QuestionKnowledgePoint.question_id == question_id
    ).delete(synchronize_session=False)
    session.query(QuestionTagRelation).filter(
        QuestionTagRelation.question_id == question_id
    ).delete(synchronize_session=False)
    for point_id in knowledge_point_ids:
        session.add(
            QuestionKnowledgePoint(
                question_id=question_id,
                knowledge_point_id=point_id,
                is_primary=1 if point_id == primary_knowledge_point_id else 0,
            )
        )
    for tag_id in tag_ids:
        session.add(QuestionTagRelation(question_id=question_id, tag_id=tag_id))


def _apply_values(session: Session, question: Question, values: dict[str, Any]) -> None:
    question.bank_id = values["bank_id"]
    question.category_id = values["category_id"]
    question.type = values["type"]
    question.stem = values["stem"]
    question.options_json = (
        json.dumps(values["options"], ensure_ascii=False)
        if values["options"] is not None
        else None
    )
    question.answer_json = (
        json.dumps(values["answer_json"], ensure_ascii=False)
        if values["answer_json"] is not None
        else None
    )
    question.reference_answer = values["reference_answer"]
    question.explanation = values["explanation"]
    question.difficulty = values["difficulty"]
    question.default_score = values["default_score"]
    question.scoring_rubric_json = (
        json.dumps(values["scoring_rubric"], ensure_ascii=False)
        if values["scoring_rubric"] is not None
        else None
    )
    question.source_document_id = values["source_document_id"]
    question.source_page_numbers_json = (
        json.dumps(values["source_page_numbers"], ensure_ascii=False)
        if values["source_page_numbers"] is not None
        else None
    )
    question.source_snapshot_json = (
        json.dumps(values["source_snapshot"], ensure_ascii=False)
        if values["source_snapshot"] is not None
        else None
    )
    question.source_excerpt = values["source_excerpt"]
    question.updated_at = now_ms()


def _add_version(
    session: Session,
    question: Question,
    values: dict[str, Any],
    *,
    change_type: str,
    change_note: str | None = None,
) -> QuestionVersion:
    version = QuestionVersion(
        question_id=question.id,
        version_no=question.current_version_no,
        snapshot_json=json.dumps(_snapshot_from_values(values), ensure_ascii=False),
        change_type=change_type,
        change_note=change_note,
        created_at=now_ms(),
    )
    session.add(version)
    return version


def create_question(
    session: Session,
    payload: dict[str, Any],
    *,
    review_status: str = "approved",
    created_via: str = "manual",
    ai_generated: bool = False,
    ai_task_id: str | None = None,
    change_type: str = "create",
) -> Question:
    values = _normalize(
        session,
        bank_id=payload["bank_id"],
        category_id=payload.get("category_id"),
        question_type=payload["type"],
        stem=payload.get("stem"),
        options=payload.get("options"),
        answer=payload.get("answer_json"),
        reference_answer=payload.get("reference_answer"),
        explanation=payload.get("explanation"),
        difficulty=payload.get("difficulty", "medium"),
        default_score=payload.get("default_score", 1.0),
        scoring_rubric=payload.get("scoring_rubric"),
        knowledge_point_ids=payload.get("knowledge_point_ids") or [],
        primary_knowledge_point_id=payload.get("primary_knowledge_point_id"),
        tag_ids=payload.get("tag_ids") or [],
        source_document_id=payload.get("source_document_id"),
        source_page_numbers=payload.get("source_page_numbers"),
        source_excerpt=payload.get("source_excerpt"),
    )
    now = now_ms()
    question = Question(
        bank_id=values["bank_id"],
        category_id=values["category_id"],
        type=values["type"],
        stem=values["stem"],
        difficulty=values["difficulty"],
        default_score=values["default_score"],
        review_status=review_status,
        status="active",
        created_via=created_via,
        ai_generated=1 if ai_generated else 0,
        ai_task_id=ai_task_id,
        current_version_no=1,
        created_at=now,
        updated_at=now,
    )
    session.add(question)
    session.flush()
    _apply_values(session, question, values)
    _sync_relations(
        session,
        question.id,
        values["knowledge_point_ids"],
        values["primary_knowledge_point_id"],
        values["tag_ids"],
    )
    _add_version(session, question, values, change_type=change_type)
    session.commit()
    return question


def update_question(session: Session, question: Question, fields: dict[str, Any]) -> Question:
    current = _question_values(session, question)
    if "bank_id" in fields and fields["bank_id"] is not None:
        if fields["bank_id"] != question.bank_id:
            raise BusinessValidationError("题目不能通过编辑切换题库")
    merged = dict(current)
    mapping = {
        "category_id": "category_id",
        "type": "type",
        "stem": "stem",
        "options": "options",
        "answer_json": "answer_json",
        "reference_answer": "reference_answer",
        "explanation": "explanation",
        "difficulty": "difficulty",
        "default_score": "default_score",
        "scoring_rubric": "scoring_rubric",
        "knowledge_point_ids": "knowledge_point_ids",
        "primary_knowledge_point_id": "primary_knowledge_point_id",
        "tag_ids": "tag_ids",
    }
    for key, target in mapping.items():
        if key in fields:
            merged[target] = fields[key]
    if "primary_knowledge_point_id" not in fields and "knowledge_point_ids" in fields:
        if merged["primary_knowledge_point_id"] not in merged["knowledge_point_ids"]:
            merged["primary_knowledge_point_id"] = None
    values = _normalize(
        session,
        bank_id=question.bank_id,
        category_id=merged["category_id"],
        question_type=merged["type"],
        stem=merged["stem"],
        options=merged["options"],
        answer=merged["answer_json"],
        reference_answer=merged["reference_answer"],
        explanation=merged["explanation"],
        difficulty=merged["difficulty"],
        default_score=merged["default_score"],
        scoring_rubric=merged["scoring_rubric"],
        knowledge_point_ids=merged["knowledge_point_ids"] or [],
        primary_knowledge_point_id=merged["primary_knowledge_point_id"],
        tag_ids=merged["tag_ids"] or [],
        source_document_id=question.source_document_id,
        source_page_numbers=_loads(question.source_page_numbers_json),
        source_excerpt=question.source_excerpt,
        source_snapshot=current["source_snapshot"],
    )
    before = _snapshot_from_values(current)
    after = _snapshot_from_values(values)
    if before != after:
        question.current_version_no += 1
        _apply_values(session, question, values)
        _sync_relations(
            session,
            question.id,
            values["knowledge_point_ids"],
            values["primary_knowledge_point_id"],
            values["tag_ids"],
        )
        _add_version(session, question, values, change_type="edit")
    session.commit()
    return question


def delete_question(session: Session, question: Question) -> None:
    now = now_ms()
    question.status = "archived"
    question.deleted_at = now
    question.updated_at = now
    session.commit()


def restore_question(session: Session, question: Question) -> Question:
    if question.deleted_at is None:
        raise ConflictError("题目未被删除")
    question.deleted_at = None
    question.status = "active"
    question.updated_at = now_ms()
    session.commit()
    return question


def list_question_versions(
    session: Session, question_id: str, *, page: int = 1, page_size: int = 20
) -> tuple[list[dict[str, Any]], int]:
    total = int(
        session.scalar(
            select(func.count())
            .select_from(QuestionVersion)
            .where(QuestionVersion.question_id == question_id)
        )
        or 0
    )
    rows = list(
        session.scalars(
            select(QuestionVersion)
            .where(QuestionVersion.question_id == question_id)
            .order_by(QuestionVersion.version_no.desc())
            .offset((page - 1) * page_size)
            .limit(page_size)
        ).all()
    )
    return [
        {
            "id": row.id,
            "question_id": row.question_id,
            "version_no": row.version_no,
            "change_type": row.change_type,
            "change_note": row.change_note,
            "created_at": row.created_at,
        }
        for row in rows
    ], total


def get_question_version(
    session: Session, question_id: str, version_no: int
) -> QuestionVersion:
    version = session.scalar(
        select(QuestionVersion).where(
            QuestionVersion.question_id == question_id,
            QuestionVersion.version_no == version_no,
        )
    )
    if version is None:
        raise NotFoundError("题目版本不存在")
    return version


def serialize_question_version(version: QuestionVersion) -> dict[str, Any]:
    return {
        "id": version.id,
        "question_id": version.question_id,
        "version_no": version.version_no,
        "change_type": version.change_type,
        "change_note": version.change_note,
        "created_at": version.created_at,
        "snapshot": _loads(version.snapshot_json),
    }


def restore_question_version(
    session: Session, question: Question, version: QuestionVersion
) -> Question:
    snapshot = _loads(version.snapshot_json)
    if not isinstance(snapshot, dict):
        raise BusinessValidationError("版本快照损坏")
    values = _normalize(
        session,
        bank_id=snapshot["bank_id"],
        category_id=snapshot.get("category_id"),
        question_type=snapshot["type"],
        stem=snapshot.get("stem"),
        options=snapshot.get("options"),
        answer=snapshot.get("answer_json"),
        reference_answer=snapshot.get("reference_answer"),
        explanation=snapshot.get("explanation"),
        difficulty=snapshot.get("difficulty", "medium"),
        default_score=snapshot.get("default_score", 1.0),
        scoring_rubric=snapshot.get("scoring_rubric"),
        knowledge_point_ids=snapshot.get("knowledge_point_ids") or [],
        primary_knowledge_point_id=snapshot.get("primary_knowledge_point_id"),
        tag_ids=snapshot.get("tag_ids") or [],
        source_document_id=snapshot.get("source_document_id"),
        source_page_numbers=snapshot.get("source_page_numbers"),
        source_excerpt=snapshot.get("source_excerpt"),
        source_snapshot=snapshot.get("source_snapshot", _MISSING),
    )
    question.current_version_no += 1
    _apply_values(session, question, values)
    _sync_relations(
        session,
        question.id,
        values["knowledge_point_ids"],
        values["primary_knowledge_point_id"],
        values["tag_ids"],
    )
    _add_version(session, question, values, change_type="restore")
    session.commit()
    return question


def get_question_or_404(session: Session, question_id: str) -> Question:
    question = session.get(Question, question_id)
    if question is None or question.deleted_at is not None:
        raise NotFoundError("题目不存在")
    return question


def get_question_detail_or_404(session: Session, question_id: str) -> Question:
    question = session.get(Question, question_id)
    if question is None:
        raise NotFoundError("题目不存在")
    return question


def get_question_for_restore(session: Session, question_id: str) -> Question:
    question = session.get(Question, question_id)
    if question is None:
        raise NotFoundError("题目不存在")
    return question


def validate_existing_question(session: Session, question: Question) -> dict[str, Any]:
    current = _question_values(session, question)
    return _normalize(
        session,
        bank_id=current["bank_id"],
        category_id=current["category_id"],
        question_type=current["type"],
        stem=current["stem"],
        options=current["options"],
        answer=current["answer_json"],
        reference_answer=current["reference_answer"],
        explanation=current["explanation"],
        difficulty=current["difficulty"],
        default_score=current["default_score"],
        scoring_rubric=current["scoring_rubric"],
        knowledge_point_ids=current["knowledge_point_ids"],
        primary_knowledge_point_id=current["primary_knowledge_point_id"],
        tag_ids=current["tag_ids"],
        source_document_id=current["source_document_id"],
        source_page_numbers=current["source_page_numbers"],
        source_excerpt=current["source_excerpt"],
        source_snapshot=current["source_snapshot"],
    )


def _relations_for(
    session: Session, question_ids: list[str]
) -> tuple[dict[str, list[str]], dict[str, str | None], dict[str, list[str]]]:
    knowledge: dict[str, list[str]] = {qid: [] for qid in question_ids}
    primary: dict[str, str | None] = {qid: None for qid in question_ids}
    tags: dict[str, list[str]] = {qid: [] for qid in question_ids}
    if not question_ids:
        return knowledge, primary, tags
    for row in session.scalars(
        select(QuestionKnowledgePoint)
        .where(QuestionKnowledgePoint.question_id.in_(question_ids))
        .order_by(QuestionKnowledgePoint.created_at, QuestionKnowledgePoint.id)
    ).all():
        knowledge[row.question_id].append(row.knowledge_point_id)
        if row.is_primary:
            primary[row.question_id] = row.knowledge_point_id
    for row in session.scalars(
        select(QuestionTagRelation)
        .where(QuestionTagRelation.question_id.in_(question_ids))
        .order_by(QuestionTagRelation.created_at, QuestionTagRelation.id)
    ).all():
        tags[row.question_id].append(row.tag_id)
    return knowledge, primary, tags


def serialize_question(
    question: Question,
    *,
    detail: bool = False,
    knowledge_point_ids: list[str] | None = None,
    primary_knowledge_point_id: str | None = None,
    tag_ids: list[str] | None = None,
) -> dict[str, Any]:
    data: dict[str, Any] = {
        "id": question.id,
        "bank_id": question.bank_id,
        "category_id": question.category_id,
        "type": question.type,
        "stem": question.stem,
        "difficulty": question.difficulty,
        "default_score": question.default_score,
        "review_status": question.review_status,
        "status": question.status,
        "created_via": question.created_via,
        "ai_generated": bool(question.ai_generated),
        "knowledge_point_ids": knowledge_point_ids or [],
        "primary_knowledge_point_id": primary_knowledge_point_id,
        "tag_ids": tag_ids or [],
        "source_document_id": question.source_document_id,
        "source_page_numbers": _loads(question.source_page_numbers_json),
        "created_at": question.created_at,
        "updated_at": question.updated_at,
    }
    if detail:
        data.update(
            {
                "options": _loads(question.options_json),
                "answer_json": _loads(question.answer_json),
                "reference_answer": question.reference_answer,
                "explanation": question.explanation,
                "scoring_rubric": _loads(question.scoring_rubric_json),
                "source_excerpt": question.source_excerpt,
                "source_snapshot": _loads(question.source_snapshot_json),
                "current_version_no": question.current_version_no,
                "ai_task_id": question.ai_task_id,
                "reviewed_at": question.reviewed_at,
                "rejected_reason": question.rejected_reason,
            }
        )
    return data


def serialize_questions(
    session: Session, questions: list[Question], *, detail: bool = False
) -> list[dict[str, Any]]:
    ids = [question.id for question in questions]
    knowledge, primary, tags = _relations_for(session, ids)
    return [
        serialize_question(
            question,
            detail=detail,
            knowledge_point_ids=knowledge.get(question.id, []),
            primary_knowledge_point_id=primary.get(question.id),
            tag_ids=tags.get(question.id, []),
        )
        for question in questions
    ]


def _category_subtree(session: Session, category_id: str) -> list[str]:
    ids = {category_id}
    pending = [category_id]
    while pending:
        children = list(
            session.scalars(
                select(Category.id).where(
                    Category.parent_id.in_(pending),
                    Category.deleted_at.is_(None),
                )
            ).all()
        )
        fresh = [child for child in children if child not in ids]
        ids.update(fresh)
        pending = fresh
    return list(ids)


def _escape_like(value: str) -> str:
    return value.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_")


def list_questions(
    session: Session,
    *,
    bank_id: str | None = None,
    category_id: str | None = None,
    include_subcategories: bool = True,
    knowledge_point_id: str | None = None,
    tag_id: str | None = None,
    question_type: str | None = None,
    difficulty: str | None = None,
    review_status: str | None = None,
    status: str | None = None,
    include_archived: bool = False,
    created_via: str | None = None,
    ai_generated: bool | None = None,
    source_document_id: str | None = None,
    q: str | None = None,
    from_ts: int | None = None,
    to_ts: int | None = None,
    sort: str = "created_at",
    order: str = "desc",
    page: int = 1,
    page_size: int = 20,
) -> tuple[list[Question], int]:
    conditions = []
    if bank_id:
        conditions.append(Question.bank_id == bank_id)
    if category_id:
        if include_subcategories:
            conditions.append(
                Question.category_id.in_(_category_subtree(session, category_id))
            )
        else:
            conditions.append(Question.category_id == category_id)
    if knowledge_point_id:
        conditions.append(
            Question.id.in_(
                select(QuestionKnowledgePoint.question_id).where(
                    QuestionKnowledgePoint.knowledge_point_id == knowledge_point_id
                )
            )
        )
    if tag_id:
        conditions.append(
            Question.id.in_(
                select(QuestionTagRelation.question_id).where(
                    QuestionTagRelation.tag_id == tag_id
                )
            )
        )
    if question_type:
        conditions.append(Question.type == question_type)
    if difficulty:
        conditions.append(Question.difficulty == difficulty)
    if review_status is None:
        conditions.append(Question.review_status == "approved")
    elif review_status != "all":
        conditions.append(Question.review_status == review_status)
    if status is None:
        conditions.append(Question.status == "active")
    elif status != "all":
        conditions.append(Question.status == status)
    if not include_archived:
        conditions.append(Question.deleted_at.is_(None))
    if created_via:
        conditions.append(Question.created_via == created_via)
    if ai_generated is not None:
        conditions.append(Question.ai_generated == (1 if ai_generated else 0))
    if source_document_id:
        conditions.append(Question.source_document_id == source_document_id)
    if q:
        pattern = f"%{_escape_like(q)}%"
        conditions.append(
            or_(
                Question.stem.ilike(pattern, escape="\\"),
                Question.explanation.ilike(pattern, escape="\\"),
                Question.reference_answer.ilike(pattern, escape="\\"),
                Question.source_excerpt.ilike(pattern, escape="\\"),
            )
        )
    if from_ts is not None:
        conditions.append(Question.created_at >= from_ts)
    if to_ts is not None:
        conditions.append(Question.created_at <= to_ts)
    total = int(
        session.scalar(
            select(func.count()).select_from(Question).where(*conditions)
        )
        or 0
    )
    sort_column = {
        "created_at": Question.created_at,
        "updated_at": Question.updated_at,
        "difficulty": Question.difficulty,
        "default_score": Question.default_score,
    }.get(sort, Question.created_at)
    order_expression = sort_column.asc() if order == "asc" else sort_column.desc()
    rows = list(
        session.scalars(
            select(Question)
            .where(*conditions)
            .order_by(order_expression, Question.id)
            .offset((page - 1) * page_size)
            .limit(page_size)
        ).all()
    )
    return rows, total
