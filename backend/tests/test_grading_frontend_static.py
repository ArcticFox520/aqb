from pathlib import Path

from app.core.config import PROJECT_ROOT

FRONTEND = PROJECT_ROOT / "frontend"
PAGES = FRONTEND / "js" / "pages"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_grading_routes_nav_and_assets_are_wired():
    index = _read(FRONTEND / "index.html")
    app = _read(FRONTEND / "js" / "app.js")
    shell = _read(FRONTEND / "js" / "shell.js")
    assert 'href="/css/grading.css"' in index
    assert '"/answers/:answerId/images"' in app
    assert '"/grading"' in app
    assert '"/grading/:id"' in app
    assert 'href: "/grading"' in shell
    assert "阅卷" in shell
    assert (FRONTEND / "css" / "grading.css").exists()
    for name in ("answer-images.js", "grading.js", "grading-detail.js"):
        assert (PAGES / name).exists()


def test_answer_images_use_real_upload_recognition_and_processing_apis():
    page = _read(PAGES / "answer-images.js")
    api = _read(FRONTEND / "js" / "api.js")
    assert "export async function" in page
    assert "innerHTML" not in page
    assert 'href: "#"' not in page
    assert "TODO" not in page
    assert "uploadAnswerImages" in page
    assert "uploadAnswerImages" in api
    assert "FormData" in api
    assert "files" in api
    assert "/answers/" in page
    assert "/attachments" in page
    assert "/recognize" in page
    assert "/recognition/confirm" in page
    assert "/tasks/" in page
    assert "?variant=" in page
    assert "原图" in page and "处理" in page
    assert "旋转" in page and "裁剪" in page and "压缩" in page
    assert "未确认" in page
    assert "确认识别" in page
    assert "GRADING_STATUS" in page
    assert "ANSWER_STATUS" in page
    assert "triggerGrade" in page
    assert "/grade" in page
    assert "保留" in page
    assert "草稿" in page
    assert "已提交" in page
    assert "multiple" in page


def test_grading_queue_filters_and_batch_results_are_real():
    page = _read(PAGES / "grading.js")
    assert "export async function" in page
    assert "innerHTML" not in page
    assert 'href: "#"' not in page
    assert "TODO" not in page
    assert "/grades" in page
    assert "/practice/sessions" in page
    assert "pending_confirmation" in page
    assert "confirmed" in page
    assert "rejected" in page
    assert "批量确认" in page
    assert "/grading/batch-confirm" in page
    assert "逐项" in page
    assert "待确认" in page and "正式" in page
    assert "置信度" in page and "模型" in page
    assert "题型" in page and "会话" in page
    assert "question_type" in page
    assert "failed" in page and "succeeded" in page
    assert "is_current" in page
    assert "历史" in page


def test_grading_detail_actions_require_reasons_and_hide_closed_actions():
    page = _read(PAGES / "grading-detail.js")
    assert "export async function" in page
    assert "innerHTML" not in page
    assert 'href: "#"' not in page
    assert "TODO" not in page
    assert "/grading/" in page
    assert "/confirm" in page
    assert "/adjust" in page
    assert "/reject" in page
    assert "/regrade" in page
    assert "已确认" in page
    assert "重新判分" in page
    assert "驳回" in page
    assert "改分" in page
    assert "原因不能为空" in page
    assert "before_score" in page or "修改前" in page
    assert "调整历史" in page
    assert "学习数据" in page and "linked" in page
    assert "参考答案" in page
    assert "置信度" in page
    assert "ANSWER_MODE" in page
    assert "历史评分" in page


def test_grading_static_assets_served_as_spa(client):
    for path in (
        "/answers/example-id/images",
        "/grading",
        "/grading/example-id",
    ):
        assert client.get(path).status_code == 200
    for asset in (
        "/js/pages/answer-images.js",
        "/js/pages/grading.js",
        "/js/pages/grading-detail.js",
        "/css/grading.css",
    ):
        assert client.get(asset).status_code == 200
