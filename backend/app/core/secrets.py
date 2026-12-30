"""Fernet encryption for provider API keys with a local master key."""
from __future__ import annotations

import os
from pathlib import Path
from typing import Any

from cryptography.fernet import Fernet, InvalidToken


class SecretError(Exception):
    """The configured master key or an encrypted value can no longer be used."""


class SecretBox:
    def __init__(self, settings: Any) -> None:
        self.settings = settings
        raw_key = str(settings.encryption_key or "").strip() or os.environ.get(
            "APP_ENCRYPTION_KEY", ""
        ).strip()
        if raw_key:
            key = raw_key.encode("utf-8")
        else:
            key = self._load_or_create_key()
        try:
            self._fernet = Fernet(key)
        except Exception as exc:  # malformed key material
            raise SecretError("主密钥无效，请检查 AQB_ENCRYPTION_KEY 或 data/keys/master.key") from exc

    @property
    def key_path(self) -> Path:
        return Path(self.settings.keys_dir) / "master.key"

    def _load_or_create_key(self) -> bytes:
        path = self.key_path
        if path.is_file():
            return path.read_bytes().strip()
        path.parent.mkdir(parents=True, exist_ok=True)
        key = Fernet.generate_key()
        try:
            descriptor = os.open(
                path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600
            )
        except FileExistsError:
            return path.read_bytes().strip()
        with os.fdopen(descriptor, "wb") as handle:
            handle.write(key)
        try:
            os.chmod(path, 0o600)
        except OSError:
            pass
        return key

    def encrypt(self, plaintext: str) -> str:
        if plaintext is None:
            raise SecretError("无法加密空值")
        return self._fernet.encrypt(str(plaintext).encode("utf-8")).decode("ascii")

    def decrypt(self, token: str) -> str:
        if not token:
            raise SecretError("没有可解密的密钥")
        try:
            return self._fernet.decrypt(str(token).encode("ascii")).decode("utf-8")
        except (InvalidToken, ValueError, TypeError) as exc:
            raise SecretError("无法解密已保存的密钥，请检查主密钥是否变化") from exc
