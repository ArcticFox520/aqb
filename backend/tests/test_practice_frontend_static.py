from pathlib import Path

from app.core.config import PROJECT_ROOT

FRONTEND = PROJECT_ROOT / "frontend"
PAGES = FRONTEND / "js" / "pages"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_practice_routes_nav_and_assets_are_wired():
    index = _read(FRONTEND / "index.html")
    app = _read(FRONTEND / "js" / "app.js")
    shell = _read(FRONTEND / "js" / "shell.js")
    assert 'href="/css/practice.css"' in index
    assert '"/practice"' in app
    assert '"/practice/sessions/:id"' in app
    assert 'href: "/practice"' in shell
    assert "练习" in shell
    assert (FRONTEND / "css" / "practice.css").exists()
    assert (PAGES / "practice.js").exists()
    assert (PAGES / "practice-session.js").exists()
    assert (FRONTEND / "js" / "answer-ui.js").exists()


def test_practice_center_modes_and_real_api_contract():
    practice = _read(PAGES / "practice.js")
    combined = practice + _read(FRONTEND / "js" / "answer-ui.js")
    assert "export async function" in practice
    assert "innerHTML" not in practice
    assert 'href: "#"' not in practice
    assert "TODO" not in practice
    for mode in (
        "sequential",
        "random",
        "knowledge",
        "difficulty",
        "type",
        "wrong",
        "favorite",
        "custom",
    ):
        assert mode in practice
    assert "/practice/preview" in practice
    assert "/practice/start" in practice
    assert "/practice/sessions" in practice
    assert "/questions" in practice
    assert "/knowledge-points" in practice
    assert "可用" in practice
    assert "禁用" in practice or "不可" in practice or "不足" in practice
    assert "预览" in practice or "检查" in practice
    assert "practice-start-button" in practice
    assert "refreshStartButton" in practice
    assert "未掌握" in practice or "错题" in practice
    assert "收藏" in practice


def test_practice_session_uses_real_answers_reveal_and_debounced_drafts():
    session = _read(PAGES / "practice-session.js")
    answer_ui = _read(FRONTEND / "js" / "answer-ui.js")
    assert "export async function" in session
    assert "innerHTML" not in session
    assert "innerHTML" not in answer_ui
    assert 'href: "#"' not in session
    assert "TODO" not in session
    assert "/practice/sessions/" in session
    assert "/answer" in session
    assert "/submit" in session
    assert "/pause" in session
    assert "/resume" in session
    assert "/finish" in session
    assert "window.setTimeout" in session
    assert "保存中" in session and "已保存" in session
    assert "待确认" in session
    assert "正式成绩" in session
    assert "reveal" in session
    assert "/grading" in session
    assert "/answers/" in session
    assert "triggerGrade" in session
    assert "触发 AI 判分" in session
    assert "/answers/${answerId}/grade" in session
    assert "尚无评分结果" in answer_ui
    assert "OBJECTIVE_TYPES" in answer_ui
    assert "停止" not in session
    for question_type in (
        "single_choice",
        "multiple_choice",
        "true_false",
        "fill_blank",
        "short_answer",
        "calculation",
        "comprehensive",
    ):
        assert question_type in answer_ui
    assert "window.katex" in answer_ui or "katex" in answer_ui
    assert "answer_json" in answer_ui and "answer_text" in answer_ui
    assert "正确答案" in answer_ui or "参考答案" in answer_ui


def test_practice_static_assets_served_as_spa(client):
    for path in ("/practice", "/practice/sessions/example-id"):
        assert client.get(path).status_code == 200
    for asset in (
        "/js/pages/practice.js",
        "/js/pages/practice-session.js",
        "/js/answer-ui.js",
        "/css/practice.css",
    ):
        assert client.get(asset).status_code == 200
