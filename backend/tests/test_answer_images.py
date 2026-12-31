import io

from PIL import Image


def _png(color="white", size=(200, 100)) -> bytes:
    image = Image.new("RGB", size, color)
    buffer = io.BytesIO()
    image.save(buffer, format="PNG")
    return buffer.getvalue()


def _bank(client):
    return client.post("/api/v1/banks", json={"name": "Image Bank"}).json()["data"]


def _question(client, bank_id):
    return client.post(
        "/api/v1/questions",
        json={
            "bank_id": bank_id,
            "type": "short_answer",
            "stem": "图片作答题目",
            "reference_answer": "参考答案",
            "default_score": 5,
        },
    ).json()["data"]


def _session(client, bank_id, question_id):
    response = client.post(
        "/api/v1/practice/start",
        json={
            "mode": "custom",
            "bank_id": bank_id,
            "question_ids": [question_id],
        },
    )
    assert response.status_code == 201
    return response.json()["data"]


def _answer(client, session_id, question_id):
    response = client.post(
        f"/api/v1/practice/sessions/{session_id}/answer",
        json={
            "question_id": question_id,
            "answer_mode": "image",
            "answer_text": "",
        },
    )
    assert response.status_code == 200, response.text
    return response.json()["data"]["answer_record_id"]


def _upload(client, answer_id, files):
    return client.post(
        f"/api/v1/answers/{answer_id}/attachments",
        files=[
            ("files", (name, content, mime))
            for name, content, mime in files
        ],
    )


def test_answer_images_upload_process_reorder_delete_and_detail(client):
    bank = _bank(client)
    question = _question(client, bank["id"])
    session = _session(client, bank["id"], question["id"])
    answer_id = _answer(client, session["id"], question["id"])
    first_png = _png("white")
    second_png = _png("black")
    uploaded = _upload(
        client,
        answer_id,
        [
            ("first.png", first_png, "image/png"),
            ("second.png", second_png, "image/png"),
        ],
    )
    assert uploaded.status_code == 201, uploaded.text
    attachments = uploaded.json()["data"]
    assert [item["original_filename"] for item in attachments] == [
        "first.png",
        "second.png",
    ]
    assert [item["sort_order"] for item in attachments] == [0, 1]
    first_id, second_id = attachments[0]["id"], attachments[1]["id"]

    original = client.get(
        f"/api/v1/answers/{answer_id}/attachments/{first_id}/file",
        params={"variant": "original"},
    )
    assert original.status_code == 200
    assert original.content == first_png

    processed = client.put(
        f"/api/v1/answers/{answer_id}/attachments/{first_id}",
        json={
            "rotation_degrees": 90,
            "crop": {"x": 0, "y": 0, "w": 100, "h": 50},
            "compress": {"max_side": 80, "quality": 70},
        },
    )
    assert processed.status_code == 200, processed.text
    first = processed.json()["data"]
    assert first["rotation_degrees"] == 90
    assert first["crop_json"] == {"x": 0, "y": 0, "w": 100, "h": 50}
    assert first["processed_relative_path"]
    after_original = client.get(
        f"/api/v1/answers/{answer_id}/attachments/{first_id}/file",
        params={"variant": "original"},
    )
    assert after_original.content == first_png
    after_processed = client.get(
        f"/api/v1/answers/{answer_id}/attachments/{first_id}/file",
        params={"variant": "processed"},
    )
    assert after_processed.status_code == 200
    assert after_processed.content != first_png

    reordered = client.put(
        f"/api/v1/answers/{answer_id}/attachments/reorder",
        json={"attachment_ids": [second_id, first_id]},
    )
    assert reordered.status_code == 200, reordered.text
    detail = client.get(f"/api/v1/answers/{answer_id}")
    assert detail.status_code == 200
    data = detail.json()["data"]
    assert [item["id"] for item in data["attachments"]] == [second_id, first_id]
    assert data["answer"]["answer_mode"] == "image"

    deleted = client.delete(f"/api/v1/answers/{answer_id}/attachments/{second_id}")
    assert deleted.status_code == 200
    detail = client.get(f"/api/v1/answers/{answer_id}").json()["data"]
    assert [item["id"] for item in detail["attachments"]] == [first_id]


def test_answer_images_validation_and_draft_only(client):
    bank = _bank(client)
    question = _question(client, bank["id"])
    session = _session(client, bank["id"], question["id"])
    answer_id = _answer(client, session["id"], question["id"])

    invalid = _upload(client, answer_id, [("bad.png", b"not-an-image", "image/png")])
    assert invalid.status_code in {400, 415}
    wrong_type = _upload(client, answer_id, [("note.txt", b"text", "text/plain")])
    assert wrong_type.status_code in {400, 415}

    uploaded = _upload(client, answer_id, [("first.png", _png(), "image/png")])
    assert uploaded.status_code == 201
    attachment_id = uploaded.json()["data"][0]["id"]
    submitted = client.post(
        f"/api/v1/practice/sessions/{session['id']}/submit",
        json={"question_ids": [question["id"]]},
    )
    assert submitted.status_code == 200
    blocked_upload = _upload(client, answer_id, [("second.png", _png(), "image/png")])
    assert blocked_upload.status_code == 409
    blocked_update = client.put(
        f"/api/v1/answers/{answer_id}/attachments/{attachment_id}",
        json={"rotation_degrees": 90},
    )
    assert blocked_update.status_code == 409
    blocked_delete = client.delete(
        f"/api/v1/answers/{answer_id}/attachments/{attachment_id}"
    )
    assert blocked_delete.status_code == 409
