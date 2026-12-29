"""System health, info, OCR and worker status helpers."""
from __future__ import annotations

import os
import platform
import shutil
import socket
import subprocess

from alembic.config import Config
from alembic.script import ScriptDirectory
from sqlalchemy import func, select, text
from sqlalchemy.orm import Session

from app import __version__
from app.core.config import Settings
from app.core.settings_defs import DEFAULT_SETTINGS
from app.db.base import now_ms
from app.models import AiModel, AiProvider, BackgroundTask

WORKER_STALE_MS = 30_000


def _safe_settings_map(session: Session) -> dict:
    from app.services.settings_service import get_settings_map

    try:
        return get_settings_map(session)
    except Exception:
        return dict(DEFAULT_SETTINGS)


def _heartbeat(settings: Settings) -> int | None:
    path = settings.worker_heartbeat_path
    try:
        return int(path.read_text(encoding="utf-8").strip())
    except (OSError, ValueError):
        return None


def _worker_checks(session: Session, settings: Settings, now: int) -> dict:
    heartbeat = _heartbeat(settings)
    running = 0
    try:
        running = int(
            session.scalar(
                select(func.count())
                .select_from(BackgroundTask)
                .where(BackgroundTask.status == "running")
            )
            or 0
        )
    except Exception:
        running = 0
    ok = heartbeat is not None and now - heartbeat <= WORKER_STALE_MS
    return {"ok": ok, "last_heartbeat_at": heartbeat, "running_tasks": running}


def _ocr_checks(settings: Settings, settings_map: dict) -> dict:
    configured = settings_map.get("ocr.tesseract_cmd") or settings.tesseract_cmd or ""
    executable = configured or shutil.which("tesseract")
    if not executable or (os.path.isabs(executable) and not os.path.exists(executable)):
        return {
            "ok": False,
            "engine": "tesseract",
            "version": None,
            "languages": [],
            "message": "未找到 Tesseract，请安装并配置 ocr.tesseract_cmd 或 PATH",
        }

    version = None
    languages: list[str] = []
    try:
        completed = subprocess.run(
            [executable, "--version"],
            capture_output=True,
            text=True,
            timeout=5,
            check=False,
        )
        if completed.returncode == 0:
            lines = [line.strip() for line in completed.stdout.splitlines() if line.strip()]
            version = lines[0] if lines else None
        completed_langs = subprocess.run(
            [executable, "--list-langs"],
            capture_output=True,
            text=True,
            timeout=5,
            check=False,
        )
        if completed_langs.returncode == 0:
            lines = completed_langs.stdout.splitlines()
            languages = [line.strip() for line in lines[1:] if line.strip()]
    except (OSError, subprocess.TimeoutExpired):
        version = None

    if not languages:
        configured_languages = settings_map.get("ocr.languages", "")
        if isinstance(configured_languages, str):
            languages = [part for part in configured_languages.split("+") if part]

    return {
        "ok": version is not None,
        "engine": "tesseract",
        "version": version,
        "languages": languages,
    }


def _storage_checks(settings: Settings) -> dict:
    return {
        "uploads_writable": os.access(settings.uploads_dir, os.W_OK),
        "backups_writable": os.access(settings.backups_dir, os.W_OK),
    }


def _migration_checks(session: Session, settings: Settings) -> dict:
    head = None
    try:
        head = ScriptDirectory.from_config(
            Config(str(settings.alembic_config_path))
        ).get_current_head()
    except Exception:
        head = None
    current = None
    try:
        current = session.execute(text("SELECT version_num FROM alembic_version")).scalar()
    except Exception:
        current = None
    return {"current": current, "head": head}


def get_health(session: Session, settings: Settings) -> dict:
    now = now_ms()
    session.execute(text("SELECT 1")).scalar()
    settings_map = _safe_settings_map(session)
    worker = _worker_checks(session, settings, now)
    ocr = _ocr_checks(settings, settings_map)
    storage = _storage_checks(settings)
    migrations = _migration_checks(session, settings)

    migrations_ok = bool(
        migrations["current"] and migrations["head"] and migrations["current"] == migrations["head"]
    )
    all_ok = (
        worker["ok"]
        and ocr["ok"]
        and storage["uploads_writable"]
        and storage["backups_writable"]
        and migrations_ok
    )
    return {
        "status": "ok" if all_ok else "degraded",
        "checks": {
            "database": {"ok": True},
            "worker": worker,
            "ocr": ocr,
            "storage": storage,
            "migrations": migrations,
        },
    }


def _lan_addresses() -> list[str]:
    addresses: set[str] = set()
    try:
        for info in socket.getaddrinfo(
            socket.gethostname(), None, socket.AF_INET, socket.SOCK_STREAM
        ):
            address = info[4][0]
            if not address.startswith("127.") and not address.startswith("169.254."):
                addresses.add(address)
    except OSError:
        pass
    return sorted(addresses)


def _safe_count(session: Session, stmt) -> int:
    try:
        return int(session.scalar(stmt) or 0)
    except Exception:
        return 0


def get_info(session: Session, settings: Settings) -> dict:
    now = now_ms()
    settings_map = _safe_settings_map(session)
    worker = _worker_checks(session, settings, now)
    ocr = _ocr_checks(settings, settings_map)
    provider_count = _safe_count(
        session,
        select(func.count()).select_from(AiProvider).where(AiProvider.deleted_at.is_(None)),
    )
    model_count = _safe_count(
        session,
        select(func.count()).select_from(AiModel).where(AiModel.deleted_at.is_(None)),
    )
    return {
        "app_version": __version__,
        "python_version": platform.python_version(),
        "platform": platform.platform(),
        "data_dir": str(settings.resolved_data_dir),
        "database_path": str(settings.resolved_database_path),
        "lan_addresses": _lan_addresses(),
        "port": settings.port,
        "allowed_cidrs": settings_map.get("security.allowed_cidrs"),
        "upload_limits": {
            "file_mb": settings_map.get("security.upload_max_file_mb"),
            "image_mb": settings_map.get("security.image_max_file_mb"),
            "request_mb": settings_map.get("security.upload_max_request_mb"),
        },
        "allowed_extensions": settings_map.get("security.allowed_extensions"),
        "ocr": ocr,
        "ai": {
            "provider_count": provider_count,
            "model_count": model_count,
            "bindings": settings_map.get("ai.purpose_bindings", {}),
        },
        "worker": {
            "running": worker["ok"],
            "last_heartbeat_at": worker["last_heartbeat_at"],
        },
        "stats_timezone": settings_map.get("stats.timezone"),
        "theme_default": settings_map.get("app.theme_default"),
    }
