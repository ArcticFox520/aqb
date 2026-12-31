"""Mock exam paper assembly and management."""
from __future__ import annotations

import json
import random
from typing import Any

from sqlalchemy import func, select
from sqlalchemy.orm import Session

from app.core.errors import (
    AppError,
    BusinessValidationError,
    ConflictError,
    ErrorCode,
    NotFoundError,
)
from app.core.settings_defs import QUESTION_TYPES
from app.db.base import now_ms
from app.models import (
    Category,
    ExamPaper,
    ExamQuestion,
    ExamRecord,
    Question,
    QuestionKnowledgePoint,
    QuestionVersion,
)
from app.services import question_bank_service


def _loads(raw: str | None) -> Any:
    if not raw:
        return None
    try:
        return json.loads(raw)
    except (TypeError, ValueError):
        return None


def get_paper_or_404(session: Session, paper_id: str) -> ExamPaper:
    paper = session.get(ExamPaper, paper_id)
    if paper is None:
        raise NotFoundError("试卷不存在")
    return paper


def _usable_question(session: Session, question_id: str) -> Question:
    question = session.get(Question, question_id)
    if question is None or question.deleted_at is not None:
        raise AppError(
            "试卷题目不存在或不可用",
            code=ErrorCode.QUESTION_NOT_APPROVED,
            http_status=409,
            data={"question_id": question_id},
        )
    if question.review_status != "approved" or question.status != "active":
        raise AppError(
            "试卷只能包含已审核且有效的题目",
            code=ErrorCode.QUESTION_NOT_APPROVED,
            http_status=409,
            data={"question_id": question_id},
        )
    return question


def _version_for(session: Session, question: Question) -> QuestionVersion:
    version = session.scalar(
        select(QuestionVersion).where(
            QuestionVersion.question_id == question.id,
            QuestionVersion.version_no == question.current_version_no,
        )
    )
    if version is None:
        raise ConflictError("题目缺少当前版本")
    return version


def _category_subtree(session: Session, category_ids: list[str]) -> list[str]:
    ids = set(category_ids)
    pending = list(category_ids)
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


def _group_candidates(
    session: Session,
    *,
    bank_ids: list[str],
    category_ids: list[str],
    knowledge_point_ids: list[str],
    types: list[str],
    difficulties: list[str],
):
    conditions = [
        Question.review_status == "approved",
        Question.status == "active",
        Question.deleted_at.is_(None),
    ]
    if bank_ids:
        conditions.append(Question.bank_id.in_(bank_ids))
    if category_ids:
        conditions.append(
            Question.category_id.in_(_category_subtree(session, category_ids))
        )
    if knowledge_point_ids:
        conditions.append(
            Question.id.in_(
                select(QuestionKnowledgePoint.question_id).where(
                    QuestionKnowledgePoint.knowledge_point_id.in_(knowledge_point_ids)
                )
            )
        )
    if types:
        conditions.append(Question.type.in_(types))
    if difficulties:
        conditions.append(Question.difficulty.in_(difficulties))
    return select(Question).where(*conditions).order_by(
        Question.created_at.asc(), Question.id.asc()
    )


def _validate_common(
    *,
    title: str,
    duration_minutes: int,
    total_score: float,
    publish: bool,
) -> None:
    if not str(title or "").strip():
        raise BusinessValidationError("试卷名称不能为空")
    if not 1 <= int(duration_minutes) <= 1440:
        raise BusinessValidationError("考试时长必须在 1 到 1440 分钟之间")
    if float(total_score) <= 0:
        raise BusinessValidationError("试卷总分必须大于 0")
    if not isinstance(publish, bool):
        raise BusinessValidationError("publish 必须是布尔值")


def _manual_questions(
    session: Session, questions: list[dict[str, Any]]
) -> list[dict[str, Any]]:
    if not questions:
        raise BusinessValidationError("试卷至少需要一道题")
    seen = set()
    selected = []
    for item in questions:
        question_id = str(item.get("question_id") or "")
        if question_id in seen:
            raise BusinessValidationError("试卷题目不能重复")
        seen.add(question_id)
        score = float(item.get("score") or 0)
        if score <= 0:
            raise BusinessValidationError("每题分值必须大于 0")
        question = _usable_question(session, question_id)
        selected.append({"question": question, "score": score})
    return selected


