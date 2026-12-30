from pathlib import Path

from sqlalchemy import select

from app.models import BackgroundTask, Document, QuestionBank
from app.services.settings_service import update_settings


def _upload(client, *, name="sample.pdf", content=b"%PDF-1.4\n% test\n", **data):
    fields = {"auto_parse": "false", **{k: v for k, v in data.items() if v is not None}}
    return client.post(
        "/api/v1/documents",
        files={"file": (name, content, "application/octet-stream")},
        data=fields,
    )


def _files(settings) -> set[Path]:
    folder = settings.uploads_dir / "documents"
    return set(folder.iterdir()) if folder.exists() else set()


def test_upload_document_creates_record_and_file(client, settings, session_factory):
    response = _upload(client, title="线性代数讲义")
    assert response.status_code == 201
    data = response.json()["data"]
    assert data["title"] == "线性代数讲义"
    assert data["original_filename"] == "sample.pdf"
    assert data["status"] == "uploaded"
    assert data["file_ext"] == "pdf"
    assert data["page_count"] == 0
    assert data["latest_task_id"] is None

    with session_factory() as session:
        document = session.get(Document, data["id"])
        assert document is not None
        assert (settings.uploads_dir / document.relative_path).is_file()
        assert document.sha256


def test_upload_rejects_unsupported_extension_and_wrong_magic(client, settings):
    before = _files(settings)
    response = _upload(client, name="sample.exe", content=b"MZ")
    assert response.status_code == 415
    assert response.json()["code"] == 41501

    response = _upload(client, name="fake.pdf", content=b"hello")
    assert response.status_code == 415
    assert _files(settings) == before


def test_upload_rejects_empty_file(client):
    response = _upload(client, name="empty.pdf", content=b"")
    assert response.status_code == 415


def test_upload_size_limit(client, settings, session):
    update_settings(session, {"security.upload_max_file_mb": 1})
    session.commit()
    before = _files(settings)
    response = _upload(client, name="large.pdf", content=b"%PDF-" + b"x" * (1024 * 1024 + 1))
    assert response.status_code == 413
    assert response.json()["code"] == 41301
    assert _files(settings) == before


def test_upload_sanitizes_path_bearing_filename(client, settings):
    response = _upload(client, name=r"..\..\evil.pdf")
    assert response.status_code == 201
    data = response.json()["data"]
    assert data["original_filename"] == "evil.pdf"
    with session_factory_for(client)() as session:
        document = session.get(Document, data["id"])
        assert document is not None
        assert (settings.uploads_dir / document.relative_path).resolve().is_relative_to(
            (settings.uploads_dir / "documents").resolve()
        )


def session_factory_for(client):
    return client.app.state.session_factory


def test_upload_auto_parse_creates_pending_task(client, session_factory):
    response = _upload(client, auto_parse="true")
    assert response.status_code == 201
    data = response.json()["data"]
    assert data["status"] == "queued"
    assert data["latest_task_id"]
    assert data["latest_task"]["task_type"] == "document_parse"
    assert data["latest_task"]["status"] == "pending"

    with session_factory() as session:
        document = session.get(Document, data["id"])
        assert document.status == "queued"
        task = session.get(BackgroundTask, document.latest_task_id)
        assert task.related_entity_type == "document"
        assert task.related_entity_id == document.id


def test_upload_assigns_existing_bank_and_rejects_missing(client, session):
    bank = QuestionBank(name="阶段二测试题库")
    session.add(bank)
    session.commit()
    bank_id = bank.id

    response = _upload(client, bank_id=bank_id)
    assert response.status_code == 201
    assert response.json()["data"]["bank_id"] == bank_id

    response = _upload(client, bank_id="missing-bank")
    assert response.status_code == 404


def test_list_filter_pagination_and_delete(client, settings):
    first = _upload(client, title="第一份资料")
    second = _upload(client, title="第二份资料")
    assert first.status_code == second.status_code == 201

    response = client.get("/api/v1/documents", params={"q": "第一份", "page": 1, "page_size": 1})
    assert response.status_code == 200
    payload = response.json()["data"]
    assert payload["total"] == 1
    assert payload["items"][0]["title"] == "第一份资料"

    response = client.get("/api/v1/documents", params={"page": 1, "page_size": 1})
    assert response.status_code == 200
    assert response.json()["data"]["total"] == 2

    document_id = first.json()["data"]["id"]
    with session_factory_for(client)() as session:
        document = session.get(Document, document_id)
        stored = settings.uploads_dir / document.relative_path
    assert stored.is_file()

    response = client.delete(f"/api/v1/documents/{document_id}")
    assert response.status_code == 200
    assert response.json()["data"] == {"deleted": True}
    assert stored.is_file()
    assert client.get(f"/api/v1/documents/{document_id}").status_code == 404
    listing = client.get("/api/v1/documents").json()["data"]
    assert listing["total"] == 1
    assert all(item["id"] != document_id for item in listing["items"])


def test_delete_cancels_pending_and_running_tasks(client, session_factory):
    pending = _upload(client, auto_parse="true").json()["data"]
    response = client.delete(f"/api/v1/documents/{pending['id']}")
    assert response.status_code == 200
    with session_factory() as session:
        task = session.get(BackgroundTask, pending["latest_task_id"])
        assert task.status == "cancelled"

    running = _upload(client, auto_parse="true").json()["data"]
    with session_factory() as session:
        task = session.get(BackgroundTask, running["latest_task_id"])
        task.status = "running"
        task.worker_id = "test-worker"
        session.commit()
    response = client.delete(f"/api/v1/documents/{running['id']}")
    assert response.status_code == 200
    with session_factory() as session:
        task = session.get(BackgroundTask, running["latest_task_id"])
        assert task.cancel_requested == 1


def test_document_detail_includes_latest_task(client):
    response = _upload(client, auto_parse="true")
    document = response.json()["data"]
    detail = client.get(f"/api/v1/documents/{document['id']}").json()["data"]
    assert detail["latest_task"]["id"] == document["latest_task_id"]
    assert detail["latest_task"]["progress"] == 0
