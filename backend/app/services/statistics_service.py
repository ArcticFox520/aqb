"""Confirmed-only learning statistics and the rebuildable daily cache."""
from __future__ import annotations

import json
from datetime import date, datetime, timedelta
from typing import Any
from zoneinfo import ZoneInfo

from sqlalchemy import func, select
from sqlalchemy.orm import Session

from app.core.errors import BusinessValidationError, NotFoundError
from app.db.base import now_ms
from app.models import (
    AnswerRecord,
    ExamPaper,
    ExamRecord,
    GradingResult,
    KnowledgePoint,
    LearningDailyStat,
    PracticeSession,
    Question,
    QuestionKnowledgePoint,
    QuestionVersion,
    ReviewRecord,
    WrongQuestion,
)

OBJECTIVE_TYPES = {"single_choice", "multiple_choice", "true_false", "fill_blank"}
SUBJECTIVE_TYPES = {"short_answer", "calculation", "comprehensive"}


def _loads(raw: str | None) -> Any:
    if not raw:
        return None
    try:
        return json.loads(raw)
    except (TypeError, ValueError):
        return None


def _timezone(settings_map: dict[str, Any]) -> ZoneInfo:
    try:
        return ZoneInfo(str(settings_map.get("stats.timezone", "Asia/Shanghai")))
    except Exception:
        return ZoneInfo("Asia/Shanghai")


def _date_key(ts: int, tz: ZoneInfo) -> str:
    return datetime.fromtimestamp(ts / 1000, tz).date().isoformat()


def _parse_date(value: str | None, label: str) -> date | None:
    if not value:
        return None
    try:
        parsed = date.fromisoformat(value)
    except ValueError as exc:
        raise BusinessValidationError(f"{label} 必须是 YYYY-MM-DD") from exc
    return parsed


def _today(settings_map: dict[str, Any]) -> date:
    return datetime.now(_timezone(settings_map)).date()


def _correct(snapshot: dict[str, Any], grading: GradingResult, threshold: float) -> bool:
    if grading.final_score is None or grading.max_score <= 0:
        return False
    if snapshot.get("type") in OBJECTIVE_TYPES:
        return grading.final_score >= grading.max_score - 1e-9
    return grading.final_score / grading.max_score >= threshold


def _answer_rows(
    session: Session,
    settings_map: dict[str, Any],
    *,
    bank_id: str | None = None,
    from_date: date | None = None,
    to_date: date | None = None,
) -> list[dict[str, Any]]:
    tz = _timezone(settings_map)
    threshold = float(settings_map.get("stats.subjective_correct_ratio", 0.6))
    statements = (
        session.execute(
            select(AnswerRecord, GradingResult, QuestionVersion, PracticeSession)
            .join(GradingResult, GradingResult.answer_record_id == AnswerRecord.id)
            .join(QuestionVersion, QuestionVersion.id == AnswerRecord.question_version_id)
            .join(PracticeSession, PracticeSession.id == AnswerRecord.session_id)
            .where(
                GradingResult.is_current == 1,
                GradingResult.status == "confirmed",
                AnswerRecord.status != "draft",
            )
        ).all()
    )
    rows = []
    for answer, grading, version, practice_session in statements:
        snapshot = _loads(version.snapshot_json) or {}
        if bank_id and snapshot.get("bank_id") != bank_id:
            continue
        if answer.submitted_at is None:
            continue
        day = datetime.fromtimestamp(answer.submitted_at / 1000, tz).date()
        if from_date is not None and day < from_date:
            continue
        if to_date is not None and day > to_date:
            continue
        rows.append(
            {
                "answer": answer,
                "grading": grading,
                "snapshot": snapshot,
                "session": practice_session,
                "date": day.isoformat(),
                "type": snapshot.get("type") or "unknown",
                "bank_id": snapshot.get("bank_id"),
                "knowledge_point_ids": list(snapshot.get("knowledge_point_ids") or []),
                "correct": _correct(snapshot, grading, threshold),
                "score": float(grading.final_score or 0.0),
                "max_score": float(grading.max_score or 0.0),
                "session_type": practice_session.session_type,
            }
        )
    return rows