def _random_questions(
    session: Session,
    groups: list[dict[str, Any]],
    *,
    top_bank_ids: list[str],
) -> tuple[list[dict[str, Any]], list[dict[str, Any]], list[str]]:
    if not groups:
        raise BusinessValidationError("随机组卷至少需要一个分组")
    selected: list[dict[str, Any]] = []
    selected_ids: set[str] = set()
    normalized_groups: list[dict[str, Any]] = []
    all_banks: list[str] = []
    rng = random.Random()
    for index, raw in enumerate(groups):
        count = int(raw.get("count") or 0)
        score_each = float(raw.get("score_each") or 0)
        if count <= 0 or score_each <= 0:
            raise BusinessValidationError("分组数量和分值必须大于 0")
        bank_ids = [str(item) for item in (raw.get("bank_ids") or top_bank_ids or [])]
        category_ids = [str(item) for item in (raw.get("category_ids") or [])]
        knowledge_point_ids = [
            str(item) for item in (raw.get("knowledge_point_ids") or [])
        ]
        types = [str(item) for item in (raw.get("types") or [])]
        difficulties = [str(item) for item in (raw.get("difficulties") or [])]
        if any(item not in QUESTION_TYPES for item in types):
            raise BusinessValidationError("分组包含非法题型")
        if any(item not in {"easy", "medium", "hard"} for item in difficulties):
            raise BusinessValidationError("分组包含非法难度")
        query = _group_candidates(
            session,
            bank_ids=bank_ids,
            category_ids=category_ids,
            knowledge_point_ids=knowledge_point_ids,
            types=types,
            difficulties=difficulties,
        )
        candidates = [
            question
            for question in session.scalars(query).all()
            if question.id not in selected_ids
        ]
        if len(candidates) < count:
            raise ConflictError(
                "随机组卷题目不足",
                data={
                    "available": len(candidates),
                    "requested": count,
                    "group_index": index,
                },
            )
        chosen = rng.sample(candidates, count)
        for question in chosen:
            selected_ids.add(question.id)
            selected.append({"question": question, "score": score_each})
            all_banks.append(question.bank_id)
        all_banks.extend(bank_ids)
        normalized_groups.append(
            {
                "count": count,
                "score_each": score_each,
                "bank_ids": bank_ids,
                "category_ids": category_ids,
                "knowledge_point_ids": knowledge_point_ids,
                "types": types,
                "difficulties": difficulties,
            }
        )
    return selected, normalized_groups, list(dict.fromkeys(all_banks))


def _prepare(
    session: Session,
    *,
    title: str,
    description: str | None,
    bank_ids: list[str],
    publish: bool,
    duration_minutes: int,
    total_score: float,
    questions: list[dict[str, Any]] | None,
    groups: list[dict[str, Any]] | None,
) -> tuple[list[dict[str, Any]], str, list[str], dict[str, Any] | None]:
    _validate_common(
        title=title,
        duration_minutes=duration_minutes,
        total_score=total_score,
        publish=publish,
    )
    top_banks = [str(item) for item in bank_ids or []]
    if bool(questions) == bool(groups):
        raise BusinessValidationError("questions 与 groups 必须二选一")
    if questions:
        selected = _manual_questions(session, questions)
        mode = "manual"
        config = None
        all_banks = top_banks or list(
            dict.fromkeys(item["question"].bank_id for item in selected)
        )
    else:
        selected, normalized_groups, selected_banks = _random_questions(
            session, groups or [], top_bank_ids=top_banks
        )
        mode = "random"
        config = {"groups": normalized_groups}
        all_banks = top_banks or selected_banks
    actual_total = sum(float(item["score"]) for item in selected)
    if abs(actual_total - float(total_score)) > 1e-6:
        raise BusinessValidationError(
            f"试卷总分必须等于题目分值之和（当前为 {actual_total:g}）"
        )
    return selected, mode, list(dict.fromkeys(all_banks)), config


def _apply_questions(
    session: Session, paper: ExamPaper, selected: list[dict[str, Any]]
) -> None:
    for order_no, item in enumerate(selected, start=1):
        question = item["question"]
        version = _version_for(session, question)
        session.add(
            ExamQuestion(
                paper_id=paper.id,
                question_id=question.id,
                question_version_id=version.id,
                order_no=order_no,
                score=float(item["score"]),
                created_at=now_ms(),
            )
        )


def create_paper(
    session: Session,
    *,
    title: str,
    description: str | None = None,
    bank_ids: list[str] | None = None,
    publish: bool = True,
    duration_minutes: int = 60,
    total_score: float,
    questions: list[dict[str, Any]] | None = None,
    groups: list[dict[str, Any]] | None = None,
) -> ExamPaper:
    for bank_id in bank_ids or []:
        question_bank_service.get_bank_or_404(session, bank_id)
    selected, mode, all_banks, config = _prepare(
        session,
        title=title,
        description=description,
        bank_ids=bank_ids or [],
        publish=publish,
        duration_minutes=duration_minutes,
        total_score=total_score,
        questions=questions,
        groups=groups,
    )
    now = now_ms()
    paper = ExamPaper(
        title=str(title).strip(),
        description=description,
        bank_ids_json=json.dumps(all_banks, ensure_ascii=False),
        status="published" if publish else "draft",
        assembly_mode=mode,
        assembly_config_json=(
            json.dumps(config, ensure_ascii=False) if config is not None else None
        ),
        total_score=float(total_score),
        duration_minutes=int(duration_minutes),
        question_count=len(selected),
        created_at=now,
        updated_at=now,
    )
    session.add(paper)
    session.flush()
    _apply_questions(session, paper, selected)
    session.commit()
    return paper


