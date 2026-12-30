from pathlib import Path

from doc_samples import cjk_font_path, make_image
from fake_openai import FakeOpenAI, _success

from app.models import AiTask, AnswerRecord, BackgroundTask
from app.workers.handlers import build_default_registry
from app.workers.runner import TaskWorker


def _worker(session_factory, settings):
    return TaskWorker(
        session_factory,
        build_default_registry(settings),
        settings,
        worker_id="recognition-test-worker",
    )


def _bank(client):
    return client.post("/api/v1/banks", json={"name": "Recognition Bank"}).json()["data"]


def _question(client, bank_id):
    return client.post(
        "/api/v1/questions",
        json={
            "bank_id": bank_id,
            "type": "short_answer",
            "stem": "识别题目",
            "reference_answer": "参考答案",
        },
    ).json()["data"]


def _session(client, bank_id, question_id):
    return client.post(
        "/api/v1/practice/start",
        json={"mode": "custom", "bank_id": bank_id, "question_ids": [question_id]},
    ).json()["data"]


def _answer(client, session_id, question_id):
    return client.post(
        f"/api/v1/practice/sessions/{session_id}/answer",
        json={"question_id": question_id, "answer_mode": "image", "answer_text": ""},
    ).json()["data"]["answer_record_id"]


def _upload(client, answer_id, content, filename="answer.png"):
    return client.post(
        f"/api/v1/answers/{answer_id}/attachments",
        files=[("files", (filename, content, "image/png"))],
    )


def _recognize(client, answer_id, method="ocr"):
    return client.post(
        f"/api/v1/answers/{answer_id}/recognize",
        json={"method": method},
    )


def test_ocr_recognize_confirm_and_rerecognition_preserves_confirmed_text(
    client, session_factory, settings, tmp_path
):
    bank = _bank(client)
    question = _question(client, bank["id"])
    session = _session(client, bank["id"], question["id"])
    answer_id = _answer(client, session["id"], question["id"])
    font = cjk_font_path()
    assert font is not None
    image_path = make_image(tmp_path / "answer.png", "人工智能 OCR 123", font)
    uploaded = _upload(client, answer_id, image_path.read_bytes())
    assert uploaded.status_code == 201
    attachment_id = uploaded.json()["data"][0]["id"]

    response = _recognize(client, answer_id, "ocr")
    assert response.status_code == 202, response.text
    assert _recognize(client, answer_id, "ocr").status_code == 409
    task_id = response.json()["data"]["task_id"]
    assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session_db:
        answer = session_db.get(AnswerRecord, answer_id)
        task = session_db.get(BackgroundTask, task_id)
        ai_count = session_db.query(AiTask).count()
    assert task.status == "succeeded"
    assert answer.recognized_text and ("OCR" in answer.recognized_text or "123" in answer.recognized_text)
    assert answer.recognized_text != "确认后的文本"
    assert answer.answer_text == ""
    assert answer.recognition_status == "recognized"
    assert ai_count == 0

    detail = client.get(f"/api/v1/answers/{answer_id}").json()["data"]
    assert detail["attachments"][0]["id"] == attachment_id
    assert detail["attachments"][0]["recognition_status"] == "recognized"
    assert detail["attachments"][0]["ocr_text"]
    assert detail["answer"]["recognition_status"] == "recognized"

    confirmed = client.post(
        f"/api/v1/answers/{answer_id}/recognition/confirm",
        json={"text": "确认后的文本"},
    )
    assert confirmed.status_code == 200, confirmed.text
    assert confirmed.json()["data"]["answer"]["answer_text"] == "确认后的文本"
    assert confirmed.json()["data"]["answer"]["recognition_status"] == "confirmed"

    again = _recognize(client, answer_id, "ocr")
    assert again.status_code == 202
    assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session_db:
        answer = session_db.get(AnswerRecord, answer_id)
    assert answer.recognized_text and answer.recognized_text != "确认后的文本"
    assert answer.answer_text == "确认后的文本"
    assert answer.recognition_status == "recognized"


def test_ocr_uses_processed_image_not_original(
    client, session_factory, settings, tmp_path
):
    bank = _bank(client)
    question = _question(client, bank["id"])
    session = _session(client, bank["id"], question["id"])
    answer_id = _answer(client, session["id"], question["id"])
    font = cjk_font_path()
    image_path = make_image(tmp_path / "processed.png", "人工智能 OCR 123", font)
    uploaded = _upload(client, answer_id, image_path.read_bytes())
    assert uploaded.status_code == 201
    attachment_id = uploaded.json()["data"][0]["id"]
    processed = client.put(
        f"/api/v1/answers/{answer_id}/attachments/{attachment_id}",
        json={"rotation_degrees": 0, "crop": {"x": 0, "y": 200, "w": 1200, "h": 100}},
    )
    assert processed.status_code == 200, processed.text
    assert processed.json()["data"]["processed_relative_path"]

    response = _recognize(client, answer_id, "ocr")
    assert response.status_code == 202, response.text
    assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session_db:
        answer = session_db.get(AnswerRecord, answer_id)
        assert answer.recognition_status == "recognized"
        assert not (answer.recognized_text or "").strip()


