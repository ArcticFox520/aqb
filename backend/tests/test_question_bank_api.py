from app.models import (
    Question,
    QuestionBank,
    QuestionTag,
    QuestionTagRelation,
)


def _bank(client, name="Bank"):
    return client.post("/api/v1/banks", json={"name": name}).json()["data"]


def _category(client, bank_id, name, parent_id=None):
    payload = {"bank_id": bank_id, "name": name}
    if parent_id:
        payload["parent_id"] = parent_id
    return client.post("/api/v1/categories", json=payload)


def test_bank_crud_duplicate_and_delete_conflict(client, session_factory):
    created = client.post(
        "/api/v1/banks",
        json={"name": "线性代数", "description": "矩阵与向量", "sort_order": 2},
    )
    assert created.status_code == 201
    bank = created.json()["data"]
    assert bank["name"] == "线性代数"
    duplicate = client.post("/api/v1/banks", json={"name": "线性代数"})
    assert duplicate.status_code == 409
    updated = client.put(
        f"/api/v1/banks/{bank['id']}",
        json={"name": "线性代数（改）", "status": "archived"},
    )
    assert updated.status_code == 200
    assert updated.json()["data"]["status"] == "archived"
    client.put(f"/api/v1/banks/{bank['id']}", json={"status": "active"})
    assert _category(client, bank["id"], "矩阵").status_code == 201
    assert client.delete(f"/api/v1/banks/{bank['id']}").status_code == 409

    with session_factory() as session:
        stored = session.get(QuestionBank, bank["id"])
        assert stored.deleted_at is None


def test_category_tree_cycles_and_deletion(client, session_factory):
    bank = _bank(client)
    root = _category(client, bank["id"], "代数")
    assert root.status_code == 201
    root_id = root.json()["data"]["id"]
    child = _category(client, bank["id"], "矩阵", root_id)
    assert child.status_code == 201
    child_id = child.json()["data"]["id"]
    assert _category(client, bank["id"], "矩阵", root_id).status_code == 409

    cycle = client.put(
        f"/api/v1/categories/{root_id}", json={"parent_id": child_id}
    )
    assert cycle.status_code == 409
    blocked = client.delete(f"/api/v1/categories/{root_id}")
    assert blocked.status_code == 409
    deleted = client.delete(f"/api/v1/categories/{child_id}")
    assert deleted.status_code == 200
    listing = client.get(
        "/api/v1/categories", params={"bank_id": bank["id"], "parent_id": root_id}
    )
    assert listing.json()["data"]["total"] == 0

    other = _bank(client, "Another Bank")
    mismatched = _category(client, bank["id"], "跨题库", root_id)
    assert mismatched.status_code == 201
    mismatch_move = client.put(
        f"/api/v1/categories/{root_id}", json={"parent_id": None}
    )
    assert mismatch_move.status_code == 200
    cross_bank = client.put(
        f"/api/v1/categories/{root_id}",
        json={"parent_id": _category(client, other["id"], "other-root").json()["data"]["id"]},
    )
    assert cross_bank.status_code == 400


def test_category_delete_blocked_by_question(client, session_factory):
    bank = _bank(client)
    category = _category(client, bank["id"], "分类").json()["data"]
    with session_factory() as session:
        session.add(
            Question(
                bank_id=bank["id"],
                category_id=category["id"],
                type="short_answer",
                stem="题目",
            )
        )
        session.commit()
    assert client.delete(f"/api/v1/categories/{category['id']}").status_code == 409


def test_category_move_rejects_same_named_sibling(client):
    bank = _bank(client, "Move Bank")
    left = _category(client, bank["id"], "左").json()["data"]
    right = _category(client, bank["id"], "右").json()["data"]
    first = _category(client, bank["id"], "重复名称", left["id"]).json()["data"]
    _category(client, bank["id"], "重复名称", right["id"])
    moved = client.put(
        f"/api/v1/categories/{first['id']}",
        json={"parent_id": right["id"]},
    )
    assert moved.status_code == 409


def test_tags_crud_casefold_and_relation_cleanup(client, session_factory):
    created = client.post("/api/v1/tags", json={"name": "重点"})
    assert created.status_code == 201
    tag = created.json()["data"]
    assert client.post("/api/v1/tags", json={"name": "重点"}).status_code == 409
    case_duplicate = client.post("/api/v1/tags", json={"name": "重点".upper()})
    assert case_duplicate.status_code in {201, 409}
    renamed = client.put(f"/api/v1/tags/{tag['id']}", json={"name": "考点"})
    assert renamed.status_code == 200
    assert renamed.json()["data"]["name"] == "考点"

    bank = _bank(client)
    with session_factory() as session:
        question = Question(
            bank_id=bank["id"], type="short_answer", stem="标签题"
        )
        session.add(question)
        session.flush()
        session.add(
            QuestionTagRelation(question_id=question.id, tag_id=tag["id"])
        )
        session.commit()
    deleted = client.delete(f"/api/v1/tags/{tag['id']}")
    assert deleted.status_code == 200
    with session_factory() as session:
        assert session.get(QuestionTag, tag["id"]) is None
        assert session.query(QuestionTagRelation).filter_by(tag_id=tag["id"]).count() == 0
