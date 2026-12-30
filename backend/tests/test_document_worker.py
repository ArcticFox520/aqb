import threading

import pytest
from sqlalchemy import select

from app.document_parser.ocr import OCRService
from app.document_parser.types import ParsedPage, ParseOutcome
from app.db.base import now_ms
from app.models import BackgroundTask, BackgroundTaskLog, Document, DocumentPage
from app.services.document_service import create_document_task
from app.services.settings_service import update_settings
from app.services.task_service import cancel_task
from app.workers.context import TaskCancelled, TaskContext
from app.workers.document_handlers import _cleanup_page_dirs, _persist_parsed_pages
from app.workers.handlers import build_default_registry
from app.workers.queue import reclaim_expired_tasks
from app.workers.runner import TaskWorker
from doc_samples import (
    cjk_font_path,
    make_mixed_pdf,
    make_scanned_pdf,
    make_text_pdf,
)


def _font():
    font = cjk_font_path()
    if font is None:
        pytest.skip("需要中文字体生成扫描 PDF 样本")
    return font


def _upload(client, source, *, auto_parse=True):
    return client.post(
        "/api/v1/documents",
        files={"file": (source.name, source.read_bytes(), "application/octet-stream")},
        data={"auto_parse": "true" if auto_parse else "false"},
    )


def _worker(session_factory, settings):
    return TaskWorker(
        session_factory,
        build_default_registry(settings),
        settings,
        worker_id="document-test-worker",
    )


def _new_task(session_factory, document_id, task_type, config):
    with session_factory() as session:
        document = session.get(Document, document_id)
        task = create_document_task(
            session, document, task_type=task_type, config=config
        )
        session.commit()
        return task.id


def _set_setting(session_factory, key, value):
    with session_factory() as session:
        update_settings(session, {key: value})


def _pages(session_factory, document_id):
    with session_factory() as session:
        return list(
            session.scalars(
                select(DocumentPage)
                .where(DocumentPage.document_id == document_id)
                .order_by(DocumentPage.page_no)
            ).all()
        )


def test_registry_registers_document_handlers(settings):
    registry = build_default_registry(settings)
    assert {"document_parse", "ocr"}.issubset(set(registry.registered_types()))


def test_auto_parse_text_pdf_persists_pages(client, session_factory, settings, tmp_path):
    source = make_text_pdf(
        tmp_path / "notes.pdf",
        [
            "Chapter one text is long enough for direct extraction.",
            "Chapter two text is also long enough for direct extraction.",
        ],
    )
    response = _upload(client, source)
    assert response.status_code == 201
    document = response.json()["data"]
    task_id = document["latest_task_id"]

    assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        stored = session.get(Document, document["id"])
        pages = list(
            session.scalars(
                select(DocumentPage)
                .where(DocumentPage.document_id == document["id"])
                .order_by(DocumentPage.page_no)
            ).all()
        )
        logs = list(
            session.scalars(
                select(BackgroundTaskLog).where(BackgroundTaskLog.task_id == task_id)
            ).all()
        )
    assert task.status == "succeeded"
    assert stored.status == "parsed"
    assert stored.page_count == 2
    assert stored.parsed_page_count == 2
    assert stored.ocr_page_count == 0
    assert [page.page_no for page in pages] == [1, 2]
    assert all(page.status == "succeeded" for page in pages)
    assert all(page.extraction_method == "text" for page in pages)
    assert "Chapter one" in (pages[0].content_text or "")
    assert logs


def test_scanned_pdf_ocr_succeeds(client, session_factory, settings, tmp_path):
    font = _font()
    source = make_scanned_pdf(tmp_path / "scan.pdf", ["人工智能 OCR 123"], font)
    response = _upload(client, source)
    task_id = response.json()["data"]["latest_task_id"]
    document_id = response.json()["data"]["id"]

    assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        stored = session.get(Document, document_id)
        page = session.scalar(
            select(DocumentPage).where(DocumentPage.document_id == document_id)
        )
    assert task.status == "succeeded"
    assert stored.status == "parsed"
    assert stored.ocr_page_count == 1
    assert page.status == "succeeded"
    assert page.extraction_method == "ocr"
    assert "人工智能" in (page.content_text or "")
    assert page.ocr_confidence is not None


def test_mixed_pdf_with_missing_ocr_is_partial(
    client, session_factory, settings, tmp_path
):
    _set_setting(session_factory, "ocr.tesseract_cmd", str(tmp_path / "missing-tesseract.exe"))
    source = make_mixed_pdf(
        tmp_path / "mixed.pdf",
        ["Text pages stay available when OCR is missing."],
        "人工智能 OCR",
        _font(),
    )
    response = _upload(client, source)
    document = response.json()["data"]
    task_id = document["latest_task_id"]
    assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        stored = session.get(Document, document["id"])
        pages = _pages(session_factory, document["id"])
        logs = list(
            session.scalars(
                select(BackgroundTaskLog).where(BackgroundTaskLog.task_id == task_id)
            ).all()
        )
    assert task.status == "partial"
    assert stored.status == "partially_parsed"
    assert stored.page_count == 2
    assert stored.parsed_page_count == 1
    assert [page.status for page in pages] == ["succeeded", "failed"]
    assert pages[1].error_message
    assert any("失败" in log.message or "OCR" in log.message for log in logs)