def test_vision_recognition_requires_binding_and_uses_ai_task(
    client, session_factory, settings, tmp_path
):
    bank = _bank(client)
    question = _question(client, bank["id"])
    session = _session(client, bank["id"], question["id"])
    answer_id = _answer(client, session["id"], question["id"])
    font = cjk_font_path()
    image_path = make_image(tmp_path / "vision.png", "视觉识别", font)
    assert _upload(client, answer_id, image_path.read_bytes()).status_code == 201

    unbound = _recognize(client, answer_id, "vision")
    assert unbound.status_code == 409
    assert unbound.json()["code"] == 40905

    with FakeOpenAI(lambda body: _success("视觉模型识别文本")) as fake:
        provider = client.post(
            "/api/v1/ai/providers",
            json={
                "name": "Vision Provider",
                "base_url": fake.base_url,
                "api_key": "sk-vision-1234",
            },
        ).json()["data"]
        model = client.post(
            "/api/v1/ai/models",
            json={
                "provider_id": provider["id"],
                "model_name": "vision-model",
                "capabilities": {"vision": {"supported": True}},
            },
        ).json()["data"]
        assert client.put(
            "/api/v1/ai/bindings",
            json={"bindings": {"image_recognition": model["id"]}},
        ).status_code == 200
        response = _recognize(client, answer_id, "vision")
        assert response.status_code == 202, response.text
        task_id = response.json()["data"]["task_id"]
        assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session_db:
        answer = session_db.get(AnswerRecord, answer_id)
        task = session_db.get(BackgroundTask, task_id)
        ai_task = session_db.query(AiTask).one()
    assert task.status == "succeeded"
    assert ai_task.task_type == "image_recognition"
    assert ai_task.status == "succeeded"
    assert answer.recognized_text == "视觉模型识别文本"
    assert answer.answer_text == ""
    assert answer.recognition_status == "recognized"


def test_recognition_failure_preserves_old_text_and_draft_gate(
    client, session_factory, settings, tmp_path
):
    bank = _bank(client)
    question = _question(client, bank["id"])
    session = _session(client, bank["id"], question["id"])
    answer_id = _answer(client, session["id"], question["id"])
    font = cjk_font_path()
    image_path = make_image(tmp_path / "failure.png", "人工智能 OCR 123", font)
    assert _upload(client, answer_id, image_path.read_bytes()).status_code == 201
    assert _recognize(client, answer_id, "ocr").status_code == 202
    assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session_db:
        answer = session_db.get(AnswerRecord, answer_id)
        old_text = answer.recognized_text
        assert old_text
        session_db.get(AnswerRecord, answer_id).answer_text = "旧确认文本"
        session_db.commit()

    with FakeOpenAI(lambda body: (500, {"error": {"message": "upstream down"}})) as fake:
        provider = client.post(
            "/api/v1/ai/providers",
            json={
                "name": "Broken Vision Provider",
                "base_url": fake.base_url,
                "api_key": "sk-broken-1234",
            },
        ).json()["data"]
        model = client.post(
            "/api/v1/ai/models",
            json={
                "provider_id": provider["id"],
                "model_name": "broken-vision",
                "capabilities": {"vision": {"supported": True}},
            },
        ).json()["data"]
        assert client.put(
            "/api/v1/ai/bindings",
            json={"bindings": {"image_recognition": model["id"]}},
        ).status_code == 200
        assert _recognize(client, answer_id, "vision").status_code == 202
        assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session_db:
        answer = session_db.get(AnswerRecord, answer_id)
        assert answer.answer_text == "旧确认文本"
        assert answer.recognized_text == old_text
        assert answer.recognition_status == "failed"

    submitted = client.post(
        f"/api/v1/practice/sessions/{session['id']}/submit",
        json={"question_ids": [question["id"]]},
    )
    assert submitted.status_code == 200
    blocked = _recognize(client, answer_id, "ocr")
    assert blocked.status_code == 409
    blocked_confirm = client.post(
        f"/api/v1/answers/{answer_id}/recognition/confirm",
        json={"text": "太晚了"},
    )
    assert blocked_confirm.status_code == 409
