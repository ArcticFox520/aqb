from pathlib import Path

import pytest
from pydantic import ValidationError

from app.core.config import PROJECT_ROOT, Settings


def test_default_paths_are_anchored_to_project_root(tmp_path, monkeypatch):
    monkeypatch.delenv("AQB_PORT", raising=False)
    s = Settings(_env_file=None, host="127.0.0.1", port=8001)
    assert s.resolved_data_dir == PROJECT_ROOT / "data"
    assert s.resolved_database_path == PROJECT_ROOT / "data" / "database" / "app.db"
    assert s.frontend_path == PROJECT_ROOT / "frontend"
    assert s.worker_heartbeat_path == s.resolved_data_dir / "worker.heartbeat"


def test_absolute_data_dir_creates_all_subdirs(tmp_path):
    s = Settings(_env_file=None, data_dir=tmp_path / "data")
    s.ensure_data_dirs()
    for rel in [
        "database",
        "uploads/documents",
        "uploads/pages",
        "uploads/answers",
        "uploads/exports",
        "backups",
        "logs",
        "keys",
    ]:
        assert (s.resolved_data_dir / rel).is_dir()


def test_relative_data_dir_is_anchored_to_project_root():
    s = Settings(_env_file=None, data_dir=Path("custom-data"))
    assert s.resolved_data_dir == PROJECT_ROOT / "custom-data"


def test_env_prefix_overrides(monkeypatch):
    monkeypatch.setenv("AQB_PORT", "9123")
    assert Settings(_env_file=None).port == 9123


def test_empty_optional_values_become_none(monkeypatch):
    monkeypatch.setenv("AQB_DATABASE_PATH", "")
    monkeypatch.setenv("AQB_ENCRYPTION_KEY", "")
    monkeypatch.setenv("AQB_TESSERACT_CMD", "")
    monkeypatch.setenv("AQB_HOST", "")
    s = Settings(_env_file=None)
    assert s.database_path is None
    assert s.encryption_key is None
    assert s.tesseract_cmd is None
    assert s.host is None


def test_invalid_port_rejected():
    with pytest.raises(ValidationError):
        Settings(_env_file=None, port=70000)
