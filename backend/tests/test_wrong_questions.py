from fake_openai import FakeOpenAI, json_content

from app.models import AnswerRecord, GradingResult, WrongQuestion
from app.services import learning_service
from app.workers.handlers import build_default_registry
from app.workers.runner import TaskWorker


def _worker(session_factory, settings):
    return TaskWorker(
        session_factory,
        build_default_registry(settings),
        settings,
        worker_id="wrong-test-worker",
    )


def _bank(client, name="Wrong Bank"):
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
):
    payload = {
        "bank_id": bank_id,
        "type": question_type,
        "stem": stem,
        "default_score": 5,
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


def _answer(client, session_id, question_id, **payload):
    return client.post(
        f"/api/v1/practice/sessions/{session_id}/answer",
        json={"question_id": question_id, **payload},
    )


def _configure(client, fake):
    provider = client.post(
        "/api/v1/ai/providers",
        json={
            "name": "Wrong Provider",
            "base_url": fake.base_url,
            "api_key": "sk-wrong-1234",
            "max_retries": 0,
        },
    ).json()["data"]
    model = client.post(
        "/api/v1/ai/models",
        json={
            "provider_id": provider["id"],
            "model_name": "wrong-model",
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


def test_wrong_question_is_written_only_on_confirmed_and_is_idempotent(
    client, session_factory, settings
):
    bank = _bank(client)
    question = _question(client, bank["id"], stem="错误客观题")
    session = _session(client, bank["id"], [question["id"]])
    assert _answer(
        client, session["id"], question["id"], answer_json="B"
    ).status_code == 200
    submitted = client.post(
        f"/api/v1/practice/sessions/{session['id']}/submit", json={}
    )
    assert submitted.status_code == 200
    with session_factory() as session_db:
        wrong = session_db.query(WrongQuestion).one()
        assert wrong.wrong_count == 1
        assert wrong.mastered == 0
        assert wrong.question_id == question["id"]
        assert wrong.wrong_reason == "规则判分"
        grading = session_db.query(GradingResult).one()
        answer = session_db.query(AnswerRecord).one()
        assert answer.status == "graded"
        learning_service.apply_confirmed_grading(session_db, grading)
        session_db.commit()
    with session_factory() as session_db:
        assert session_db.query(WrongQuestion).one().wrong_count == 1

    pending_question = _question(
        client, bank["id"], stem="待确认主观题", question_type="short_answer"
    )
    pending_session = _session(client, bank["id"], [pending_question["id"]])
    assert _answer(
        client, pending_session["id"], pending_question["id"], answer_text="答案"
    ).status_code == 200
    with FakeOpenAI(lambda body: json_content(_payload())) as fake:
        _configure(client, fake)
        pending_submit = client.post(
            f"/api/v1/practice/sessions/{pending_session['id']}/submit", json={}
        )
        assert pending_submit.status_code == 202
        assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session_db:
        assert session_db.query(WrongQuestion).count() == 1
        pending_id = session_db.query(GradingResult).filter_by(
            question_id=pending_question["id"]
        ).one().id
    assert client.post(
        f"/api/v1/grading/{pending_id}/reject", json={"reason": "不要"}
    ).status_code == 200
    with session_factory() as session_db:
        assert session_db.query(WrongQuestion).count() == 1

    correct_question = _question(client, bank["id"], stem="正确客观题")
    correct_session = _session(client, bank["id"], [correct_question["id"]])
    assert _answer(
        client, correct_session["id"], correct_question["id"], answer_json="A"
    ).status_code == 200
    correct_submit = client.post(
        f"/api/v1/practice/sessions/{correct_session['id']}/submit", json={}
    )
    assert correct_submit.status_code == 200
    with session_factory() as session_db:
        assert session_db.query(WrongQuestion).count() == 1


def test_mastered_wrong_is_reactivated(client, session_factory):
    bank = _bank(client)
    question = _question(client, bank["id"], stem="掌握后再次错误")
    session = _session(client, bank["id"], [question["id"]])
    assert _answer(
        client, session["id"], question["id"], answer_json="B"
    ).status_code == 200
    assert client.post(
        f"/api/v1/practice/sessions/{session['id']}/submit", json={}
    ).status_code == 200
    with session_factory() as session_db:
        wrong = session_db.query(WrongQuestion).one()
        wrong_id = wrong.id
    patched = client.patch(
        f"/api/v1/wrong-questions/{wrong_id}", json={"mastered": True}
    )
    assert patched.status_code == 200
    assert patched.json()["data"]["mastered"] is True
    assert client.get("/api/v1/wrong-questions").json()["data"]["total"] == 0
    assert client.get(
        "/api/v1/wrong-questions", params={"mastered": "true"}
    ).json()["data"]["total"] == 1

    assert _answer(
        client, session["id"], question["id"], answer_json="B"
    ).status_code == 200
    assert client.post(
        f"/api/v1/practice/sessions/{session['id']}/submit", json={}
    ).status_code == 200
    with session_factory() as session_db:
        wrong = session_db.query(WrongQuestion).one()
        assert wrong.wrong_count == 2
        assert wrong.mastered == 0
        assert wrong.mastered_at is None
    assert client.get("/api/v1/wrong-questions").json()["data"]["total"] == 1


def test_wrong_api_filters_note_and_history(client, session_factory, settings):
    with FakeOpenAI(lambda body: json_content(_payload(score=2))) as fake:
        bank = _bank(client)
        point = _point(client, bank["id"])
        single = _question(
            client,
            bank["id"],
            stem="筛选客观题",
            knowledge_point_ids=[point["id"]],
        )
        session = _session(client, bank["id"], [single["id"]])
        assert _answer(
            client, session["id"], single["id"], answer_json="B"
        ).status_code == 200
        assert client.post(
            f"/api/v1/practice/sessions/{session['id']}/submit", json={}
        ).status_code == 200

        short = _question(
            client,
            bank["id"],
            stem="筛选主观题",
            question_type="short_answer",
            knowledge_point_ids=[point["id"]],
        )
        short_session = _session(client, bank["id"], [short["id"]])
        assert _answer(
            client, short_session["id"], short["id"], answer_text="我的主观答案"
        ).status_code == 200
        _configure(client, fake)
        assert client.post(
            f"/api/v1/practice/sessions/{short_session['id']}/submit", json={}
        ).status_code == 202
        assert _worker(session_factory, settings).run_once() is True
        pending_id = client.get(
            "/api/v1/grades",
            params={"answer_record_id": client.get(
                f"/api/v1/practice/sessions/{short_session['id']}"
            ).json()["data"]["questions"][0]["user"]["answer_record_id"]},
        ).json()["data"]["items"][0]["id"]
        assert client.post(f"/api/v1/grading/{pending_id}/confirm").status_code == 200

    listing = client.get("/api/v1/wrong-questions").json()["data"]
    assert listing["total"] == 2
    single_only = client.get(
        "/api/v1/wrong-questions", params={"type": "single_choice"}
    ).json()["data"]
    assert single_only["total"] == 1
    assert single_only["items"][0]["question"]["stem"] == "筛选客观题"
    by_point = client.get(
        "/api/v1/wrong-questions", params={"knowledge_point_id": point["id"]}
    ).json()["data"]
    assert by_point["total"] == 2
    assert by_point["items"][0]["knowledge_points"][0]["id"] == point["id"]

    single_id = single_only["items"][0]["id"]
    patched = client.patch(
        f"/api/v1/wrong-questions/{single_id}",
        json={"user_note": "下次先看定义", "mastered": True},
    )
    assert patched.status_code == 200
    assert patched.json()["data"]["user_note"] == "下次先看定义"
    assert client.get("/api/v1/wrong-questions").json()["data"]["total"] == 1
    history = client.get(f"/api/v1/wrong-questions/{single_id}/history")
    assert history.status_code == 200
    items = history.json()["data"]["items"]
    assert len(items) == 1
    assert items[0]["question_id"] == single["id"]
    assert items[0]["current_grading"]["status"] == "confirmed"
    assert items[0]["gradings"][0]["method"] == "rule"


def test_confirmed_grading_response_has_real_linked(
    client, session_factory, settings
):
    bank = _bank(client)
    question = _question(
        client, bank["id"], stem="联动题", question_type="short_answer"
    )
    session = _session(client, bank["id"], [question["id"]])
    assert _answer(
        client, session["id"], question["id"], answer_text="答案"
    ).status_code == 200
    with FakeOpenAI(lambda body: json_content(_payload(score=2))) as fake:
        _configure(client, fake)
        assert client.post(
            f"/api/v1/practice/sessions/{session['id']}/submit", json={}
        ).status_code == 202
        assert _worker(session_factory, settings).run_once() is True
        detail = client.get(f"/api/v1/practice/sessions/{session['id']}").json()["data"]
        answer_id = detail["questions"][0]["user"]["answer_record_id"]
        grading_id = client.get(f"/api/v1/answers/{answer_id}").json()["data"][
            "current_grading"
        ]["id"]
        confirmed = client.post(f"/api/v1/grading/{grading_id}/confirm")
        assert confirmed.status_code == 200
        linked = confirmed.json()["data"]["linked"]
        assert linked["wrong_questions"]["question_id"] == question["id"]
        assert linked["wrong_questions"]["wrong_count"] == 1
        assert linked["review_records"]["status"] == "active"
        assert linked["statistics"]["dates"]
        assert linked["exam_record"] is None
        detail_linked = client.get(f"/api/v1/grading/{grading_id}").json()["data"][
            "linked"
        ]
        assert detail_linked["wrong_questions"]["wrong_count"] == 1
        assert detail_linked["review_records"]["status"] == "active"
