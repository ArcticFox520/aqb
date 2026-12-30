from app.models import AiModel, AiProvider


def _create_provider(client, **overrides):
    payload = {
        "name": "Fake OpenAI",
        "base_url": "https://api.example.test/v1",
        "api_key": "sk-secret-12345678",
    }
    payload.update(overrides)
    return client.post("/api/v1/ai/providers", json=payload)


def _create_model(client, provider_id, **overrides):
    payload = {
        "provider_id": provider_id,
        "model_name": "fake-model",
        "display_name": "Fake Model",
        "default_temperature": 0.2,
    }
    payload.update(overrides)
    return client.post("/api/v1/ai/models", json=payload)


def test_provider_creation_masks_key_and_encrypts_storage(client, session_factory):
    response = _create_provider(client)
    assert response.status_code == 201
    data = response.json()["data"]
    assert data["api_key_hint"] == "5678"
    assert data["has_api_key"] is True
    assert "api_key" not in data
    assert "api_key_ciphertext" not in data

    with session_factory() as session:
        provider = session.get(AiProvider, data["id"])
        assert provider.api_key_ciphertext
        assert "sk-secret-12345678" not in provider.api_key_ciphertext
        assert provider.api_key_hint == "5678"


def test_provider_update_keeps_key_when_omitted_and_clears_empty_key(client):
    provider = _create_provider(client).json()["data"]
    provider_id = provider["id"]
    updated = client.put(f"/api/v1/ai/providers/{provider_id}", json={"name": "Renamed"})
    assert updated.status_code == 200
    assert updated.json()["data"]["has_api_key"] is True
    assert updated.json()["data"]["api_key_hint"] == "5678"

    cleared = client.put(f"/api/v1/ai/providers/{provider_id}", json={"api_key": ""})
    assert cleared.status_code == 200
    assert cleared.json()["data"]["has_api_key"] is False
    assert cleared.json()["data"]["api_key_hint"] is None


def test_provider_validation_and_duplicate_name(client):
    invalid = _create_provider(client, base_url="ftp://example.test")
    assert invalid.status_code == 400
    first = _create_provider(client, name="Duplicate")
    assert first.status_code == 201
    second = _create_provider(client, name="Duplicate")
    assert second.status_code == 409


def test_model_capabilities_manual_and_duplicate(client):
    provider = _create_provider(client).json()["data"]
    created = _create_model(
        client,
        provider["id"],
        capabilities={
            "vision": {"supported": False, "note": "manual"},
            "structured_output": {"supported": None},
        },
    )
    assert created.status_code == 201
    data = created.json()["data"]
    assert data["capabilities"]["vision"]["supported"] is False
    assert data["capabilities"]["vision"]["source"] == "manual"
    assert data["capabilities_source"] == "manual"
    duplicate = _create_model(client, provider["id"], model_name="fake-model")
    assert duplicate.status_code == 409


def test_bindings_block_model_and_provider_deletion_until_force(client, session_factory):
    provider = _create_provider(client).json()["data"]
    model = _create_model(client, provider["id"]).json()["data"]
    bound = client.put(
        "/api/v1/ai/bindings",
        json={"bindings": {"question_generation": model["id"]}},
    )
    assert bound.status_code == 200
    assert bound.json()["data"]["bindings"]["question_generation"] == model["id"]

    blocked = client.delete(f"/api/v1/ai/models/{model['id']}")
    assert blocked.status_code == 409
    forced_model = client.delete(f"/api/v1/ai/models/{model['id']}?force=true")
    assert forced_model.status_code == 200
    assert client.get("/api/v1/ai/bindings").json()["data"]["bindings"][
        "question_generation"
    ] is None

    second = _create_model(client, provider["id"], model_name="second-model").json()["data"]
    assert client.put(
        "/api/v1/ai/bindings",
        json={"bindings": {"knowledge_extraction": second["id"]}},
    ).status_code == 200
    assert client.delete(f"/api/v1/ai/providers/{provider['id']}").status_code == 409
    forced_provider = client.delete(f"/api/v1/ai/providers/{provider['id']}?force=true")
    assert forced_provider.status_code == 200
    with session_factory() as session:
        assert session.get(AiProvider, provider["id"]).deleted_at is not None
        assert session.get(AiModel, second["id"]).deleted_at is not None
    assert client.get("/api/v1/ai/bindings").json()["data"]["bindings"][
        "knowledge_extraction"
    ] is None


def test_binding_rejects_unknown_or_disabled_models(client):
    unknown = client.put(
        "/api/v1/ai/bindings",
        json={"bindings": {"question_generation": "00000000-0000-4000-8000-000000000000"}},
    )
    assert unknown.status_code in {400, 404, 409}

    provider = _create_provider(client).json()["data"]
    model = _create_model(client, provider["id"], enabled=False).json()["data"]
    disabled = client.put(
        "/api/v1/ai/bindings",
        json={"bindings": {"question_generation": model["id"]}},
    )
    assert disabled.status_code in {400, 409}


def test_ai_test_with_corrupt_master_key_returns_storage_unavailable(
    client, settings
):
    provider = _create_provider(client).json()["data"]
    model = _create_model(client, provider["id"]).json()["data"]
    (settings.keys_dir / "master.key").write_bytes(b"not-a-fernet-key")
    tested = client.post(
        "/api/v1/ai/test",
        json={"provider_id": provider["id"], "model_id": model["id"]},
    )
    assert tested.status_code == 503
    assert tested.json()["code"] == 50301
