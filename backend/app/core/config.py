"""Application configuration loaded from AQB_* environment variables and .env."""
from __future__ import annotations

import sys
from functools import lru_cache
from pathlib import Path

from pydantic import Field, field_validator
from pydantic_settings import BaseSettings, SettingsConfigDict

# In a PyInstaller onedir build, package data is collected under _MEIPASS.
# The source-tree calculation (parents[3]) points one directory too high there.
PROJECT_ROOT = (
    Path(getattr(sys, "_MEIPASS")).resolve()
    if getattr(sys, "frozen", False)
    else Path(__file__).resolve().parents[3]
)


class Settings(BaseSettings):
    model_config = SettingsConfigDict(
        env_prefix="AQB_",
        env_file=PROJECT_ROOT / ".env",
        env_file_encoding="utf-8",
        extra="ignore",
    )

    host: str | None = None
    port: int = Field(default=8000, ge=1, le=65535)
    data_dir: Path = Path("data")
    database_path: Path | None = None
    encryption_key: str | None = None
    log_level: str = "INFO"
    tesseract_cmd: str | None = None
    worker_concurrency: int = Field(default=1, ge=1, le=8)
    worker_poll_interval_ms: int = Field(default=1000, ge=100)
    worker_lease_seconds: int = Field(default=60, ge=10)
    auto_migrate: bool = False
    frontend_dir: Path = Path("frontend")

    @field_validator("host", "encryption_key", "tesseract_cmd", mode="before")
    @classmethod
    def _blank_string_to_none(cls, value):
        if isinstance(value, str) and not value.strip():
            return None
        return value

    @field_validator("database_path", mode="before")
    @classmethod
    def _blank_path_to_none(cls, value):
        if isinstance(value, str) and not value.strip():
            return None
        return value

    @staticmethod
    def _anchor(path: Path) -> Path:
        path = Path(path)
        if path.is_absolute():
            return path.resolve()
        return (PROJECT_ROOT / path).resolve()

    @property
    def resolved_data_dir(self) -> Path:
        return self._anchor(self.data_dir)

    @property
    def resolved_database_path(self) -> Path:
        if self.database_path is not None:
            return self._anchor(self.database_path)
        return self.resolved_data_dir / "database" / "app.db"

    @property
    def uploads_dir(self) -> Path:
        return self.resolved_data_dir / "uploads"

    @property
    def pages_dir(self) -> Path:
        return self.uploads_dir / "pages"

    @property
    def answers_dir(self) -> Path:
        return self.uploads_dir / "answers"

    @property
    def exports_dir(self) -> Path:
        return self.uploads_dir / "exports"

    @property
    def backups_dir(self) -> Path:
        return self.resolved_data_dir / "backups"

    @property
    def logs_dir(self) -> Path:
        return self.resolved_data_dir / "logs"

    @property
    def keys_dir(self) -> Path:
        return self.resolved_data_dir / "keys"

    @property
    def frontend_path(self) -> Path:
        return self._anchor(self.frontend_dir)

    @property
    def worker_heartbeat_path(self) -> Path:
        return self.resolved_data_dir / "worker.heartbeat"

    @property
    def alembic_config_path(self) -> Path:
        return PROJECT_ROOT / "backend" / "alembic.ini"

    @property
    def sqlalchemy_url(self) -> str:
        return "sqlite+pysqlite:///" + self.resolved_database_path.as_posix()

    def ensure_data_dirs(self) -> None:
        for path in (
            self.resolved_data_dir / "database",
            self.uploads_dir / "documents",
            self.pages_dir,
            self.answers_dir,
            self.exports_dir,
            self.backups_dir,
            self.logs_dir,
            self.keys_dir,
        ):
            path.mkdir(parents=True, exist_ok=True)


@lru_cache(maxsize=1)
def get_settings() -> Settings:
    return Settings()
