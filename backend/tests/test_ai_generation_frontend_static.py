from pathlib import Path

from app.core.config import PROJECT_ROOT

FRONTEND = PROJECT_ROOT / "frontend"
PAGES = FRONTEND / "js" / "pages"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_ai_pages_are_wired_into_shell_and_routes():
    index = _read(FRONTEND / "index.html")
    app = _read(FRONTEND / "js" / "app.js")
    shell = _read(FRONTEND / "js" / "shell.js")
    assert 'href="/css/ai.css"' in index
    for route in ("/ai", "/generate", "/generations", "/generations/:id"):
        assert f'"{route}"' in app
    for nav in ("/ai", "/generate", "/generations"):
        assert f'href: "{nav}"' in shell
    assert "AI 配置" in shell


def test_ai_frontend_files_have_no_innerhtml_and_use_real_apis():
    names = (
        "ai-config.js",
        "generate.js",
        "generations.js",
        "generation-detail.js",
    )
    combined = ""
    for name in names:
        page = _read(PAGES / name)
        assert "export async function" in page
        assert "innerHTML" not in page
        assert 'href: "#"' not in page
        assert "TODO" not in page
        combined += page
    assert "/ai/providers" in combined
    assert "/ai/models" in combined
    assert "/ai/bindings" in combined
    assert "/ai/test" in combined
    assert "/ai/usage" in combined
    assert "/ai/generation" in combined


def test_ai_key_is_never_backfilled_and_40905_has_a_link():
    config = _read(PAGES / "ai-config.js")
    generate = _read(PAGES / "generate.js")
    assert 'type: "password"' in config
    assert "provider?.api_key" not in config
    assert "api_key_hint" in config
    assert "error.code === 40905" in generate
    assert "前往 AI 模型配置" in generate
    assert "尚未绑定" in generate
    assert "任务日志" in _read(PAGES / "generate.js") or "日志" in generate


def test_generation_review_controls_are_real():
    detail = _read(PAGES / "generation-detail.js")
    assert '/confirm' in detail
    assert '/reject' in detail
    assert "confirm_all" in detail
    assert "reject_all" in detail
    assert "驳回原因不能为空" in detail
    assert "skipped" in detail
    assert "validation_warnings" in detail
    assert "/questions/${question.id}" in detail
    assert "review_status" in detail


def test_ai_routes_and_assets_are_served_as_spa(client):
    for path in ("/ai", "/generate", "/generations", "/generations/example-id"):
        assert client.get(path).status_code == 200
    for asset in (
        "/js/pages/ai-config.js",
        "/js/pages/generate.js",
        "/js/pages/generations.js",
        "/js/pages/generation-detail.js",
        "/js/question-ui.js",
        "/css/ai.css",
    ):
        assert client.get(asset).status_code == 200
