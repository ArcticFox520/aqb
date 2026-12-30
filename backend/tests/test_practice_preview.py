def _bank(client):
    return client.post("/api/v1/banks", json={"name": "Preview Bank"}).json()["data"]


def _question(client, bank_id, stem):
    return client.post(
        "/api/v1/questions",
        json={
            "bank_id": bank_id,
            "type": "short_answer",
            "stem": stem,
            "reference_answer": "参考答案",
        },
    ).json()["data"]


def _preview(client, **payload):
    return client.post("/api/v1/practice/preview", json=payload)


def test_practice_preview_counts_available_and_explain_disabled_modes(client):
    bank = _bank(client)
    first = _question(client, bank["id"], "预览一")
    second = _question(client, bank["id"], "预览二")

    random_preview = _preview(client, mode="random", bank_id=bank["id"], count=3)
    assert random_preview.status_code == 200, random_preview.text
    data = random_preview.json()["data"]
    assert data["available"] == 2
    assert data["requested"] == 3
    assert data["enabled"] is False

    sequential = _preview(client, mode="sequential", bank_id=bank["id"], count=2)
    assert sequential.json()["data"]["available"] == 2
    assert sequential.json()["data"]["enabled"] is True

    custom = _preview(
        client,
        mode="custom",
        bank_id=bank["id"],
        question_ids=[first["id"], "missing-question"],
    )
    custom_data = custom.json()["data"]
    assert custom_data["available"] == 1
    assert custom_data["requested"] == 2
    assert custom_data["missing"] == 1
    assert custom_data["enabled"] is False

    for mode, field in (
        ("knowledge", "knowledge_point_ids"),
        ("difficulty", "difficulties"),
        ("type", "types"),
    ):
        missing = _preview(client, mode=mode, bank_id=bank["id"], **{field: []})
        assert missing.status_code == 200, missing.text
        assert missing.json()["data"]["available"] == 0
        assert missing.json()["data"]["enabled"] is False
        assert missing.json()["data"]["reason"]

    wrong = _preview(client, mode="wrong", bank_id=bank["id"])
    favorite = _preview(client, mode="favorite", bank_id=bank["id"])
    assert wrong.json()["data"]["available"] == 0
    assert wrong.json()["data"]["reason"]
    assert favorite.json()["data"]["available"] == 0
    assert favorite.json()["data"]["reason"]