def _finished_sessions(
    session: Session,
    settings_map: dict[str, Any],
    *,
    session_type: str,
    bank_id: str | None = None,
    from_date: date | None = None,
    to_date: date | None = None,
) -> list[PracticeSession]:
    tz = _timezone(settings_map)
    conditions = [
        PracticeSession.status == "finished",
        PracticeSession.session_type == session_type,
    ]
    if bank_id:
        conditions.append(PracticeSession.bank_id == bank_id)
    rows = session.scalars(select(PracticeSession).where(*conditions)).all()
    result = []
    for row in rows:
        day = datetime.fromtimestamp(row.started_at / 1000, tz).date()
        if from_date is not None and day < from_date:
            continue
        if to_date is not None and day > to_date:
            continue
        result.append(row)
    return result


def _confirmed_exams(
    session: Session,
    settings_map: dict[str, Any],
    *,
    bank_id: str | None = None,
    from_date: date | None = None,
    to_date: date | None = None,
) -> list[ExamRecord]:
    tz = _timezone(settings_map)
    rows = session.scalars(
        select(ExamRecord).where(ExamRecord.status == "confirmed")
    ).all()
    result = []
    for row in rows:
        if row.confirmed_at is None:
            continue
        if bank_id:
            paper = session.get(ExamPaper, row.paper_id)
            paper_banks = _loads(paper.bank_ids_json) if paper is not None else []
            if not isinstance(paper_banks, list):
                paper_banks = []
            if bank_id not in paper_banks:
                continue
        day = datetime.fromtimestamp(row.confirmed_at / 1000, tz).date()
        if from_date is not None and day < from_date:
            continue
        if to_date is not None and day > to_date:
            continue
        result.append(row)
    return result


def _type_breakdown(rows: list[dict[str, Any]]) -> list[dict[str, Any]]:
    grouped: dict[str, list[dict[str, Any]]] = {}
    for row in rows:
        grouped.setdefault(row["type"], []).append(row)
    result = []
    for question_type in sorted(grouped):
        items = grouped[question_type]
        answers = len(items)
        correct = sum(1 for item in items if item["correct"])
        max_score = sum(item["max_score"] for item in items)
        score = sum(item["score"] for item in items)
        result.append(
            {
                "type": question_type,
                "answer_count": answers,
                "correct_count": correct,
                "accuracy": round(correct / answers, 6) if answers else 0.0,
                "score_rate": round(score / max_score, 6) if max_score else 0.0,
            }
        )
    return result


def _knowledge_breakdown(rows: list[dict[str, Any]]) -> list[dict[str, Any]]:
    grouped: dict[str, list[dict[str, Any]]] = {}
    for row in rows:
        for point_id in row["knowledge_point_ids"]:
            grouped.setdefault(str(point_id), []).append(row)
    result = []
    for point_id in sorted(grouped):
        items = grouped[point_id]
        answers = len(items)
        correct = sum(1 for item in items if item["correct"])
        max_score = sum(item["max_score"] for item in items)
        score = sum(item["score"] for item in items)
        result.append(
            {
                "knowledge_point_id": point_id,
                "answer_count": answers,
                "correct_count": correct,
                "accuracy": round(correct / answers, 6) if answers else 0.0,
                "score_rate": round(score / max_score, 6) if max_score else 0.0,
            }
        )
    return result


