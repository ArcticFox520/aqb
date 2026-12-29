"""Short-lived in-process cache for security settings used by middleware."""
from __future__ import annotations

import threading
import time
from typing import Any

from sqlalchemy.orm import Session, sessionmaker

from app.core.errors import UnavailableError
from app.services.settings_service import get_settings_map


class SettingsCache:
    def __init__(self, session_factory: sessionmaker[Session], ttl_seconds: float = 5.0) -> None:
        self._session_factory = session_factory
        self._ttl_seconds = ttl_seconds
        self._lock = threading.Lock()
        self._loaded_at = 0.0
        self._value: dict[str, Any] | None = None

    def get(self) -> dict[str, Any]:
        now = time.monotonic()
        with self._lock:
            if self._value is not None and now - self._loaded_at < self._ttl_seconds:
                return dict(self._value)
        try:
            with self._session_factory() as session:
                value = get_settings_map(session)
        except Exception as exc:
            raise UnavailableError("无法读取系统设置") from exc
        with self._lock:
            self._value = value
            self._loaded_at = time.monotonic()
        return dict(value)

    def invalidate(self) -> None:
        with self._lock:
            self._value = None
            self._loaded_at = 0.0
