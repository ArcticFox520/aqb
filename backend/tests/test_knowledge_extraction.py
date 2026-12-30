import json

import pytest
from doc_samples import make_text_pdf
from sqlalchemy import select

from app.models import (
    AiTask,
    AiTaskLog,
    AiUsageLog,
    BackgroundTask,
    Document,
    KnowledgePoint,
    QuestionBank,
)
from app.db.base import now_ms
from app.workers.queue import reclaim_expired_tasks
from app.workers.handlers import build_default_registry
from app.workers.runner import TaskWorker
from fake_openai import FakeOpenAI, _success, json_content


def _worker(session_factory, settings):
    return TaskWorker(
        session_factory,
        build_default_registry(settings),
        settings,
        worker_id="ai-task-test-worker",
    )


def _upload(client, source, *, bank_id=None, auto_parse=True):
    data = {"auto_parse": "true" if auto_parse else "false"}
    if bank_id:
        data["bank_id"] = bank_id
    return client.post(
        "/api/v1/documents",
        files={"file": (source.name, source.read_bytes(), "application/octet-stream")},
        data=data,
    )


def _bank(session_factory, name="Linear Algebra"):
    with session_factory() as session:
        bank = QuestionBank(name=name)
        session.add(bank)
        session.commit()
        return bank.id


def _configure_ai(client, base_url):
    provider = client.post(
        "/api/v1/ai/providers",
        json={
            "name": "Knowledge Fake",
            "base_url": base_url,
            "api_key": "sk-knowledge-1234",
        },
    ).json()["data"]
    model = client.post(
        "/api/v1/ai/models",
        json={"provider_id": provider["id"], "model_name": "fake-model"},
    ).json()["data"]
    binding = client.put(
        "/api/v1/ai/bindings",
        json={"bindings": {"knowledge_extraction": model["id"]}},
    )
    assert binding.status_code == 200
    return provider, model


def _prepared_document(client, session_factory, settings, tmp_path, *, bank_id):
    source = make_text_pdf(
        tmp_path / "knowledge.pdf",
        [
            "线性代数第一章：矩阵与向量。矩阵是二维数组。",
            "第二章：特征值与特征向量。",
        ],
    )
    document = _upload(client, source, bank_id=bank_id).json()["data"]
    assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session:
        stored = session.get(Document, document["id"])
        assert stored.status == "parsed"
    return document


def test_knowledge_extraction_creates_points_and_logs_usage(
    client, session_factory, settings, tmp_path
):
    bank_id = _bank(session_factory)
    document = _prepared_document(
        client, session_factory, settings, tmp_path, bank_id=bank_id
    )
    response_payload = json_content(
        {
            "knowledge_points": [
                {
                    "name": "矩阵与向量",
                    "description": "矩阵和向量的基础概念",
                    "page_numbers": [1],
                    "source_excerpt": "矩阵是二维数组。",
                }
            ]
        }
    )
    with FakeOpenAI(lambda payload: response_payload) as fake:
        _provider, model = _configure_ai(client, fake.base_url)
        response = client.post(
            "/api/v1/ai/knowledge-extraction",
            json={
                "document_id": document["id"],
                "bank_id": bank_id,
                "instructions": "重点提取定义",
            },
        )
        assert response.status_code == 202
        payload = response.json()["data"]
        task_id = payload["task_id"]
        ai_task_id = payload["ai_task_id"]
        assert _worker(session_factory, settings).run_once() is True

    with session_factory() as session:
        background = session.get(BackgroundTask, task_id)
        ai_task = session.get(AiTask, ai_task_id)
        points = session.query(KnowledgePoint).all()
        usage = session.query(AiUsageLog).all()
        logs = session.query(AiTaskLog).filter_by(ai_task_id=ai_task_id).all()
    assert background.status == "succeeded"
    assert ai_task.status == "succeeded"
    assert ai_task.result_count == 1
    assert len(points) == 1
    assert points[0].name == "矩阵与向量"
    assert points[0].origin == "ai"
    assert points[0].source_document_id == document["id"]
    assert points[0].source_page_numbers_json == "[1]"
    assert points[0].ai_task_id == ai_task_id
    assert usage and usage[0].ai_task_id == ai_task_id
    assert usage[0].request_type == "knowledge_extraction"
    assert logs

    listing = client.get("/api/v1/ai/tasks", params={"task_type": "knowledge_extraction"})
    assert listing.status_code == 200
    assert listing.json()["data"]["total"] == 1
    detail = client.get(f"/api/v1/ai/tasks/{ai_task_id}")
    assert detail.status_code == 200
    assert detail.json()["data"]["result"]["created"] >= 1
    task_logs = client.get(f"/api/v1/ai/tasks/{ai_task_id}/logs")
    assert task_logs.status_code == 200
    assert task_logs.json()["data"]["items"]
    usage_response = client.get("/api/v1/ai/usage")
    assert usage_response.status_code == 200
    assert usage_response.json()["data"]["summary"]["requests"] >= 1
    points_response = client.get(
        "/api/v1/knowledge-points", params={"bank_id": bank_id}
    )
    assert points_response.status_code == 200
    assert points_response.json()["data"]["total"] == 1


