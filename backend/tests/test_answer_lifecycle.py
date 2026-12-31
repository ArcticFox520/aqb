from app.models import AnswerRecord, GradingResult


def _bank(client):
    return client.post("/api/v1/banks", json={"name": "Answer Bank"}).json()["data"]


def _question(
    client,
    bank_id,
    *,
    stem,
    question_type,
    difficulty="medium",
    score=2.0,
):
    payload = {
        "bank_id": bank_id,
        "type": question_type,
        "stem": stem,
        "difficulty": difficulty,
        "default_score": score,
    }
    if question_type == "single_choice":
        payload.update(
            {
                "options": [{"key": "A", "text": "A"}, {"key": "B", "text": "B"}],
                "answer_json": "A",
            }
        )
    elif question_type == "multiple_choice":
        payload.update(
            {
                "options": [
                    {"key": "A", "text": "A"},
                    {"key": "B", "text": "B"},
                    {"key": "C", "text": "C"},
                ],
                "answer_json": ["A", "B"],
            }
        )
    elif question_type == "true_false":
        payload["answer_json"] = True
    elif question_type == "fill_blank":
        payload["answer_json"] = ["答案一", "答案二"]
    else:
        payload["reference_answer"] = "参考答案"
    response = client.post("/api/v1/questions", json=payload)
    assert response.status_code == 201, response.text
    return response.json()["data"]


def _start(client, bank_id, question_ids):
    response = client.post(
        "/api/v1/practice/start",
        json={"mode": "custom", "bank_id": bank_id, "question_ids": question_ids},
    )
    assert response.status_code == 201, response.text
    return response.json()["data"]


def _answer(client, session_id, question_id, **payload):
    return client.post(
        f"/api/v1/practice/sessions/{session_id}/answer",
        json={"question_id": question_id, **payload},
    )


def test_answer_drafts_submit_rule_grading_and_reanswer_history(client, session_factory):
    bank = _bank(client)
    single = _question(client, bank["id"], stem="单选", question_type="single_choice")
    multiple = _question(
        client, bank["id"], stem="多选", question_type="multiple_choice"
    )
    true_false = _question(
        client, bank["id"], stem="判断", question_type="true_false"
    )
    fill = _question(client, bank["id"], stem="填空", question_type="fill_blank")
    subjective = _question(
        client, bank["id"], stem="简答", question_type="short_answer"
    )
    session = _start(
        client,
        bank["id"],
        [single["id"], multiple["id"], true_false["id"], fill["id"], subjective["id"]],
    )
    session_id = session["id"]

    draft = _answer(
        client,
        session_id,
        single["id"],
        answer_mode="text",
        answer_json="A",
        time_spent_ms=1200,
    )
    assert draft.status_code == 200, draft.text
    assert draft.json()["data"]["status"] == "draft"
    assert draft.json()["data"]["attempt_no"] == 1
    before = client.get(f"/api/v1/practice/sessions/{session_id}").json()["data"]
    assert before["questions"][0]["user"]["answer_json"] == "A"
    assert before["questions"][0]["reveal"] is None

    _answer(client, session_id, multiple["id"], answer_json=["A", "B"])
    _answer(client, session_id, true_false["id"], answer_json=True)
    _answer(client, session_id, fill["id"], answer_json=["答案一", "错误"])
    _answer(client, session_id, subjective["id"], answer_text="我的简答")

    submitted = client.post(f"/api/v1/practice/sessions/{session_id}/submit", json={})
    assert submitted.status_code == 200, submitted.text
    results = {item["question_id"]: item for item in submitted.json()["data"]["results"]}
    assert results[single["id"]]["status"] == "graded"
    assert results[single["id"]]["grading_status"] == "confirmed"
    assert results[single["id"]]["score"] == 2.0
    assert results[multiple["id"]]["score"] == 2.0
    assert results[true_false["id"]]["score"] == 2.0
    assert results[fill["id"]]["score"] == 1.0
    assert results[subjective["id"]]["status"] == "submitted"
    assert results[subjective["id"]]["grading_status"] == "pending"
    assert results[subjective["id"]]["task_id"] is None

    detail = client.get(f"/api/v1/practice/sessions/{session_id}").json()["data"]
    reveal = {item["question_id"]: item["reveal"] for item in detail["questions"]}
    assert reveal[fill["id"]]["answer_json"] == ["答案一", "答案二"]
    assert reveal[fill["id"]]["grading"]["final_score"] == 1.0
    assert reveal[subjective["id"]]["reference_answer"] == "参考答案"
    assert detail["questions"][0]["reveal"]["grading"]["method"] == "rule"

    second = _answer(client, session_id, single["id"], answer_json="B")
    assert second.status_code == 200
    assert second.json()["data"]["attempt_no"] == 2
    with session_factory() as session:
        records = (
            session.query(AnswerRecord)
            .filter_by(session_id=session_id, question_id=single["id"])
            .order_by(AnswerRecord.attempt_no)
            .all()
        )
        assert [record.is_latest for record in records] == [0, 1]
        assert records[0].status == "graded"
        assert records[1].status == "draft"
    resub = client.post(f"/api/v1/practice/sessions/{session_id}/submit", json={})
    assert resub.status_code == 200
    resub_results = {item["question_id"]: item for item in resub.json()["data"]["results"]}
    assert resub_results[single["id"]]["score"] == 0.0
    with session_factory() as session:
        assert session.query(GradingResult).filter_by(question_id=single["id"]).count() == 2


def test_answer_validation_editable_state_and_no_answer_skip(client):
    bank = _bank(client)
    single = _question(client, bank["id"], stem="校验单选", question_type="single_choice")
    true_false = _question(client, bank["id"], stem="校验判断", question_type="true_false")
    session = _start(client, bank["id"], [single["id"], true_false["id"]])
    session_id = session["id"]

    invalid = _answer(client, session_id, single["id"], answer_json="Z")
    assert invalid.status_code == 400
    invalid_bool = _answer(client, session_id, true_false["id"], answer_json="yes")
    assert invalid_bool.status_code == 400

    saved = _answer(client, session_id, single["id"], answer_json="A")
    assert saved.status_code == 200
    edited = _answer(client, session_id, single["id"], answer_json="B")
    assert edited.status_code == 200
    assert edited.json()["data"]["answer_record_id"] == saved.json()["data"]["answer_record_id"]
    empty_submit = client.post(
        f"/api/v1/practice/sessions/{session_id}/submit", json={}
    )
    assert empty_submit.status_code == 200
    assert len(empty_submit.json()["data"]["results"]) == 1
    assert empty_submit.json()["data"]["results"][0]["question_id"] == single["id"]

    finished = client.post(
        f"/api/v1/practice/sessions/{session_id}/finish", json={"auto_submit": False}
    )
    assert finished.status_code == 200
    late = _answer(client, session_id, single["id"], answer_json="A")
    assert late.status_code == 409
    late_submit = client.post(
        f"/api/v1/practice/sessions/{session_id}/submit",
        json={"question_ids": [single["id"]]},
    )
    assert late_submit.status_code == 409