def test_all_scanned_pdf_without_ocr_fails_then_recovers(
    client, session_factory, settings, tmp_path
):
    _set_setting(session_factory, "ocr.tesseract_cmd", str(tmp_path / "missing-tesseract.exe"))
    source = make_scanned_pdf(tmp_path / "scan.pdf", ["人工智能 OCR 123"], _font())
    response = _upload(client, source)
    document = response.json()["data"]
    first_task_id = document["latest_task_id"]
    assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session:
        first_task = session.get(BackgroundTask, first_task_id)
        stored = session.get(Document, document["id"])
    assert first_task.status == "failed"
    assert stored.status == "failed"
    assert stored.parsed_page_count == 0

    _set_setting(session_factory, "ocr.tesseract_cmd", "")
    second_task_id = _new_task(
        session_factory,
        document["id"],
        "document_parse",
        {"force": True, "force_ocr": False, "pages": None, "ocr_languages": "chi_sim+eng"},
    )
    assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session:
        second_task = session.get(BackgroundTask, second_task_id)
        stored = session.get(Document, document["id"])
    assert second_task.status == "succeeded"
    assert stored.status == "parsed"


def test_force_ocr_reprocesses_text_pages(client, session_factory, settings, tmp_path):
    source = make_text_pdf(tmp_path / "text.pdf", ["Text page for forced OCR verification."])
    response = _upload(client, source)
    document = response.json()["data"]
    worker = _worker(session_factory, settings)
    assert worker.run_once() is True
    task_id = _new_task(
        session_factory,
        document["id"],
        "document_parse",
        {"force": True, "force_ocr": True, "pages": None, "ocr_languages": "chi_sim+eng"},
    )
    assert worker.run_once() is True
    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        page = session.scalar(
            select(DocumentPage).where(DocumentPage.document_id == document["id"])
        )
    assert task.status == "succeeded"
    assert page.extraction_method == "ocr"


def test_page_subset_parse_creates_pending_pages(
    client, session_factory, settings, tmp_path
):
    source = make_text_pdf(
        tmp_path / "three.pdf",
        [
            "First page text has more than twenty characters.",
            "Second page text has more than twenty characters.",
            "Third page text has more than twenty characters.",
        ],
    )
    response = _upload(client, source, auto_parse=False)
    document = response.json()["data"]
    task_id = _new_task(
        session_factory,
        document["id"],
        "document_parse",
        {"force": False, "force_ocr": False, "pages": [2], "ocr_languages": "chi_sim+eng"},
    )
    assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        stored = session.get(Document, document["id"])
    pages = _pages(session_factory, document["id"])
    assert task.status == "succeeded"
    assert stored.status == "partially_parsed"
    assert stored.page_count == 3
    assert [page.status for page in pages] == ["pending", "succeeded", "pending"]
    assert "Second page" in (pages[1].content_text or "")


def test_ocr_task_updates_existing_page(client, session_factory, settings, tmp_path):
    source = make_text_pdf(tmp_path / "text.pdf", ["Text page available for a re-OCR task."])
    response = _upload(client, source)
    document = response.json()["data"]
    worker = _worker(session_factory, settings)
    assert worker.run_once() is True
    task_id = _new_task(
        session_factory,
        document["id"],
        "ocr",
        {"pages": [1], "ocr_languages": "chi_sim+eng"},
    )
    assert worker.run_once() is True
    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        stored = session.get(Document, document["id"])
        page = session.scalar(
            select(DocumentPage).where(DocumentPage.document_id == document["id"])
        )
    assert task.status == "succeeded"
    assert stored.status == "parsed"
    assert stored.ocr_page_count == 1
    assert page.extraction_method == "ocr"
    assert page.image_relative_path


