from PIL import Image

from fake_openai import FakeOpenAI, _success, json_content

from app.models import AiTask, AnswerRecord, GradingResult
from app.workers.handlers import build_default_registry
from app.workers.runner import TaskWorker


def _worker(session_factory, settings):
    return TaskWorker(
        session_factory,
        build_default_registry(settings),
        settings,
        worker_id="grading-test-worker",
    )


def _bank(client):
    return client.post("/api/v1/banks", json={"name": "AI Grading Bank"}).json()["data"]


def _question(client, bank_id, *, question_type="short_answer", score=5):
    payload = {
        "bank_id": bank_id,
        "type": question_type,
        "stem": "评分题目",
        "default_score": score,
    }
    if question_type == "short_answer":
        payload["reference_answer"] = "参考答案"
    else:
        payload.update(
            {
                "options": [{"key": "A", "text": "A"}, {"key": "B", "text": "B"}],
                "answer_json": "A",
            }
        )
    response = client.post("/api/v1/questions", json=payload)
    assert response.status_code == 201, response.text
    return response.json()["data"]


def _session(client, bank_id, question_id):
    response = client.post(
        "/api/v1/practice/start",
        json={"mode": "custom", "bank_id": bank_id, "question_ids": [question_id]},
    )
    assert response.status_code == 201
    return response.json()["data"]


def _answer(client, session_id, question_id, **payload):
    response = client.post(
        f"/api/v1/practice/sessions/{session_id}/answer",
        json={"question_id": question_id, **payload},
    )
    assert response.status_code == 200, response.text
    return response.json()["data"]["answer_record_id"]


def _configure(client, fake, *, image=False):
    provider = client.post(
        "/api/v1/ai/providers",
        json={
            "name": "Grading Provider",
            "base_url": fake.base_url,
            "api_key": "sk-grading-1234",
            "max_retries": 0,
        },
    ).json()["data"]
    capabilities = {"json_mode": {"supported": True}}
    if image:
        capabilities["vision"] = {"supported": True}
    model = client.post(
        "/api/v1/ai/models",
        json={
            "provider_id": provider["id"],
            "model_name": "grading-model",
            "capabilities": capabilities,
        },
    ).json()["data"]
    assert client.put(
        "/api/v1/ai/bindings",
        json={
            "bindings": {
                "text_grading": model["id"],
                "image_grading": model["id"],
            }
        },
    ).status_code == 200
    return provider, model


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


def test_text_ai_grading_creates_pending_result_and_force_regrades(
    client, session_factory, settings
):
    bank = _bank(client)
    question = _question(client, bank["id"])
    session = _session(client, bank["id"], question["id"])
    answer_id = _answer(client, session["id"], question["id"], answer_text="我的答案")
    calls = []

    def responder(body):
        calls.append(body)
        return json_content(_grading_payload(score=3 + len(calls) - 1))

    with FakeOpenAI(responder) as fake:
        _configure(client, fake)
        submitted = client.post(
            f"/api/v1/practice/sessions/{session['id']}/submit", json={}
        )
        assert submitted.status_code == 202, submitted.text
        result = submitted.json()["data"]["results"][0]
        assert result["task_id"]
        assert _worker(session_factory, settings).run_once() is True
        first_detail = client.get(f"/api/v1/answers/{answer_id}").json()["data"]
        assert first_detail["current_grading"]["status"] == "pending_confirmation"
        assert first_detail["current_grading"]["raw_score"] == 3
        regrade = client.post(
            f"/api/v1/answers/{answer_id}/grade", json={"force": True}
        )
        assert regrade.status_code == 202, regrade.text
        assert _worker(session_factory, settings).run_once() is True

    with session_factory() as session_db:
        answer = session_db.get(AnswerRecord, answer_id)
        grading = (
            session_db.query(GradingResult)
            .order_by(GradingResult.attempt_no)
            .first()
        )
        ai_task = session_db.query(AiTask).order_by(AiTask.created_at).first()
    assert answer.status == "graded"
    assert grading.method == "ai"
    assert grading.status == "superseded"
    assert grading.raw_score == 3
    assert grading.final_score is None
    assert grading.max_score == 5
    assert grading.reason == "主要步骤正确"
    assert grading.provider_name == "Grading Provider"
    assert grading.model_name == "grading-model"
    assert ai_task.task_type == "text_grading"
    assert ai_task.status == "succeeded"
    assert calls and calls[0]["messages"]

    with session_factory() as session_db:
        results = (
            session_db.query(GradingResult)
            .filter_by(answer_record_id=answer_id)
            .order_by(GradingResult.attempt_no)
            .all()
        )
    assert len(results) == 2
    assert [item.is_current for item in results] == [0, 1]
    assert results[0].status == "superseded"
    assert results[1].status == "pending_confirmation"
    assert results[1].raw_score == 4


