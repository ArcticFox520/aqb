from doc_samples import make_text_pdf

from app.models import (
    AiTask,
    BackgroundTask,
    Document,
    Question,
    QuestionVersion,
)
from app.workers.handlers import build_default_registry
from app.workers.runner import TaskWorker
from fake_openai import FakeOpenAI, _success, json_content


def _worker(session_factory, settings):
    return TaskWorker(
        session_factory,
        build_default_registry(settings),
        settings,
        worker_id="generation-test-worker",
    )


def _bank(client, name="Generation Bank"):
    return client.post("/api/v1/banks", json={"name": name}).json()["data"]


def _upload(client, source, *, bank_id):
    return client.post(
        "/api/v1/documents",
        files={"file": (source.name, source.read_bytes(), "application/octet-stream")},
        data={"auto_parse": "true", "bank_id": bank_id},
    )


def _configure_ai(client, base_url):
    provider = client.post(
        "/api/v1/ai/providers",
        json={
            "name": "Generation Fake",
            "base_url": base_url,
            "api_key": "sk-generation-1234",
        },
    ).json()["data"]
    model = client.post(
        "/api/v1/ai/models",
        json={
            "provider_id": provider["id"],
            "model_name": "fake-model",
            "capabilities": {"json_mode": {"supported": True}},
        },
    ).json()["data"]
    assert client.put(
        "/api/v1/ai/bindings",
        json={"bindings": {"question_generation": model["id"]}},
    ).status_code == 200
    return provider, model


def _generated(questions):
    return json_content({"questions": questions})


def _single_choice(stem, *, page=1):
    return {
        "type": "single_choice",
        "stem": stem,
        "options": [
            {"key": "A", "text": "正确选项"},
            {"key": "B", "text": "错误选项"},
        ],
        "answer_json": "A",
        "reference_answer": None,
        "explanation": "根据资料。",
        "difficulty": "medium",
        "default_score": 1.0,
        "scoring_rubric": [],
        "knowledge_point_ids": [],
        "page_numbers": [page],
        "source_excerpt": "资料原文。",
    }


def _prepared_document(client, session_factory, settings, tmp_path, bank_id):
    source = make_text_pdf(
        tmp_path / "generation.pdf", ["矩阵是二维数组。", "特征值用于矩阵分析。"]
    )
    document = _upload(client, source, bank_id=bank_id).json()["data"]
    assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session:
        assert session.get(Document, document["id"]).status == "parsed"
    return document


def test_generation_validation_requires_source_and_binding(
    client, session_factory, settings, tmp_path
):
    bank = _bank(client)
    document = _prepared_document(
        client, session_factory, settings, tmp_path, bank["id"]
    )
    no_source = client.post(
        "/api/v1/ai/generation", json={"bank_id": bank["id"]}
    )
    assert no_source.status_code in {400, 409}
    no_binding = client.post(
        "/api/v1/ai/generation",
        json={
            "bank_id": bank["id"],
            "document_id": document["id"],
            "count": 1,
            "question_types": ["single_choice"],
            "auto_extract_knowledge": False,
        },
    )
    assert no_binding.status_code == 409


def test_generation_creates_pending_questions_and_review_gate(
    client, session_factory, settings, tmp_path
):
    bank = _bank(client)
    document = _prepared_document(
        client, session_factory, settings, tmp_path, bank["id"]
    )
    payload = {
        "bank_id": bank["id"],
        "document_id": document["id"],
        "count": 2,
        "question_types": ["single_choice"],
        "difficulty": "medium",
        "auto_extract_knowledge": False,
    }
    with FakeOpenAI(
        lambda body: _generated(
            [
                _single_choice("矩阵题一", page=1),
                _single_choice("矩阵题二", page=2),
            ]
        )
    ) as fake:
        _configure_ai(client, fake.base_url)
        response = client.post("/api/v1/ai/generation", json=payload)
        assert response.status_code == 202
        ids = response.json()["data"]
        assert _worker(session_factory, settings).run_once() is True

    with session_factory() as session:
        task = session.get(AiTask, ids["generation_id"])
        background = session.get(BackgroundTask, ids["task_id"])
        questions = session.query(Question).all()
        versions = session.query(QuestionVersion).all()
    assert task.status == "succeeded"
    assert background.status == "succeeded"
    assert len(questions) == 2
    assert all(question.review_status == "pending_review" for question in questions)
    assert all(question.ai_generated == 1 for question in questions)
    assert all(question.created_via == "ai" for question in questions)
    assert all(question.ai_task_id == ids["generation_id"] for question in questions)
    assert all(version.change_type == "ai_generate" for version in versions)

    detail = client.get(f"/api/v1/ai/generation/{ids['generation_id']}")
    assert detail.status_code == 200
    assert detail.json()["data"]["counts"]["generated"] == 2
    assert detail.json()["data"]["counts"]["pending_review"] == 2
    results = client.get(
        f"/api/v1/ai/generation/{ids['generation_id']}/results"
    )
    assert results.json()["data"]["total"] == 2
    default_questions = client.get("/api/v1/questions", params={"bank_id": bank["id"]})
    assert default_questions.json()["data"]["total"] == 0
    batches = client.get("/api/v1/ai/generation")
    assert batches.json()["data"]["total"] == 1

    question_ids = [question["id"] for question in results.json()["data"]["items"]]
    confirm = client.post(
        f"/api/v1/ai/generation/{ids['generation_id']}/confirm",
        json={"question_ids": [question_ids[0]]},
    )
    assert confirm.status_code == 200
    assert confirm.json()["data"]["approved"] == 1
    approved_list = client.get("/api/v1/questions", params={"bank_id": bank["id"]})
    assert approved_list.json()["data"]["total"] == 1
    reject = client.post(
        f"/api/v1/ai/generation/{ids['generation_id']}/reject",
        json={"question_ids": [question_ids[1]], "reason": "题目重复"},
    )
    assert reject.status_code == 200
    assert reject.json()["data"]["rejected"] == 1
    final_detail = client.get(f"/api/v1/ai/generation/{ids['generation_id']}").json()["data"]
    assert final_detail["counts"]["approved"] == 1
    assert final_detail["counts"]["rejected"] == 1


