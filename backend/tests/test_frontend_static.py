from pathlib import Path

from app.core.config import PROJECT_ROOT

FRONTEND = PROJECT_ROOT / "frontend"


def test_index_and_assets(client):
    response = client.get("/")
    assert response.status_code == 200
    assert "text/html" in response.headers["content-type"]
    assert 'src="/js/app.js"' in response.text
    assert "AI 智能题库" in response.text
    assert "<script>" not in response.text

    assert client.get("/css/tokens.css").status_code == 200
    assert client.get("/js/app.js").status_code == 200
    assert client.get("/assets/fonts/Saira.ttf").status_code == 200


def test_spa_fallback_but_not_for_api(client):
    response = client.get("/some/spa/route")
    assert response.status_code == 200
    assert "text/html" in response.headers["content-type"]

    response = client.get("/api/v1/does-not-exist")
    assert response.status_code == 404
    assert response.json()["code"] == 40401


def test_data_directory_is_not_served(client):
    response = client.get("/data/database/app.db")
    assert response.status_code == 404
    assert b"SQLite format" not in response.content


def test_theme_toggle_memory_assets_present():
    index = (FRONTEND / "index.html").read_text(encoding="utf-8")
    init = (FRONTEND / "js" / "theme-init.js").read_text(encoding="utf-8")
    theme = (FRONTEND / "js" / "theme.js").read_text(encoding="utf-8")
    assert 'src="/js/theme-init.js"' in index
    assert "aqb.theme" in init
    assert "document.documentElement.dataset.theme" in init
    assert "aqb.theme" in theme
    assert "localStorage" in theme
    assert (FRONTEND / "assets" / "fonts" / "Saira.ttf").exists()
    assert (FRONTEND / "assets" / "fonts" / "OFL.txt").exists()


def test_frontend_uses_only_local_assets():
    index = (FRONTEND / "index.html").read_text(encoding="utf-8")
    assert "http://" not in index
    assert "https://" not in index
    assert "cdn" not in index.lower()
