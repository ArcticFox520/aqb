import logging
from uuid import UUID, uuid4

from fastapi import Request
from fastapi.testclient import TestClient

from app.core.config import Settings
from app.core.errors import AppError
from app.core.responses import success_response


def _make_client(tmp_path, **client_kwargs):
    from app.main import create_app

    app = create_app(Settings(_env_file=None, data_dir=tmp_path / "data"))

    @app.get("/api/v1/_test/ok")
    def ok(request: Request):
        return success_response(request, {"n": 1})

    @app.get("/api/v1/_test/number")
    def number(n: int):
        return {"n": n}

    @app.get("/api/v1/_test/conflict")
    def conflict():
        raise AppError("x", code=40901, http_status=409)

    @app.get("/api/v1/_test/boom")
    def boom():
        raise RuntimeError("boom")

    @app.get("/api/v1/_test/log")
    def log_route(request: Request):
        logging.getLogger("aqb.test").info("logging-check")
        return success_response(request, {"ok": True})

    return TestClient(app, **client_kwargs)


def test_success_envelope_and_request_id(tmp_path):
    client = _make_client(tmp_path)
    r = client.get("/api/v1/_test/ok")
    assert r.status_code == 200
    body = r.json()
    assert set(body) == {"code", "message", "data", "request_id"}
    assert body["code"] == 0
    assert body["message"] == "success"
    assert body["data"] == {"n": 1}
    assert r.headers["X-Request-ID"] == body["request_id"]
    UUID(body["request_id"])


def test_incoming_request_id_reused_and_invalid_replaced(tmp_path):
    client = _make_client(tmp_path)
    supplied = str(uuid4())
    r = client.get("/api/v1/_test/ok", headers={"X-Request-ID": supplied})
    assert r.json()["request_id"] == supplied
    assert r.headers["X-Request-ID"] == supplied

    r = client.get("/api/v1/_test/ok", headers={"X-Request-ID": "not-a-uuid"})
    body = r.json()
    assert body["request_id"] != "not-a-uuid"
    assert UUID(body["request_id"])
    assert r.headers["X-Request-ID"] == body["request_id"]


def test_unknown_route_returns_envelope(tmp_path):
    client = _make_client(tmp_path)
    r = client.get("/api/v1/no-such-api-route")
    assert r.status_code == 404
    body = r.json()
    assert body["code"] == 40401
    assert UUID(body["request_id"])
    assert r.headers["X-Request-ID"] == body["request_id"]


def test_validation_error_returns_envelope(tmp_path):
    client = _make_client(tmp_path)
    r = client.get("/api/v1/_test/number", params={"n": "abc"})
    assert r.status_code == 422
    body = r.json()
    assert body["code"] == 42200
    assert body["data"]["errors"]
    assert body["request_id"]


def test_app_error_is_mapped(tmp_path):
    client = _make_client(tmp_path)
    r = client.get("/api/v1/_test/conflict")
    assert r.status_code == 409
    body = r.json()
    assert body["code"] == 40901
    assert body["message"] == "x"
    assert r.headers["X-Request-ID"] == body["request_id"]


def test_unhandled_error_returns_500_envelope_without_traceback(tmp_path):
    client = _make_client(tmp_path, raise_server_exceptions=False)
    r = client.get("/api/v1/_test/boom")
    assert r.status_code == 500
    body = r.json()
    assert body["code"] == 50001
    assert "boom" not in r.text
    assert "Traceback" not in r.text
    assert UUID(body["request_id"])
    assert r.headers["X-Request-ID"] == body["request_id"]


def test_request_logging_includes_request_id(tmp_path):
    client = _make_client(tmp_path)
    supplied = str(uuid4())
    r = client.get("/api/v1/_test/log", headers={"X-Request-ID": supplied})
    assert r.status_code == 200
    log_file = tmp_path / "data" / "logs" / "app.log"
    assert log_file.exists()
    content = log_file.read_text(encoding="utf-8")
    assert supplied in content
    assert "logging-check" in content


def test_logging_rotation_is_configured(tmp_path):
    from app.core.logging import configure_logging

    settings = Settings(_env_file=None, data_dir=tmp_path / "rotation-data")
    logger = configure_logging(settings)
    rotating = [
        handler
        for handler in logger.handlers
        if isinstance(handler, logging.handlers.RotatingFileHandler)
    ]
    assert rotating
    assert rotating[0].maxBytes == 5_000_000
    assert rotating[0].backupCount == 5