def test_generation_invalid_json_fails_without_fake_questions(
    client, session_factory, settings, tmp_path
):
    bank = _bank(client)
    document = _prepared_document(
        client, session_factory, settings, tmp_path, bank["id"]
    )
    with FakeOpenAI(lambda body: _success("not-json")) as fake:
        _configure_ai(client, fake.base_url)
        ids = client.post(
            "/api/v1/ai/generation",
            json={
                "bank_id": bank["id"],
                "document_id": document["id"],
                "count": 1,
                "question_types": ["single_choice"],
                "auto_extract_knowledge": False,
            },
        ).json()["data"]
        assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session:
        task = session.get(AiTask, ids["generation_id"])
        count = session.query(Question).count()
    assert task.status == "failed"
    assert count == 0


def test_generation_short_count_is_partial_and_uses_knowledge_points(
    client, session_factory, settings, tmp_path
):
    bank = _bank(client, "KP Generation Bank")
    point = client.post(
        "/api/v1/knowledge-points",
        json={"bank_id": bank["id"], "name": "矩阵"},
    ).json()["data"]
    response_question = _single_choice("知识点题目")
    response_question["page_numbers"] = []
    response_question["knowledge_point_ids"] = [point["id"]]
    with FakeOpenAI(lambda body: _generated([response_question])) as fake:
        _configure_ai(client, fake.base_url)
        response = client.post(
            "/api/v1/ai/generation",
            json={
                "bank_id": bank["id"],
                "knowledge_point_ids": [point["id"]],
                "count": 3,
                "question_types": ["single_choice"],
                "auto_extract_knowledge": False,
            },
        )
        assert response.status_code == 202
        ids = response.json()["data"]
        assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session:
        task = session.get(AiTask, ids["generation_id"])
        questions = session.query(Question).all()
    assert task.status == "partial"
    assert len(questions) == 1
    assert questions[0].stem == "知识点题目"
    links = client.get(
        "/api/v1/questions", params={"review_status": "pending_review", "bank_id": bank["id"]}
    ).json()["data"]["items"]
    assert links[0]["knowledge_point_ids"] == [point["id"]]


def test_generation_auto_extracts_knowledge_points_first(
    client, session_factory, settings, tmp_path
):
    bank = _bank(client, "Auto Extract Bank")
    document = _prepared_document(
        client, session_factory, settings, tmp_path, bank["id"]
    )

    def responder(body):
        system = body["messages"][0]["content"]
        if "知识点提取助手" in system:
            return json_content(
                {
                    "knowledge_points": [
                        {
                            "name": "矩阵",
                            "description": "二维数组",
                            "page_numbers": [1],
                            "source_excerpt": "矩阵是二维数组。",
                        }
                    ]
                }
            )
        return _generated([_single_choice("自动提取后的题目")])

    with FakeOpenAI(responder) as fake:
        _configure_ai(client, fake.base_url)
        response = client.post(
            "/api/v1/ai/generation",
            json={
                "bank_id": bank["id"],
                "document_id": document["id"],
                "count": 1,
                "question_types": ["single_choice"],
                "auto_extract_knowledge": True,
            },
        )
        assert response.status_code == 202
        ids = response.json()["data"]
        assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session:
        from app.models import KnowledgePoint

        points = session.query(KnowledgePoint).all()
        task = session.get(AiTask, ids["generation_id"])
    assert len(points) == 1
    assert points[0].name == "矩阵"
    assert task.status == "succeeded"
    detail = client.get(f"/api/v1/ai/generation/{ids['generation_id']}").json()["data"]
    assert detail["result"]["auto_extracted"] == 1


def test_document_generate_route(client, session_factory, settings, tmp_path):
    bank = _bank(client, "Document Route Bank")
    document = _prepared_document(
        client, session_factory, settings, tmp_path, bank["id"]
    )
    with FakeOpenAI(lambda body: _generated([_single_choice("路由生成题")])) as fake:
        _configure_ai(client, fake.base_url)
        response = client.post(
            f"/api/v1/documents/{document['id']}/generate",
            json={
                "bank_id": bank["id"],
                "count": 1,
                "question_types": ["single_choice"],
                "auto_extract_knowledge": False,
            },
        )
        assert response.status_code == 202
        assert response.json()["data"]["generation_id"]
        assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session:
        assert session.query(Question).count() == 1
