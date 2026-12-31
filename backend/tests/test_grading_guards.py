from fake_openai import FakeOpenAI, json_content
import time

from app.models import AiModel, AiProvider, AiTask, AnswerRecord, GradingResult
from app.services.ai_task_service import create_ai_task
from app.workers.handlers import build_default_registry
from app.workers.runner import TaskWorker


def _worker(session_factory, settings):
    return TaskWorker(
        session_factory,
        build_default_registry(settings),
        settings,
        worker_id="guard-test-worker",
    )


def _bank(client):
    return client.post("/api/v1/banks", json={"name": "Guard Bank"}).json()["data"]


def _question(client, bank_id, question_type="short_answer", stem="评分防护题"):
    payload = {
        "bank_id": bank_id,
        "type": question_type,
        "stem": stem,
        "default_score": 5,
    }
    if question_type == "single_choice":
        payload.update(
            {
                "options": [{"key": "A", "text": "A"}, {"key": "B", "text": "B"}],
                "answer_json": "A",
            }
        )
    else:
        payload["reference_answer"] = "参考答案"
    return client.post("/api/v1/questions", json=payload).json()["data"]


def _session(client, bank_id, question_ids):
    return client.post(
        "/api/v1/practice/start",
        json={"mode": "custom", "bank_id": bank_id, "question_ids": question_ids},
    ).json()["data"]


def _answer(client, session_id, question_id, **payload):
    return client.post(
        f"/api/v1/practice/sessions/{session_id}/answer",
        json={"question_id": question_id, **payload},
    )


def _configure(client, fake):
    provider = client.post(
        "/api/v1/ai/providers",
        json={
            "name": "Guard Provider",
            "base_url": fake.base_url,
            "api_key": "sk-guard-1234",
            "max_retries": 0,
        },
    ).json()["data"]
    model = client.post(
        "/api/v1/ai/models",
        json={
            "provider_id": provider["id"],
            "model_name": "guard-model",
            "capabilities": {"json_mode": {"supported": True}},
        },
    ).json()["data"]
    assert client.put(
        "/api/v1/ai/bindings",
        json={"bindings": {"text_grading": model["id"]}},
    ).status_code == 200


def _payload(score=3.5):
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


def _pending_answer(client, session_factory, settings, fake):
    bank = _bank(client)
    question = _question(client, bank["id"])
    session = _session(client, bank["id"], [question["id"]])
    assert _answer(client, session["id"], question["id"], answer_text="答案").status_code == 200
    _configure(client, fake)
    submitted = client.post(
        f"/api/v1/practice/sessions/{session['id']}/submit", json={}
    )
    assert submitted.status_code == 202, submitted.text
    assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session_db:
        answer = session_db.query(AnswerRecord).one()
        grading = session_db.query(GradingResult).one()
        return session["id"], answer.id, grading.id


def test_regrade_invalidates_old_current_and_blocks_confirm_and_duplicate(
    client, session_factory, settings
):
    with FakeOpenAI(lambda body: json_content(_payload())) as fake:
        _, answer_id, old_id = _pending_answer(
            client, session_factory, settings, fake
        )
        regraded = client.post(
            f"/api/v1/answers/{answer_id}/grade", json={"force": True}
        )
        assert regraded.status_code == 202, regraded.text
        detail = client.get(f"/api/v1/answers/{answer_id}").json()["data"]
        assert detail["current_grading"] is None
        old = client.get(f"/api/v1/grading/{old_id}").json()["data"]["grading"]
        assert old["status"] == "superseded"
        assert old["is_current"] is False
        assert client.post(f"/api/v1/grading/{old_id}/confirm").status_code == 409
        duplicate = client.post(
            f"/api/v1/answers/{answer_id}/grade", json={"force": True}
        )
        assert duplicate.status_code == 409
        assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session_db:
        rows = (
            session_db.query(GradingResult)
            .filter_by(answer_record_id=answer_id)
            .order_by(GradingResult.attempt_no)
            .all()
        )
    assert [row.status for row in rows] == ["superseded", "pending_confirmation"]
    assert [row.is_current for row in rows] == [0, 1]


def test_noncurrent_grading_actions_fail_and_list_exposes_current(
    client, session_factory, settings
):
    with FakeOpenAI(lambda body: json_content(_payload())) as fake:
        _, answer_id, old_id = _pending_answer(
            client, session_factory, settings, fake
        )
        rejected = client.post(
            f"/api/v1/grading/{old_id}/reject", json={"reason": "先驳回"}
        )
        assert rejected.status_code == 200
        regraded = client.post(f"/api/v1/grading/{old_id}/regrade")
        assert regraded.status_code == 202
        assert _worker(session_factory, settings).run_once() is True
    assert client.post(
        f"/api/v1/grading/{old_id}/adjust", json={"score": 4, "reason": "x"}
    ).status_code == 409
    assert client.post(f"/api/v1/grading/{old_id}/reject", json={"reason": "x"}).status_code == 409
    assert client.post(f"/api/v1/grading/{old_id}/confirm").status_code == 409
    listing = client.get("/api/v1/grades?page_size=50").json()["data"]["items"]
    old = next(item for item in listing if item["id"] == old_id)
    current = [item for item in listing if item["status"] == "pending_confirmation"]
    assert old["is_current"] is False
    assert current and current[0]["is_current"] is True


