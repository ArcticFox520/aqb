from datetime import datetime, timezone as dt_timezone

from fake_openai import FakeOpenAI, json_content

from app.models import (
    AnswerRecord,
    BackgroundTask,
    GradingResult,
    LearningDailyStat,
    ReviewRecord,
    WrongQuestion,
)
from app.workers.handlers import build_default_registry
from app.workers.runner import TaskWorker


def _worker(session_factory, settings):
    return TaskWorker(
        session_factory,
        build_default_registry(settings),
        settings,
        worker_id="statistics-test-worker",
    )


def _bank(client, name="Statistics Bank"):
    return client.post("/api/v1/banks", json={"name": name}).json()["data"]


def _point(client, bank_id, name="函数"):
    return client.post(
        "/api/v1/knowledge-points", json={"bank_id": bank_id, "name": name}
    ).json()["data"]


def _question(
    client,
    bank_id,
    *,
    stem,
    question_type="single_choice",
    knowledge_point_ids=None,
    default_score=5,
):
    payload = {
        "bank_id": bank_id,
        "type": question_type,
        "stem": stem,
        "default_score": default_score,
    }
    if question_type == "single_choice":
        payload.update(
            {
                "options": [
                    {"key": "A", "text": "A"},
                    {"key": "B", "text": "B"},
                ],
                "answer_json": "A",
            }
        )
    else:
        payload["reference_answer"] = "参考答案"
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


def _answer(client, session_id, question_id, answer_json="A", answer_text=None):
    payload = {"question_id": question_id}
    if answer_json is not None:
        payload["answer_json"] = answer_json
    if answer_text is not None:
        payload["answer_text"] = answer_text
    return client.post(
        f"/api/v1/practice/sessions/{session_id}/answer", json=payload
    )


def _submit(client, session_id):
    return client.post(f"/api/v1/practice/sessions/{session_id}/submit", json={})


def _finish(client, session_id):
    return client.post(
        f"/api/v1/practice/sessions/{session_id}/finish",
        json={"auto_submit": False},
    )


def _configure(client, fake):
    provider = client.post(
        "/api/v1/ai/providers",
        json={
            "name": "Statistics Provider",
            "base_url": fake.base_url,
            "api_key": "sk-statistics-1234",
            "max_retries": 0,
        },
    ).json()["data"]
    model = client.post(
        "/api/v1/ai/models",
        json={
            "provider_id": provider["id"],
            "model_name": "statistics-model",
            "capabilities": {"json_mode": {"supported": True}},
        },
    ).json()["data"]
    assert client.put(
        "/api/v1/ai/bindings",
        json={"bindings": {"text_grading": model["id"]}},
    ).status_code == 200


def _payload(score=3):
    return {
        "raw_score": score,
        "max_score": 5,
        "scoring_points": [{"point": "步骤", "score": score, "reason": "ok"}],
        "reason": "理由",
        "loss_reason": "失分",
        "reference_answer": "参考答案",
        "suggestions": "建议",
        "confidence": 0.8,
    }


def _overview(client, **params):
    response = client.get("/api/v1/statistics/overview", params=params)
    assert response.status_code == 200, response.text
    return response.json()["data"]


def _confirmed_rule(client, bank_id, *, stem="统计客观题", answer="A", kp=None):
    question = _question(
        client,
        bank_id,
        stem=stem,
        knowledge_point_ids=[kp] if kp else None,
    )
    session = _session(client, bank_id, [question["id"]])
    assert _answer(client, session["id"], question["id"], answer).status_code == 200
    assert _submit(client, session["id"]).status_code == 200
    return question, session


def test_statistics_exclude_pending_and_noncurrent(
    client, session_factory, settings
):
    bank = _bank(client)
    _, session = _confirmed_rule(client, bank["id"], stem="只算当前")
    first = _overview(client)
    assert first["total_confirmed_answers"] == 1
    assert first["total_correct"] == 1
    assert first["score_rate"] == 1.0

    with session_factory() as session_db:
        answer = session_db.query(AnswerRecord).one()
        session_db.add(
            GradingResult(
                answer_record_id=answer.id,
                question_id=answer.question_id,
                attempt_no=2,
                is_current=0,
                method="ai",
                status="confirmed",
                raw_score=1,
                max_score=5,
                final_score=1,
                reason="旧非当前",
                confirmed_at=answer.submitted_at,
            )
        )
        session_db.commit()
    assert _overview(client)["total_confirmed_answers"] == 1

    pending_question = _question(
        client, bank["id"], stem="待确认", question_type="short_answer"
    )
    pending_session = _session(client, bank["id"], [pending_question["id"]])
    assert _answer(
        client,
        pending_session["id"],
        pending_question["id"],
        answer_json=None,
        answer_text="待确认答案",
    ).status_code == 200
    with FakeOpenAI(lambda body: json_content(_payload(score=2))) as fake:
        _configure(client, fake)
        assert _submit(client, pending_session["id"]).status_code == 202
        assert _worker(session_factory, settings).run_once() is True
    assert _overview(client)["total_confirmed_answers"] == 1
    with session_factory() as session_db:
        pending_grading = (
            session_db.query(GradingResult)
            .filter_by(question_id=pending_question["id"])
            .one()
        )
    assert client.post(
        f"/api/v1/grading/{pending_grading.id}/reject", json={"reason": "不采用"}
    ).status_code == 200
    assert _overview(client)["total_confirmed_answers"] == 1


