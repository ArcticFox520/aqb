from pathlib import Path

import pytest
from sqlalchemy import select

from app.models import BackgroundTask, Document, QuestionBank
from app.services.settings_service import update_settings
from app.workers.handlers import build_default_registry
from app.workers.runner import TaskWorker
from doc_samples import (
    cjk_font_path,
    make_docx,
    make_scanned_pdf,
    make_text_pdf,
)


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


def _upload_source(client, source, *, auto_parse=True):
    return client.post(
        "/api/v1/documents",
        files={"file": (source.name, source.read_bytes(), "application/octet-stream")},
        data={"auto_parse": "true" if auto_parse else "false"},
    )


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


def _worker(session_factory, settings):
    return TaskWorker(
        session_factory,
        build_default_registry(settings),
        settings,
        worker_id="api-test-worker",
    )


def _set_setting(session, key, value):
    update_settings(session, {key: value})
    session.commit()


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
    bank = QuestionBank(name="文档测试题库")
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


def test_parse_trigger_and_pages_endpoints(client, session_factory, settings, tmp_path):
    source = make_text_pdf(
        tmp_path / "pages.pdf",
        [
            "The first page has enough text for direct extraction.",
            "The second page also has enough text for extraction.",
        ],
    )
    document = _upload_source(client, source, auto_parse=False).json()["data"]
    response = client.post(f"/api/v1/documents/{document['id']}/parse")
    assert response.status_code == 202
    task_id = response.json()["data"]["task_id"]
    assert task_id
    assert _worker(session_factory, settings).run_once() is True

    detail = client.get(f"/api/v1/documents/{document['id']}").json()["data"]
    assert detail["status"] == "parsed"
    assert detail["page_count"] == 2
    assert detail["parsed_page_count"] == 2
    pages = client.get(f"/api/v1/documents/{document['id']}/pages").json()["data"]
    assert pages["total"] == 2
    assert [item["page_no"] for item in pages["items"]] == [1, 2]
    assert "first page" in (pages["items"][0]["content_text"] or "")
    image_url = pages["items"][0]["image_url"]
    assert image_url
    image = client.get(image_url)
    assert image.status_code == 200
    assert image.headers["content-type"] == "image/png"
    assert image.content.startswith(b"\x89PNG")
    single = client.get(f"/api/v1/documents/{document['id']}/pages/2")
    assert single.status_code == 200
    assert "second page" in (single.json()["data"]["content_text"] or "")
    missing = client.get(f"/api/v1/documents/{document['id']}/pages/99")
    assert missing.status_code == 404


def test_parse_conflict_and_force_replaces_active_task(
    client, session_factory, settings, tmp_path
):
    source = make_text_pdf(tmp_path / "active.pdf", ["Active task conflict test page text."])
    document = _upload_source(client, source).json()["data"]
    first_task_id = document["latest_task_id"]
    conflicting = client.post(f"/api/v1/documents/{document['id']}/parse")
    assert conflicting.status_code == 409
    assert conflicting.json()["code"] == 40901
    forced = client.post(
        f"/api/v1/documents/{document['id']}/parse", json={"force": True}
    )
    assert forced.status_code == 202
    second_task_id = forced.json()["data"]["task_id"]
    assert second_task_id != first_task_id
    with session_factory() as session:
        first = session.get(BackgroundTask, first_task_id)
        second = session.get(BackgroundTask, second_task_id)
        stored = session.get(Document, document["id"])
    assert first.status == "cancelled"
    assert second.status == "pending"
    assert stored.latest_task_id == second_task_id
    assert stored.status == "queued"


def test_parse_invalid_page_range_returns_400(client, session_factory, settings, tmp_path):
    source = make_text_pdf(tmp_path / "range.pdf", ["One page text for range validation."])
    document = _upload_source(client, source).json()["data"]
    assert _worker(session_factory, settings).run_once() is True
    response = client.post(
        f"/api/v1/documents/{document['id']}/parse", json={"pages": [99]}
    )
    assert response.status_code == 400


def test_ocr_trigger_and_office_image_conflict(
    client, session_factory, settings, tmp_path
):
    pdf = make_text_pdf(tmp_path / "text.pdf", ["Text page available for re-OCR operation."])
    pdf_document = _upload_source(client, pdf).json()["data"]
    worker = _worker(session_factory, settings)
    assert worker.run_once() is True
    response = client.post(
        f"/api/v1/documents/{pdf_document['id']}/ocr", json={"pages": [1]}
    )
    assert response.status_code == 202
    assert worker.run_once() is True
    page = client.get(f"/api/v1/documents/{pdf_document['id']}/pages/1").json()["data"]
    assert page["extraction_method"] == "ocr"

    docx = make_docx(tmp_path / "notes.docx", ["DOCX page text has no rendered image."])
    docx_document = _upload_source(client, docx).json()["data"]
    assert worker.run_once() is True
    conflict = client.post(f"/api/v1/documents/{docx_document['id']}/ocr")
    assert conflict.status_code == 409
    docx_page = client.get(
        f"/api/v1/documents/{docx_document['id']}/pages/1"
    ).json()["data"]
    assert docx_page["image_url"] is None
    assert (
        client.get(
            f"/api/v1/documents/{docx_document['id']}/pages/1/image"
        ).status_code
        == 404
    )


def test_retry_failed_parse_after_ocr_fix(
    client, session, session_factory, settings, tmp_path
):
    font = cjk_font_path()
    if font is None:
        pytest.skip("需要中文字体生成扫描 PDF 样本")
    _set_setting(session, "ocr.tesseract_cmd", str(tmp_path / "missing-tesseract.exe"))
    source = make_scanned_pdf(tmp_path / "scan.pdf", ["人工智能 OCR 123"], font)
    document = _upload_source(client, source).json()["data"]
    assert _worker(session_factory, settings).run_once() is True
    assert client.get(f"/api/v1/documents/{document['id']}").json()["data"]["status"] == "failed"

    _set_setting(session, "ocr.tesseract_cmd", "")
    retried = client.post(f"/api/v1/documents/{document['id']}/parse")
    assert retried.status_code == 202
    assert _worker(session_factory, settings).run_once() is True
    detail = client.get(f"/api/v1/documents/{document['id']}").json()["data"]
    assert detail["status"] == "parsed"
    assert detail["parsed_page_count"] == 1


def test_generic_task_retry_updates_document_latest(
    client, session, session_factory, settings, tmp_path
):
    font = cjk_font_path()
    if font is None:
        pytest.skip("需要中文字体生成扫描 PDF 样本")
    _set_setting(session, "ocr.tesseract_cmd", str(tmp_path / "missing-tesseract.exe"))
    source = make_scanned_pdf(tmp_path / "scan.pdf", ["人工智能 OCR 123"], font)
    document = _upload_source(client, source).json()["data"]
    old_task_id = document["latest_task_id"]
    assert _worker(session_factory, settings).run_once() is True
    _set_setting(session, "ocr.tesseract_cmd", "")

    response = client.post(f"/api/v1/tasks/{old_task_id}/retry")
    assert response.status_code == 202
    new_task_id = response.json()["data"]["task_id"]
    assert new_task_id != old_task_id
    detail = client.get(f"/api/v1/documents/{document['id']}").json()["data"]
    assert detail["latest_task_id"] == new_task_id
    assert detail["status"] == "queued"

    assert _worker(session_factory, settings).run_once() is True
    detail = client.get(f"/api/v1/documents/{document['id']}").json()["data"]
    assert detail["status"] == "parsed"
