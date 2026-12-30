from app.db.base import now_ms
from app.models import Favorite, Question, WrongQuestion


def _bank(client, name="Practice Bank"):
    return client.post("/api/v1/banks", json={"name": name}).json()["data"]


def _point(client, bank_id, name="矩阵"):
    return client.post(
        "/api/v1/knowledge-points", json={"bank_id": bank_id, "name": name}
    ).json()["data"]


def _question(
    client,
    bank_id,
    *,
    stem,
    question_type="single_choice",
    difficulty="medium",
    knowledge_point_ids=None,
):
    payload = {
        "bank_id": bank_id,
        "type": question_type,
        "stem": stem,
        "difficulty": difficulty,
    }
    if question_type in {"single_choice", "multiple_choice"}:
        payload.update(
            {
                "options": [
                    {"key": "A", "text": "A"},
                    {"key": "B", "text": "B"},
                ],
                "answer_json": "A" if question_type == "single_choice" else ["A"],
            }
        )
    else:
        payload["reference_answer"] = "参考答案"
    if knowledge_point_ids:
        payload["knowledge_point_ids"] = knowledge_point_ids
    response = client.post("/api/v1/questions", json=payload)
    assert response.status_code == 201, response.text
    return response.json()["data"]


def _start(client, **payload):
    return client.post("/api/v1/practice/start", json=payload)


def test_practice_start_selects_only_usable_questions_and_hides_answers(
    client, session_factory
):
    bank = _bank(client)
    first = _question(client, bank["id"], stem="可用题目一", difficulty="easy")
    second = _question(client, bank["id"], stem="可用题目二", difficulty="hard")
    archived = _question(client, bank["id"], stem="归档题目", difficulty="medium")
    client.delete(f"/api/v1/questions/{archived['id']}")
    with session_factory() as session:
        session.add(
            Question(
                bank_id=bank["id"],
                type="short_answer",
                stem="待审核题目",
                review_status="pending_review",
                default_score=1.0,
            )
        )
        session.commit()
    result = _start(
        client,
        mode="random",
        bank_id=bank["id"],
        count=2,
        random_seed=7,
    )
    assert result.status_code == 201, result.text
    data = result.json()["data"]
    assert data["session_type"] == "practice"
    assert data["status"] == "in_progress"
    assert data["question_count"] == 2
    assert {item["question_id"] for item in data["questions"]} == {
        first["id"],
        second["id"],
    }
    for item in data["questions"]:
        assert item["question_version_id"]
        assert item["reveal"] is None
        assert "answer_json" not in item
        assert "reference_answer" not in item
        assert "explanation" not in item
        assert item["options"]
    assert data["questions"][0]["question_id"] in {first["id"], second["id"]}
    shortage = _start(client, mode="random", bank_id=bank["id"], count=3)
    assert shortage.status_code == 409
    assert shortage.json()["code"] == 40901
    assert shortage.json()["data"]["available"] == 2


def test_practice_modes_filters_wrong_favorite_and_custom(client, session_factory):
    bank = _bank(client, "Filter Bank")
    point = _point(client, bank["id"])
    single = _question(
        client,
        bank["id"],
        stem="单选易题",
        difficulty="easy",
        knowledge_point_ids=[point["id"]],
    )
    multiple = _question(
        client,
        bank["id"],
        stem="多选难题",
        question_type="multiple_choice",
        difficulty="hard",
    )
    subjective = _question(
        client,
        bank["id"],
        stem="简答题",
        question_type="short_answer",
    )
    with session_factory() as session:
        now = now_ms()
        session.add(
            WrongQuestion(
                question_id=multiple["id"],
                wrong_count=2,
                first_wrong_at=now,
                last_wrong_at=now,
                mastered=0,
            )
        )
        session.add(Favorite(question_id=subjective["id"]))
        session.commit()

    by_type = _start(
        client,
        mode="type",
        bank_id=bank["id"],
        types=["single_choice"],
        count=1,
    )
    assert by_type.status_code == 201
    assert [item["question_id"] for item in by_type.json()["data"]["questions"]] == [
        single["id"]
    ]

    by_difficulty = _start(
        client,
        mode="difficulty",
        bank_id=bank["id"],
        difficulties=["hard"],
        count=1,
    )
    assert by_difficulty.status_code == 201
    assert [item["question_id"] for item in by_difficulty.json()["data"]["questions"]] == [
        multiple["id"]
    ]

    by_knowledge = _start(
        client,
        mode="knowledge",
        bank_id=bank["id"],
        knowledge_point_ids=[point["id"]],
        count=1,
    )
    assert by_knowledge.status_code == 201
    assert [item["question_id"] for item in by_knowledge.json()["data"]["questions"]] == [
        single["id"]
    ]

    wrong = _start(client, mode="wrong", bank_id=bank["id"], count=1)
    assert wrong.status_code == 201
    assert [item["question_id"] for item in wrong.json()["data"]["questions"]] == [
        multiple["id"]
    ]

    favorite = _start(client, mode="favorite", bank_id=bank["id"], count=1)
    assert favorite.status_code == 201
    assert [item["question_id"] for item in favorite.json()["data"]["questions"]] == [
        subjective["id"]
    ]

    custom = _start(
        client,
        mode="custom",
        bank_id=bank["id"],
        question_ids=[subjective["id"], single["id"], subjective["id"]],
    )
    assert custom.status_code == 201
    assert [item["question_id"] for item in custom.json()["data"]["questions"]] == [
        subjective["id"],
        single["id"],
    ]

    invalid_custom = _start(
        client,
        mode="custom",
        bank_id=bank["id"],
        question_ids=["00000000-0000-4000-8000-000000000000"],
    )
    assert invalid_custom.status_code in {400, 404, 409}


def test_practice_pause_resume_finish_list_and_detail(client):
    bank = _bank(client, "Lifecycle Bank")
    question = _question(client, bank["id"], stem="生命周期题目")
    result = _start(client, mode="sequential", bank_id=bank["id"], count=1)
    assert result.status_code == 201
    session_id = result.json()["data"]["id"]
    started = result.json()["data"]
    assert started["questions"][0]["question_id"] == question["id"]
    assert started["current_index"] == 0

    listing = client.get("/api/v1/practice/sessions", params={"session_type": "practice"})
    assert listing.status_code == 200
    assert listing.json()["data"]["total"] == 1
    assert listing.json()["data"]["items"][0]["id"] == session_id

    paused = client.post(f"/api/v1/practice/sessions/{session_id}/pause")
    assert paused.status_code == 200
    assert paused.json()["data"]["status"] == "paused"
    assert paused.json()["data"]["paused_at"] is not None
    resumed = client.post(f"/api/v1/practice/sessions/{session_id}/resume")
    assert resumed.status_code == 200
    assert resumed.json()["data"]["status"] == "in_progress"
    assert resumed.json()["data"]["paused_at"] is None

    finished = client.post(
        f"/api/v1/practice/sessions/{session_id}/finish",
        json={"auto_submit": False},
    )
    assert finished.status_code == 200, finished.text
    finished_data = finished.json()["data"]
    assert finished_data["status"] == "finished"
    assert finished_data["finished_at"] is not None
    assert finished_data["summary"]["question_count"] == 1
    again = client.post(
        f"/api/v1/practice/sessions/{session_id}/finish",
        json={"auto_submit": False},
    )
    assert again.status_code == 409

    detail = client.get(f"/api/v1/practice/sessions/{session_id}")
    assert detail.status_code == 200
    assert detail.json()["data"]["id"] == session_id
    assert detail.json()["data"]["questions"][0]["question_id"] == question["id"]
