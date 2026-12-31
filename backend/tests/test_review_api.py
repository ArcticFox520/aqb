from datetime import datetime, timezone as dt_timezone
from zoneinfo import ZoneInfo

from sqlalchemy import select

from app.db.base import now_ms
from app.models import (
    AnswerRecord,
    GradingResult,
    PracticeSession,
    QuestionVersion,
    ReviewRecord,
)
from app.services import learning_service
from app.services.review_strategy import SM2Strategy, quality_for_ratio

DEFAULT_CONFIG = {
    "name": "sm2",
    "initial_interval_days": 1,
    "ease_default": 2.5,
    "min_ease": 1.3,
    "mastered_interval_days": 21,
    "include_exams": False,
    "quality_from_ratio": [
        {"min_ratio": 0.9, "quality": 5},
        {"min_ratio": 0.75, "quality": 4},
        {"min_ratio": 0.5, "quality": 3},
        {"min_ratio": 0.25, "quality": 2},
        {"min_ratio": 0.0, "quality": 1},
    ],
}


def _bank(client, name="Review Bank"):
    return client.post("/api/v1/banks", json={"name": name}).json()["data"]


def _point(client, bank_id, name="数列"):
    return client.post(
        "/api/v1/knowledge-points", json={"bank_id": bank_id, "name": name}
    ).json()["data"]


def _question(client, bank_id, *, stem="复习题", knowledge_point_ids=None):
    payload = {
        "bank_id": bank_id,
        "type": "single_choice",
        "stem": stem,
        "options": [{"key": "A", "text": "A"}, {"key": "B", "text": "B"}],
        "answer_json": "A",
        "default_score": 5,
    }
    if knowledge_point_ids:
        payload["knowledge_point_ids"] = knowledge_point_ids
    response = client.post("/api/v1/questions", json=payload)
    assert response.status_code == 201, response.text
    return response.json()["data"]


def _session(client, bank_id, question_ids):
    return client.post(
        "/api/v1/practice/start",
        json={"mode": "custom", "bank_id": bank_id, "question_ids": question_ids},
    ).json()["data"]


def _answer(client, session_id, question_id, answer_json="A"):
    return client.post(
        f"/api/v1/practice/sessions/{session_id}/answer",
        json={"question_id": question_id, "answer_json": answer_json},
    )


def _submit(client, session_id):
    return client.post(f"/api/v1/practice/sessions/{session_id}/submit", json={})


def _reviewed_question(client, bank_id, *, stem="复习题", answer="A", kp=None):
    question = _question(
        client, bank_id, stem=stem, knowledge_point_ids=[kp] if kp else None
    )
    session = _session(client, bank_id, [question["id"]])
    assert _answer(client, session["id"], question["id"], answer).status_code == 200
    assert _submit(client, session["id"]).status_code == 200
    return question, session


def _exam_grading(session_factory, question, score):
    with session_factory() as session_db:
        version = session_db.scalar(
            select(QuestionVersion).where(
                QuestionVersion.question_id == question["id"],
                QuestionVersion.version_no == 1,
            )
        )
        now = now_ms()
        practice_session = PracticeSession(
            session_type="exam",
            mode="paper",
            title=" Exam ",
            status="finished",
            question_refs_json=(
                '[{"question_id":"%s","question_version_id":"%s","version_no":1,"score":5}]'
                % (question["id"], version.id)
            ),
            question_count=1,
            started_at=now,
            last_activity_at=now,
            finished_at=now,
            active_duration_ms=0,
        )
        session_db.add(practice_session)
        session_db.flush()
        answer = AnswerRecord(
            session_id=practice_session.id,
            question_id=question["id"],
            question_version_id=version.id,
            question_index=0,
            attempt_no=1,
            status="graded",
            answer_mode="text",
            answer_json='"A"',
            is_latest=1,
            submitted_at=now,
            graded_at=now,
        )
        session_db.add(answer)
        session_db.flush()
        grading = GradingResult(
            answer_record_id=answer.id,
            question_id=question["id"],
            attempt_no=1,
            is_current=1,
            method="rule",
            status="confirmed",
            raw_score=score,
            max_score=5,
            final_score=score,
            reason="rule",
            confirmed_at=now,
        )
        session_db.add(grading)
        session_db.flush()
        learning_service.apply_confirmed_grading(session_db, grading)
        session_db.commit()
        return practice_session.id, grading.id


