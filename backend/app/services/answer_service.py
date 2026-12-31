"""Answer drafts, attempts, submission and objective rule grading."""
from __future__ import annotations

import json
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
from app.db.base import now_ms
from app.models import (
    AnswerAttachment,
    AnswerRecord,
    ExamRecord,
    GradingResult,
    PracticeSession,
    QuestionVersion,
)
from app.services import learning_service

OBJECTIVE_TYPES = {"single_choice", "multiple_choice", "true_false", "fill_blank"}
SUBJECTIVE_TYPES = {"short_answer", "calculation", "comprehensive"}


def _loads(raw: str | None) -> Any:
    if not raw:
        return None
    try:
        return json.loads(raw)
    except (TypeError, ValueError):
        return None


def _refs(practice_session: PracticeSession) -> list[dict[str, Any]]:
    return _loads(practice_session.question_refs_json) or []


def _ref_for_question(
    practice_session: PracticeSession, question_id: str
) -> tuple[int, dict[str, Any]] | None:
    for index, ref in enumerate(_refs(practice_session)):
        if ref.get("question_id") == question_id:
            return index, ref
    return None


def _snapshot_for(session: Session, version_id: str) -> dict[str, Any]:
    version = session.get(QuestionVersion, version_id)
    if version is None:
        raise ConflictError("题目版本不存在")
    return _loads(version.snapshot_json) or {}


def snapshot_for_answer(session: Session, answer: AnswerRecord) -> dict[str, Any]:
    return _snapshot_for(session, answer.question_version_id)


def current_grading(session: Session, answer_id: str) -> GradingResult | None:
    return _current_grading(session, answer_id)


def reference_score(session: Session, answer: AnswerRecord) -> float:
    practice_session = session.get(PracticeSession, answer.session_id)
    if practice_session is not None:
        match = _ref_for_question(practice_session, answer.question_id)
        if match is not None and match[1].get("score") is not None:
            return float(match[1]["score"])
    snapshot = snapshot_for_answer(session, answer)
    return float(snapshot.get("default_score") or 1.0)


def _validate_save(
    snapshot: dict[str, Any],
    *,
    answer_mode: str,
    answer_text: str | None,
    answer_json: Any,
):
    if answer_mode not in {"text", "image", "mixed"}:
        raise BusinessValidationError("answer_mode 不合法")
    question_type = snapshot.get("type")
    if question_type in OBJECTIVE_TYPES:
        if answer_json is None:
            if answer_mode == "text":
                raise BusinessValidationError("该题需要结构化答案")
            return
        if question_type == "single_choice":
            if not isinstance(answer_json, str):
                raise BusinessValidationError("单选题答案格式错误")
            if answer_json.strip() not in {
                str(option.get("key")) for option in snapshot.get("options") or []
            }:
                raise BusinessValidationError("单选答案不在选项中")
        elif question_type == "multiple_choice":
            if not isinstance(answer_json, list) or not answer_json:
                raise BusinessValidationError("多选题答案格式错误")
            keys = [str(option.get("key")) for option in snapshot.get("options") or []]
            values = [str(item).strip() for item in answer_json]
            if any(item not in keys for item in values):
                raise BusinessValidationError("多选答案包含非法选项")
        elif question_type == "true_false":
            if not isinstance(answer_json, bool):
                raise BusinessValidationError("判断题答案必须是布尔值")
        elif question_type == "fill_blank":
            if not isinstance(answer_json, list) or any(
                not isinstance(item, str) for item in answer_json
            ):
                raise BusinessValidationError("填空题答案必须是字符串数组")
        return
    if question_type in SUBJECTIVE_TYPES:
        if answer_mode == "text" and not str(answer_text or "").strip():
            raise BusinessValidationError("主观题需要文本答案")


def _latest_answer(
    session: Session, session_id: str, question_id: str
) -> AnswerRecord | None:
    return session.scalar(
        select(AnswerRecord).where(
            AnswerRecord.session_id == session_id,
            AnswerRecord.question_id == question_id,
            AnswerRecord.is_latest == 1,
        )
    )


