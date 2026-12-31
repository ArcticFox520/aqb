def _bank(client, name="Favorite Bank"):
    return client.post("/api/v1/banks", json={"name": name}).json()["data"]


def _tag(client, name="重点"):
    return client.post("/api/v1/tags", json={"name": name}).json()["data"]


def _question(client, bank_id, *, stem="收藏题目", tag_ids=None):
    payload = {
        "bank_id": bank_id,
        "type": "single_choice",
        "stem": stem,
        "options": [{"key": "A", "text": "A"}, {"key": "B", "text": "B"}],
        "answer_json": "A",
        "default_score": 5,
    }
    if tag_ids:
        payload["tag_ids"] = tag_ids
    response = client.post("/api/v1/questions", json=payload)
    assert response.status_code == 201, response.text
    return response.json()["data"]


def test_add_list_note_and_delete_favorite(client):
    bank = _bank(client)
    tag = _tag(client)
    question = _question(client, bank["id"], tag_ids=[tag["id"]])
    created = client.post(
        "/api/v1/favorites",
        json={"question_id": question["id"], "note": "考前复习"},
    )
    assert created.status_code == 201, created.text
    favorite = created.json()["data"]
    assert favorite["question_id"] == question["id"]
    assert favorite["note"] == "考前复习"
    assert favorite["question"]["stem"] == "收藏题目"
    assert client.post(
        "/api/v1/favorites", json={"question_id": question["id"]}
    ).status_code == 409

    listing = client.get("/api/v1/favorites").json()["data"]
    assert listing["total"] == 1
    assert listing["items"][0]["id"] == favorite["id"]
    by_tag = client.get(
        "/api/v1/favorites", params={"tag_id": tag["id"]}
    ).json()["data"]
    assert by_tag["total"] == 1
    by_question = client.get(
        "/api/v1/favorites", params={"question_id": question["id"]}
    ).json()["data"]
    assert by_question["total"] == 1
    assert client.get(
        "/api/v1/favorites", params={"question_id": "missing"}
    ).json()["data"]["total"] == 0

    patched = client.patch(
        f"/api/v1/favorites/{favorite['id']}", json={"note": "看错题"}
    )
    assert patched.status_code == 200
    assert patched.json()["data"]["note"] == "看错题"
    assert client.delete(f"/api/v1/favorites/{favorite['id']}").status_code == 200
    assert client.get("/api/v1/favorites").json()["data"]["total"] == 0

    assert client.post(
        "/api/v1/favorites", json={"question_id": "missing"}
    ).status_code == 404
    archived = _question(client, bank["id"], stem="归档收藏题")
    assert client.delete(f"/api/v1/questions/{archived['id']}").status_code == 200
    assert client.post(
        "/api/v1/favorites", json={"question_id": archived["id"]}
    ).status_code in {400, 404, 409}


def test_favorite_mode_practice_uses_real_favorites(client):
    bank = _bank(client)
    question = _question(client, bank["id"], stem="收藏练习题目")
    preview = client.post(
        "/api/v1/practice/preview",
        json={"mode": "favorite", "bank_id": bank["id"], "count": 1},
    ).json()["data"]
    assert preview["available"] == 0
    assert preview["enabled"] is False
    client.post("/api/v1/favorites", json={"question_id": question["id"]})
    preview = client.post(
        "/api/v1/practice/preview",
        json={"mode": "favorite", "bank_id": bank["id"], "count": 1},
    ).json()["data"]
    assert preview["available"] == 1
    assert preview["enabled"] is True
    started = client.post(
        "/api/v1/practice/start",
        json={"mode": "favorite", "bank_id": bank["id"], "count": 1},
    )
    assert started.status_code == 201
    assert started.json()["data"]["questions"][0]["question_id"] == question["id"]
