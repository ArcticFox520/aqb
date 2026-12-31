"""Mock exam paper assembly and management."""
from __future__ import annotations

import json
import logging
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
    AnswerAttachment,
    AnswerRecord,
    Category,
    ExamPaper,
    ExamQuestion,
    ExamRecord,
    GradingResult,
    PracticeSession,
    Question,
    QuestionKnowledgePoint,
    QuestionVersion,
)
from app.services import attachment_service, question_bank_service, statistics_service
from app.services.settings_service import get_settings_map

logger = logging.getLogger("aqb.exam")

OBJECTIVE_TYPES = {
    "single_choice",
    "multiple_choice",
    "true_false",
    "fill_blank",
}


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
    diagnostics: list[dict[str, Any]] = []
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
        diagnostics.append(
            {
                "group_index": index,
                "available": len(candidates),
                "requested": count,
            }
        )
        if len(candidates) < count:
            continue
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
    shortfalls = [
        item for item in diagnostics if item["available"] < item["requested"]
    ]
    if shortfalls:
        first = shortfalls[0]
        raise ConflictError(
            "随机组卷题目不足",
            data={
                "available": first["available"],
                "requested": first["requested"],
                "group_index": first["group_index"],
                "groups": diagnostics,
            },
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


def _exam_record_for_submit(
    session: Session, paper: ExamPaper, exam_record_id: str | None
) -> ExamRecord:
    if exam_record_id:
        record = session.get(ExamRecord, exam_record_id)
        if record is None or record.paper_id != paper.id:
            raise NotFoundError("考试记录不存在")
        return record
    records = list(
        session.scalars(
            select(ExamRecord).where(
                ExamRecord.paper_id == paper.id,
                ExamRecord.status == "in_progress",
            )
        ).all()
    )
    if len(records) != 1:
        raise ConflictError(
            "存在多个进行中的考试，请指定 exam_record_id"
            if records
            else "当前没有进行中的考试",
            data={"in_progress_records": [item.id for item in records]},
        )
    return records[0]


def _record_for_result(
    session: Session, paper: ExamPaper, exam_record_id: str | None
) -> ExamRecord:
    if exam_record_id:
        record = session.get(ExamRecord, exam_record_id)
        if record is None or record.paper_id != paper.id:
            raise NotFoundError("考试记录不存在")
        return record
    record = session.scalar(
        select(ExamRecord)
        .where(ExamRecord.paper_id == paper.id)
        .order_by(ExamRecord.started_at.desc(), ExamRecord.id.desc())
        .limit(1)
    )
    if record is None:
        raise NotFoundError("该试卷没有考试记录")
    return record


def _record_summary(record: ExamRecord) -> dict[str, Any]:
    return {
        "id": record.id,
        "session_id": record.session_id,
        "status": record.status,
        "submit_reason": record.submit_reason,
        "started_at": record.started_at,
        "submitted_at": record.submitted_at,
        "deadline_at": record.deadline_at,
        "duration_ms": record.duration_ms,
        "max_score": record.max_score,
        "raw_score": record.raw_score,
        "confirmed_score": record.confirmed_score,
        "confirmed_at": record.confirmed_at,
    }


def start_exam(
    session: Session, paper: ExamPaper, *, shuffle_questions: bool = False
) -> dict[str, Any]:
    if paper.status != "published":
        raise ConflictError("只有已发布且未归档的试卷可以开始考试")
    questions = list(
        session.scalars(
            select(ExamQuestion)
            .where(ExamQuestion.paper_id == paper.id)
            .order_by(ExamQuestion.order_no.asc())
        ).all()
    )
    if shuffle_questions:
        random.Random().shuffle(questions)
    refs = []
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
    response_questions = []
    for index, item in enumerate(questions):
        version = versions.get(item.question_version_id)
        snapshot = _loads(version.snapshot_json) if version is not None else {}
        snapshot = snapshot if isinstance(snapshot, dict) else {}
        refs.append(
            {
                "question_id": item.question_id,
                "question_version_id": item.question_version_id,
                "version_no": version.version_no if version is not None else None,
                "score": item.score,
            }
        )
        response_questions.append(
            {
                "index": index,
                "question_id": item.question_id,
                "question_version_id": item.question_version_id,
                "order_no": item.order_no,
                "score": item.score,
                "type": snapshot.get("type"),
                "stem": snapshot.get("stem"),
                "options": snapshot.get("options"),
            }
        )
    now = now_ms()
    deadline = now + int(paper.duration_minutes) * 60_000
    practice_session = PracticeSession(
        session_type="exam",
        mode="paper",
        title=paper.title,
        exam_paper_id=paper.id,
        status="in_progress",
        config_json=json.dumps(
            {"shuffle_questions": bool(shuffle_questions)}, ensure_ascii=False
        ),
        question_refs_json=json.dumps(refs, ensure_ascii=False),
        question_count=len(refs),
        current_index=0,
        started_at=now,
        last_activity_at=now,
        active_duration_ms=0,
        active_since=now,
        created_at=now,
        updated_at=now,
    )
    session.add(practice_session)
    session.flush()
    record = ExamRecord(
        paper_id=paper.id,
        session_id=practice_session.id,
        status="in_progress",
        started_at=now,
        deadline_at=deadline,
        max_score=paper.total_score,
        created_at=now,
        updated_at=now,
    )
    session.add(record)
    session.commit()
    return {
        "exam_record_id": record.id,
        "session_id": practice_session.id,
        "started_at": now,
        "deadline_at": deadline,
        "duration_minutes": paper.duration_minutes,
        "total_score": paper.total_score,
        "questions": response_questions,
    }


def submit_exam(
    session: Session,
    paper: ExamPaper,
    *,
    exam_record_id: str | None = None,
    reason: str = "manual",
    autosubmit: bool = False,
) -> dict[str, Any]:
    from app.services import answer_service

    record = _exam_record_for_submit(session, paper, exam_record_id)
    if record.status != "in_progress":
        raise ConflictError("考试当前不可提交")
    practice_session = session.get(PracticeSession, record.session_id)
    if practice_session is None:
        raise NotFoundError("考试会话不存在")
    if not autosubmit:
        incomplete = _incomplete_objective_images(session, practice_session)
        if incomplete:
            raise BusinessValidationError(
                "客观题图片作答需要先确认结构化答案后再提交",
                data={"question_ids": incomplete},
            )
    now = now_ms()
    submit_reason = "timeout" if now >= record.deadline_at else (reason or "manual")
    result = answer_service.submit_exam_answers(session, practice_session)
    record.status = "submitted"
    record.submitted_at = now
    record.duration_ms = max(0, now - record.started_at)
    record.submit_reason = submit_reason
    record.updated_at = now
    gradings = list(
        session.scalars(
            select(GradingResult)
            .join(AnswerRecord, AnswerRecord.id == GradingResult.answer_record_id)
            .where(
                AnswerRecord.session_id == practice_session.id,
                GradingResult.is_current == 1,
            )
        ).all()
    )
    record.raw_score = round(
        sum(float(item.raw_score or 0.0) for item in gradings), 6
    )
    record.confirmed_score = round(
        sum(
            float(item.final_score or 0.0)
            for item in gradings
            if item.status == "confirmed"
        ),
        6,
    )
    reconcile_exam_record(session, practice_session.id)
    session.commit()
    settings_map = get_settings_map(session)
    dates = {
        statistics_service.date_for_timestamp(
            practice_session.started_at, settings_map
        )
    }
    if record.confirmed_at is not None:
        dates.add(
            statistics_service.date_for_timestamp(
                record.confirmed_at, settings_map
            )
        )
    statistics_service.refresh_daily_stats(session, settings_map, dates)
    return {
        "exam_record_id": record.id,
        "session_id": practice_session.id,
        "status": record.status,
        "submit_reason": record.submit_reason,
        "has_tasks": bool(result.get("has_tasks")),
        "results": result.get("results", []),
    }


def reconcile_exam_record(
    session: Session, session_id: str
) -> ExamRecord | None:
    record = session.scalar(
        select(ExamRecord).where(ExamRecord.session_id == session_id)
    )
    if record is None or record.status == "in_progress":
        return record
    practice_session = session.get(PracticeSession, session_id)
    if practice_session is None:
        return record
    refs = _loads(practice_session.question_refs_json) or []
    answers = {
        answer.question_id: answer
        for answer in session.scalars(
            select(AnswerRecord).where(
                AnswerRecord.session_id == session_id,
                AnswerRecord.is_latest == 1,
            )
        ).all()
    }
    gradings = {
        grading.answer_record_id: grading
        for grading in (
            session.scalars(
                select(GradingResult).where(
                    GradingResult.answer_record_id.in_(
                        [answer.id for answer in answers.values()]
                    ),
                    GradingResult.is_current == 1,
                )
            ).all()
            if answers
            else []
        )
    }
    current = []
    all_confirmed = bool(refs)
    for ref in refs:
        answer = answers.get(ref.get("question_id"))
        grading = gradings.get(answer.id) if answer is not None else None
        if grading is None or grading.status != "confirmed":
            all_confirmed = False
        if grading is not None:
            current.append(grading)
    now = now_ms()
    record.raw_score = round(
        sum(float(item.raw_score or 0.0) for item in current), 6
    )
    record.confirmed_score = round(
        sum(
            float(item.final_score or 0.0)
            for item in current
            if item.status == "confirmed"
        ),
        6,
    )
    if all_confirmed:
        record.status = "confirmed"
        record.confirmed_at = record.confirmed_at or now
    else:
        record.status = "submitted"
        record.confirmed_at = None
    record.updated_at = now
    session.flush()
    return record


def _incomplete_objective_images(
    session: Session, practice_session: PracticeSession
) -> list[str]:
    refs = _loads(practice_session.question_refs_json) or []
    question_ids = []
    for ref in refs:
        answer = session.scalar(
            select(AnswerRecord).where(
                AnswerRecord.session_id == practice_session.id,
                AnswerRecord.question_id == ref.get("question_id"),
                AnswerRecord.is_latest == 1,
            )
        )
        if answer is None:
            continue
        version = session.get(QuestionVersion, answer.question_version_id)
        snapshot = _loads(version.snapshot_json) if version is not None else {}
        if not isinstance(snapshot, dict):
            continue
        if snapshot.get("type") not in OBJECTIVE_TYPES:
            continue
        if _loads(answer.answer_json) is not None:
            continue
        has_media = answer.answer_mode in {"image", "mixed"} or bool(
            session.scalar(
                select(AnswerAttachment.id).where(
                    AnswerAttachment.answer_record_id == answer.id,
                    AnswerAttachment.deleted_at.is_(None),
                )
            )
        )
        if has_media:
            question_ids.append(answer.question_id)
    return question_ids


def sweep_expired_exams(session_factory, settings) -> int:
    with session_factory() as session:
        settings_map = get_settings_map(session)
        if not settings_map.get("exam.auto_submit_on_timeout", True):
            return 0
        now = now_ms()
        due = list(
            session.scalars(
                select(ExamRecord).where(
                    ExamRecord.status == "in_progress",
                    ExamRecord.deadline_at <= now,
                )
            ).all()
        )
        record_ids = [item.id for item in due]
    submitted = 0
    for record_id in record_ids:
        with session_factory() as session:
            record = session.get(ExamRecord, record_id)
            if record is None or record.status != "in_progress":
                continue
            if record.deadline_at > now_ms():
                continue
            paper = session.get(ExamPaper, record.paper_id)
            if paper is None:
                continue
            try:
                submit_exam(
                    session,
                    paper,
                    exam_record_id=record.id,
                    reason="timeout",
                    autosubmit=True,
                )
                submitted += 1
            except Exception:
                session.rollback()
                logger.exception("exam timeout submission failed: %s", record_id)
    return submitted


def list_records(session: Session, paper: ExamPaper) -> dict[str, Any]:
    records = list(
        session.scalars(
            select(ExamRecord)
            .where(ExamRecord.paper_id == paper.id)
            .order_by(ExamRecord.started_at.desc(), ExamRecord.id.desc())
        ).all()
    )
    return {
        "items": [_record_summary(item) for item in records],
        "total": len(records),
    }


def get_result(
    session: Session, paper: ExamPaper, *, exam_record_id: str | None = None
) -> dict[str, Any]:
    record = _record_for_result(session, paper, exam_record_id)
    if record.status == "in_progress":
        raise ConflictError("考试尚未提交")
    practice_session = session.get(PracticeSession, record.session_id)
    if practice_session is None:
        raise NotFoundError("考试会话不存在")
    refs = _loads(practice_session.question_refs_json) or []
    questions = []
    for index, ref in enumerate(refs):
        version = session.get(QuestionVersion, ref.get("question_version_id"))
        snapshot = _loads(version.snapshot_json) if version is not None else {}
        snapshot = snapshot if isinstance(snapshot, dict) else {}
        answer = session.scalar(
            select(AnswerRecord).where(
                AnswerRecord.session_id == practice_session.id,
                AnswerRecord.question_id == ref.get("question_id"),
                AnswerRecord.is_latest == 1,
            )
        )
        user = (
            attachment_service.serialize_answer(session, answer)
            if answer is not None
            else None
        )
        current = user.get("current_grading") if user is not None else None
        questions.append(
            {
                "index": index,
                "question_id": ref.get("question_id"),
                "question_version_id": ref.get("question_version_id"),
                "order_no": index + 1,
                "score": ref.get("score"),
                "type": snapshot.get("type"),
                "stem": snapshot.get("stem"),
                "options": snapshot.get("options"),
                "answer_json": snapshot.get("answer_json"),
                "reference_answer": snapshot.get("reference_answer"),
                "explanation": snapshot.get("explanation"),
                "scoring_rubric": snapshot.get("scoring_rubric"),
                "snapshot": snapshot,
                "user": user,
                "current_grading": current,
            }
        )
    return {
        **_record_summary(record),
        "exam_record_id": record.id,
        "paper_id": paper.id,
        "formal": record.status == "confirmed",
        "questions": questions,
    }
