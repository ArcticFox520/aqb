from fake_openai import FakeOpenAI, json_content

from app.models import (
    GradingAdjustment,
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
        worker_id="grading-review-worker",
    )


def _bank(client):
    return client.post("/api/v1/banks", json={"name": "Review Bank"}).json()["data"]


def _question(client, bank_id, stem="评分审核题目"):
    return client.post(
        "/api/v1/questions",
        json={
            "bank_id": bank_id,
            "type": "short_answer",
            "stem": stem,
            "reference_answer": "参考答案",
            "default_score": 5,
        },
    ).json()["data"]


def _session(client, bank_id, question_ids):
    return client.post(
        "/api/v1/practice/start",
        json={"mode": "custom", "bank_id": bank_id, "question_ids": question_ids},
    ).json()["data"]


def _answer(client, session_id, question_id, text="我的答案"):
    return client.post(
        f"/api/v1/practice/sessions/{session_id}/answer",
        json={"question_id": question_id, "answer_text": text},
    ).json()["data"]["answer_record_id"]


def _configure(client, fake):
    provider = client.post(
        "/api/v1/ai/providers",
        json={
            "name": "Review Provider",
            "base_url": fake.base_url,
            "api_key": "sk-review-1234",
            "max_retries": 0,
        },
    ).json()["data"]
    model = client.post(
        "/api/v1/ai/models",
        json={
            "provider_id": provider["id"],
            "model_name": "review-model",
            "capabilities": {"json_mode": {"supported": True}},
        },
    ).json()["data"]
    assert client.put(
        "/api/v1/ai/bindings",
        json={"bindings": {"text_grading": model["id"]}},
    ).status_code == 200


def _grading_payload(score=3, reason="主要步骤正确"):
    return {
        "raw_score": score,
        "max_score": 5,
        "scoring_points": [{"point": "主要步骤", "score": score, "reason": reason}],
        "reason": reason,
        "loss_reason": "缺少单位",
        "reference_answer": "参考答案",
        "suggestions": "补充单位",
        "confidence": 0.8,
    }


def _make_pending(client, session_factory, settings, bank, questions, call_text="我的答案"):
    question_ids = [item["id"] for item in questions]
    session = _session(client, bank["id"], question_ids)
    for question in questions:
        _answer(client, session["id"], question["id"], call_text)
    submitted = client.post(
        f"/api/v1/practice/sessions/{session['id']}/submit", json={}
    )
    assert submitted.status_code == 202, submitted.text
    for _ in questions:
        assert _worker(session_factory, settings).run_once() is True
    return session["id"]


def test_grading_list_detail_confirm_and_adjust_audit(
    client, session_factory, settings
):
    bank = _bank(client)
    question = _question(client, bank["id"])
    calls = []

    def responder(body):
        calls.append(body)
        return json_content(_grading_payload(score=3))

    with FakeOpenAI(responder) as fake:
        _configure(client, fake)
        session_id = _make_pending(
            client, session_factory, settings, bank, [question]
        )
        listing = client.get(
            "/api/v1/grades",
            params={"session_id": session_id, "status": "pending_confirmation"},
        )
        assert listing.status_code == 200
        assert listing.json()["data"]["total"] == 1
        item = listing.json()["data"]["items"][0]
        assert item["status"] == "pending_confirmation"
        assert item["question"]["stem"] == "评分审核题目"
        grading_id = item["id"]
        detail = client.get(f"/api/v1/grading/{grading_id}")
        assert detail.status_code == 200
        detail_data = detail.json()["data"]
        assert detail_data["grading"]["raw_score"] == 3
        assert detail_data["grading"]["status"] == "pending_confirmation"
        assert detail_data["question"]["reference_answer"] == "参考答案"
        assert detail_data["answer"]["answer_text"] == "我的答案"

        confirmed = client.post(f"/api/v1/grading/{grading_id}/confirm")
        assert confirmed.status_code == 200, confirmed.text
        confirm_data = confirmed.json()["data"]
        assert confirm_data["grading"]["status"] == "confirmed"
        assert confirm_data["grading"]["final_score"] == 3
        assert confirm_data["grading"]["confirmed_at"] is not None
        assert confirm_data["linked"]["wrong_questions"]["question_id"] == question["id"]
        assert confirm_data["linked"]["wrong_questions"]["wrong_count"] == 1
        assert confirm_data["linked"]["review_records"]["status"] == "active"
        assert confirm_data["linked"]["statistics"]["dates"]
        assert confirm_data["linked"]["exam_record"] is None
        assert client.post(f"/api/v1/grading/{grading_id}/confirm").status_code == 409
        assert client.post(f"/api/v1/grading/{grading_id}/reject", json={"reason": "x"}).status_code == 409

        adjusted = client.post(
            f"/api/v1/grading/{grading_id}/adjust",
            json={"score": 4.5, "reason": "第三步方法正确但缺少单位"},
        )
        assert adjusted.status_code == 200, adjusted.text
        adjusted_data = adjusted.json()["data"]
        assert adjusted_data["grading"]["status"] == "confirmed"
        assert adjusted_data["grading"]["final_score"] == 4.5
        assert len(adjusted_data["adjustments"]) == 1
        adjustment = adjusted_data["adjustments"][0]
        assert adjustment["before_score"] == 3
        assert adjustment["after_score"] == 4.5
        assert adjustment["reason"] == "第三步方法正确但缺少单位"
        assert client.post(
            f"/api/v1/grading/{grading_id}/adjust", json={"score": 6, "reason": "超分"}
        ).status_code == 400
        assert client.post(
            f"/api/v1/grading/{grading_id}/adjust", json={"score": 1, "reason": ""}
        ).status_code == 400
        assert client.get(f"/api/v1/grading/{grading_id}/regrade").status_code == 405
        assert client.post(f"/api/v1/grading/{grading_id}/regrade").status_code == 409
    with session_factory() as session_db:
        assert session_db.query(WrongQuestion).one().wrong_count == 1
        assert session_db.query(ReviewRecord).count() == 1
        assert session_db.query(LearningDailyStat).count() == 1


