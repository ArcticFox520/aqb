from app.models import KnowledgePoint, Question, QuestionBank, QuestionTag


def _bank(client, name="Question Bank"):
    return client.post("/api/v1/banks", json={"name": name}).json()["data"]


def _category(client, bank_id, name="分类"):
    return client.post(
        "/api/v1/categories", json={"bank_id": bank_id, "name": name}
    ).json()["data"]


def _kp(client, bank_id, name="知识点"):
    return client.post(
        "/api/v1/knowledge-points", json={"bank_id": bank_id, "name": name}
    ).json()["data"]


def _tag(client, name="标签"):
    return client.post("/api/v1/tags", json={"name": name}).json()["data"]


def _base_payload(bank_id, **overrides):
    payload = {
        "bank_id": bank_id,
        "type": "single_choice",
        "stem": "下面哪个是矩阵？",
        "options": [
            {"key": "A", "text": "二维数组"},
            {"key": "B", "text": "标量"},
        ],
        "answer_json": "A",
        "explanation": "矩阵是二维数组。",
        "difficulty": "medium",
        "default_score": 2.0,
    }
    payload.update(overrides)
    return payload


def _create_question(client, bank_id, **overrides):
    return client.post(
        "/api/v1/questions", json=_base_payload(bank_id, **overrides)
    )


def test_create_question_validation_all_types_and_versions(
    client, session_factory
):
    bank = _bank(client)
    category = _category(client, bank["id"])
    point = _kp(client, bank["id"])
    tag = _tag(client, "重点")

    created = _create_question(
        client,
        bank["id"],
        category_id=category["id"],
        knowledge_point_ids=[point["id"]],
        primary_knowledge_point_id=point["id"],
        tag_ids=[tag["id"]],
    )
    assert created.status_code == 201
    question = created.json()["data"]
    assert question["review_status"] == "approved"
    assert question["created_via"] == "manual"
    assert question["current_version_no"] == 1
    assert question["knowledge_point_ids"] == [point["id"]]
    assert question["primary_knowledge_point_id"] == point["id"]
    assert question["tag_ids"] == [tag["id"]]
    assert question["options"][0]["key"] == "A"

    variants = [
        (
            "multiple_choice",
            {
                "answer_json": ["A", "B"],
            },
        ),
        ("true_false", {"answer_json": True, "options": None}),
        ("fill_blank", {"answer_json": ["答案一", "答案二"], "options": None}),
        (
            "short_answer",
            {"answer_json": None, "reference_answer": "参考答案", "options": None},
        ),
    ]
    for question_type, overrides in variants:
        response = _create_question(
            client, bank["id"], type=question_type, **overrides
        )
        assert response.status_code == 201, response.text
    versions = client.get(
        f"/api/v1/questions/{question['id']}/versions"
    ).json()["data"]
    assert versions["total"] == 1


def test_question_validation_rules(client, session_factory):
    bank = _bank(client)
    other = _bank(client, "Other")
    other_point = _kp(client, other["id"])
    invalid_payloads = [
        _base_payload(bank["id"], options=None),
        _base_payload(bank["id"], answer_json="Z"),
        _base_payload(bank["id"], options=[{"key": "A", "text": "only"}]),
        _base_payload(bank["id"], type="multiple_choice", answer_json="A"),
        _base_payload(bank["id"], type="true_false", answer_json="true", options=None),
        _base_payload(bank["id"], type="fill_blank", answer_json=None, options=None),
        _base_payload(
            bank["id"], type="short_answer", answer_json=None, options=None
        ),
        _base_payload(bank["id"], default_score=0),
        _base_payload(bank["id"], knowledge_point_ids=[other_point["id"]]),
        _base_payload(
            bank["id"],
            knowledge_point_ids=[],
            primary_knowledge_point_id=other_point["id"],
        ),
    ]
    for payload in invalid_payloads:
        response = client.post("/api/v1/questions", json=payload)
        assert response.status_code in {400, 404}, (payload, response.text)


