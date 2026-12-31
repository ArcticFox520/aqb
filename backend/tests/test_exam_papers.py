from app.db.base import now_ms
from app.models import ExamPaper, ExamRecord, PracticeSession, Question, QuestionVersion


def _bank(client, name="Exam Bank"):
    return client.post("/api/v1/banks", json={"name": name}).json()["data"]


def _question(
    client,
    bank_id,
    *,
    stem="考试题",
    question_type="single_choice",
    knowledge_point_ids=None,
    difficulty="medium",
):
    payload = {
        "bank_id": bank_id,
        "type": question_type,
        "stem": stem,
        "difficulty": difficulty,
        "default_score": 5,
    }
    if question_type == "single_choice":
        payload.update(
            {
                "options": [{"key": "A", "text": "A"}, {"key": "B", "text": "B"}],
                "answer_json": "A",
            }
        )
    else:
        payload["reference_answer"] = "参考答案"
    if knowledge_point_ids:
        payload["knowledge_point_ids"] = knowledge_point_ids
    response = client.post("/api/v1/questions", json=payload)
    assert response.status_code == 201, response.text
    return response.json()["data"]


def _create(client, **overrides):
    payload = {
        "title": "期中模拟",
        "publish": True,
        "duration_minutes": 60,
        "total_score": 10,
    }
    payload.update(overrides)
    return client.post("/api/v1/exams", json=payload)


def test_manual_paper_validates_total_score_and_question_availability(client):
    bank = _bank(client)
    first = _question(client, bank["id"], stem="手动卷一")
    second = _question(client, bank["id"], stem="手动卷二")
    created = _create(
        client,
        bank_ids=[bank["id"]],
        questions=[
            {"question_id": first["id"], "score": 5},
            {"question_id": second["id"], "score": 5},
        ],
    )
    assert created.status_code == 201, created.text
    paper = created.json()["data"]
    assert paper["assembly_mode"] == "manual"
    assert paper["status"] == "published"
    assert paper["question_count"] == 2
    assert paper["total_score"] == 10
    detail = client.get(f"/api/v1/exams/{paper['id']}").json()["data"]
    assert [item["question_id"] for item in detail["questions"]] == [
        first["id"],
        second["id"],
    ]
    assert detail["questions"][0]["snapshot"]["answer_json"] == "A"
    assert detail["questions"][0]["snapshot"]["stem"] == "手动卷一"

    wrong_total = _create(
        client,
        questions=[
            {"question_id": first["id"], "score": 5},
            {"question_id": second["id"], "score": 4},
        ],
    )
    assert wrong_total.status_code == 400
    duplicate = _create(
        client,
        total_score=10,
        questions=[
            {"question_id": first["id"], "score": 5},
            {"question_id": first["id"], "score": 5},
        ],
    )
    assert duplicate.status_code in {400, 409}
    archived = _question(client, bank["id"], stem="不可用题目")
    assert client.delete(f"/api/v1/questions/{archived['id']}").status_code == 200
    unavailable = _create(
        client,
        total_score=5,
        questions=[{"question_id": archived["id"], "score": 5}],
    )
    assert unavailable.status_code in {400, 409}


def test_random_paper_groups_are_unique_and_report_shortfalls(client):
    bank = _bank(client)
    first = _question(client, bank["id"], stem="随机单选一", question_type="single_choice")
    second = _question(client, bank["id"], stem="随机单选二", question_type="single_choice")
    third = _question(client, bank["id"], stem="随机主观", question_type="short_answer")
    created = _create(
        client,
        total_score=15,
        groups=[
            {"count": 2, "score_each": 5, "types": ["single_choice"]},
            {"count": 1, "score_each": 5, "types": ["short_answer"]},
        ],
    )
    assert created.status_code == 201, created.text
    paper = created.json()["data"]
    assert paper["assembly_mode"] == "random"
    assert paper["question_count"] == 3
    assert paper["total_score"] == 15
    detail = client.get(f"/api/v1/exams/{paper['id']}").json()["data"]
    ids = [item["question_id"] for item in detail["questions"]]
    assert len(ids) == len(set(ids))
    assert set(ids) == {first["id"], second["id"], third["id"]}
    shortfall = _create(
        client,
        total_score=25,
        groups=[{"count": 5, "score_each": 5, "types": ["single_choice"]}],
    )
    assert shortfall.status_code == 409
    assert shortfall.json()["code"] == 40901
    assert shortfall.json()["data"]["available"] == 2
    assert shortfall.json()["data"]["groups"][0]["available"] == 2
    assert shortfall.json()["data"]["groups"][0]["requested"] == 5


def test_paper_crud_and_archive_rules(client, session_factory):
    bank = _bank(client)
    first = _question(client, bank["id"], stem="编辑前")
    second = _question(client, bank["id"], stem="编辑后")
    created = _create(
        client,
        publish=False,
        total_score=5,
        questions=[{"question_id": first["id"], "score": 5}],
    )
    assert created.status_code == 201
    paper_id = created.json()["data"]["id"]
    assert created.json()["data"]["status"] == "draft"
    listing = client.get("/api/v1/exams").json()["data"]
    assert listing["total"] == 1
    updated = client.put(
        f"/api/v1/exams/{paper_id}",
        json={
            "title": "编辑后的试卷",
            "publish": True,
            "duration_minutes": 90,
            "total_score": 5,
            "questions": [{"question_id": second["id"], "score": 5}],
        },
    )
    assert updated.status_code == 200, updated.text
    assert updated.json()["data"]["title"] == "编辑后的试卷"
    assert updated.json()["data"]["duration_minutes"] == 90
    detail = client.get(f"/api/v1/exams/{paper_id}").json()["data"]
    assert detail["questions"][0]["question_id"] == second["id"]

    with session_factory() as session_db:
        paper = session_db.get(ExamPaper, paper_id)
        version = session_db.query(QuestionVersion).filter_by(
            question_id=second["id"], version_no=1
        ).one()
        now = now_ms()
        practice_session = PracticeSession(
            session_type="exam",
            mode="paper",
            exam_paper_id=paper.id,
            title=paper.title,
            status="in_progress",
            question_refs_json=(
                '[{"question_id":"%s","question_version_id":"%s","version_no":1,"score":5}]'
                % (second["id"], version.id)
            ),
            question_count=1,
            started_at=now,
            last_activity_at=now,
            active_since=now,
        )
        session_db.add(practice_session)
        session_db.flush()
        session_db.add(
            ExamRecord(
                paper_id=paper.id,
                session_id=practice_session.id,
                status="in_progress",
                started_at=now,
                deadline_at=now + 3_600_000,
                max_score=5,
            )
        )
        session_db.commit()
    blocked = client.put(
        f"/api/v1/exams/{paper_id}",
        json={
            "title": "不允许",
            "publish": True,
            "duration_minutes": 60,
            "total_score": 5,
            "questions": [{"question_id": first["id"], "score": 5}],
        },
    )
    assert blocked.status_code == 409
    deleted = client.delete(f"/api/v1/exams/{paper_id}")
    assert deleted.status_code == 200
    archived = client.get(f"/api/v1/exams/{paper_id}").json()["data"]
    assert archived["status"] == "archived"
    assert client.get("/api/v1/exams", params={"status": "archived"}).json()["data"][
        "total"
    ] == 1
    invalid = _create(client, duration_minutes=0)
    assert invalid.status_code in {400, 422}
