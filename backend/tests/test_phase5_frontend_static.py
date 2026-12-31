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
    assert "学习数据" in page
    assert "错题" in page
    assert "复习" in page
    assert "统计" in page


def test_exam_pages_routes_and_real_flow():
    app = _read("js/app.js")
    shell = _read("js/shell.js")
    for route in ("/exams", "/exams/:id", "/exams/:id/attempt", "/exams/:id/result"):
        assert f'path: "{route}"' in app
    assert 'href: "/exams"' in shell
    exams = _read("js/pages/exams.js")
    detail = _read("js/pages/exam-detail.js")
    attempt = _read("js/pages/exam-attempt.js")
    result = _read("js/pages/exam-result.js")
    assert "/exams?" in exams
    assert "groups" in exams and "questions" in exams and "total_score" in exams
    assert "apiPost(\"/exams\"" in exams
    assert "error?.data?.groups" in exams
    assert "this.data" in _read("js/api.js")
    assert "/exams/${paperId}" in detail
    assert f"/exams/${{paperId}}/start" in detail
    assert "/records" in detail or "/result" in detail
    assert "/practice/sessions/" in attempt
    assert "/submit" in attempt
    assert "deadline_at" in attempt
    assert "确认提交试卷" in attempt
    assert "formal" in result
    assert "待确认" in result
    assert "/grading/" in result


def test_statistics_page_dashboard_and_local_svg_charts():
    app = _read("js/app.js")
    shell = _read("js/shell.js")
    assert 'path: "/statistics"' in app
    assert 'href: "/statistics"' in shell
    page = _read("js/pages/statistics.js")
    for endpoint in (
        "/statistics/overview",
        "/statistics/trends",
        "/statistics/knowledge-points",
        "/statistics/wrong-questions",
    ):
        assert endpoint in page
    assert "仅统计已确认成绩" in page
    assert "from" in page and "to" in page and "bank_id" in page
    assert "趋势" in page
    assert "题型" in page
    assert "知识点" in page
    assert "错题" in page
    assert "考试" in page
    charts = _read("js/charts.js")
    assert "createElementNS" in charts
    assert "renderBarChart" in charts
    assert "renderLineChart" in charts
    assert "svg" in charts
    assert "echarts" not in charts.lower()
    assert "cdn" not in charts.lower()
    assert "/css/statistics.css" in _read("index.html")
    dashboard = _read("js/pages/dashboard.js")
    assert "/statistics/overview" in dashboard