def test_question_list_filters_and_unapproved_hidden(client, session_factory):
    bank = _bank(client)
    point = _kp(client, bank["id"])
    tag = _tag(client, "标签一")
    approved = _create_question(
        client,
        bank["id"],
        knowledge_point_ids=[point["id"]],
        tag_ids=[tag["id"]],
        stem="矩阵题目",
    ).json()["data"]
    with session_factory() as session:
        session.add(
            Question(
                bank_id=bank["id"],
                type="single_choice",
                stem="未审核题目",
                review_status="pending_review",
                options_json='[{"key":"A","text":"A"}]',
                answer_json='"A"',
            )
        )
        session.commit()
    listing = client.get("/api/v1/questions", params={"bank_id": bank["id"]})
    assert listing.status_code == 200
    data = listing.json()["data"]
    assert data["total"] == 1
    assert data["items"][0]["id"] == approved["id"]
    pending = client.get(
        "/api/v1/questions",
        params={"bank_id": bank["id"], "review_status": "pending_review"},
    )
    assert pending.json()["data"]["total"] == 1
    search = client.get("/api/v1/questions", params={"q": "矩阵"})
    assert search.json()["data"]["total"] == 1
    by_tag = client.get("/api/v1/questions", params={"tag_id": tag["id"]})
    assert by_tag.json()["data"]["total"] == 1
    by_point = client.get(
        "/api/v1/questions", params={"knowledge_point_id": point["id"]}
    )
    assert by_point.json()["data"]["total"] == 1


def test_edit_creates_version_and_restore_history(client):
    bank = _bank(client)
    point = _kp(client, bank["id"])
    question = _create_question(client, bank["id"]).json()["data"]
    updated = client.put(
        f"/api/v1/questions/{question['id']}",
        json={
            "stem": "修改后的题干",
            "options": [
                {"key": "A", "text": "新选项 A"},
                {"key": "B", "text": "新选项 B"},
            ],
            "answer_json": "B",
            "knowledge_point_ids": [point["id"]],
            "primary_knowledge_point_id": point["id"],
        },
    )
    assert updated.status_code == 200
    data = updated.json()["data"]
    assert data["current_version_no"] == 2
    assert data["stem"] == "修改后的题干"
    assert data["review_status"] == "approved"

    versions = client.get(
        f"/api/v1/questions/{question['id']}/versions"
    ).json()["data"]
    assert versions["total"] == 2
    version_one = client.get(
        f"/api/v1/questions/{question['id']}/versions/1"
    ).json()["data"]
    assert version_one["snapshot"]["stem"] == "下面哪个是矩阵？"
    restored = client.post(
        f"/api/v1/questions/{question['id']}/versions/1/restore"
    )
    assert restored.status_code == 200
    restored_data = restored.json()["data"]
    assert restored_data["stem"] == "下面哪个是矩阵？"
    assert restored_data["current_version_no"] == 3
    assert restored_data["review_status"] == "approved"


def test_question_delete_and_restore(client, session_factory):
    bank = _bank(client)
    question = _create_question(client, bank["id"]).json()["data"]
    deleted = client.delete(f"/api/v1/questions/{question['id']}")
    assert deleted.status_code == 200
    archived_detail = client.get(f"/api/v1/questions/{question['id']}")
    assert archived_detail.status_code == 200
    assert archived_detail.json()["data"]["status"] == "archived"
    hidden = client.get("/api/v1/questions", params={"bank_id": bank["id"]})
    assert hidden.json()["data"]["total"] == 0
    archived_list = client.get(
        "/api/v1/questions",
        params={
            "bank_id": bank["id"],
            "status": "archived",
            "review_status": "all",
            "include_archived": "true",
        },
    )
    assert archived_list.status_code == 200
    assert archived_list.json()["data"]["total"] == 1
    versions = client.get(f"/api/v1/questions/{question['id']}/versions")
    assert versions.status_code == 200
    restored = client.post(f"/api/v1/questions/{question['id']}/restore")
    assert restored.status_code == 200
    assert client.get(f"/api/v1/questions/{question['id']}").status_code == 200
    with session_factory() as session:
        stored = session.get(Question, question["id"])
        assert stored.deleted_at is None