def _record_count(session: Session, paper_id: str) -> int:
    return int(
        session.scalar(
            select(func.count())
            .select_from(ExamRecord)
            .where(ExamRecord.paper_id == paper_id)
        )
        or 0
    )


def update_paper(
    session: Session,
    paper: ExamPaper,
    *,
    title: str,
    description: str | None,
    bank_ids: list[str],
    publish: bool,
    duration_minutes: int,
    total_score: float,
    questions: list[dict[str, Any]] | None,
    groups: list[dict[str, Any]] | None,
) -> ExamPaper:
    if _record_count(session, paper.id) > 0:
        raise ConflictError("已有考试记录的试卷不能修改")
    for bank_id in bank_ids:
        question_bank_service.get_bank_or_404(session, bank_id)
    selected, mode, all_banks, config = _prepare(
        session,
        title=title,
        description=description,
        bank_ids=bank_ids,
        publish=publish,
        duration_minutes=duration_minutes,
        total_score=total_score,
        questions=questions,
        groups=groups,
    )
    session.query(ExamQuestion).filter_by(paper_id=paper.id).delete()
    paper.title = str(title).strip()
    paper.description = description
    paper.bank_ids_json = json.dumps(all_banks, ensure_ascii=False)
    paper.status = "published" if publish else "draft"
    paper.assembly_mode = mode
    paper.assembly_config_json = (
        json.dumps(config, ensure_ascii=False) if config is not None else None
    )
    paper.total_score = float(total_score)
    paper.duration_minutes = int(duration_minutes)
    paper.question_count = len(selected)
    paper.updated_at = now_ms()
    session.flush()
    _apply_questions(session, paper, selected)
    session.commit()
    return paper


def archive_paper(session: Session, paper: ExamPaper) -> ExamPaper:
    paper.status = "archived"
    paper.updated_at = now_ms()
    session.commit()
    return paper


def _latest_record(session: Session, paper_id: str) -> dict[str, Any] | None:
    record = session.scalar(
        select(ExamRecord)
        .where(ExamRecord.paper_id == paper_id)
        .order_by(ExamRecord.started_at.desc(), ExamRecord.id.desc())
        .limit(1)
    )
    if record is None:
        return None
    return {
        "id": record.id,
        "session_id": record.session_id,
        "status": record.status,
        "submit_reason": record.submit_reason,
        "started_at": record.started_at,
        "submitted_at": record.submitted_at,
        "deadline_at": record.deadline_at,
        "max_score": record.max_score,
        "raw_score": record.raw_score,
        "confirmed_score": record.confirmed_score,
        "confirmed_at": record.confirmed_at,
    }


def serialize_paper(
    session: Session, paper: ExamPaper, *, detail: bool = False
) -> dict[str, Any]:
    data: dict[str, Any] = {
        "id": paper.id,
        "title": paper.title,
        "description": paper.description,
        "bank_ids": _loads(paper.bank_ids_json) or [],
        "status": paper.status,
        "assembly_mode": paper.assembly_mode,
        "total_score": paper.total_score,
        "duration_minutes": paper.duration_minutes,
        "question_count": paper.question_count,
        "created_at": paper.created_at,
        "updated_at": paper.updated_at,
        "latest_record": _latest_record(session, paper.id),
    }
    if not detail:
        return data
    if paper.assembly_mode == "random":
        config = _loads(paper.assembly_config_json) or {}
        data["groups"] = config.get("groups") if isinstance(config, dict) else []
    questions = session.scalars(
        select(ExamQuestion)
        .where(ExamQuestion.paper_id == paper.id)
        .order_by(ExamQuestion.order_no.asc())
    ).all()
    versions = {
        version.id: version
        for version in session.scalars(
            select(QuestionVersion).where(
                QuestionVersion.id.in_(
                    [item.question_version_id for item in questions]
                )
            )
        ).all()
    }
    data["questions"] = [
        {
            "id": item.id,
            "question_id": item.question_id,
            "question_version_id": item.question_version_id,
            "order_no": item.order_no,
            "score": item.score,
            "version_no": versions[item.question_version_id].version_no
            if item.question_version_id in versions
            else None,
            "snapshot": _loads(versions[item.question_version_id].snapshot_json) or {}
            if item.question_version_id in versions
            else {},
        }
        for item in questions
    ]
    return data


def list_papers(
    session: Session,
    *,
    status: str | None = None,
    page: int = 1,
    page_size: int = 20,
) -> tuple[list[ExamPaper], int]:
    conditions = []
    if status:
        conditions.append(ExamPaper.status == status)
    base = select(ExamPaper)
    if conditions:
        base = base.where(*conditions)
    total = int(
        session.scalar(select(func.count()).select_from(base.subquery())) or 0
    )
    rows = list(
        session.scalars(
            base.order_by(ExamPaper.created_at.desc(), ExamPaper.id.desc())
            .offset((page - 1) * page_size)
            .limit(page_size)
        ).all()
    )
    return rows, total
