import json
import time
from datetime import datetime, timedelta
from zoneinfo import ZoneInfo

from fake_openai import FakeOpenAI, json_content

from app.db.base import now_ms
from app.models import (
    AnswerRecord,
    ExamRecord,
    GradingResult,
    LearningDailyStat,
    ReviewRecord,
    WrongQuestion,
)
from app.services import exam_service
from app.workers.handlers import build_default_registry
from app.workers.runner import TaskWorker


def _worker(session_factory, settings):
    return TaskWorker(
        session_factory,
        build_default_registry(settings),
        settings,
        worker_id="exam-confirmation-worker",
    )


def _bank(client, name="Exam Confirm Bank"):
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


def _paper(client, question_scores, *, duration=60):
    return client.post(
        "/api/v1/exams",
        json={
            "title": "确认门禁考试",
            "publish": True,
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
            "name": "Exam Confirm Provider",
            "base_url": fake.base_url,
            "api_key": "sk-exam-confirm-1234",
            "max_retries": 0,
        },
    ).json()["data"]
    model = client.post(
        "/api/v1/ai/models",
        json={
            "provider_id": provider["id"],
            "model_name": "exam-confirm-model",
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


def _start(client, paper_id):
    response = client.post(f"/api/v1/exams/{paper_id}/start", json={})
    assert response.status_code == 201, response.text
    return response.json()["data"]


def _answer(client, session_id, question_id, **payload):
    return client.post(
        f"/api/v1/practice/sessions/{session_id}/answer",
        json={"question_id": question_id, **payload},
    )


def _submit(client, paper_id, exam_record_id):
    return client.post(
        f"/api/v1/exams/{paper_id}/submit",
        json={"exam_record_id": exam_record_id},
    )


def _overview(client):
    response = client.get("/api/v1/statistics/overview")
    assert response.status_code == 200, response.text
    return response.json()["data"]


def test_exam_stays_submitted_until_all_current_results_confirmed(
    client, session_factory, settings
):
    bank = _bank(client)
    objective = _question(client, bank["id"], stem="门禁客观")
    subjective = _question(
        client, bank["id"], stem="门禁主观", question_type="short_answer"
    )
    paper_id = _paper(client, [(objective, 5), (subjective, 5)]).json()["data"]["id"]
    started = _start(client, paper_id)
    assert _answer(
        client, started["session_id"], objective["id"], answer_json="A"
    ).status_code == 200
    assert _answer(
        client, started["session_id"], subjective["id"], answer_text="我的主观答案"
    ).status_code == 200
    with FakeOpenAI(lambda body: json_content(_payload(score=3))) as fake:
        _configure(client, fake)
        assert _submit(client, paper_id, started["exam_record_id"]).status_code == 202
        assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session_db:
        record = session_db.get(ExamRecord, started["exam_record_id"])
        assert record.status == "submitted"
        assert record.raw_score == 8
        grading = (
            session_db.query(GradingResult)
            .filter_by(question_id=subjective["id"])
            .one()
        )
    result = client.get(
        f"/api/v1/exams/{paper_id}/result",
        params={"exam_record_id": started["exam_record_id"]},
    ).json()["data"]
    assert result["formal"] is False
    assert result["confirmed_score"] == 5
    assert result["raw_score"] == 8
    confirmed = client.post(f"/api/v1/grading/{grading.id}/confirm")
    assert confirmed.status_code == 200, confirmed.text
    with session_factory() as session_db:
        record = session_db.get(ExamRecord, started["exam_record_id"])
        assert record.status == "confirmed"
        assert record.confirmed_score == 8
        assert record.confirmed_at is not None
    result = client.get(
        f"/api/v1/exams/{paper_id}/result",
        params={"exam_record_id": started["exam_record_id"]},
    ).json()["data"]
    assert result["formal"] is True
    assert result["confirmed_score"] == 8
    assert _overview(client)["confirmed_exam_count"] == 1


def test_exam_adjust_updates_confirmed_score_once(
    client, session_factory, settings
):
    assert client.put(
        "/api/v1/settings", json={"settings": {"review.include_exams": True}}
    ).status_code == 200
    bank = _bank(client)
    question = _question(client, bank["id"], stem="考试改分")
    paper_id = _paper(client, [(question, 5)]).json()["data"]["id"]
    started = _start(client, paper_id)
    assert _answer(
        client, started["session_id"], question["id"], answer_json="B"
    ).status_code == 200
    assert _submit(client, paper_id, started["exam_record_id"]).status_code == 200
    with session_factory() as session_db:
        record = session_db.get(ExamRecord, started["exam_record_id"])
        assert record.status == "confirmed"
        assert record.confirmed_score == 0
        grading = session_db.query(GradingResult).one()
        assert session_db.query(WrongQuestion).one().wrong_count == 1
        assert session_db.query(ReviewRecord).one().last_quality == 1
        wrong_id = session_db.query(WrongQuestion).one().id
        review_id = session_db.query(ReviewRecord).one().id
    adjusted = client.post(
        f"/api/v1/grading/{grading.id}/adjust",
        json={"score": 3, "reason": "复核"},
    )
    assert adjusted.status_code == 200, adjusted.text
    with session_factory() as session_db:
        record = session_db.get(ExamRecord, started["exam_record_id"])
        assert record.status == "confirmed"
        assert record.confirmed_score == 3
        assert session_db.query(WrongQuestion).one().id == wrong_id
        assert session_db.query(WrongQuestion).one().wrong_count == 1
        assert session_db.query(ReviewRecord).one().id == review_id
    overview = _overview(client)
    assert overview["confirmed_exam_count"] == 1
    assert overview["exam_score_rate"] == 0.6


def test_exam_timeout_auto_submits_saved_drafts_and_rejects_late_saves(
    client, session_factory, settings
):
    bank = _bank(client)
    objective = _question(client, bank["id"], stem="超时客观")
    subjective = _question(
        client, bank["id"], stem="超时主观", question_type="short_answer"
    )
    paper_id = _paper(client, [(objective, 5), (subjective, 5)]).json()["data"]["id"]
    started = _start(client, paper_id)
    assert _answer(
        client, started["session_id"], objective["id"], answer_json="A"
    ).status_code == 200
    assert _answer(
        client, started["session_id"], subjective["id"], answer_text="按时答案"
    ).status_code == 200
    with FakeOpenAI(lambda body: json_content(_payload(score=3))) as fake:
        _configure(client, fake)
        with session_factory() as session_db:
            record = session_db.get(ExamRecord, started["exam_record_id"])
            record.deadline_at = now_ms() - 1
            session_db.commit()
        late = _answer(
            client, started["session_id"], objective["id"], answer_json="B"
        )
        assert late.status_code == 409
        assert exam_service.sweep_expired_exams(session_factory, settings) == 1
        assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session_db:
        record = session_db.get(ExamRecord, started["exam_record_id"])
        assert record.status == "submitted"
        assert record.submit_reason == "timeout"
    result = client.get(
        f"/api/v1/exams/{paper_id}/result",
        params={"exam_record_id": started["exam_record_id"]},
    ).json()["data"]
    objective_result = result["questions"][0]
    assert objective_result["current_grading"]["final_score"] == 5
    subjective_result = result["questions"][1]
    assert subjective_result["current_grading"]["status"] == "pending_confirmation"


def test_exam_auto_submit_disabled_allows_manual_submit(
    client, session_factory, settings
):
    assert client.put(
        "/api/v1/settings", json={"settings": {"exam.auto_submit_on_timeout": False}}
    ).status_code == 200
    bank = _bank(client)
    question = _question(client, bank["id"], stem="手动超时")
    paper_id = _paper(client, [(question, 5)]).json()["data"]["id"]
    started = _start(client, paper_id)
    assert _answer(
        client, started["session_id"], question["id"], answer_json="A"
    ).status_code == 200
    with session_factory() as session_db:
        record = session_db.get(ExamRecord, started["exam_record_id"])
        record.deadline_at = now_ms() - 1
        session_db.commit()
    assert exam_service.sweep_expired_exams(session_factory, settings) == 0
    with session_factory() as session_db:
        assert session_db.get(ExamRecord, started["exam_record_id"]).status == "in_progress"
    assert client.post(
        f"/api/v1/exams/{paper_id}/submit",
        json={"exam_record_id": started["exam_record_id"]},
    ).status_code == 200
    with session_factory() as session_db:
        record = session_db.get(ExamRecord, started["exam_record_id"])
        assert record.status == "confirmed"
        assert record.submit_reason == "timeout"


def test_ai_grading_max_score_uses_exam_question_score(
    client, session_factory, settings
):
    bank = _bank(client)
    question = _question(
        client, bank["id"], stem="AI 满分按试卷", question_type="short_answer"
    )
    paper_id = _paper(client, [(question, 3)]).json()["data"]["id"]
    started = _start(client, paper_id)
    assert _answer(
        client, started["session_id"], question["id"], answer_text="答案"
    ).status_code == 200
    with FakeOpenAI(lambda body: json_content(_payload(score=3))) as fake:
        _configure(client, fake)
        assert _submit(client, paper_id, started["exam_record_id"]).status_code == 202
        assert _worker(session_factory, settings).run_once() is True
    with session_factory() as session_db:
        grading = session_db.query(GradingResult).one()
        assert grading.method == "ai"
        assert grading.max_score == 3
        assert grading.raw_score == 3


def test_ai_grading_prompt_uses_exam_score_not_question_default(
    client, session_factory, settings
):
    bank = _bank(client)
    question = _question(
        client, bank["id"], stem="AI 提示满分按试卷", question_type="short_answer"
    )
    paper_id = _paper(client, [(question, 3)]).json()["data"]["id"]
    started = _start(client, paper_id)
    assert _answer(
        client, started["session_id"], question["id"], answer_text="答案"
    ).status_code == 200
    with FakeOpenAI(lambda body: json_content(_payload(score=4))) as fake:
        _configure(client, fake)
        assert _submit(client, paper_id, started["exam_record_id"]).status_code == 202
        assert _worker(session_factory, settings).run_once() is True
        prompt = json.dumps(fake.requests[-1]["payload"], ensure_ascii=False)
    assert "题目满分是 3.0 分" in prompt
    assert "题目满分是 5 分" not in prompt
    with session_factory() as session_db:
        assert session_db.query(GradingResult).count() == 0
        answer = session_db.query(AnswerRecord).filter_by(question_id=question["id"]).one()
        assert answer.status == "grading_failed"


def test_exam_raw_score_tracks_pending_reject_and_regrade(
    client, session_factory, settings
):
    bank = _bank(client)
    objective = _question(client, bank["id"], stem="原始分客观")
    subjective = _question(
        client, bank["id"], stem="原始分主观", question_type="short_answer"
    )
    paper_id = _paper(client, [(objective, 5), (subjective, 5)]).json()["data"]["id"]
    started = _start(client, paper_id)
    assert _answer(
        client, started["session_id"], objective["id"], answer_json="A"
    ).status_code == 200
    assert _answer(
        client, started["session_id"], subjective["id"], answer_text="答案"
    ).status_code == 200
    with FakeOpenAI(lambda body: json_content(_payload(score=3))) as fake:
        _configure(client, fake)
        assert _submit(client, paper_id, started["exam_record_id"]).status_code == 202
        assert _worker(session_factory, settings).run_once() is True
        with session_factory() as session_db:
            record = session_db.get(ExamRecord, started["exam_record_id"])
            assert record.raw_score == 8
            grading = (
                session_db.query(GradingResult)
                .filter_by(question_id=subjective["id"])
                .one()
            )
        rejected = client.post(
            f"/api/v1/grading/{grading.id}/reject", json={"reason": "需要重判"}
        )
        assert rejected.status_code == 200, rejected.text
        with session_factory() as session_db:
            record = session_db.get(ExamRecord, started["exam_record_id"])
            assert record.raw_score == 8
            assert record.confirmed_score == 5
        regraded = client.post(f"/api/v1/grading/{grading.id}/regrade")
        assert regraded.status_code == 202, regraded.text
        with session_factory() as session_db:
            record = session_db.get(ExamRecord, started["exam_record_id"])
            assert record.raw_score == 5
            assert record.status == "submitted"
        assert _worker(session_factory, settings).run_once() is True
        with session_factory() as session_db:
            record = session_db.get(ExamRecord, started["exam_record_id"])
            assert record.raw_score == 8
            assert record.status == "submitted"


def test_objective_only_exam_submission_refreshes_daily_cache(
    client, session_factory, settings
):
    bank = _bank(client)
    question = _question(client, bank["id"], stem="纯客观缓存")
    paper_id = _paper(client, [(question, 5)]).json()["data"]["id"]
    started = _start(client, paper_id)
    assert _answer(
        client, started["session_id"], question["id"], answer_json="A"
    ).status_code == 200
    time.sleep(0.02)
    assert _submit(client, paper_id, started["exam_record_id"]).status_code == 200
    with session_factory() as session_db:
        row = (
            session_db.query(LearningDailyStat)
            .filter(LearningDailyStat.exam_count > 0)
            .one()
        )
        assert row.exam_count == 1
        assert row.study_duration_ms > 0
    trends = client.get("/api/v1/statistics/trends").json()["data"]
    assert sum(item["exams"] for item in trends["daily"]) == 1


def test_exam_confirmation_refreshes_confirmed_date_across_midnight(
    client, session_factory, settings
):
    bank = _bank(client)
    question = _question(
        client, bank["id"], stem="跨日确认", question_type="short_answer"
    )
    paper_id = _paper(client, [(question, 5)]).json()["data"]["id"]
    started = _start(client, paper_id)
    assert _answer(
        client, started["session_id"], question["id"], answer_text="跨日答案"
    ).status_code == 200
    with FakeOpenAI(lambda body: json_content(_payload(score=3))) as fake:
        _configure(client, fake)
        assert _submit(client, paper_id, started["exam_record_id"]).status_code == 202
        assert _worker(session_factory, settings).run_once() is True
        with session_factory() as session_db:
            answer = (
                session_db.query(AnswerRecord)
                .filter_by(question_id=question["id"])
                .one()
            )
            answer.submitted_at = now_ms() - 86400000
            session_db.commit()
            grading = session_db.query(GradingResult).one()
        confirmed = client.post(f"/api/v1/grading/{grading.id}/confirm")
        assert confirmed.status_code == 200, confirmed.text
    tz = ZoneInfo("Asia/Shanghai")
    today = datetime.now(tz).date().isoformat()
    yesterday = (datetime.now(tz).date() - timedelta(days=1)).isoformat()
    with session_factory() as session_db:
        row = session_db.query(LearningDailyStat).filter_by(stat_date=today).one()
        assert row.exam_count == 1
        expected = session_db.query(LearningDailyStat).filter_by(
            stat_date=yesterday
        ).one_or_none()
        assert expected is not None


def test_manual_exam_submit_rejects_objective_image_without_structured_answer(
    client, session_factory, settings
):
    bank = _bank(client)
    question = _question(client, bank["id"], stem="客观图片门禁")
    paper_id = _paper(client, [(question, 5)]).json()["data"]["id"]
    started = _start(client, paper_id)
    saved = _answer(
        client,
        started["session_id"],
        question["id"],
        answer_mode="image",
        answer_text="图片答案",
    )
    assert saved.status_code == 200, saved.text
    submitted = _submit(client, paper_id, started["exam_record_id"])
    assert submitted.status_code == 400, submitted.text
    assert submitted.json()["data"]["question_ids"] == [question["id"]]
    with session_factory() as session_db:
        assert (
            session_db.get(ExamRecord, started["exam_record_id"]).status
            == "in_progress"
        )
        record = session_db.get(ExamRecord, started["exam_record_id"])
        record.deadline_at = now_ms() - 1
        session_db.commit()
    assert exam_service.sweep_expired_exams(session_factory, settings) == 1
    with session_factory() as session_db:
        record = session_db.get(ExamRecord, started["exam_record_id"])
        assert record.status == "confirmed"
        assert record.confirmed_score == 0


def test_linked_has_real_wrong_review_stats_and_exam(
    client, session_factory, settings
):
    assert client.put(
        "/api/v1/settings", json={"settings": {"review.include_exams": True}}
    ).status_code == 200
    bank = _bank(client)
    objective = _question(client, bank["id"], stem="联动考试客观")
    subjective = _question(
        client, bank["id"], stem="联动考试主观", question_type="short_answer"
    )
    paper_id = _paper(client, [(objective, 5), (subjective, 5)]).json()["data"]["id"]
    started = _start(client, paper_id)
    assert _answer(
        client, started["session_id"], objective["id"], answer_json="B"
    ).status_code == 200
    assert _answer(
        client, started["session_id"], subjective["id"], answer_text="答案"
    ).status_code == 200
    with FakeOpenAI(lambda body: json_content(_payload(score=3))) as fake:
        _configure(client, fake)
        assert _submit(client, paper_id, started["exam_record_id"]).status_code == 202
        assert _worker(session_factory, settings).run_once() is True
        answer = client.get(
            f"/api/v1/practice/sessions/{started['session_id']}"
        ).json()["data"]["questions"][1]["user"]["answer_record_id"]
        grading_id = client.get(f"/api/v1/answers/{answer}").json()["data"][
            "current_grading"
        ]["id"]
        confirmed = client.post(f"/api/v1/grading/{grading_id}/confirm")
        assert confirmed.status_code == 200, confirmed.text
        linked = confirmed.json()["data"]["linked"]
        assert linked["wrong_questions"]["question_id"] == subjective["id"]
        assert linked["review_records"]["status"] == "active"
        assert linked["statistics"]["dates"]
        assert linked["exam_record"]["status"] == "confirmed"
        assert linked["exam_record"]["confirmed_score"] == 3
