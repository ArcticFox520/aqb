from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FRONTEND = ROOT / "frontend"


def _read(relative: str) -> str:
    return (FRONTEND / relative).read_text(encoding="utf-8")


def test_learning_routes_pages_and_nav_use_real_apis():
    app = _read("js/app.js")
    shell = _read("js/shell.js")
    for route in ("/wrong", "/favorites", "/review"):
        assert f'path: "{route}"' in app
        assert f'href: "{route}"' in shell
    wrong = _read("js/pages/wrong.js")
    favorites = _read("js/pages/favorites.js")
    review = _read("js/pages/review.js")
    assert "apiGet(`/wrong-questions" in wrong
    assert "apiPatch(`/wrong-questions/" in wrong
    assert "wrong-questions/" in wrong and "/history" in wrong
    assert "mastered" in wrong
    assert "knowledge_point_id" in wrong
    assert "重新练习" in wrong
    assert "开始复习" in wrong
    assert "favorites" in favorites
    assert 'apiPost("/practice/start"' in favorites
    assert "apiDelete(`/favorites/" in favorites
    assert "apiPatch(`/favorites/" in favorites
    assert "取消收藏" in favorites
    assert "/review/summary" in review
    assert "/review/records" in review
    assert "/review/history" in review
    assert "/review/start" in review
    assert "apiPatch(`/review/records/" in review
    assert "include_overdue" in review
    assert "今日待复习" in review
    assert "已逾期" in review
    assert "已暂停" in review
    assert "已掌握" in review
    assert "策略" in review
    assert "/settings" not in review


def test_learning_assets_and_favorite_controls():
    api = _read("js/api.js")
    assert "export async function apiPatch" in api
    index = _read("index.html")
    assert "/css/learning.css" in index
    question_detail = _read("js/pages/question-detail.js")
    practice = _read("js/pages/practice-session.js")
    assert "/favorites" in question_detail
    assert "favorite" in question_detail.lower()
    assert "apiPost(\"/favorites\"" in question_detail
    assert "/favorites" in practice
    assert "toggleFavorite" in practice


def test_grading_detail_displays_real_phase_five_linkage():
    page = _read("js/pages/grading-detail.js")
    assert "linked" in page
    assert "阶段五" in page
    assert "错题" in page
    assert "复习" in page
    assert "统计" in page