def _daily_row(
    day: str,
    *,
    rows: list[dict[str, Any]],
    sessions: list[PracticeSession],
    exams: list[ExamRecord],
    settings_map: dict[str, Any],
) -> dict[str, Any]:
    tz = _timezone(settings_map)
    day_rows = [row for row in rows if row["date"] == day]
    day_practice = [
        item
        for item in sessions
        if item.session_type == "practice"
        and _date_key(item.started_at, tz) == day
    ]
    day_review = [
        item
        for item in sessions
        if item.session_type == "review" and _date_key(item.started_at, tz) == day
    ]
    day_exams = [item for item in exams if _date_key(item.confirmed_at, tz) == day]
    day_sessions = [
        item
        for item in sessions
        if _date_key(item.started_at, tz) == day
    ]
    correct = sum(1 for item in day_rows if item["correct"])
    return {
        "stat_date": day,
        "practice_session_count": len(day_practice),
        "review_session_count": len(day_review),
        "exam_count": len(day_exams),
        "answer_count": len(day_rows),
        "correct_count": correct,
        "wrong_count": len(day_rows) - correct,
        "review_count": sum(
            1 for item in day_rows if item["session_type"] == "review"
        ),
        "study_duration_ms": sum(int(item.active_duration_ms or 0) for item in day_sessions),
        "confirmed_score_sum": round(sum(item["score"] for item in day_rows), 6),
        "max_score_sum": round(sum(item["max_score"] for item in day_rows), 6),
        "type_breakdown_json": json.dumps(_type_breakdown(day_rows), ensure_ascii=False),
        "knowledge_point_breakdown_json": json.dumps(
            _knowledge_breakdown(day_rows), ensure_ascii=False
        ),
        "computed_at": now_ms(),
    }


def _all_data(
    session: Session, settings_map: dict[str, Any]
) -> tuple[list[dict[str, Any]], list[PracticeSession], list[ExamRecord]]:
    rows = _answer_rows(session, settings_map)
    sessions = list(
        session.scalars(
            select(PracticeSession).where(
                PracticeSession.status == "finished",
                PracticeSession.session_type.in_(["practice", "review", "exam"]),
            )
        ).all()
    )
    exams = _confirmed_exams(session, settings_map)
    return rows, sessions, exams


def refresh_daily_stats(
    session: Session,
    settings_map: dict[str, Any],
    dates: set[str],
    *,
    commit: bool = True,
) -> list[str]:
    if not dates:
        return []
    rows, sessions, exams = _all_data(session, settings_map)
    changed = []
    for day in sorted(dates):
        row = _daily_row(
            day, rows=rows, sessions=sessions, exams=exams, settings_map=settings_map
        )
        cache = session.scalar(
            select(LearningDailyStat).where(LearningDailyStat.stat_date == day)
        )
        if cache is None:
            cache = LearningDailyStat(stat_date=day, computed_at=row["computed_at"])
            session.add(cache)
        for key, value in row.items():
            setattr(cache, key, value)
        changed.append(day)
    if commit:
        session.commit()
    else:
        session.flush()
    return changed


def rebuild_daily_stats(session: Session, settings_map: dict[str, Any]) -> int:
    rows, sessions, exams = _all_data(session, settings_map)
    tz = _timezone(settings_map)
    dates = {row["date"] for row in rows}
    for item in sessions:
        dates.add(_date_key(item.started_at, tz))
    for item in exams:
        if item.confirmed_at is not None:
            dates.add(_date_key(item.confirmed_at, tz))
    session.query(LearningDailyStat).delete()
    for day in sorted(dates):
        row = _daily_row(
            day, rows=rows, sessions=sessions, exams=exams, settings_map=settings_map
        )
        session.add(LearningDailyStat(**row))
    session.commit()
    return len(dates)


def refresh_for_answer(
    session: Session,
    settings_map: dict[str, Any],
    answer: AnswerRecord,
    *,
    commit: bool = True,
) -> list[str]:
    if answer.submitted_at is None:
        return []
    day = _date_key(answer.submitted_at, _timezone(settings_map))
    return refresh_daily_stats(session, settings_map, {day}, commit=commit)


def refresh_for_session(
    session: Session,
    settings_map: dict[str, Any],
    practice_session: PracticeSession,
    *,
    commit: bool = True,
) -> list[str]:
    day = _date_key(practice_session.started_at, _timezone(settings_map))
    return refresh_daily_stats(session, settings_map, {day}, commit=commit)


def answer_date(settings_map: dict[str, Any], answer: AnswerRecord) -> str | None:
    if answer.submitted_at is None:
        return None
    return _date_key(answer.submitted_at, _timezone(settings_map))