def test_cancel_running_parse_marks_document_cancelled(
    client, session_factory, settings, tmp_path, monkeypatch
):
    source = make_scanned_pdf(tmp_path / "scan.pdf", ["人工智能 OCR 123"], _font())
    response = _upload(client, source)
    document = response.json()["data"]
    task_id = document["latest_task_id"]
    started = threading.Event()
    release = threading.Event()
    original = OCRService.recognize_with_timeout

    def slow_recognize(self, image_path, timeout_seconds=None):
        started.set()
        release.wait(timeout=5)
        return original(self, image_path, timeout_seconds=timeout_seconds)

    monkeypatch.setattr(OCRService, "recognize_with_timeout", slow_recognize)
    worker = _worker(session_factory, settings)
    thread = threading.Thread(target=worker.run_once)
    thread.start()
    try:
        assert started.wait(timeout=5)
        with session_factory() as session:
            cancel_task(session, task_id)
    finally:
        release.set()
        thread.join(timeout=10)
    assert not thread.is_alive()
    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        stored = session.get(Document, document["id"])
    assert task.status == "cancelled"
    assert stored.status == "cancelled"


def test_stale_document_task_does_not_overwrite_newer_task(
    client, session_factory, settings, tmp_path
):
    source = make_text_pdf(tmp_path / "text.pdf", ["Stale guard needs a real text PDF page."])
    response = _upload(client, source)
    document = response.json()["data"]
    first_task_id = document["latest_task_id"]
    second_task_id = _new_task(
        session_factory,
        document["id"],
        "document_parse",
        {"force": True, "force_ocr": False, "pages": None, "ocr_languages": "chi_sim+eng"},
    )
    worker = _worker(session_factory, settings)
    assert worker.run_once() is True
    with session_factory() as session:
        first_task = session.get(BackgroundTask, first_task_id)
        second_task = session.get(BackgroundTask, second_task_id)
        stored = session.get(Document, document["id"])
    assert first_task.status == "cancelled"
    assert second_task.status == "pending"
    assert stored.status == "queued"
    assert _pages(session_factory, document["id"]) == []

    assert worker.run_once() is True
    with session_factory() as session:
        second_task = session.get(BackgroundTask, second_task_id)
        stored = session.get(Document, document["id"])
    assert second_task.status == "succeeded"
    assert stored.status == "parsed"


def test_final_page_write_rejects_lost_attempt_ownership(
    client, session_factory, settings, tmp_path
):
    source = make_text_pdf(tmp_path / "race.pdf", ["Attempt fencing needs a real text page."])
    response = _upload(client, source)
    document = response.json()["data"]
    task_id = document["latest_task_id"]
    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        task.status = "running"
        task.worker_id = "worker-a"
        task.attempt = 1
        session.commit()

    context = TaskContext(
        task_id=task_id,
        payload={"document_id": document["id"]},
        session_factory=session_factory,
        worker_id="worker-a",
        attempt=1,
    )
    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        task.worker_id = "worker-b"
        task.attempt = 2
        session.commit()

    outcome = ParseOutcome(
        total_pages=1,
        pages=[
            ParsedPage(
                page_no=1,
                extraction_method="text",
                content_text="stale worker output",
            )
        ],
    )
    with pytest.raises(TaskCancelled):
        _persist_parsed_pages(context, settings, outcome, full_parse=True)
    with session_factory() as session:
        stored = session.get(Document, document["id"])
        pages = _pages(session_factory, document["id"])
    assert stored.status == "queued"
    assert pages == []


def test_final_page_write_yields_to_cancel_request(
    client, session_factory, settings, tmp_path
):
    source = make_text_pdf(tmp_path / "cancel-race.pdf", ["Cancel must win final page commit."])
    response = _upload(client, source)
    document = response.json()["data"]
    task_id = document["latest_task_id"]
    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        task.status = "running"
        task.worker_id = "worker-a"
        task.attempt = 1
        task.cancel_requested = 1
        session.commit()
    context = TaskContext(
        task_id=task_id,
        payload={"document_id": document["id"]},
        session_factory=session_factory,
        worker_id="worker-a",
        attempt=1,
    )
    outcome = ParseOutcome(
        total_pages=1,
        pages=[
            ParsedPage(
                page_no=1,
                extraction_method="text",
                content_text="cancelled page output",
            )
        ],
    )
    with pytest.raises(TaskCancelled):
        _persist_parsed_pages(context, settings, outcome, full_parse=True)
    with session_factory() as session:
        stored = session.get(Document, document["id"])
        pages = _pages(session_factory, document["id"])
    assert stored.status == "queued"
    assert pages == []


def test_page_images_are_scoped_by_task_attempt(
    client, session_factory, settings, tmp_path
):
    source = make_text_pdf(tmp_path / "attempt.pdf", ["Attempt-scoped page image test."])
    response = _upload(client, source)
    document = response.json()["data"]
    assert _worker(session_factory, settings).run_once() is True
    pages = _pages(session_factory, document["id"])
    assert pages[0].image_relative_path.startswith(
        f"pages/{document['id']}/{document['latest_task_id']}-1/"
    )