def save_answer(
    session: Session,
    practice_session: PracticeSession,
    *,
    question_id: str,
    answer_mode: str = "text",
    answer_text: str | None = None,
    answer_json: Any = None,
    time_spent_ms: int | None = None,
) -> AnswerRecord:
    if practice_session.status not in {"in_progress", "paused"}:
        raise ConflictError("会话已结束，不能继续作答")
    if practice_session.session_type == "exam":
        exam_record = session.scalar(
            select(ExamRecord).where(ExamRecord.session_id == practice_session.id)
        )
        if exam_record is None or exam_record.status != "in_progress":
            raise ConflictError("考试当前不可作答")
        if now_ms() >= exam_record.deadline_at:
            raise ConflictError("考试已截止，不能继续作答")
    match = _ref_for_question(practice_session, question_id)
    if match is None:
        raise NotFoundError("题目不在本会话中")
    question_index, ref = match
    snapshot = _snapshot_for(session, ref["question_version_id"])
    _validate_save(
        snapshot,
        answer_mode=answer_mode,
        answer_text=answer_text,
        answer_json=answer_json,
    )
    now = now_ms()
    latest = _latest_answer(session, practice_session.id, question_id)
    if latest is not None and latest.status == "draft":
        record = latest
    else:
        attempt_no = (latest.attempt_no + 1) if latest is not None else 1
        if latest is not None:
            latest.is_latest = 0
            session.flush()
        record = AnswerRecord(
            session_id=practice_session.id,
            question_id=question_id,
            question_version_id=ref["question_version_id"],
            question_index=question_index,
            attempt_no=attempt_no,
            status="draft",
            answer_mode=answer_mode,
            is_latest=1,
            recognition_status="none",
            created_at=now,
            updated_at=now,
        )
        session.add(record)
    record.answer_mode = answer_mode
    record.answer_text = answer_text if answer_text is not None else None
    record.answer_json = (
        json.dumps(answer_json, ensure_ascii=False)
        if answer_json is not None
        else None
    )
    if time_spent_ms is not None:
        record.time_spent_ms = max(0, int(time_spent_ms))
    record.updated_at = now
    practice_session.current_index = question_index
    practice_session.last_activity_at = now
    practice_session.updated_at = now
    session.commit()
    return record


def _current_grading(
    session: Session, answer_record_id: str
) -> GradingResult | None:
    return session.scalar(
        select(GradingResult).where(
            GradingResult.answer_record_id == answer_record_id,
            GradingResult.is_current == 1,
        )
    )


def _rule_score(
    snapshot: dict[str, Any], answer_json: Any, max_score: float
) -> tuple[float, list[dict[str, Any]]]:
    question_type = snapshot.get("type")
    correct = snapshot.get("answer_json")
    if question_type == "single_choice":
        ok = isinstance(answer_json, str) and answer_json.strip() == str(correct)
        return (max_score if ok else 0.0, [{"point": "单选", "score": max_score if ok else 0.0, "reason": "正确" if ok else "错误"}])
    if question_type == "true_false":
        ok = isinstance(answer_json, bool) and answer_json == correct
        return (max_score if ok else 0.0, [{"point": "判断", "score": max_score if ok else 0.0, "reason": "正确" if ok else "错误"}])
    if question_type == "multiple_choice":
        user = set(str(item) for item in answer_json) if isinstance(answer_json, list) else set()
        expected = set(str(item) for item in correct) if isinstance(correct, list) else set()
        ok = bool(expected) and user == expected
        return (max_score if ok else 0.0, [{"point": "多选", "score": max_score if ok else 0.0, "reason": "正确" if ok else "错误"}])
    if question_type == "fill_blank":
        expected_blanks = correct if isinstance(correct, list) else []
        user_blanks = answer_json if isinstance(answer_json, list) else []
        total = len(expected_blanks)
        if total == 0:
            return 0.0, []
        points = []
        correct_count = 0
        for index, expected in enumerate(expected_blanks):
            actual = user_blanks[index] if index < len(user_blanks) else None
            ok = isinstance(actual, str) and actual.strip().casefold() == str(expected).strip().casefold()
            if ok:
                correct_count += 1
            points.append(
                {
                    "point": f"第{index + 1}空",
                    "score": max_score / total if ok else 0.0,
                    "reason": "正确" if ok else "错误",
                }
            )
        return max_score * correct_count / total, points
    return 0.0, []