def date_for_timestamp(ts: int, settings_map: dict[str, Any]) -> str:
    return _date_key(ts, _timezone(settings_map))


def _bank_or_404(session: Session, bank_id: str | None) -> None:
    if not bank_id:
        return
    from app.services import question_bank_service

    question_bank_service.get_bank_or_404(session, bank_id)


def get_overview(
    session: Session,
    settings_map: dict[str, Any],
    *,
    bank_id: str | None = None,
    from_date: str | None = None,
    to_date: str | None = None,
) -> dict[str, Any]:
    _bank_or_404(session, bank_id)
    start = _parse_date(from_date, "from")
    end = _parse_date(to_date, "to")
    rows = _answer_rows(
        session, settings_map, bank_id=bank_id, from_date=start, to_date=end
    )
    correct = sum(1 for row in rows if row["correct"])
    score = sum(row["score"] for row in rows)
    max_score = sum(row["max_score"] for row in rows)
    practice = _finished_sessions(
        session,
        settings_map,
        session_type="practice",
        bank_id=bank_id,
        from_date=start,
        to_date=end,
    )
    exams = _confirmed_exams(
        session, settings_map, bank_id=bank_id, from_date=start, to_date=end
    )
    exam_score = sum(float(item.confirmed_score or 0.0) for item in exams)
    exam_max = sum(float(item.max_score or 0.0) for item in exams)
    wrong_query = select(func.count()).select_from(WrongQuestion).join(
        Question, Question.id == WrongQuestion.question_id
    )
    wrong_conditions = [Question.deleted_at.is_(None)]
    if bank_id:
        wrong_conditions.append(Question.bank_id == bank_id)
    active_wrong = int(
        session.scalar(wrong_query.where(*wrong_conditions, WrongQuestion.mastered == 0))
        or 0
    )
    mastered = int(
        session.scalar(wrong_query.where(*wrong_conditions, WrongQuestion.mastered == 1))
        or 0
    )
    due_query = (
        select(func.count())
        .select_from(ReviewRecord)
        .join(Question, Question.id == ReviewRecord.question_id)
        .where(ReviewRecord.status == "active", ReviewRecord.due_at <= now_ms())
    )
    if bank_id:
        due_query = due_query.where(Question.bank_id == bank_id)
    due = int(session.scalar(due_query) or 0)
    return {
        "total_practice_sessions": len(practice),
        "total_confirmed_answers": len(rows),
        "total_correct": correct,
        "accuracy": round(correct / len(rows), 6) if rows else 0.0,
        "confirmed_score_sum": round(score, 6),
        "max_score_sum": round(max_score, 6),
        "score_rate": round(score / max_score, 6) if max_score else 0.0,
        "wrong_active_count": active_wrong,
        "mastered_count": mastered,
        "confirmed_exam_count": len(exams),
        "exam_score_rate": round(exam_score / exam_max, 6) if exam_max else 0.0,
        "due_review_count": due,
        "by_type": _type_breakdown(rows),
    }


def _date_range(
    settings_map: dict[str, Any], from_date: str | None, to_date: str | None
) -> tuple[date, date]:
    end = _parse_date(to_date, "to") or _today(settings_map)
    start = _parse_date(from_date, "from") or (end - timedelta(days=29))
    if start > end:
        raise BusinessValidationError("from 不能晚于 to")
    return start, end


def _session_matches_bank(
    session: Session, practice_session: PracticeSession, bank_id: str
) -> bool:
    if practice_session.session_type == "practice":
        return practice_session.bank_id == bank_id
    if practice_session.session_type == "exam":
        paper = session.get(ExamPaper, practice_session.exam_paper_id)
        banks = _loads(paper.bank_ids_json) if paper is not None else []
        return isinstance(banks, list) and bank_id in banks
    if practice_session.session_type == "review":
        versions = session.execute(
            select(QuestionVersion.snapshot_json)
            .join(AnswerRecord, AnswerRecord.question_version_id == QuestionVersion.id)
            .where(
                AnswerRecord.session_id == practice_session.id,
                AnswerRecord.status != "draft",
            )
        ).all()
        for (raw,) in versions:
            snapshot = _loads(raw) or {}
            if snapshot.get("bank_id") == bank_id:
                return True
    return False