def test_cleanup_keeps_images_of_another_running_task(
    client, session_factory, settings, tmp_path
):
    source = make_text_pdf(tmp_path / "cleanup.pdf", ["Cleanup guard needs a real text page."])
    response = _upload(client, source, auto_parse=False)
    document = response.json()["data"]
    with session_factory() as session:
        running_task = BackgroundTask(
            task_type="document_parse",
            status="running",
            worker_id="other-worker",
            attempt=1,
            related_entity_type="document",
            related_entity_id=document["id"],
            payload_json="{}",
        )
        session.add(running_task)
        session.commit()
        running_task_id = running_task.id
    directory = settings.pages_dir / document["id"] / f"{running_task_id}-1"
    directory.mkdir(parents=True)
    (directory / "page-0001.png").write_bytes(b"in-progress")
    context = TaskContext(
        task_id="cleanup-check",
        payload={"document_id": document["id"]},
        session_factory=session_factory,
        worker_id="cleaner",
        attempt=1,
    )
    _cleanup_page_dirs(context, settings, document["id"])
    assert directory.is_dir()


def test_pending_cancel_marks_document_cancelled(
    client, session_factory, settings, tmp_path
):
    source = make_text_pdf(tmp_path / "pending-cancel.pdf", ["Pending task cancel status test."])
    response = _upload(client, source)
    document = response.json()["data"]
    task_id = document["latest_task_id"]
    cancel = client.post(f"/api/v1/tasks/{task_id}/cancel")
    assert cancel.status_code == 200
    stored_document = client.get(f"/api/v1/documents/{document['id']}").json()["data"]
    with session_factory() as session:
        stored_task = session.get(BackgroundTask, task_id)
    assert stored_task.status == "cancelled"
    assert stored_document["status"] == "cancelled"


def test_lease_expiry_terminal_state_reconciles_document(
    client, session_factory, settings, tmp_path
):
    source = make_text_pdf(tmp_path / "lease-failed.pdf", ["Lease expiry failure status test."])
    document = _upload(client, source).json()["data"]
    with session_factory() as session:
        task = session.get(BackgroundTask, document["latest_task_id"])
        task.status = "running"
        task.worker_id = "dead-worker"
        task.attempt = 1
        task.max_attempts = 1
        task.started_at = now_ms()
        task.lease_expires_at = now_ms() - 1
        stored_document = session.get(Document, document["id"])
        stored_document.status = "parsing"
        session.commit()
    assert reclaim_expired_tasks(session_factory) >= 1
    with session_factory() as session:
        task = session.get(BackgroundTask, document["latest_task_id"])
        stored_document = session.get(Document, document["id"])
    assert task.status == "failed"
    assert stored_document.status == "failed"
    assert stored_document.parse_finished_at is not None


def test_lease_requeue_reconciles_document_to_queued(
    client, session_factory, settings, tmp_path
):
    source = make_text_pdf(tmp_path / "lease-requeue.pdf", ["Lease expiry requeue status test."])
    document = _upload(client, source).json()["data"]
    with session_factory() as session:
        task = session.get(BackgroundTask, document["latest_task_id"])
        task.status = "running"
        task.worker_id = "dead-worker"
        task.attempt = 1
        task.max_attempts = 3
        task.started_at = now_ms()
        task.lease_expires_at = now_ms() - 1
        stored_document = session.get(Document, document["id"])
        stored_document.status = "parsing"
        session.commit()
    assert reclaim_expired_tasks(session_factory) >= 1
    with session_factory() as session:
        task = session.get(BackgroundTask, document["latest_task_id"])
        stored_document = session.get(Document, document["id"])
    assert task.status == "pending"
    assert task.attempt == 2
    assert stored_document.status == "queued"
    assert stored_document.parse_started_at is None


def test_failed_reocr_preserves_existing_page_content(
    client, session_factory, settings, tmp_path
):
    source = make_text_pdf(tmp_path / "preserve.pdf", ["Existing text must survive a failed OCR rerun."])
    document = _upload(client, source).json()["data"]
    assert _worker(session_factory, settings).run_once() is True
    before = _pages(session_factory, document["id"])[0]
    before_status = before.status
    before_method = before.extraction_method
    before_text = before.content_text
    before_confidence = before.ocr_confidence
    assert before_status == "succeeded", (before.status, before.error_message)

    _set_setting(
        session_factory,
        "ocr.tesseract_cmd",
        str(tmp_path / "missing-tesseract.exe"),
    )
    response = client.post(
        f"/api/v1/documents/{document['id']}/ocr", json={"pages": [1]}
    )
    assert response.status_code == 202
    task_id = response.json()["data"]["task_id"]
    assert _worker(session_factory, settings).run_once() is True
    after = _pages(session_factory, document["id"])[0]
    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        stored_document = session.get(Document, document["id"])
    assert task.status == "failed"
    assert stored_document.status == "parsed"
    assert after.status == before_status
    assert after.extraction_method == before_method
    assert after.content_text == before_text
    assert after.ocr_confidence == before_confidence
