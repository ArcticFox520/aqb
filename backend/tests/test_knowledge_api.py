from app.models import (
    KnowledgePoint,
    Question,
    QuestionBank,
    QuestionKnowledgePoint,
)


def _bank(session_factory, name="Knowledge Bank"):
    with session_factory() as session:
        bank = QuestionBank(name=name)
        session.add(bank)
        session.commit()
        return bank.id


def _create_point(client, bank_id, name, parent_id=None):
    payload = {"bank_id": bank_id, "name": name}
    if parent_id:
        payload["parent_id"] = parent_id
    return client.post("/api/v1/knowledge-points", json=payload)


def test_knowledge_point_crud_and_hierarchy_guards(client, session_factory):
    bank_id = _bank(session_factory)
    root = _create_point(client, bank_id, "数学")
    assert root.status_code == 201
    root_id = root.json()["data"]["id"]
    duplicate = _create_point(client, bank_id, "数学")
    assert duplicate.status_code == 409
    child = _create_point(client, bank_id, "线性代数", root_id)
    assert child.status_code == 201
    child_id = child.json()["data"]["id"]

    cyclic = client.put(
        f"/api/v1/knowledge-points/{root_id}", json={"parent_id": child_id}
    )
    assert cyclic.status_code == 409
    blocked = client.delete(f"/api/v1/knowledge-points/{root_id}")
    assert blocked.status_code == 409

    renamed = client.put(
        f"/api/v1/knowledge-points/{child_id}",
        json={"name": "矩阵与向量", "description": "基础"},
    )
    assert renamed.status_code == 200
    assert renamed.json()["data"]["name"] == "矩阵与向量"
    listing = client.get(
        "/api/v1/knowledge-points",
        params={"bank_id": bank_id, "parent_id": root_id},
    )
    assert listing.json()["data"]["total"] == 1

    deleted = client.delete(f"/api/v1/knowledge-points/{child_id}")
    assert deleted.status_code == 200
    assert client.get(
        "/api/v1/knowledge-points", params={"bank_id": bank_id, "parent_id": root_id}
    ).json()["data"]["total"] == 0


def test_knowledge_point_merge_moves_question_links_and_children(
    client, session_factory
):
    bank_id = _bank(session_factory)
    source_id = _create_point(client, bank_id, "源知识点").json()["data"]["id"]
    target_id = _create_point(client, bank_id, "目标知识点").json()["data"]["id"]
    child_id = _create_point(client, bank_id, "子知识点", source_id).json()["data"]["id"]
    with session_factory() as session:
        question = Question(bank_id=bank_id, type="short_answer", stem="测试题")
        session.add(question)
        session.flush()
        session.add(
            QuestionKnowledgePoint(
                question_id=question.id,
                knowledge_point_id=source_id,
                is_primary=1,
            )
        )
        session.commit()
        question_id = question.id

    merged = client.post(
        f"/api/v1/knowledge-points/{source_id}/merge",
        json={"target_id": target_id, "note": "去重"},
    )
    assert merged.status_code == 200
    assert merged.json()["data"]["id"] == target_id

    with session_factory() as session:
        link = session.query(QuestionKnowledgePoint).filter_by(
            question_id=question_id
        ).one()
    assert link.knowledge_point_id == target_id
    # The child point was reparented under the target point.
    child_response = client.get("/api/v1/knowledge-points", params={"parent_id": target_id})
    assert any(
        item["id"] == child_id for item in child_response.json()["data"]["items"]
    )
    with_counts = client.get(
        "/api/v1/knowledge-points",
        params={"bank_id": bank_id, "with_counts": "true"},
    )
    target = next(
        item
        for item in with_counts.json()["data"]["items"]
        if item["id"] == target_id
    )
    assert target["question_count"] == 1
    source = client.get(
        "/api/v1/knowledge-points", params={"bank_id": bank_id, "status": "merged"}
    ).json()["data"]["items"][0]
    assert source["merged_into_id"] == target_id


def test_knowledge_point_merge_rejects_child_name_conflict(client, session_factory):
    bank_id = _bank(session_factory, "Merge Conflict Bank")
    source_id = _create_point(client, bank_id, "源").json()["data"]["id"]
    target_id = _create_point(client, bank_id, "目标").json()["data"]["id"]
    assert _create_point(client, bank_id, "重复子节点", source_id).status_code == 201
    assert _create_point(client, bank_id, "重复子节点", target_id).status_code == 201
    merged = client.post(
        f"/api/v1/knowledge-points/{source_id}/merge",
        json={"target_id": target_id},
    )
    assert merged.status_code == 409
    with session_factory() as session:
        source = session.get(KnowledgePoint, source_id)
        assert source.status == "active"