def _cache_daily(
    session: Session, start: date, end: date
) -> dict[str, dict[str, Any]]:
    rows = session.scalars(
        select(LearningDailyStat).where(
            LearningDailyStat.stat_date >= start.isoformat(),
            LearningDailyStat.stat_date <= end.isoformat(),
        )
    ).all()
    result = {}
    for row in rows:
        result[row.stat_date] = {
            "practice_sessions": row.practice_session_count,
            "review_sessions": row.review_session_count,
            "exams": row.exam_count,
            "answer_count": row.answer_count,
            "correct_count": row.correct_count,
            "accuracy": round(row.correct_count / row.answer_count, 6)
            if row.answer_count
            else 0.0,
            "score_rate": round(row.confirmed_score_sum / row.max_score_sum, 6)
            if row.max_score_sum
            else 0.0,
            "study_duration_ms": row.study_duration_ms,
            "_score_sum": row.confirmed_score_sum,
            "_max_sum": row.max_score_sum,
        }
    return result


def get_trends(
    session: Session,
    settings_map: dict[str, Any],
    *,
    bank_id: str | None = None,
    from_date: str | None = None,
    to_date: str | None = None,
    granularity: str = "day",
) -> dict[str, Any]:
    if granularity not in {"day", "week"}:
        raise BusinessValidationError("granularity 只能是 day 或 week")
    _bank_or_404(session, bank_id)
    start, end = _date_range(settings_map, from_date, to_date)
    rows = _answer_rows(
        session, settings_map, bank_id=bank_id, from_date=start, to_date=end
    )
    all_rows, all_sessions, all_exams = _all_data(session, settings_map)
    if bank_id:
        sessions = [
            item
            for item in all_sessions
            if _session_matches_bank(session, item, bank_id)
        ]
        exams = _confirmed_exams(
            session, settings_map, bank_id=bank_id, from_date=start, to_date=end
        )
        daily_map: dict[str, dict[str, Any]] = {}
        cursor = start
        while cursor <= end:
            day = cursor.isoformat()
            row = _daily_row(
                day,
                rows=rows,
                sessions=sessions,
                exams=exams,
                settings_map=settings_map,
            )
            daily_map[day] = {
                "practice_sessions": row["practice_session_count"],
                "review_sessions": row["review_session_count"],
                "exams": row["exam_count"],
                "answer_count": row["answer_count"],
                "correct_count": row["correct_count"],
                "accuracy": round(
                    row["correct_count"] / row["answer_count"], 6
                )
                if row["answer_count"]
                else 0.0,
                "score_rate": round(
                    row["confirmed_score_sum"] / row["max_score_sum"], 6
                )
                if row["max_score_sum"]
                else 0.0,
                "study_duration_ms": row["study_duration_ms"],
                "_score_sum": row["confirmed_score_sum"],
                "_max_sum": row["max_score_sum"],
            }
            cursor += timedelta(days=1)
    else:
        exams = _confirmed_exams(
            session, settings_map, from_date=start, to_date=end
        )
        daily_map = _cache_daily(session, start, end)
    daily_full = []
    cursor = start
    while cursor <= end:
        key = cursor.isoformat()
        item = daily_map.get(key) or {
            "practice_sessions": 0,
            "review_sessions": 0,
            "exams": 0,
            "answer_count": 0,
            "correct_count": 0,
            "accuracy": 0.0,
            "score_rate": 0.0,
            "study_duration_ms": 0,
            "_score_sum": 0.0,
            "_max_sum": 0.0,
        }
        daily_full.append(
            {
                "date": key,
                "practice_sessions": item["practice_sessions"],
                "review_sessions": item["review_sessions"],
                "exams": item["exams"],
                "answer_count": item["answer_count"],
                "correct_count": item["correct_count"],
                "accuracy": item["accuracy"],
                "score_rate": item["score_rate"],
                "study_duration_ms": item["study_duration_ms"],
                "_score_sum": item["_score_sum"],
                "_max_sum": item["_max_sum"],
            }
        )
        cursor += timedelta(days=1)
    if granularity == "week":
        weekly: dict[str, dict[str, Any]] = {}
        for item in daily_full:
            current = datetime.fromisoformat(item["date"]).date()
            week_start = current - timedelta(days=current.weekday())
            key = week_start.isoformat()
            bucket = weekly.setdefault(
                key,
                {
                    "date": key,
                    "practice_sessions": 0,
                    "review_sessions": 0,
                    "exams": 0,
                    "answer_count": 0,
                    "correct_count": 0,
                    "accuracy": 0.0,
                    "score_rate": 0.0,
                    "study_duration_ms": 0,
                    "_score_sum": 0.0,
                    "_max_sum": 0.0,
                },
            )
            for field in (
                "practice_sessions",
                "review_sessions",
                "exams",
                "answer_count",
                "correct_count",
                "study_duration_ms",
                "_score_sum",
                "_max_sum",
            ):
                bucket[field] += item[field]
        for item in weekly.values():
            item["accuracy"] = (
                round(item["correct_count"] / item["answer_count"], 6)
                if item["answer_count"]
                else 0.0
            )
            item["score_rate"] = (
                round(item["_score_sum"] / item["_max_sum"], 6)
                if item["_max_sum"]
                else 0.0
            )
        daily_full = sorted(weekly.values(), key=lambda item: item["date"])
    daily = [
        {key: value for key, value in item.items() if not key.startswith("_")}
        for item in daily_full
    ]
    exam_scores = []
    for item in exams:
        paper = session.get(ExamPaper, item.paper_id)
        exam_scores.append(
            {
                "exam_record_id": item.id,
                "paper_title": paper.title if paper is not None else None,
                "date": _date_key(item.confirmed_at, _timezone(settings_map)),
                "score": item.confirmed_score,
                "max_score": item.max_score,
                "score_rate": round(
                    float(item.confirmed_score or 0.0) / float(item.max_score or 1.0), 6
                ),
            }
        )
    return {"daily": daily, "exam_scores": exam_scores}


