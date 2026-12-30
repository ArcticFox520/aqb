import pytest

from app.workers.handlers import build_default_registry
from app.workers.runner import TaskWorker
from doc_samples import (
    cjk_font_path,
    make_docx,
    make_image,
    make_pptx,
    make_scanned_pdf,
    make_text_pdf,
    make_xlsx,
)


def _upload(client, source):
    return client.post(
        "/api/v1/documents",
        files={"file": (source.name, source.read_bytes(), "application/octet-stream")},
        data={"auto_parse": "true"},
    )


@pytest.mark.parametrize("kind", ["text_pdf", "docx", "pptx", "xlsx", "scanned_pdf", "image"])
def test_generated_documents_parse_end_to_end(
    kind, client, session_factory, settings, tmp_path
):
    if kind == "text_pdf":
        source = make_text_pdf(tmp_path / "sample.pdf", ["Real text PDF end to end content."])
        expected = "end to end"
    elif kind == "docx":
        source = make_docx(tmp_path / "sample.docx", ["DOCX end to end content."])
        expected = "DOCX end to end"
    elif kind == "pptx":
        source = make_pptx(tmp_path / "sample.pptx", ["PPTX end to end content."])
        expected = "PPTX end to end"
    elif kind == "xlsx":
        source = make_xlsx(tmp_path / "sample.xlsx", {"Sheet": [["XLSX", "value"]]})
        expected = "XLSX"
    else:
        font = cjk_font_path()
        if font is None:
            pytest.skip("需要中文字体生成 OCR 样本")
        if kind == "scanned_pdf":
            source = make_scanned_pdf(tmp_path / "sample.pdf", ["人工智能 OCR 123"], font)
        else:
            source = make_image(tmp_path / "sample.png", "人工智能 OCR 123", font)
        expected = "人工智能"

    response = _upload(client, source)
    assert response.status_code == 201
    document = response.json()["data"]
    worker = TaskWorker(
        session_factory,
        build_default_registry(settings),
        settings,
        worker_id="e2e-worker",
    )
    assert worker.run_once() is True
    detail = client.get(f"/api/v1/documents/{document['id']}").json()["data"]
    assert detail["status"] == "parsed"
    pages = client.get(f"/api/v1/documents/{document['id']}/pages").json()["data"]
    assert pages["total"] >= 1
    assert expected in (pages["items"][0]["content_text"] or "")
    if kind in {"docx", "pptx", "xlsx"}:
        assert pages["items"][0]["image_url"] is None
    else:
        assert pages["items"][0]["image_url"]
        image = client.get(pages["items"][0]["image_url"])
        assert image.status_code == 200