def test_reject_adjust_rejected_and_regrade_supersedes(
    client, session_factory, settings
):
    bank = _bank(client)
    first_question = _question(client, bank["id"], "驳回改分题目")
    second_question = _question(client, bank["id"], "驳回重判题目")
    calls = []

    def responder(body):
        calls.append(body)
        return json_content(_grading_payload(score=2 + len(calls) - 1))

    with FakeOpenAI(responder) as fake:
        _configure(client, fake)
        _make_pending(
            client,
            session_factory,
            settings,
            bank,
            [first_question, second_question],
        )
        with session_factory() as session_db:
            rows = session_db.query(GradingResult).all()
            first_id = next(
                row.id for row in rows if row.question_id == first_question["id"]
            )
            second_id = next(
                row.id for row in rows if row.question_id == second_question["id"]
            )
        empty_reason = client.post(
            f"/api/v1/grading/{first_id}/reject", json={"reason": " "}
        )
        assert empty_reason.status_code == 400
        rejected = client.post(
            f"/api/v1/grading/{first_id}/reject", json={"reason": "步骤缺失"}
        )
        assert rejected.status_code == 200
        rejected_data = rejected.json()["data"]["grading"]
        assert rejected_data["status"] == "rejected"
        assert rejected_data["final_score"] is None
        assert rejected_data["reject_reason"] == "步骤缺失"

        adjusted = client.post(
            f"/api/v1/grading/{first_id}/adjust",
            json={"score": 3.5, "reason": "人工复核"},
        )
        assert adjusted.status_code == 200
        assert adjusted.json()["data"]["grading"]["status"] == "confirmed"
        assert adjusted.json()["data"]["adjustments"][0]["before_score"] == 2

        regrade = client.post(f"/api/v1/grading/{first_id}/regrade")
        assert regrade.status_code == 409

        second_rejected = client.post(
            f"/api/v1/grading/{second_id}/reject", json={"reason": "需要重新评分"}
        )
        assert second_rejected.status_code == 200
        regrade = client.post(f"/api/v1/grading/{second_id}/regrade")
        assert regrade.status_code == 202, regrade.text
        assert _worker(session_factory, settings).run_once() is True
        with session_factory() as session_db:
            second_answer_id = session_db.get(
                GradingResult, second_id
            ).answer_record_id
    with session_factory() as session_db:
        results = (
            session_db.query(GradingResult)
            .filter_by(answer_record_id=second_answer_id)
            .order_by(GradingResult.attempt_no)
            .all()
        )
    assert len(results) == 2
    assert results[0].status == "rejected"
    assert results[0].is_current == 0
    assert results[1].status == "pending_confirmation"
    assert results[1].is_current == 1
    assert results[1].raw_score == 4


def test_batch_confirm_is_per_item_and_reports_failures(
    client, session_factory, settings
):
    bank = _bank(client)
    first = _question(client, bank["id"], "批量一")
    second = _question(client, bank["id"], "批量二")
    with FakeOpenAI(lambda body: json_content(_grading_payload(score=3))) as fake:
        _configure(client, fake)
        _make_pending(client, session_factory, settings, bank, [first, second])
        with session_factory() as session_db:
            results = session_db.query(GradingResult).all()
            ids = [item.id for item in results]
        confirmed = client.post(f"/api/v1/grading/{ids[0]}/confirm")
        assert confirmed.status_code == 200
        batch = client.post(
            "/api/v1/grading/batch-confirm",
            json={"ids": [ids[1], ids[0], "missing-id"]},
        )
        assert batch.status_code == 200, batch.text
        data = batch.json()["data"]
        assert [item["id"] for item in data["succeeded"]] == [ids[1]]
        assert {item["id"] for item in data["failed"]} == {ids[0], "missing-id"}
    with session_factory() as session_db:
        rows = session_db.query(GradingResult).order_by(GradingResult.attempt_no).all()
        assert all(row.status == "confirmed" for row in rows)
        assert session_db.query(GradingAdjustment).count() == 0


def test_grading_list_filters_question_type(client, session_factory, settings):
    bank = _bank(client)
    calculation = client.post(
        "/api/v1/questions",
        json={
            "bank_id": bank["id"],
            "type": "calculation",
            "stem": "计算题目",
            "reference_answer": "参考答案",
            "default_score": 5,
        },
    ).json()["data"]
    subjective = _question(client, bank["id"], "主观题目")
    with FakeOpenAI(lambda body: json_content(_grading_payload(score=3))) as fake:
        _configure(client, fake)
        _make_pending(
            client,
            session_factory,
            settings,
            bank,
            [calculation, subjective],
        )
    listing = client.get(
        "/api/v1/grades", params={"question_type": "calculation"}
    )
    assert listing.status_code == 200
    data = listing.json()["data"]
    assert data["total"] == 1
    assert data["items"][0]["question"]["type"] == "calculation"
    assert data["items"][0]["answer_mode"] == "text"
