from pathlib import Path

from app.core.config import PROJECT_ROOT

FRONTEND = PROJECT_ROOT / "frontend"


def test_document_pages_are_wired_into_the_shell():
    index = (FRONTEND / "index.html").read_text(encoding="utf-8")
    app = (FRONTEND / "js" / "app.js").read_text(encoding="utf-8")
    shell = (FRONTEND / "js" / "shell.js").read_text(encoding="utf-8")
    assert 'href="/css/documents.css"' in index
    assert '"/documents"' in app
    assert '"/documents/:id"' in app
    assert 'href: "/documents"' in shell
    assert "资料" in shell


def test_document_api_client_exports_and_pages_exist():
    api = (FRONTEND / "js" / "api.js").read_text(encoding="utf-8")
    assert "export async function apiPost" in api
    assert "export async function apiDelete" in api
    assert "export function uploadDocument" in api
    for name in ("documents.js", "document-detail.js"):
        page = (FRONTEND / "js" / "pages" / name).read_text(encoding="utf-8")
        assert "export async function" in page
        assert "innerHTML" not in page
    assert (FRONTEND / "css" / "documents.css").is_file()


def test_document_routes_are_served_as_spa(client):
    assert client.get("/documents").status_code == 200
    assert client.get("/documents/example-id").status_code == 200
    assert client.get("/js/pages/documents.js").status_code == 200
    assert client.get("/js/pages/document-detail.js").status_code == 200
    assert client.get("/css/documents.css").status_code == 200
