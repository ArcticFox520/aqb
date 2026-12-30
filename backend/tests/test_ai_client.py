import json

import httpx
import pytest

from app.ai.client import AIClientError, OpenAICompatibleClient
from app.core.secrets import SecretBox
from app.models import AiModel, AiProvider, AiUsageLog


def _provider(settings, *, max_retries=0, base_url="https://api.example.test/v1"):
    return AiProvider(
        id="11111111-1111-4111-8111-111111111111",
        name="Fake Provider",
        base_url=base_url,
        api_key_ciphertext=SecretBox(settings).encrypt("sk-test-key-1234"),
        api_key_hint="1234",
        timeout_seconds=5,
        max_retries=max_retries,
        custom_headers_json=json.dumps({"X-Test-Header": "yes"}),
        enabled=1,
    )


def _model():
    return AiModel(
        id="22222222-2222-4222-8222-222222222222",
        provider_id="11111111-1111-4111-8111-111111111111",
        model_name="fake-model",
        default_temperature=0.2,
        max_output_tokens=128,
        capabilities_json="{}",
        enabled=1,
    )


def _success(payload=None):
    body = {
        "id": "resp-1",
        "choices": [
            {"message": {"role": "assistant", "content": '{"ok": true}'}}
        ],
        "usage": {"prompt_tokens": 11, "completion_tokens": 7, "total_tokens": 18},
    }
    if payload:
        body.update(payload)
    return httpx.Response(200, json=body)


def test_client_chat_payload_auth_usage_and_callback(settings):
    seen = {}

    def handler(request):
        seen["path"] = request.url.path
        seen["auth"] = request.headers.get("authorization")
        seen["custom"] = request.headers.get("x-test-header")
        seen["payload"] = json.loads(request.content)
        return _success()

    transport = httpx.MockTransport(handler)
    events = []
    client = OpenAICompatibleClient(
        _provider(settings),
        _model(),
        settings=settings,
        transport=transport,
        usage_sink=events.append,
        request_type="question_generation",
    )
    result = client.chat(
        [{"role": "user", "content": "hello"}],
        temperature=0.1,
        max_tokens=50,
        response_format={"type": "json_object"},
    )
    assert seen["path"] == "/v1/chat/completions"
    assert seen["auth"] == "Bearer sk-test-key-1234"
    assert seen["custom"] == "yes"
    assert seen["payload"]["model"] == "fake-model"
    assert seen["payload"]["temperature"] == 0.1
    assert seen["payload"]["max_tokens"] == 50
    assert seen["payload"]["response_format"] == {"type": "json_object"}
    assert result.text == '{"ok": true}'
    assert result.prompt_tokens == 11
    assert result.completion_tokens == 7
    assert result.total_tokens == 18
    assert result.http_status == 200
    assert len(events) == 1
    event = events[0]
    assert event.status == "success"
    assert event.request_type == "question_generation"
    assert event.provider_name == "Fake Provider"
    assert event.model_name == "fake-model"
    assert event.total_tokens == 18


def test_client_classifies_auth_failure_without_retry(settings):
    calls = []

    def handler(request):
        calls.append(request)
        return httpx.Response(401, json={"error": {"message": "bad key"}})

    client = OpenAICompatibleClient(
        _provider(settings, max_retries=2),
        _model(),
        settings=settings,
        transport=httpx.MockTransport(handler),
    )
    with pytest.raises(AIClientError) as error:
        client.chat([{"role": "user", "content": "hello"}])
    assert error.value.kind == "auth"
    assert error.value.http_status == 401
    assert len(calls) == 1


def test_client_retries_rate_limit_and_uses_usage_events(settings):
    attempts = {"count": 0}

    def handler(request):
        attempts["count"] += 1
        if attempts["count"] == 1:
            return httpx.Response(429, json={"error": {"message": "slow down"}})
        return _success()

    events = []
    client = OpenAICompatibleClient(
        _provider(settings, max_retries=1),
        _model(),
        settings=settings,
        transport=httpx.MockTransport(handler),
        usage_sink=events.append,
    )
    result = client.chat([{"role": "user", "content": "hello"}])
    assert result.text == '{"ok": true}'
    assert attempts["count"] == 2
    assert [event.status for event in events] == ["error", "success"]