def get_knowledge_points(
    session: Session,
    settings_map: dict[str, Any],
    *,
    bank_id: str | None = None,
    from_date: str | None = None,
    to_date: str | None = None,
) -> dict[str, Any]:
    _bank_or_404(session, bank_id)
    start = _parse_date(from_date, "from")
    end = _parse_date(to_date, "to")
    rows = _answer_rows(
        session, settings_map, bank_id=bank_id, from_date=start, to_date=end
    )
    grouped: dict[str, list[dict[str, Any]]] = {}
    for row in rows:
        for point_id in row["knowledge_point_ids"]:
            grouped.setdefault(str(point_id), []).append(row)
    review_rows = session.execute(
        select(QuestionKnowledgePoint.knowledge_point_id, ReviewRecord.mastery_level)
        .join(ReviewRecord, ReviewRecord.question_id == QuestionKnowledgePoint.question_id)
    ).all()
    mastery: dict[str, list[int]] = {}
    for point_id, level in review_rows:
        mastery.setdefault(point_id, []).append(int(level))
    wrong_rows = session.execute(
        select(QuestionKnowledgePoint.knowledge_point_id, func.count())
        .join(WrongQuestion, WrongQuestion.question_id == QuestionKnowledgePoint.question_id)
        .where(WrongQuestion.mastered == 0)
        .group_by(QuestionKnowledgePoint.knowledge_point_id)
    ).all()
    wrong_counts = {point_id: int(count) for point_id, count in wrong_rows}
    point_ids = set(grouped) | set(mastery)
    points = {
        point.id: point
        for point in session.scalars(
            select(KnowledgePoint).where(KnowledgePoint.id.in_(point_ids))
        ).all()
    } if point_ids else {}
    items = []
    for point_id in sorted(point_ids):
        point = points.get(point_id)
        if point is None:
            continue
        if bank_id and point.bank_id != bank_id:
            continue
        group = grouped.get(point_id, [])
        answers = len(group)
        correct = sum(1 for item in group if item["correct"])
        max_score = sum(item["max_score"] for item in group)
        score = sum(item["score"] for item in group)
        levels = mastery.get(point_id, [])
        items.append(
            {
                "knowledge_point_id": point_id,
                "name": point.name,
                "parent_id": point.parent_id,
                "answer_count": answers,
                "correct_count": correct,
                "accuracy": round(correct / answers, 6) if answers else 0.0,
                "score_rate": round(score / max_score, 6) if max_score else 0.0,
                "mastery_level": round(sum(levels) / len(levels)) if levels else None,
                "wrong_count": wrong_counts.get(point_id, 0),
                "last_activity_at": max(
                    (item["answer"].submitted_at for item in group if item["answer"].submitted_at),
                    default=None,
                ),
            }
        )
    return {"items": items}


