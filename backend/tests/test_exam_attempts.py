from fake_openai import FakeOpenAI, json_content

from app.db.base import now_ms
from app.models import (
    AiTask,
    AnswerRecord,
    ExamRecord,
    GradingResult,
    PracticeSession,
)
from app.workers.handlers import build_default_registry
from app.workers.runner import TaskWorker


def _worker(session_factory, settings):
    return TaskWorker(
        session_factory,
        build_default_registry(settings),
        settings,
        worker_id="exam-attempt-worker",
    )


def _bank(client, name="Exam Attempt Bank"):
    return client.post("/api/v1/banks", json={"name": name}).json()["data"]


def _question(client, bank_id, *, stem, question_type="single_choice"):
    payload = {
        "bank_id": bank_id,
        "type": question_type,
        "stem": stem,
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
    response = client.post("/api/v1/questions", json=payload)
    assert response.status_code == 201, response.text
    return response.json()["data"]


def _paper(client, question_scores, *, title="模拟考试", duration=60, publish=True):
    return client.post(
        "/api/v1/exams",
        json={
            "title": title,
            "publish": publish,
            "duration_minutes": duration,
            "total_score": sum(score for _question_data, score in question_scores),
            "questions": [
                {"question_id": item["id"], "score": score}
                for item, score in question_scores
            ],
        },
    )


def _configure(client, fake):
    provider = client.post(
        "/api/v1/ai/providers",
        json={
            "name": "Exam Attempt Provider",
            "base_url": fake.base_url,
            "api_key": "sk-exam-1234",
            "max_retries": 0,
        },
    ).json()["data"]
    model = client.post(
        "/api/v1/ai/models",
        json={
            "provider_id": provider["id"],
            "model_name": "exam-model",
            "capabilities": {"json_mode": {"supported": True}},
        },
    ).json()["data"]
    assert client.put(
        "/api/v1/ai/bindings",
        json={"bindings": {"text_grading": model["id"]}},
    ).status_code == 200


def _payload(score=3):
    return {
        "raw_score": score,
        "max_score": 5,
        "scoring_points": [{"point": "步骤", "score": score, "reason": "ok"}],
        "reason": "理由",
        "loss_reason": "失分",
        "reference_answer": "参考答案",
        "suggestions": "建议",
        "confidence": 0.8,
    }


def test_exam_start_answer_save_and_reveal_gate(client):
    bank = _bank(client)
    question = _question(client, bank["id"], stem="开始考试题")
    created = _paper(client, [(question, 5)])
    assert created.status_code == 201, created.text
    paper_id = created.json()["data"]["id"]
    started = client.post(f"/api/v1/exams/{paper_id}/start", json={})
    assert started.status_code == 201, started.text
    data = started.json()["data"]
    assert data["exam_record_id"]
    assert data["session_id"]
    assert data["duration_minutes"] == 60
    assert data["total_score"] == 5
    assert data["started_at"] < data["deadline_at"]
    assert data["questions"][0]["stem"] == "开始考试题"
    assert "answer_json" not in data["questions"][0]
    session = client.get(f"/api/v1/practice/sessions/{data['session_id']}").json()["data"]
    assert session["session_type"] == "exam"
    assert session["questions"][0]["reveal"] is None
    assert session["questions"][0]["user"]["answer_record_id"] is None

    saved = client.post(
        f"/api/v1/practice/sessions/{data['session_id']}/answer",
        json={"question_id": question["id"], "answer_json": "A"},
    )
    assert saved.status_code == 200, saved.text
    detail = client.get(
        f"/api/v1/practice/sessions/{data['session_id']}"
    ).json()["data"]
    assert detail["questions"][0]["reveal"] is None
    assert client.post(
        f"/api/v1/practice/sessions/{data['session_id']}/submit", json={}
    ).status_code == 409
    assert client.post(
        f"/api/v1/practice/sessions/{data['session_id']}/finish",
        json={"auto_submit": False},
    ).status_code == 409
    assert client.post(
        f"/api/v1/practice/sessions/{data['session_id']}/pause", json={}
    ).status_code == 409


def test_exam_submit_uses_saved_drafts_and_scores_unanswered_zero(
    client, session_factory, settings
):
    bank = _bank(client)
    answered_objective = _question(client, bank["id"], stem="已答客观")
    answered_subjective = _question(
        client, bank["id"], stem="已答主观", question_type="short_answer"
    )
    empty_objective = _question(client, bank["id"], stem="未答客观")
    empty_subjective = _question(
        client, bank["id"], stem="未答主观", question_type="short_answer"
    )
    created = _paper(
        client,
        [
            (answered_objective, 5),
            (answered_subjective, 5),
            (empty_objective, 5),
            (empty_subjective, 5),
        ],
    )
    assert created.status_code == 201
    paper_id = created.json()["data"]["id"]
    started = client.post(f"/api/v1/exams/{paper_id}/start", json={}).json()["data"]
    session_id = started["session_id"]
    assert client.post(
        f"/api/v1/practice/sessions/{session_id}/answer",
        json={"question_id": answered_objective["id"], "answer_json": "A"},
    ).status_code == 200
    assert client.post(
        f"/api/v1/practice/sessions/{session_id}/answer",
        json={
            "question_id": answered_subjective["id"],
            "answer_text": "我的主观答案",
        },
    ).status_code == 200
    with FakeOpenAI(lambda body: json_content(_payload(score=4))) as fake:
        _configure(client, fake)
        submitted = client.post(
            f"/api/v1/exams/{paper_id}/submit", json={"exam_record_id": started["exam_record_id"]}
        )
        assert submitted.status_code == 202, submitted.text
        assert submitted.json()["data"]["has_tasks"] is True
        assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session_db:
        record = session_db.get(ExamRecord, started["exam_record_id"])
        practice = session_db.get(PracticeSession, session_id)
        answers = session_db.query(AnswerRecord).filter_by(session_id=session_id).all()
        gradings = session_db.query(GradingResult).all()
        ai_tasks = session_db.query(AiTask).filter_by(
            task_type="text_grading"
        ).all()
    assert record.status == "submitted"
    assert record.submit_reason == "manual"
    assert practice.status == "finished"
    assert len(answers) == 4
    assert len(ai_tasks) == 1
    by_question = {
        item.question_id: item
        for item in answers
    }
    for empty in (empty_objective, empty_subjective):
        answer = by_question[empty["id"]]
        assert answer.answer_json is None
        assert answer.answer_text is None
        grading = next(
            item for item in gradings if item.answer_record_id == answer.id
        )
        assert grading.method == "rule"
        assert grading.status == "confirmed"
        assert grading.final_score == 0
        assert grading.max_score == 5
    objective_answer = by_question[answered_objective["id"]]
    objective_grading = next(
        item for item in gradings if item.answer_record_id == objective_answer.id
    )
    assert objective_grading.method == "rule"
    assert objective_grading.final_score == 5
    subjective_answer = by_question[answered_subjective["id"]]
    subjective_grading = next(
        item for item in gradings if item.answer_record_id == subjective_answer.id
    )
    assert subjective_grading.method == "ai"
    assert subjective_grading.status == "pending_confirmation"
    assert subjective_grading.final_score is None


def test_exam_rule_score_uses_exam_question_score(client):
    bank = _bank(client)
    question = _question(client, bank["id"], stem="试卷分值题")
    created = _paper(client, [(question, 3)])
    assert created.status_code == 201
    paper_id = created.json()["data"]["id"]
    started = client.post(f"/api/v1/exams/{paper_id}/start", json={}).json()["data"]
    assert client.post(
        f"/api/v1/practice/sessions/{started['session_id']}/answer",
        json={"question_id": question["id"], "answer_json": "A"},
    ).status_code == 200
    submitted = client.post(
        f"/api/v1/exams/{paper_id}/submit",
        json={"exam_record_id": started["exam_record_id"]},
    )
    assert submitted.status_code == 200, submitted.text
    with__ = client.get(
        f"/api/v1/exams/{paper_id}/result",
        params={"exam_record_id": started["exam_record_id"]},
    )
    assert with__.status_code == 200, with__.text
    data = with__.json()["data"]
    assert data["max_score"] == 3
    assert data["questions"][0]["current_grading"]["max_score"] == 3
    assert data["questions"][0]["current_grading"]["final_score"] == 3


def test_exam_result_and_multiple_attempts(client, session_factory, settings):
    bank = _bank(client)
    objective = _question(client, bank["id"], stem="多尝试客观")
    subjective = _question(
        client, bank["id"], stem="多尝试主观", question_type="short_answer"
    )
    created = _paper(client, [(objective, 5), (subjective, 5)])
    paper_id = created.json()["data"]["id"]
    first = client.post(f"/api/v1/exams/{paper_id}/start", json={}).json()["data"]
    in_progress = client.get(
        f"/api/v1/exams/{paper_id}/result",
        params={"exam_record_id": first["exam_record_id"]},
    )
    assert in_progress.status_code == 409
    assert client.post(
        f"/api/v1/practice/sessions/{first['session_id']}/answer",
        json={"question_id": objective["id"], "answer_json": "A"},
    ).status_code == 200
    assert client.post(
        f"/api/v1/practice/sessions/{first['session_id']}/answer",
        json={"question_id": subjective["id"], "answer_text": "答案"},
    ).status_code == 200
    with FakeOpenAI(lambda body: json_content(_payload(score=3))) as fake:
        _configure(client, fake)
        submitted = client.post(
            f"/api/v1/exams/{paper_id}/submit",
            json={"exam_record_id": first["exam_record_id"]},
        )
        assert submitted.status_code == 202
        assert _worker(session_factory, settings).run_once() is True
    result = client.get(
        f"/api/v1/exams/{paper_id}/result",
        params={"exam_record_id": first["exam_record_id"]},
    )
    assert result.status_code == 200
    data = result.json()["data"]
    assert data["formal"] is False
    assert data["exam_record_id"] == first["exam_record_id"]
    assert data["max_score"] == 10
    assert len(data["questions"]) == 2
    assert data["questions"][0]["current_grading"]["status"] == "confirmed"
    assert data["questions"][1]["current_grading"]["status"] == "pending_confirmation"
    assert data["questions"][0]["reference_answer"] is not None or data["questions"][0]["snapshot"]

    second = client.post(f"/api/v1/exams/{paper_id}/start", json={}).json()["data"]
    assert second["exam_record_id"] != first["exam_record_id"]
    records = client.get(f"/api/v1/exams/{paper_id}/records").json()["data"]
    assert records["total"] == 2
    assert client.get(f"/api/v1/exams/{paper_id}/result").status_code == 409
    second_result = client.get(
        f"/api/v1/exams/{paper_id}/result",
        params={"exam_record_id": second["exam_record_id"]},
    )
    assert second_result.status_code == 409
    first_again = client.get(
        f"/api/v1/exams/{paper_id}/result",
        params={"exam_record_id": first["exam_record_id"]},
    ).json()["data"]
    assert first_again["exam_record_id"] == first["exam_record_id"]


def test_exam_accepts_answers_before_deadline_only(client, session_factory):
    bank = _bank(client)
    question = _question(client, bank["id"], stem="截止时间题")
    created = _paper(client, [(question, 5)])
    paper_id = created.json()["data"]["id"]
    started = client.post(f"/api/v1/exams/{paper_id}/start", json={}).json()["data"]
    with session_factory() as session_db:
        record = session_db.get(ExamRecord, started["exam_record_id"])
        record.deadline_at = now_ms() - 1
        session_db.commit()
    late = client.post(
        f"/api/v1/practice/sessions/{started['session_id']}/answer",
        json={"question_id": question["id"], "answer_json": "A"},
    )
    assert late.status_code == 409
    submitted = client.post(
        f"/api/v1/exams/{paper_id}/submit",
        json={"exam_record_id": started["exam_record_id"]},
    )
    assert submitted.status_code in {200, 202}
    with session_factory() as session_db:
        record = session_db.get(ExamRecord, started["exam_record_id"])
        assert record.status == "confirmed"
        assert record.submit_reason == "timeout"
