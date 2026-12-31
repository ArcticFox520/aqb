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
    assert "/system/health" in settings
    assert "默认" in settings and "已修改" in settings
    assert "window.confirm" in settings
    assert "重试" in settings


def test_backups_page_uses_real_backup_restore_api_and_requires_confirmation():
    app = _read("js/app.js")
    shell = _read("js/shell.js")
    assert 'path: "/backups"' in app
    assert 'href: "/backups"' in shell
    page = _read("js/pages/backups.js")
    assert 'apiGet("/backups' in page
    assert 'apiPost("/backups"' in page
    assert "apiPost(" in page
    assert "confirm: true" in page
    assert "/restore" in page
    assert "restore_uploads" in page
    assert "apiDelete(`/backups/" in page
    assert "立即备份" in page
    assert "下载" in page
    assert "删除" in page
    assert "恢复" in page
    assert "pre_restore" in page
    assert "确认" in page
    assert "setInterval" in page
    assert "重试" in page


def test_global_fallback_offers_retry_and_request_id_copy():
    app = _read("js/app.js")
    assert "重新加载" in app
    assert "复制请求 ID" in app
    assert "navigator.clipboard" in app
    assert "execCommand" in app
    assert "requestId" in app


def test_frontend_shell_uses_only_local_assets():
    index = _read("index.html")
    assert "http://" not in index
    assert "https://" not in index
    system = _read("css/system.css")
    assert "@import" not in system
    assert "url(http" not in system