def test_overview_correctness_and_score_rates(client, session_factory, settings):
    bank = _bank(client)
    _, objective_session = _confirmed_rule(client, bank["id"], stem="客观满分")
    assert _finish(client, objective_session["id"]).status_code == 200
    question = _question(
        client, bank["id"], stem="主观题", question_type="short_answer"
    )
    scores = [3, 2, 4.5]
    with FakeOpenAI(
        lambda body: json_content(_payload(score=scores.pop(0)))
    ) as fake:
        _configure(client, fake)
        for index in range(3):
            session = _session(client, bank["id"], [question["id"]])
            assert _answer(
                client,
                session["id"],
                question["id"],
                answer_json=None,
                answer_text=f"我的答案 {index}",
            ).status_code == 200
            assert _submit(client, session["id"]).status_code == 202
            assert _worker(session_factory, settings).run_once() is True
            listing = client.get(
                "/api/v1/grades",
                params={
                    "answer_record_id": client.get(
                        f"/api/v1/practice/sessions/{session['id']}"
                    ).json()["data"]["questions"][0]["user"]["answer_record_id"]
                },
            ).json()["data"]["items"]
            assert client.post(f"/api/v1/grading/{listing[0]['id']}/confirm").status_code == 200
            assert _finish(client, session["id"]).status_code == 200

    overview = _overview(client)
    assert overview["total_confirmed_answers"] == 4
    assert overview["total_correct"] == 3
    assert overview["accuracy"] == 0.75
    assert overview["score_rate"] == 0.725
    assert overview["total_practice_sessions"] == 4
    by_type = {item["type"]: item for item in overview["by_type"]}
    assert by_type["single_choice"]["answer_count"] == 1
    assert by_type["short_answer"]["answer_count"] == 3
    assert by_type["short_answer"]["correct_count"] == 2
    assert by_type["short_answer"]["score_rate"] == 0.633333


def test_statistics_hooks_refresh_after_confirm_adjust_finish(
    client, session_factory, settings
):
    bank = _bank(client)
    question = _question(
        client, bank["id"], stem="确认后统计", question_type="short_answer"
    )
    session = _session(client, bank["id"], [question["id"]])
    assert _answer(
        client, session["id"], question["id"], answer_json=None, answer_text="答案"
    ).status_code == 200
    with FakeOpenAI(lambda body: json_content(_payload(score=3))) as fake:
        _configure(client, fake)
        assert _submit(client, session["id"]).status_code == 202
        assert _worker(session_factory, settings).run_once() is True
        before = _overview(client)["total_confirmed_answers"]
        assert before == 0
        answer_id = client.get(
            f"/api/v1/practice/sessions/{session['id']}"
        ).json()["data"]["questions"][0]["user"]["answer_record_id"]
        detail = client.get(f"/api/v1/answers/{answer_id}").json()["data"]
        grading_id = detail["current_grading"]["id"]
        confirmed = client.post(f"/api/v1/grading/{grading_id}/confirm")
        assert confirmed.status_code == 200
        assert confirmed.json()["data"]["linked"]["statistics"]["dates"]
        after = _overview(client)
        assert after["total_confirmed_answers"] == 1
        assert after["score_rate"] == 0.6
        adjusted = client.post(
            f"/api/v1/grading/{grading_id}/adjust",
            json={"score": 4, "reason": "复核"},
        )
        assert adjusted.status_code == 200
        assert _overview(client)["score_rate"] == 0.8
    assert _finish(client, session["id"]).status_code == 200
    assert _overview(client)["total_practice_sessions"] == 1
    with session_factory() as session_db:
        assert session_db.query(LearningDailyStat).count() >= 1


