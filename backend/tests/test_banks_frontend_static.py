from pathlib import Path

from app.core.config import PROJECT_ROOT

FRONTEND = PROJECT_ROOT / "frontend"
PAGES = FRONTEND / "js" / "pages"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_bank_pages_are_wired_into_shell_and_routes():
    index = _read(FRONTEND / "index.html")
    app = _read(FRONTEND / "js" / "app.js")
    shell = _read(FRONTEND / "js" / "shell.js")
    assert 'href="/css/banks.css"' in index
    assert '"/banks"' in app
    assert '"/questions/:id"' in app
    assert 'href: "/banks"' in shell
    assert "题库" in shell


def test_bank_page_has_real_filters_pending_entry_and_import_export():
    banks = _read(PAGES / "banks.js")
    assert 'review_status: "approved"' in banks
    assert "待审核" in banks
    assert "pending_review" in banks
    assert "category_id" in banks
    assert "knowledge_point_id" in banks
    assert "tag_id" in banks
    assert "apiUpload(\"/questions/import\"" in banks
    assert "/api/v1/questions/export" in banks
    assert "no innerHTML" not in banks
    assert "innerHTML" not in banks
    assert 'href: "#"' not in banks
    assert "page_size" in banks
    assert "上一页" in banks and "下一页" in banks
    assert "已归档" in banks
    assert "include_archived" in banks


def test_question_detail_covers_snapshots_edit_archive_versions_and_source():
    detail = _read(PAGES / "question-detail.js")
    assert "来源资料已删除" in detail
    assert "source_snapshot" in detail
    assert 'q.status === "archived"' in detail
    assert "buildQuestionEditor" in detail
    assert "/questions/${question.id}" in detail
    assert "/restore" in detail
    assert "/versions" in detail
    assert "apiGet(`/questions/${params.id}/versions/${version.version_no}`)" in detail
    assert "恢复此版本" in detail
    assert "归档" in detail
    assert "innerHTML" not in detail
    assert 'href: "#"' not in detail


def test_question_editor_supports_all_real_types_and_saves_versions():
    editor = _read(FRONTEND / "js" / "question-editor.js")
    assert "QUESTION_TYPES" in editor
    assert "scoring_rubric" in editor
    assert "knowledge_point_ids" in editor
    assert "tag_ids" in editor
    assert "answer_json" in editor
    assert "reference_answer" in editor
    assert "apiPut" not in editor  # the caller owns the network call
    assert "innerHTML" not in editor


def test_upload_form_uses_real_banks():
    documents = _read(PAGES / "documents.js")
    assert 'apiGet("/banks")' in documents
    assert "归属题库" in documents
    assert "bankId: bankSelect.value" in documents
    assert "bank_id" in _read(FRONTEND / "js" / "api.js")


def test_bank_routes_and_assets_are_served_as_spa(client):
    for path in ("/banks", "/questions/example-id"):
        assert client.get(path).status_code == 200
    for asset in (
        "/js/pages/banks.js",
        "/js/pages/question-detail.js",
        "/js/question-editor.js",
        "/css/banks.css",
    ):
        assert client.get(asset).status_code == 200
