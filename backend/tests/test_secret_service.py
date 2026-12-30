import pytest
from cryptography.fernet import Fernet

from app.core.secrets import SecretBox, SecretError


def test_secret_box_creates_master_key_and_roundtrips(settings):
    box = SecretBox(settings)
    token = box.encrypt("sk-test-12345678")
    assert "sk-test-12345678" not in token
    assert box.decrypt(token) == "sk-test-12345678"
    assert (settings.keys_dir / "master.key").is_file()

    reloaded = SecretBox(settings)
    assert reloaded.decrypt(token) == "sk-test-12345678"


def test_secret_box_uses_configured_encryption_key(settings):
    key = Fernet.generate_key().decode()
    configured = settings.model_copy(update={"encryption_key": key})
    box = SecretBox(configured)
    token = box.encrypt("sk-configured")
    assert "sk-configured" not in token
    assert SecretBox(configured).decrypt(token) == "sk-configured"


def test_secret_box_rejects_invalid_token(settings):
    box = SecretBox(settings)
    with pytest.raises(SecretError):
        box.decrypt("not-a-valid-token")


def test_secret_box_rejects_invalid_master_key_file(settings):
    settings.keys_dir.mkdir(parents=True, exist_ok=True)
    (settings.keys_dir / "master.key").write_bytes(b"not-a-fernet-key")
    with pytest.raises(SecretError):
        SecretBox(settings)