def test_ai_grading_invalid_json_fails_without_fake_result(
    client, session_factory, settings
):
    bank = _bank(client)
    question = _question(client, bank["id"])
    session = _session(client, bank["id"], question["id"])
    answer_id = _answer(client, session["id"], question["id"], answer_text="我的答案")
    with FakeOpenAI(lambda body: _success("not-json")) as fake:
        _configure(client, fake)
        submitted = client.post(
            f"/api/v1/practice/sessions/{session['id']}/submit", json={}
        )
        assert submitted.status_code == 202
        assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session_db:
        answer = session_db.get(AnswerRecord, answer_id)
        assert session_db.query(GradingResult).count() == 0
    assert answer.status == "grading_failed"


def test_image_ai_grading_uses_image_purpose_and_vision_payload(
    client, session_factory, settings, tmp_path
):
    bank = _bank(client)
    question = _question(client, bank["id"])
    session = _session(client, bank["id"], question["id"])
    answer_id = _answer(
        client,
        session["id"],
        question["id"],
        answer_mode="image",
        answer_text="",
    )
    image = Image.new("RGB", (100, 60), "white")
    path = tmp_path / "graded.png"
    image.save(path, format="PNG")
    uploaded = client.post(
        f"/api/v1/answers/{answer_id}/attachments",
        files=[("files", ("graded.png", path.read_bytes(), "image/png"))],
    )
    assert uploaded.status_code == 201
    attachment_id = uploaded.json()["data"][0]["id"]
    processed = client.put(
        f"/api/v1/answers/{answer_id}/attachments/{attachment_id}",
        json={"rotation_degrees": 90, "compress": {"max_side": 80, "quality": 70}},
    )
    assert processed.status_code == 200, processed.text
    processed_relative = processed.json()["data"]["processed_relative_path"]
    assert processed_relative
    calls = []

    def responder(body):
        calls.append(body)
        return json_content(_grading_payload(score=4, reason="图片步骤正确"))

    with FakeOpenAI(responder) as fake:
        _configure(client, fake, image=True)
        submitted = client.post(
            f"/api/v1/practice/sessions/{session['id']}/submit", json={}
        )
        assert submitted.status_code == 202, submitted.text
        assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session_db:
        grading = session_db.query(GradingResult).one()
        ai_task = session_db.query(AiTask).one()
    assert grading.status == "pending_confirmation"
    assert grading.raw_score == 4
    assert ai_task.task_type == "image_grading"
    content = calls[0]["messages"][0]["content"]
    assert isinstance(content, list)
    image_part = next(part for part in content if part.get("type") == "image_url")
    assert image_part["image_url"]["url"].startswith("data:image/png;base64,")
    import base64

    sent = base64.b64decode(image_part["image_url"]["url"].split(",", 1)[1])
    assert sent == (settings.answers_dir / processed_relative).read_bytes()


def test_grade_without_binding_returns_40905_and_confirmed_cannot_regrade(
    client, session_factory, settings
):
    bank = _bank(client)
    question = _question(client, bank["id"])
    session = _session(client, bank["id"], question["id"])
    answer_id = _answer(client, session["id"], question["id"], answer_text="我的答案")
    submitted = client.post(
        f"/api/v1/practice/sessions/{session['id']}/submit", json={}
    )
    assert submitted.status_code == 200
    no_binding = client.post(f"/api/v1/answers/{answer_id}/grade", json={})
    assert no_binding.status_code == 409
    assert no_binding.json()["code"] == 40905

    with FakeOpenAI(lambda body: json_content(_grading_payload())) as fake:
        _configure(client, fake)
        assert client.post(
            f"/api/v1/answers/{answer_id}/grade", json={}
        ).status_code == 202
        assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session_db:
        grading = session_db.query(GradingResult).one()
        grading.status = "confirmed"
        grading.final_score = grading.raw_score
        session_db.commit()
    blocked = client.post(f"/api/v1/answers/{answer_id}/grade", json={"force": True})
    assert blocked.status_code == 409
    assert blocked.json()["code"] == 40904