def _serialize_grading(grading: GradingResult | None) -> dict[str, Any] | None:
    if grading is None:
        return None
    return {
        "id": grading.id,
        "status": grading.status,
        "raw_score": grading.raw_score,
        "final_score": grading.final_score,
        "max_score": grading.max_score,
        "method": grading.method,
        "confidence": grading.confidence,
        "reason": grading.reason,
        "loss_reason": grading.loss_reason,
        "scoring_points": _loads(grading.scoring_points_json),
        "confirmed_at": grading.confirmed_at,
        "rejected_at": grading.rejected_at,
        "reject_reason": grading.reject_reason,
    }


def serialize_reveal(
    snapshot: dict[str, Any], answer: AnswerRecord, grading: GradingResult | None
) -> dict[str, Any]:
    return {
        "explanation": snapshot.get("explanation"),
        "reference_answer": snapshot.get("reference_answer"),
        "answer_json": snapshot.get("answer_json"),
        "grading": _serialize_grading(grading),
    }


def _rule_grade(
    session: Session,
    answer: AnswerRecord,
    snapshot: dict[str, Any],
    max_score: float,
) -> GradingResult:
    score, points = _rule_score(snapshot, _loads(answer.answer_json), max_score)
    attempt_no = int(
        session.scalar(
            select(func.max(GradingResult.attempt_no)).where(
                GradingResult.answer_record_id == answer.id
            )
        )
        or 0
    ) + 1
    now = now_ms()
    existing_current = _current_grading(session, answer.id)
    if existing_current is not None:
        existing_current.is_current = 0
        session.flush()
    grading = GradingResult(
        answer_record_id=answer.id,
        question_id=answer.question_id,
        attempt_no=attempt_no,
        is_current=1,
        method="rule",
        status="confirmed",
        raw_score=score,
        max_score=max_score,
        final_score=score,
        scoring_points_json=json.dumps(points, ensure_ascii=False),
        reason="规则判分",
        reference_answer=snapshot.get("reference_answer"),
        confirmed_at=now,
        created_at=now,
        updated_at=now,
    )
    session.add(grading)
    answer.status = "graded"
    answer.graded_at = now
    session.flush()
    learning_service.apply_confirmed_grading(session, grading)
    return grading


def grade_rule_answer(
    session: Session,
    answer: AnswerRecord,
    *,
    max_score: float | None = None,
) -> GradingResult:
    snapshot = snapshot_for_answer(session, answer)
    if snapshot.get("type") not in OBJECTIVE_TYPES:
        raise BusinessValidationError("只有客观题可以规则判分")
    if _loads(answer.answer_json) is None:
        raise BusinessValidationError("客观题需要填写结构化答案")
    if answer.status == "draft":
        raise ConflictError("请先提交答案再判分")
    if _current_grading(session, answer.id) is not None:
        raise ConflictError("该作答已有当前评分")
    result = _rule_grade(
        session,
        answer,
        snapshot,
        float(max_score if max_score is not None else reference_score(session, answer)),
    )
    session.commit()
    return result


def submit_answers(
    session: Session,
    practice_session: PracticeSession,
    question_ids: list[str] | None = None,
) -> dict[str, Any]:
    if practice_session.session_type == "exam":
        raise ConflictError("考试提交由考试接口处理")
    if practice_session.status not in {"in_progress", "paused"}:
        raise ConflictError("会话已结束，不能提交")
    refs = _refs(practice_session)
    by_question = {ref.get("question_id"): (index, ref) for index, ref in enumerate(refs)}
    if question_ids:
        targets = []
        for question_id in dict.fromkeys(str(item) for item in question_ids):
            match = by_question.get(question_id)
            if match is None:
                continue
            answer = _latest_answer(session, practice_session.id, question_id)
            if answer is not None and answer.status == "draft":
                targets.append((match[0], match[1], answer))
    else:
        targets = []
        for index, ref in enumerate(refs):
            answer = _latest_answer(session, practice_session.id, ref.get("question_id"))
            if answer is not None and answer.status == "draft":
                targets.append((index, ref, answer))
    for _index, _ref, answer in targets:
        snapshot = _snapshot_for(session, answer.question_version_id)
        if (
            snapshot.get("type") in OBJECTIVE_TYPES
            and _loads(answer.answer_json) is None
        ):
            raise BusinessValidationError(
                "客观题图片作答需要填写结构化答案后再提交"
            )
    results = []
    now = now_ms()
    for index, ref, answer in targets:
        snapshot = _snapshot_for(session, answer.question_version_id)
        question_type = snapshot.get("type")
        answer.status = "submitted"
        answer.submitted_at = now
        answer.updated_at = now
        grading = None
        grading_task = None
        if question_type in OBJECTIVE_TYPES and _loads(answer.answer_json) is not None:
            grading = _rule_grade(
                session, answer, snapshot, float(ref.get("score") or 1.0)
            )
        else:
            try:
                from app.services import ai_grading_service

                grading_task, _ai_task, _purpose = ai_grading_service.trigger_grading(
                    session, answer, force=False
                )
            except AppError as exc:
                if exc.code != ErrorCode.MODEL_CAPABILITY:
                    raise
        results.append(
            {
                "question_id": answer.question_id,
                "answer_record_id": answer.id,
                "status": answer.status,
                "grading_status": "confirmed" if grading is not None else "pending",
                "score": grading.final_score if grading is not None else None,
                "max_score": float(ref.get("score") or 1.0),
                "task_id": grading_task.id if grading_task is not None else None,
            }
        )
        practice_session.current_index = max(0, index)
    practice_session.last_activity_at = now
    practice_session.updated_at = now
    session.commit()
    return {"results": results}