def test_client_invalid_json_and_timeout_are_classified(settings):
    invalid = OpenAICompatibleClient(
        _provider(settings),
        _model(),
        settings=settings,
        transport=httpx.MockTransport(
            lambda request: httpx.Response(200, text="not-json")
        ),
    )
    with pytest.raises(AIClientError) as error:
        invalid.chat([{"role": "user", "content": "hello"}])
    assert error.value.kind == "invalid_response"

    def timeout(_request):
        raise httpx.ReadTimeout("slow upstream")

    timed = OpenAICompatibleClient(
        _provider(settings),
        _model(),
        settings=settings,
        transport=httpx.MockTransport(timeout),
    )
    with pytest.raises(AIClientError) as error:
        timed.chat([{"role": "user", "content": "hello"}])
    assert error.value.kind == "timeout"
    assert error.value.retryable is True


def test_client_lists_models_for_server_backed_connectivity(settings):
    def handler(request):
        assert request.method == "GET"
        assert request.url.path == "/v1/models"
        return httpx.Response(200, json={"data": [{"id": "fake-model"}]})

    client = OpenAICompatibleClient(
        _provider(settings),
        None,
        settings=settings,
        transport=httpx.MockTransport(handler),
    )
    assert client.list_models() == [{"id": "fake-model"}]


def _api_provider(client, **overrides):
    payload = {
        "name": "Probe Provider",
        "base_url": "https://probe.example.test/v1",
        "api_key": "sk-probe-12345678",
    }
    payload.update(overrides)
    return client.post("/api/v1/ai/providers", json=payload).json()["data"]


def _api_model(client, provider_id):
    return client.post(
        "/api/v1/ai/models",
        json={
            "provider_id": provider_id,
            "model_name": "probe-model",
            "display_name": "Probe Model",
        },
    ).json()["data"]


def test_ai_test_runs_connectivity_structured_and_vision_and_saves_capabilities(
    client, session_factory
):
    provider = _api_provider(client)
    model = _api_model(client, provider["id"])
    calls = []

    def handler(request):
        calls.append(request)
        payload = json.loads(request.content) if request.content else {}
        if payload.get("response_format", {}).get("type") == "json_schema":
            return httpx.Response(
                400,
                json={
                    "error": {
                        "message": "response_format json_schema is not supported"
                    }
                },
            )
        if payload.get("response_format", {}).get("type") == "json_object":
            return _success()
        content = payload["messages"][0]["content"]
        if isinstance(content, list):
            return _success(
                {
                    "choices": [
                        {
                            "message": {
                                "role": "assistant",
                                "content": "42",
                            }
                        }
                    ]
                }
            )
        return _success()

    client.app.state.ai_transport = httpx.MockTransport(handler)
    response = client.post(
        "/api/v1/ai/test",
        json={
            "provider_id": provider["id"],
            "model_id": model["id"],
            "checks": ["connectivity", "structured_output", "vision"],
        },
    )
    assert response.status_code == 200
    data = response.json()["data"]
    assert data["ok"] is False
    assert data["checks"]["connectivity"]["ok"] is True
    assert data["checks"]["structured_output"]["supported"] is False
    assert data["checks"]["vision"]["supported"] is True
    assert data["capabilities_saved"] is True
    assert len(calls) >= 4

    detail = client.get("/api/v1/ai/models").json()["data"]["items"][0]
    assert detail["capabilities"]["structured_output"]["supported"] is False
    assert detail["capabilities"]["json_mode"]["supported"] is True
    assert detail["capabilities"]["vision"]["supported"] is True
    provider_detail = client.get("/api/v1/ai/providers").json()["data"]["items"][0]
    assert provider_detail["last_test_status"] == "ok"
    with session_factory() as session:
        stored = session.get(AiUsageLog, session.query(AiUsageLog).first().id)
        assert stored is not None
        assert session.query(AiUsageLog).count() >= 4


def test_ai_test_provider_only_connectivity_uses_models_endpoint(client):
    provider = _api_provider(client, name="Models Only")

    def handler(request):
        assert request.method == "GET"
        assert request.url.path == "/v1/models"
        return httpx.Response(200, json={"data": []})

    client.app.state.ai_transport = httpx.MockTransport(handler)
    response = client.post(
        "/api/v1/ai/test", json={"provider_id": provider["id"]}
    )
    assert response.status_code == 200
    data = response.json()["data"]
    assert data["checks"]["connectivity"]["ok"] is True
    assert data["ok"] is True