def test_knowledge_extraction_invalid_json_fails_task(
    client, session_factory, settings, tmp_path
):
    bank_id = _bank(session_factory)
    document = _prepared_document(
        client, session_factory, settings, tmp_path, bank_id=bank_id
    )
    with FakeOpenAI(lambda payload: _success("this is not json")) as fake:
        _configure_ai(client, fake.base_url)
        payload = client.post(
            "/api/v1/ai/knowledge-extraction",
            json={"document_id": document["id"], "bank_id": bank_id},
        ).json()["data"]
        assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session:
        task = session.get(AiTask, payload["ai_task_id"])
        background = session.get(BackgroundTask, payload["task_id"])
        count = session.query(KnowledgePoint).count()
    assert task.status == "failed"
    assert background.status == "failed"
    assert count == 0


def test_knowledge_extraction_requires_binding_and_parsed_document(
    client, session_factory, settings, tmp_path
):
    bank_id = _bank(session_factory)
    document = _prepared_document(
        client, session_factory, settings, tmp_path, bank_id=bank_id
    )
    missing_binding = client.post(
        "/api/v1/ai/knowledge-extraction",
        json={"document_id": document["id"], "bank_id": bank_id},
    )
    assert missing_binding.status_code == 409
    assert missing_binding.json()["code"] == 40905

    unparsed_source = make_text_pdf(tmp_path / "unparsed.pdf", ["待解析的资料页。"])
    unparsed = _upload(client, unparsed_source, auto_parse=False).json()["data"]
    missing_pages = client.post(
        "/api/v1/ai/knowledge-extraction",
        json={"document_id": unparsed["id"], "bank_id": bank_id},
    )
    assert missing_pages.status_code == 409


def test_pending_cancel_updates_ai_task(
    client, session_factory, settings, tmp_path
):
    bank_id = _bank(session_factory)
    document = _prepared_document(
        client, session_factory, settings, tmp_path, bank_id=bank_id
    )
    with FakeOpenAI(lambda payload: json_content({"knowledge_points": []})) as fake:
        _configure_ai(client, fake.base_url)
        payload = client.post(
            "/api/v1/ai/knowledge-extraction",
            json={"document_id": document["id"], "bank_id": bank_id},
        ).json()["data"]
        cancelled = client.post(f"/api/v1/tasks/{payload['task_id']}/cancel")
        assert cancelled.status_code == 200
    with session_factory() as session:
        task = session.get(AiTask, payload["ai_task_id"])
        background = session.get(BackgroundTask, payload["task_id"])
    assert task.status == "cancelled"
    assert background.status == "cancelled"


def test_retry_ai_task_creates_new_ai_task(
    client, session_factory, settings, tmp_path
):
    bank_id = _bank(session_factory)
    document = _prepared_document(
        client, session_factory, settings, tmp_path, bank_id=bank_id
    )
    _configure_ai(client, "http://127.0.0.1:1/v1")
    payload = client.post(
        "/api/v1/ai/knowledge-extraction",
        json={"document_id": document["id"], "bank_id": bank_id},
    ).json()["data"]
    assert client.post(f"/api/v1/tasks/{payload['task_id']}/cancel").status_code == 200
    retry = client.post(f"/api/v1/tasks/{payload['task_id']}/retry")
    assert retry.status_code == 202
    new_background_id = retry.json()["data"]["task_id"]
    with session_factory() as session:
        old = session.get(AiTask, payload["ai_task_id"])
        new = session.scalar(
            select(AiTask).where(AiTask.background_task_id == new_background_id)
        )
        new_background = session.get(BackgroundTask, new_background_id)
    assert old.status == "cancelled"
    assert new is not None
    assert new.id != old.id
    assert new.status == "pending"
    assert new_background.status == "pending"
    assert json.loads(new_background.payload_json)["ai_task_id"] == new.id


def test_lease_expiry_updates_ai_task(
    client, session_factory, settings, tmp_path
):
    bank_id = _bank(session_factory)
    document = _prepared_document(
        client, session_factory, settings, tmp_path, bank_id=bank_id
    )
    _configure_ai(client, "http://127.0.0.1:1/v1")
    payload = client.post(
        "/api/v1/ai/knowledge-extraction",
        json={"document_id": document["id"], "bank_id": bank_id},
    ).json()["data"]
    with session_factory() as session:
        background = session.get(BackgroundTask, payload["task_id"])
        background.status = "running"
        background.worker_id = "dead-worker"
        background.attempt = 1
        background.max_attempts = 1
        background.started_at = now_ms()
        background.lease_expires_at = now_ms() - 1
        task = session.get(AiTask, payload["ai_task_id"])
        task.status = "running"
        session.commit()
    assert reclaim_expired_tasks(session_factory) >= 1
    with session_factory() as session:
        background = session.get(BackgroundTask, payload["task_id"])
        task = session.get(AiTask, payload["ai_task_id"])
    assert background.status == "failed"
    assert task.status == "failed"