def _has_meaningful_answer(session: Session, answer: AnswerRecord) -> bool:
    if _loads(answer.answer_json) is not None:
        return True
    if str(answer.answer_text or "").strip():
        return True
    return bool(
        session.scalar(
            select(AnswerAttachment.id).where(
                AnswerAttachment.answer_record_id == answer.id,
                AnswerAttachment.deleted_at.is_(None),
            )
        )
    )


def submit_exam_answers(
    session: Session, practice_session: PracticeSession
) -> dict[str, Any]:
    if practice_session.session_type != "exam":
        raise ConflictError("该接口只用于考试提交")
    if practice_session.status != "in_progress":
        raise ConflictError("考试当前不可提交")
    refs = _refs(practice_session)
    now = now_ms()
    results = []
    has_tasks = False
    for index, ref in enumerate(refs):
        question_id = ref.get("question_id")
        max_score = float(ref.get("score") or 1.0)
        answer = _latest_answer(session, practice_session.id, question_id)
        if answer is None:
            answer = AnswerRecord(
                session_id=practice_session.id,
                question_id=question_id,
                question_version_id=ref["question_version_id"],
                question_index=index,
                attempt_no=1,
                status="draft",
                answer_mode="text",
                is_latest=1,
                recognition_status="none",
                created_at=now,
                updated_at=now,
            )
            session.add(answer)
            session.flush()
        snapshot = _snapshot_for(session, answer.question_version_id)
        question_type = snapshot.get("type")
        meaningful = _has_meaningful_answer(session, answer)
        answer.status = "submitted"
        answer.submitted_at = now
        answer.updated_at = now
        grading = None
        grading_task = None
        if not meaningful:
            grading = _rule_grade(session, answer, snapshot, max_score)
        elif question_type in OBJECTIVE_TYPES:
            grading = _rule_grade(session, answer, snapshot, max_score)
        else:
            try:
                from app.services import ai_grading_service

                grading_task, _ai_task, _purpose = ai_grading_service.trigger_grading(
                    session, answer, force=False
                )
                has_tasks = True
            except AppError as exc:
                if exc.code != ErrorCode.MODEL_CAPABILITY:
                    raise
        results.append(
            {
                "question_id": question_id,
                "answer_record_id": answer.id,
                "status": answer.status,
                "grading_status": (
                    "confirmed" if grading is not None else "pending"
                ),
                "score": grading.final_score if grading is not None else None,
                "max_score": max_score,
                "task_id": grading_task.id if grading_task is not None else None,
            }
        )
    practice_session.current_index = max(0, len(refs) - 1)
    if practice_session.active_since is not None:
        practice_session.active_duration_ms += max(
            0, now - practice_session.active_since
        )
    from app.services import practice_service

    practice_session.summary_json = json.dumps(
        practice_service._summary(session, practice_session), ensure_ascii=False
    )
    practice_session.status = "finished"
    practice_session.finished_at = now
    practice_session.active_since = None
    practice_session.last_activity_at = now
    practice_session.updated_at = now
    session.commit()
    return {"results": results, "has_tasks": has_tasks}
