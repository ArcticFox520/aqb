from uuid import UUID

from app.db.base import now_ms
from app.models import (
    AnswerRecord,
    GradingResult,
    PracticeSession,
    Question,
    QuestionBank,
    QuestionVersion,
    WrongQuestion,
)


def test_health_envelope_and_checks(client):
    response = client.get("/api/v1/system/health")
    assert response.status_code == 200
    body = response.json()
    assert body["code"] == 0
    assert UUID(body["request_id"])
    checks = body["data"]["checks"]
    assert checks["database"]["ok"] is True
    assert "worker" in checks and "ocr" in checks and "storage" in checks
    assert "migrations" in checks
    assert body["data"]["status"] in {"ok", "degraded"}


def test_health_degraded_without_worker_heartbeat(client):
    response = client.get("/api/v1/system/health")
    assert response.status_code == 200
    checks = response.json()["data"]["checks"]
    assert checks["worker"]["ok"] is False
    assert checks["worker"]["last_heartbeat_at"] is None


def test_health_worker_heartbeat(client, settings):
    settings.worker_heartbeat_path.parent.mkdir(parents=True, exist_ok=True)
    settings.worker_heartbeat_path.write_text(str(now_ms()), encoding="utf-8")
    response = client.get("/api/v1/system/health")
    assert response.status_code == 200
    checks = response.json()["data"]["checks"]
    assert checks["worker"]["ok"] is True
    assert checks["worker"]["last_heartbeat_at"] is not None


def test_info_has_no_secrets(client):
    response = client.get("/api/v1/system/info")
    assert response.status_code == 200
    data = response.json()["data"]
    assert data["app_version"]
    assert "api_key" not in str(data).lower()
    assert "secret" not in str(data).lower()
    assert data["database_path"].endswith("app.db")
    assert "worker" in data and "ocr" in data and "ai" in data


def _seed_dashboard_rows(session):
    now = now_ms()
    bank = QuestionBank(name="Dashboard Bank")
    session.add(bank)
    session.flush()
    approved = Question(
        bank_id=bank.id,
        type="single_choice",
        stem="approved question",
        review_status="approved",
    )
    pending = Question(
        bank_id=bank.id,
        type="short_answer",
        stem="pending question",
        review_status="pending_review",
        reference_answer="reference",
    )
    session.add_all([approved, pending])
    session.flush()
    version = QuestionVersion(
        question_id=approved.id,
        version_no=1,
        snapshot_json="{}",
        change_type="create",
    )
    practice_session = PracticeSession(
        session_type="practice",
        mode="random",
        question_refs_json="[]",
        question_count=0,
        started_at=now,
        last_activity_at=now,
    )
    session.add_all([version, practice_session])
    session.flush()
    answer = AnswerRecord(
        session_id=practice_session.id,
        question_id=approved.id,
        question_version_id=version.id,
        question_index=0,
        status="graded",
    )
    session.add(answer)
    session.flush()
    grading = GradingResult(
        answer_record_id=answer.id,
        question_id=approved.id,
        method="ai",
        status="pending_confirmation",
        raw_score=1.0,
        max_score=2.0,
    )
    wrong = WrongQuestion(
        question_id=approved.id,
        first_wrong_at=now,
        last_wrong_at=now,
    )
    session.add_all([grading, wrong])
    session.commit()


def test_dashboard_counts_real_rows(client, session):
    _seed_dashboard_rows(session)
    response = client.get("/api/v1/dashboard")
    assert response.status_code == 200
    body = response.json()
    assert body["code"] == 0
    counts = body["data"]["counts"]
    assert counts["banks"] == 1
    assert counts["questions_approved"] == 1
    assert counts["questions_pending_review"] == 1
    assert counts["pending_confirmations"] == 1
    assert counts["wrong_active"] == 1
    assert counts["documents"] == 0
    assert len(body["data"]["recent_sessions"]) == 1
    assert body["data"]["recent_sessions"][0]["answer_count"] == 1
    assert body["data"]["recent_sessions"][0]["confirmed_count"] == 0


def test_settings_get_put(client):
    response = client.get("/api/v1/settings")
    assert response.status_code == 200
    items = response.json()["data"]["items"]
    by_key = {item["key"]: item for item in items}
    assert by_key["security.upload_max_file_mb"]["value"] == 100
    assert by_key["security.upload_max_file_mb"]["category"] == "security"
    assert by_key["security.upload_max_file_mb"]["default"] == 100

    response = client.put(
        "/api/v1/settings",
        json={"settings": {"security.upload_max_file_mb": 50}},
    )
    assert response.status_code == 200
    body = response.json()
    assert body["code"] == 0
    by_key = {item["key"]: item for item in body["data"]["items"]}
    assert by_key["security.upload_max_file_mb"]["value"] == 50

    response = client.get("/api/v1/settings")
    by_key = {item["key"]: item for item in response.json()["data"]["items"]}
    assert by_key["security.upload_max_file_mb"]["value"] == 50


def test_settings_rejects_invalid_payload(client):
    response = client.put(
        "/api/v1/settings",
        json={"settings": {"security.upload_max_file_mb": "100"}},
    )
    assert response.status_code == 422
    body = response.json()
    assert body["code"] == 42200
    assert body["data"]["errors"]

    response = client.put(
        "/api/v1/settings",
        json={"settings": {"no.such.setting": 1}},
    )
    assert response.status_code == 422
    assert response.json()["code"] == 42200