def test_daily_cache_uses_stats_timezone(client, session_factory, settings):
    bank = _bank(client)
    _, session = _confirmed_rule(client, bank["id"], stem="时区缓存")
    with session_factory() as session_db:
        answer = session_db.query(AnswerRecord).one()
        answer.submitted_at = int(
            datetime(2026, 12, 31, 23, 30, tzinfo=dt_timezone.utc).timestamp() * 1000
        )
        session_db.commit()
    response = client.put(
        "/api/v1/settings", json={"settings": {"stats.timezone": "UTC"}}
    )
    assert response.status_code == 200
    with session_factory() as session_db:
        task = (
            session_db.query(BackgroundTask)
            .filter_by(task_type="stats_rebuild")
            .order_by(BackgroundTask.created_at.desc())
            .first()
        )
        assert task is not None
    assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session_db:
        utc = session_db.query(LearningDailyStat).filter_by(
            stat_date="2026-12-31"
        ).one()
        assert utc.answer_count == 1
    trends = client.get(
        "/api/v1/statistics/trends",
        params={"from": "2026-12-31", "to": "2026-12-31"},
    ).json()["data"]
    assert trends["daily"][0]["date"] == "2026-12-31"
    assert trends["daily"][0]["answer_count"] == 1
    assert client.put(
        "/api/v1/settings", json={"settings": {"stats.timezone": "Asia/Shanghai"}}
    ).status_code == 200
    assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session_db:
        moved = session_db.query(LearningDailyStat).filter_by(
            stat_date="2027-01-01"
        ).one()
        assert moved.answer_count == 1


def test_knowledge_point_and_wrong_distribution(client, session_factory):
    bank = _bank(client)
    point = _point(client, bank["id"], name="函数")
    question, _ = _confirmed_rule(
        client, bank["id"], stem="知识点错题", answer="B", kp=point["id"]
    )
    overview = _overview(client)
    assert overview["wrong_active_count"] == 1
    knowledge = client.get(
        "/api/v1/statistics/knowledge-points",
        params={"bank_id": bank["id"]},
    )
    assert knowledge.status_code == 200
    item = next(
        row for row in knowledge.json()["data"]["items"]
        if row["knowledge_point_id"] == point["id"]
    )
    assert item["answer_count"] == 1
    assert item["correct_count"] == 0
    assert item["wrong_count"] == 1
    assert item["mastery_level"] == 1
    distribution = client.get(
        "/api/v1/statistics/wrong-questions",
        params={"bank_id": bank["id"]},
    ).json()["data"]
    assert distribution["total_active"] == 1
    assert distribution["by_type"][0]["type"] == "single_choice"
    assert distribution["by_knowledge_point"][0]["knowledge_point_id"] == point["id"]
    assert distribution["top_questions"][0]["question_id"] == question["id"]


def test_stats_rebuild_worker_task(client, session_factory, settings):
    bank = _bank(client)
    _confirmed_rule(client, bank["id"], stem="重建缓存")
    response = client.put(
        "/api/v1/settings", json={"settings": {"stats.timezone": "UTC"}}
    )
    assert response.status_code == 200
    with session_factory() as session_db:
        tasks = (
            session_db.query(BackgroundTask)
            .filter_by(task_type="stats_rebuild")
            .all()
        )
        assert len(tasks) == 1
    assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session_db:
        assert session_db.query(LearningDailyStat).count() >= 1


def test_statistics_bank_filter_is_live(client):
    first_bank = _bank(client, "Filter Bank One")
    second_bank = _bank(client, "Filter Bank Two")
    _, first_session = _confirmed_rule(
        client, first_bank["id"], stem="第一题库统计"
    )
    _, second_session = _confirmed_rule(
        client, second_bank["id"], stem="第二题库统计"
    )
    assert _finish(client, first_session["id"]).status_code == 200
    assert _finish(client, second_session["id"]).status_code == 200
    assert _overview(client)["total_confirmed_answers"] == 2
    first = _overview(client, bank_id=first_bank["id"])
    second = _overview(client, bank_id=second_bank["id"])
    assert first["total_confirmed_answers"] == 1
    assert first["total_practice_sessions"] == 1
    assert second["total_confirmed_answers"] == 1
    assert second["total_practice_sessions"] == 1
    from datetime import datetime
    from zoneinfo import ZoneInfo

    today = datetime.now(ZoneInfo("Asia/Shanghai")).date().isoformat()
    trends = client.get(
        "/api/v1/statistics/trends",
        params={
            "from": today,
            "to": today,
            "bank_id": first_bank["id"],
        },
    ).json()["data"]
    assert trends["daily"][0]["answer_count"] == 1
    assert trends["daily"][0]["practice_sessions"] == 1
    assert client.get(
        "/api/v1/statistics/overview", params={"bank_id": "missing"}
    ).status_code == 404
