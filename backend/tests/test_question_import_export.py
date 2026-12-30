import io
import json

from openpyxl import Workbook, load_workbook

from app.models import BackgroundTask, Question, QuestionTag, QuestionVersion
from app.workers.handlers import build_default_registry
from app.workers.runner import TaskWorker


def _worker(session_factory, settings):
    return TaskWorker(
        session_factory,
        build_default_registry(settings),
        settings,
        worker_id="question-io-test-worker",
    )


def _bank(client, name="Import Bank"):
    return client.post("/api/v1/banks", json={"name": name}).json()["data"]


def _base_question(bank_id, **overrides):
    payload = {
        "bank_id": bank_id,
        "type": "single_choice",
        "stem": "导入题目",
        "options": [
            {"key": "A", "text": "正确"},
            {"key": "B", "text": "错误"},
        ],
        "answer_json": "A",
    }
    payload.update(overrides)
    return payload


def test_json_import_partial_and_question_version(client, session_factory, settings):
    bank = _bank(client)
    rows = [
        _base_question(bank["id"]),
        _base_question(bank["id"], options=None, stem="坏题目"),
    ]
    response = client.post(
        "/api/v1/questions/import",
        files={"file": ("questions.json", json.dumps(rows, ensure_ascii=False), "application/json")},
        data={"bank_id": bank["id"]},
    )
    assert response.status_code == 202
    task_id = response.json()["data"]["task_id"]
    assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        questions = session.query(Question).all()
        versions = session.query(QuestionVersion).all()
    assert task.status == "partial"
    result = json.loads(task.result_json)
    assert result["imported"] == 1
    assert result["failed"] == 1
    assert result["errors"][0]["row"] == 2
    assert len(questions) == 1
    assert questions[0].created_via == "import"
    assert questions[0].review_status == "approved"
    assert versions[0].change_type == "import"


def test_xlsx_import_resolves_category_knowledge_and_creates_tags(
    client, session_factory, settings
):
    bank = _bank(client)
    parent = client.post(
        "/api/v1/categories", json={"bank_id": bank["id"], "name": "代数"}
    ).json()["data"]
    child = client.post(
        "/api/v1/categories",
        json={"bank_id": bank["id"], "parent_id": parent["id"], "name": "矩阵"},
    ).json()["data"]
    client.post(
        "/api/v1/knowledge-points", json={"bank_id": bank["id"], "name": "矩阵"}
    )
    workbook = Workbook()
    sheet = workbook.active
    sheet.append(
        [
            "题型",
            "题干",
            "选项A",
            "选项B",
            "正确答案",
            "解析",
            "难度",
            "分值",
            "分类",
            "知识点",
            "标签",
            "评分标准",
            "来源页码",
        ]
    )
    sheet.append(
        [
            "单选题",
            "矩阵题",
            "A 选项",
            "B 选项",
            "A",
            "解析",
            "简单",
            "2.5",
            "代数/矩阵",
            "矩阵",
            "重点;考试",
            "[]",
            "1,2",
        ]
    )
    buffer = io.BytesIO()
    workbook.save(buffer)
    response = client.post(
        "/api/v1/questions/import",
        files={
            "file": (
                "questions.xlsx",
                buffer.getvalue(),
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            )
        },
        data={"bank_id": bank["id"]},
    )
    assert response.status_code == 202
    task_id = response.json()["data"]["task_id"]
    assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        question = session.query(Question).one()
        tags = {tag.name for tag in session.query(QuestionTag).all()}
    assert task.status == "succeeded"
    assert question.type == "single_choice"
    assert question.difficulty == "easy"
    assert question.default_score == 2.5
    assert question.category_id == child["id"]
    assert tags == {"重点", "考试"}
    assert question.source_page_numbers_json == "[1, 2]"


def test_sync_export_json_and_xlsx(client):
    bank = _bank(client, "Export Bank")
    client.post("/api/v1/questions", json=_base_question(bank["id"], stem="导出题目"))
    json_response = client.get(
        "/api/v1/questions/export",
        params={"format": "json", "bank_id": bank["id"]},
    )
    assert json_response.status_code == 200
    assert json_response.headers["content-type"].startswith("application/json")
    rows = json_response.json()
    assert rows[0]["stem"] == "导出题目"
    assert "题目ID" in rows[0]

    xlsx_response = client.get(
        "/api/v1/questions/export",
        params={"format": "xlsx", "bank_id": bank["id"]},
    )
    assert xlsx_response.status_code == 200
    workbook = load_workbook(io.BytesIO(xlsx_response.content))
    headers = [cell.value for cell in workbook.active[1]]
    assert headers[:4] == ["题目ID", "题库", "分类", "题型"]


def test_async_export_and_task_download(client, session_factory, settings):
    bank = _bank(client, "Async Export Bank")
    client.post("/api/v1/questions", json=_base_question(bank["id"], stem="异步导出"))
    response = client.post(
        "/api/v1/questions/export",
        json={"format": "json", "bank_id": bank["id"]},
    )
    assert response.status_code == 202
    task_id = response.json()["data"]["task_id"]
    assert _worker(session_factory, settings).run_once() is True
    download = client.get(f"/api/v1/tasks/{task_id}/download")
    assert download.status_code == 200
    assert download.headers["content-disposition"].startswith("attachment")
    rows = json.loads(download.content)
    assert rows[0]["stem"] == "异步导出"