def test_finished_summary_is_live_and_counts_waiting_answers(
    client, session_factory, settings
):
    bank = _bank(client)
    question = _question(client, bank["id"])
    session = _session(client, bank["id"], [question["id"]])
    assert _answer(
        client, session["id"], question["id"], answer_text="答案"
    ).status_code == 200
    submitted = client.post(
        f"/api/v1/practice/sessions/{session['id']}/submit", json={}
    )
    assert submitted.status_code == 200
    finished = client.post(
        f"/api/v1/practice/sessions/{session['id']}/finish",
        json={"auto_submit": False},
    )
    assert finished.status_code == 200, finished.text
    summary = client.get(f"/api/v1/practice/sessions/{session['id']}").json()["data"]["summary"]
    assert summary["confirmed"] == 0
    assert summary["pending_confirmation"] == 1

    with FakeOpenAI(lambda body: json_content(_payload())) as fake:
        _configure(client, fake)
        answer_id = client.get(
            f"/api/v1/practice/sessions/{session['id']}"
        ).json()["data"]["questions"][0]["user"]["answer_record_id"]
        graded = client.post(f"/api/v1/answers/{answer_id}/grade", json={})
        assert graded.status_code == 202, graded.text
        assert _worker(session_factory, settings).run_once() is True
        answer_detail = client.get(f"/api/v1/answers/{answer_id}").json()["data"]
        details = client.get(
            f"/api/v1/grading/{answer_detail['current_grading']['id']}"
        ).json()["data"]
        confirmed = client.post(
            f"/api/v1/grading/{details['grading']['id']}/confirm"
        )
        assert confirmed.status_code == 200, confirmed.text
    final = client.get(f"/api/v1/practice/sessions/{session['id']}").json()["data"]
    assert final["summary"]["confirmed"] == 1
    assert final["summary"]["pending_confirmation"] == 0
    assert final["summary"]["score"] == 3.5


def test_objective_image_requires_structured_answer_for_submit(
    client, session_factory, settings
):
    bank = _bank(client)
    question = _question(
        client, bank["id"], question_type="single_choice", stem="客观图片题"
    )
    session = _session(client, bank["id"], [question["id"]])
    saved = _answer(
        client,
        session["id"],
        question["id"],
        answer_mode="image",
        answer_text="",
    )
    assert saved.status_code == 200
    answer_id = saved.json()["data"]["answer_record_id"]
    rejected = client.post(
        f"/api/v1/practice/sessions/{session['id']}/submit", json={}
    )
    assert rejected.status_code == 400
    with session_factory() as session_db:
        answer = session_db.get(AnswerRecord, answer_id)
        assert answer.status == "draft"
        assert session_db.query(GradingResult).count() == 0


def test_grade_endpoint_rule_grades_objective_without_current(
    client, session_factory, settings
):
    bank = _bank(client)
    question = _question(
        client, bank["id"], question_type="single_choice", stem="规则重判题"
    )
    session = _session(client, bank["id"], [question["id"]])
    saved = _answer(
        client, session["id"], question["id"], answer_json="A"
    )
    assert saved.status_code == 200
    answer_id = saved.json()["data"]["answer_record_id"]
    submitted = client.post(
        f"/api/v1/practice/sessions/{session['id']}/submit", json={}
    )
    assert submitted.status_code == 200
    with session_factory() as session_db:
        answer = session_db.get(AnswerRecord, answer_id)
        assert answer.status == "graded"
        for row in session_db.query(GradingResult).filter_by(
            answer_record_id=answer_id
        ).all():
            session_db.delete(row)
        answer.status = "submitted"
        session_db.commit()
    regraded = client.post(f"/api/v1/answers/{answer_id}/grade", json={})
    assert regraded.status_code == 200, regraded.text
    assert regraded.json()["data"]["purpose"] == "rule"
    assert regraded.json()["data"]["status"] == "confirmed"
    detail = client.get(f"/api/v1/answers/{answer_id}").json()["data"]
    assert detail["current_grading"]["method"] == "rule"
    assert detail["current_grading"]["status"] == "confirmed"


def test_older_grading_task_cannot_replace_newer_task(
    client, session_factory, settings
):
    bank = _bank(client)
    question = _question(client, bank["id"])
    session = _session(client, bank["id"], [question["id"]])
    assert _answer(
        client, session["id"], question["id"], answer_text="答案"
    ).status_code == 200
    with FakeOpenAI(lambda body: json_content(_payload())) as fake:
        _configure(client, fake)
        submitted = client.post(
            f"/api/v1/practice/sessions/{session['id']}/submit", json={}
        )
        assert submitted.status_code == 202
        with session_factory() as session_db:
            answer = session_db.query(AnswerRecord).one()
            provider = session_db.query(AiProvider).one()
            model = session_db.query(AiModel).one()
            time.sleep(0.01)
            _bg, newer = create_ai_task(
                session_db,
                task_type="text_grading",
                payload={
                    "answer_id": answer.id,
                    "question_id": answer.question_id,
                    "purpose": "text_grading",
                },
                provider=provider,
                model=model,
                related_entity_type="answer_record",
                related_entity_id=answer.id,
                max_attempts=1,
            )
            newer_id = newer.id
            answer_id = answer.id
        assert _worker(session_factory, settings).run_once() is True
        assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session_db:
        results = (
            session_db.query(GradingResult)
            .filter_by(answer_record_id=answer_id)
            .all()
        )
        tasks = session_db.query(AiTask).order_by(AiTask.created_at).all()
    assert len(results) == 1
    assert results[0].is_current == 1
    assert results[0].ai_task_id == newer_id
    assert next(task for task in tasks if task.id != newer_id).status == "failed"
    assert next(task for task in tasks if task.id == newer_id).status == "succeeded"
