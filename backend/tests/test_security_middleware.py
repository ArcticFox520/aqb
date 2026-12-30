from contextlib import contextmanager
from uuid import UUID

from fastapi.testclient import TestClient

from app.core.config import Settings
from app.core.errors import UnavailableError
from app.main import create_app
from app.services.settings_service import update_settings


@contextmanager
def client_for(settings, ip="127.0.0.1"):
    app = create_app(settings)
    with TestClient(app, client=(ip, 12345)) as client:
        yield client


def _invalidate(client):
    cache = getattr(client.app.state, "settings_cache", None)
    if cache is not None:
        cache.invalidate()


def test_cidr_denies_external_and_allows_private(settings, session):
    with client_for(settings, "203.0.113.5") as external:
        response = external.get("/api/v1/system/health")
        assert response.status_code == 403
        body = response.json()
        assert body["code"] == 40301
        assert response.headers["X-Request-ID"] == body["request_id"]
        assert UUID(body["request_id"])

    with client_for(settings, "10.1.2.3") as private:
        assert private.get("/api/v1/system/health").status_code == 200

    update_settings(session, {"security.allowed_cidrs": ["203.0.113.0/24"]})
    with client_for(settings, "203.0.113.5") as external:
        assert external.get("/api/v1/system/health").status_code == 200


def test_origin_check_and_preflight(client, session):
    update_settings(
        session, {"security.cors_origins": ["http://allowed.example"]}
    )
    _invalidate(client)

    response = client.post(
        "/api/v1/settings",
        json={"settings": {}},
        headers={"Origin": "http://evil.example"},
    )
    assert response.status_code == 403
    assert response.json()["code"] == 40301

    response = client.put(
        "/api/v1/settings",
        json={"settings": {}},
        headers={"Origin": "http://testserver"},
    )
    assert response.status_code == 200

    response = client.options(
        "/api/v1/system/info",
        headers={
            "Origin": "http://allowed.example",
            "Access-Control-Request-Method": "GET",
        },
    )
    assert response.status_code == 204
    assert response.headers["access-control-allow-origin"] == "http://allowed.example"

    response = client.options(
        "/api/v1/system/info",
        headers={
            "Origin": "http://evil.example",
            "Access-Control-Request-Method": "GET",
        },
    )
    assert response.status_code == 403


def test_rate_limit_returns_429_with_retry_after(client, session):
    update_settings(
        session,
        {
            "security.rate_limit": {
                "enabled": True,
                "default_per_minute": 2,
                "ai_per_minute": 2,
                "upload_per_minute": 2,
            }
        },
    )
    _invalidate(client)

    first = client.get("/api/v1/system/info")
    second = client.get("/api/v1/system/info")
    third = client.get("/api/v1/system/info")
    assert first.status_code == 200
    assert second.status_code == 200
    assert third.status_code == 429
    body = third.json()
    assert body["code"] == 42901
    assert third.headers["Retry-After"]
    assert third.headers["X-Request-ID"] == body["request_id"]


def test_body_limit_returns_413(client, session):
    update_settings(session, {"security.upload_max_request_mb": 1})
    _invalidate(client)
    response = client.post(
        "/api/v1/settings",
        content=b'{"settings":{}}' + b" " * 1_100_000,
        headers={"Content-Type": "application/json"},
    )
    assert response.status_code == 413
    body = response.json()
    assert body["code"] == 41301
    assert response.headers["X-Request-ID"] == body["request_id"]


def test_security_headers_on_all_responses(settings, client):
    response = client.get("/api/v1/system/info")
    assert response.status_code == 200
    for name in (
        "x-content-type-options",
        "x-frame-options",
        "referrer-policy",
        "content-security-policy",
    ):
        assert name in response.headers

    response = client.get("/api/v1/no-such-route")
    assert response.status_code == 404
    assert "content-security-policy" in response.headers

    with client_for(settings, "203.0.113.5") as external:
        response = external.get("/api/v1/system/health")
        assert response.status_code == 403
        assert "content-security-policy" in response.headers

    app = create_app(Settings(_env_file=None, data_dir=settings.resolved_data_dir / "other"))

    @app.get("/api/v1/_test/boom")
    def boom():
        raise RuntimeError("boom")

    with TestClient(app, raise_server_exceptions=False, client=("127.0.0.1", 12345)) as broken:
        response = broken.get("/api/v1/_test/boom")
        assert response.status_code == 500
        assert "content-security-policy" in response.headers
        assert response.json()["code"] == 50001


def test_error_responses_have_request_id(settings, client, session):
    update_settings(session, {"security.upload_max_request_mb": 1})
    _invalidate(client)
    response = client.post(
        "/api/v1/settings",
        content=b'{"settings":{}}' + b" " * 1_100_000,
        headers={"Content-Type": "application/json"},
    )
    assert response.status_code == 413
    assert response.headers["X-Request-ID"] == response.json()["request_id"]

    update_settings(
        session,
        {
            "security.rate_limit": {
                "enabled": True,
                "default_per_minute": 2,
                "ai_per_minute": 2,
                "upload_per_minute": 2,
            }
        },
    )
    _invalidate(client)
    first = client.get("/api/v1/system/info")
    second = client.get("/api/v1/system/info")
    assert first.status_code == 200
    assert second.status_code == 429
    assert second.headers["X-Request-ID"] == second.json()["request_id"]


def test_rate_limit_does_not_count_static_assets(client, session):
    update_settings(
        session,
        {
            "security.rate_limit": {
                "enabled": True,
                "default_per_minute": 2,
                "ai_per_minute": 2,
                "upload_per_minute": 2,
            }
        },
    )
    _invalidate(client)
    for _ in range(5):
        assert client.get("/css/tokens.css").status_code == 200
    assert client.get("/api/v1/system/info").status_code == 200
    assert client.get("/api/v1/system/info").status_code == 200
    assert client.get("/api/v1/system/info").status_code == 429


def test_rate_limit_does_not_count_page_image_requests(client, session):
    update_settings(
        session,
        {
            "security.rate_limit": {
                "enabled": True,
                "default_per_minute": 2,
                "ai_per_minute": 2,
                "upload_per_minute": 2,
            }
        },
    )
    _invalidate(client)
    for _ in range(5):
        response = client.get("/api/v1/documents/missing/pages/1/image")
        assert response.status_code == 404
    assert client.get("/api/v1/system/info").status_code == 200
    assert client.get("/api/v1/system/info").status_code == 200
    assert client.get("/api/v1/system/info").status_code == 429


def test_settings_cache_failure_returns_503_envelope(client):
    class BrokenCache:
        def get(self):
            raise UnavailableError("settings unavailable")

        def invalidate(self):
            pass

    client.app.state.settings_cache = BrokenCache()
    response = client.get("/api/v1/system/health")
    assert response.status_code == 503
    body = response.json()
    assert body["code"] == 50301
    assert response.headers["X-Request-ID"] == body["request_id"]
    assert "content-security-policy" in response.headers
