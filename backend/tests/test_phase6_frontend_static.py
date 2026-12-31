from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FRONTEND = ROOT / "frontend"


def _read(relative: str) -> str:
    return (FRONTEND / relative).read_text(encoding="utf-8")


def test_settings_route_and_page_use_existing_whitelist_api():
    app = _read("js/app.js")
    shell = _read("js/shell.js")
    assert 'path: "/settings"' in app
    assert 'href: "/settings"' in shell
    assert "/css/system.css" in _read("index.html")
    settings = _read("js/pages/settings.js")
    assert 'apiGet("/settings")' in settings
    assert 'apiPut("/settings"' in settings
    assert "app.theme_default" in settings
    assert "JSON.parse" in settings
    assert "保存设置" in settings
    assert "/backups" in settings
    assert "备份" in settings
    assert "review.strategy" in settings
    assert "purpose" not in settings.lower() or "/ai" in settings