def get_wrong_distribution(
    session: Session,
    settings_map: dict[str, Any],
    *,
    bank_id: str | None = None,
    from_date: str | None = None,
    to_date: str | None = None,
) -> dict[str, Any]:
    _bank_or_404(session, bank_id)
    start = _parse_date(from_date, "from")
    end = _parse_date(to_date, "to")
    tz = _timezone(settings_map)
    conditions = [Question.deleted_at.is_(None)]
    if bank_id:
        conditions.append(Question.bank_id == bank_id)
    records = list(
        session.scalars(
            select(WrongQuestion)
            .join(Question, Question.id == WrongQuestion.question_id)
            .where(*conditions)
        ).all()
    )
    if start is not None or end is not None:
        filtered = []
        for record in records:
            day = datetime.fromtimestamp(record.last_wrong_at / 1000, tz).date()
            if start is not None and day < start:
                continue
            if end is not None and day > end:
                continue
            filtered.append(record)
        records = filtered
    active = [item for item in records if not item.mastered]
    questions = {
        question.id: question
        for question in session.scalars(
            select(Question).where(Question.id.in_([item.question_id for item in records]))
        ).all()
    } if records else {}
    by_type: dict[str, int] = {}
    by_point: dict[str, int] = {}
    for record in records:
        question = questions.get(record.question_id)
        if question is not None:
            by_type[question.type] = by_type.get(question.type, 0) + 1
    kp_rows = session.execute(
        select(QuestionKnowledgePoint.question_id, QuestionKnowledgePoint.knowledge_point_id)
        .where(QuestionKnowledgePoint.question_id.in_([item.question_id for item in records]))
    ).all() if records else []
    for question_id, point_id in kp_rows:
        by_point[point_id] = by_point.get(point_id, 0) + 1
    names = {
        point.id: point.name
        for point in session.scalars(
            select(KnowledgePoint).where(KnowledgePoint.id.in_(list(by_point)))
        ).all()
    } if by_point else {}
    top = sorted(records, key=lambda item: item.wrong_count, reverse=True)[:10]
    return {
        "total_active": len(active),
        "mastered_count": len(records) - len(active),
        "by_type": [
            {"type": key, "count": value} for key, value in sorted(by_type.items())
        ],
        "by_knowledge_point": [
            {"knowledge_point_id": key, "name": names.get(key), "count": value}
            for key, value in sorted(by_point.items())
        ],
        "top_questions": [
            {
                "question_id": item.question_id,
                "stem": questions.get(item.question_id).stem
                if questions.get(item.question_id) is not None
                else None,
                "wrong_count": item.wrong_count,
                "last_wrong_at": item.last_wrong_at,
            }
            for item in top
        ],
    }


__all__ = [
    "answer_date",
    "date_for_timestamp",
    "get_knowledge_points",
    "get_overview",
    "get_trends",
    "get_wrong_distribution",
    "rebuild_daily_stats",
    "refresh_daily_stats",
    "refresh_for_answer",
    "refresh_for_session",
]