def test_sm2_schedule_quality_transitions():
    strategy = SM2Strategy()
    first = strategy.schedule(None, quality=5, now=1_000, config=DEFAULT_CONFIG)
    assert first.repetitions == 1
    assert first.interval_days == 1
    assert first.ease_factor == 2.6
    assert first.lapses == 0
    assert first.mastery_level == 5
    assert first.status == "active"
    assert first.due_at == 1_000 + 86_400_000

    from app.services.review_strategy import ReviewState

    second = strategy.schedule(
        ReviewState(
            interval_days=first.interval_days,
            ease_factor=first.ease_factor,
            repetitions=first.repetitions,
            lapses=first.lapses,
            mastery_level=first.mastery_level,
            status=first.status,
        ),
        quality=4,
        now=2_000,
        config=DEFAULT_CONFIG,
    )
    assert second.repetitions == 2
    assert second.interval_days == 6
    assert second.ease_factor == 2.6
    assert second.status == "active"

    lapse = strategy.schedule(
        ReviewState(
            interval_days=6,
            ease_factor=2.6,
            repetitions=2,
            lapses=0,
            mastery_level=4,
            status="active",
        ),
        quality=1,
        now=3_000,
        config=DEFAULT_CONFIG,
    )
    assert lapse.repetitions == 0
    assert lapse.interval_days == 1
    assert lapse.lapses == 1
    assert lapse.mastery_level == 1
    assert lapse.status == "active"

    paused = strategy.schedule(
        ReviewState(
            interval_days=1,
            ease_factor=2.5,
            repetitions=1,
            lapses=0,
            mastery_level=3,
            status="paused",
        ),
        quality=5,
        now=4_000,
        config=DEFAULT_CONFIG,
    )
    assert paused.status == "paused"

    mastered = strategy.schedule(
        ReviewState(
            interval_days=6,
            ease_factor=2.0,
            repetitions=1,
            lapses=0,
            mastery_level=4,
            status="active",
        ),
        quality=4,
        now=5_000,
        config={**DEFAULT_CONFIG, "mastered_interval_days": 6},
    )
    assert mastered.interval_days == 6
    assert mastered.status == "mastered"
    assert quality_for_ratio(DEFAULT_CONFIG, 0.9) == 5
    assert quality_for_ratio(DEFAULT_CONFIG, 0.75) == 4
    assert quality_for_ratio(DEFAULT_CONFIG, 0.25) == 2
    assert quality_for_ratio(DEFAULT_CONFIG, 0.0) == 1


def test_review_schedule_is_idempotent_for_same_grading(
    client, session_factory
):
    bank = _bank(client)
    question, _session_data = _reviewed_question(client, bank["id"], stem="幂等复习")
    with session_factory() as session_db:
        record = session_db.query(ReviewRecord).filter_by(
            question_id=question["id"]
        ).one()
        assert record.last_quality == 5
        assert record.repetitions == 1
        assert record.interval_days == 1
        assert record.strategy == "sm2"
        assert record.status == "active"
        before = (
            record.due_at,
            record.interval_days,
            record.repetitions,
            record.lapses,
            record.mastery_level,
            record.last_reviewed_at,
        )
        grading = session_db.scalar(
            select(GradingResult).where(GradingResult.question_id == question["id"])
        )
        learning_service.apply_confirmed_grading(session_db, grading)
        learning_service.apply_confirmed_grading(session_db, grading)
        session_db.commit()
    with session_factory() as session_db:
        record = session_db.query(ReviewRecord).filter_by(
            question_id=question["id"]
        ).one()
        assert before == (
            record.due_at,
            record.interval_days,
            record.repetitions,
            record.lapses,
            record.mastery_level,
            record.last_reviewed_at,
        )

    practice_session = _session(client, bank["id"], [question["id"]])
    assert _answer(client, practice_session["id"], question["id"], "B").status_code == 200
    assert _submit(client, practice_session["id"]).status_code == 200
    with session_factory() as session_db:
        record = session_db.query(ReviewRecord).filter_by(
            question_id=question["id"]
        ).one()
        assert record.last_quality == 1
        assert record.repetitions == 0
        assert record.lapses == 1
        assert record.mastery_level == 1

    exam_question = _question(
        client, _bank(client, "Exam Review Bank")["id"], stem="考试复习"
    )
    _exam_grading(session_factory, exam_question, 5)
    with session_factory() as session_db:
        exam_record = session_db.query(ReviewRecord).filter_by(
            question_id=exam_question["id"]
        ).one_or_none()
        assert exam_record is None
    response = client.put(
        "/api/v1/settings",
        json={"settings": {"review.include_exams": True}},
    )
    assert response.status_code == 200
    _exam_grading(session_factory, exam_question, 5)
    with session_factory() as session_db:
        assert session_db.query(ReviewRecord).filter_by(
            question_id=exam_question["id"]
        ).one().last_quality == 5


def test_review_start_due_and_manual(client, session_factory):
    bank = _bank(client)
    question, _ = _reviewed_question(client, bank["id"], stem="到期复习")
    empty_bank = _bank(client, "Empty Review Bank")
    empty_question = _question(client, empty_bank["id"], stem="空题库")
    empty_session = _session(client, empty_bank["id"], [empty_question["id"]])
    assert _answer(client, empty_session["id"], empty_question["id"]).status_code == 200
    assert _submit(client, empty_session["id"]).status_code == 200
    with session_factory() as session_db:
        session_db.query(ReviewRecord).filter_by(
            question_id=empty_question["id"]
        ).delete()
        session_db.commit()

    no_due = client.post(
        "/api/v1/review/start",
        json={"mode": "due", "limit": 10, "include_overdue": True},
    )
    assert no_due.status_code == 409
    assert no_due.json()["code"] == 40901

    with session_factory() as session_db:
        record = session_db.query(ReviewRecord).filter_by(
            question_id=question["id"]
        ).one()
        record.due_at = now_ms() - 1_000
        session_db.commit()
    started = client.post(
        "/api/v1/review/start",
        json={"mode": "due", "limit": 10, "include_overdue": True},
    )
    assert started.status_code == 201, started.text
    data = started.json()["data"]
    assert data["session_type"] == "review"
    assert data["mode"] == "due"
    assert data["questions"][0]["question_id"] == question["id"]
    assert data["questions"][0]["reveal"] is None

    answer = _answer(client, data["id"], question["id"], "A")
    assert answer.status_code == 200
    assert client.post(
        f"/api/v1/practice/sessions/{data['id']}/submit", json={}
    ).status_code == 200
    detail = client.get(f"/api/v1/practice/sessions/{data['id']}").json()["data"]
    assert detail["questions"][0]["reveal"]["grading"]["status"] == "confirmed"

    manual = client.post(
        "/api/v1/review/start",
        json={"mode": "manual", "question_ids": [question["id"]], "limit": 10},
    )
    assert manual.status_code == 201, manual.text
    assert manual.json()["data"]["mode"] == "manual"
    assert client.post(
        "/api/v1/review/start",
        json={"mode": "manual", "question_ids": ["missing"], "limit": 10},
    ).status_code in {404, 409}


def test_review_records_filters_patch_summary_history(client, session_factory):
    bank = _bank(client)
    point = _point(client, bank["id"])
    first, _ = _reviewed_question(
        client, bank["id"], stem="复习筛选一", kp=point["id"]
    )
    second, _ = _reviewed_question(client, bank["id"], stem="复习筛选二")
    records = client.get("/api/v1/review/records").json()["data"]
    assert records["total"] == 2
    item = next(
        row for row in records["items"] if row["question_id"] == first["id"]
    )
    assert item["question"]["stem"] == "复习筛选一"
    assert item["knowledge_points"][0]["id"] == point["id"]
    by_question = client.get(
        "/api/v1/review/records", params={"question_id": second["id"]}
    ).json()["data"]
    assert by_question["total"] == 1
    by_kp = client.get(
        "/api/v1/review/records", params={"knowledge_point_id": point["id"]}
    ).json()["data"]
    assert by_kp["total"] == 1
    with session_factory() as session_db:
        record = session_db.query(ReviewRecord).filter_by(
            question_id=second["id"]
        ).one()
        record.due_at = now_ms() - 2 * 86_400_000
        second_id = record.id
        session_db.commit()
    assert client.get(
        "/api/v1/review/records", params={"due_only": "true"}
    ).json()["data"]["total"] == 1

    summary = client.get("/api/v1/review/summary").json()["data"]
    assert summary["active"] == 2
    assert summary["due_now"] == 1
    assert summary["overdue"] >= 1
    assert summary["paused"] == 0
    assert summary["strategy"]["name"] == "sm2"
    assert summary["strategy"]["include_exams"] is False

    paused = client.patch(
        f"/api/v1/review/records/{records['items'][0]['id']}",
        json={"status": "paused"},
    )
    assert paused.status_code == 200
    assert paused.json()["data"]["status"] == "paused"
    summary = client.get("/api/v1/review/summary").json()["data"]
    assert summary["paused"] == 1
    assert summary["due_now"] == 1
    mastered = client.patch(
        f"/api/v1/review/records/{second_id}", json={"status": "mastered"}
    )
    assert mastered.status_code == 200
    assert mastered.json()["data"]["status"] == "mastered"
    assert client.get("/api/v1/review/records", params={"status": "mastered"}).json()[
        "data"
    ]["total"] == 1

    resumed = client.patch(
        f"/api/v1/review/records/{records['items'][0]['id']}",
        json={"status": "active"},
    )
    assert resumed.status_code == 200
    review_session = client.post(
        "/api/v1/review/start",
        json={"mode": "manual", "question_ids": [first["id"]], "limit": 1},
    )
    assert review_session.status_code == 201, review_session.text
    session_id = review_session.json()["data"]["id"]
    assert _answer(client, session_id, first["id"]).status_code == 200
    assert client.post(
        f"/api/v1/practice/sessions/{session_id}/submit", json={}
    ).status_code == 200
    assert client.post(
        f"/api/v1/practice/sessions/{session_id}/finish",
        json={"auto_submit": False},
    ).status_code == 200
    history = client.get("/api/v1/review/history").json()["data"]
    assert history["total"] >= 1
    assert history["items"][0]["session_type"] == "review"
    assert history["items"][0]["summary"]["question_count"] == 1
    old_history = client.get(
        "/api/v1/review/history",
        params={"from": "2000-01-01", "to": "2000-01-02"},
    )
    assert old_history.status_code == 200
    assert old_history.json()["data"]["total"] == 0
    invalid_date = client.get(
        "/api/v1/review/history", params={"from": "not-a-date"}
    )
    assert invalid_date.status_code == 400


def test_review_start_include_overdue_uses_stats_timezone(client, session_factory):
    assert client.put(
        "/api/v1/settings", json={"settings": {"stats.timezone": "UTC"}}
    ).status_code == 200
    bank = _bank(client, "Timezone Review Bank")
    today_question, _ = _reviewed_question(
        client, bank["id"], stem="UTC 今日到期"
    )
    overdue_question, _ = _reviewed_question(
        client, bank["id"], stem="UTC 已逾期"
    )
    now = datetime.now(ZoneInfo("UTC"))
    start = datetime(now.year, now.month, now.day, tzinfo=ZoneInfo("UTC"))
    start_ms = int(start.timestamp() * 1000)
    with session_factory() as session_db:
        today_record = session_db.query(ReviewRecord).filter_by(
            question_id=today_question["id"]
        ).one()
        overdue_record = session_db.query(ReviewRecord).filter_by(
            question_id=overdue_question["id"]
        ).one()
        today_record.due_at = start_ms + 60_000
        overdue_record.due_at = start_ms - 60_000
        session_db.commit()
    only_today = client.post(
        "/api/v1/review/start",
        json={"mode": "due", "limit": 10, "include_overdue": False},
    )
    assert only_today.status_code == 201, only_today.text
    ids = [item["question_id"] for item in only_today.json()["data"]["questions"]]
    assert ids == [today_question["id"]]
    assert overdue_question["id"] not in ids
    both = client.post(
        "/api/v1/review/start",
        json={"mode": "due", "limit": 10, "include_overdue": True},
    )
    assert both.status_code == 201
    assert len(both.json()["data"]["questions"]) == 2


def test_review_strategy_setting_rejects_unknown_name(client):
    settings = client.get("/api/v1/settings").json()["data"]["items"]
    strategy = next(item for item in settings if item["key"] == "review.strategy")[
        "value"
    ]
    unknown = {**strategy, "name": "fsrs"}
    rejected = client.put(
        "/api/v1/settings", json={"settings": {"review.strategy": unknown}}
    )
    assert rejected.status_code == 422
    accepted = client.put(
        "/api/v1/settings",
        json={"settings": {"review.strategy": {**strategy, "name": "sm2"}}},
    )
    assert accepted.status_code == 200
