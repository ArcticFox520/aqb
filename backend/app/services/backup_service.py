"""Backup archives, records and the worker-side backup job."""
from __future__ import annotations

import hashlib
import json
import os
import shutil
import sqlite3
import tempfile
import zipfile
from pathlib import Path
from typing import Any
from uuid import uuid4

from sqlalchemy import func, select
from sqlalchemy.orm import Session, sessionmaker

from app import __version__
from app.core.config import Settings
from app.core.errors import ConflictError, NotFoundError
from app.db.base import now_ms, new_uuid
from app.models import BackupRecord
from app.services.settings_service import get_settings_map
from app.workers.context import (
    PermanentTaskError,
    TaskCancelled,
    TaskContext,
    TaskResult,
)
from app.workers.queue import enqueue_task

BACKUP_TYPES = {"manual", "auto", "pre_restore"}
ACTIVE_STATUSES = {"pending", "running"}


def _new_filename() -> str:
    stamp = now_ms()
    return f"aqb-backup-{stamp}-{uuid4().hex[:8]}.zip"


def serialize_backup(record: BackupRecord) -> dict[str, Any]:
    return {
        "id": record.id,
        "filename": record.filename,
        "backup_type": record.backup_type,
        "status": record.status,
        "includes_uploads": bool(record.includes_uploads),
        "size_bytes": record.size_bytes,
        "sha256": record.sha256,
        "note": record.note,
        "task_id": record.task_id,
        "created_at": record.created_at,
        "completed_at": record.completed_at,
        "error_message": record.error_message,
        "last_restored_at": record.last_restored_at,
        "restore_count": record.restore_count,
        "download_url": (
            f"/api/v1/backups/{record.id}/download"
            if record.status == "succeeded" and record.deleted_at is None
            else None
        ),
    }


def get_backup_or_404(
    session: Session, backup_id: str, *, include_deleted: bool = True
) -> BackupRecord:
    record = session.get(BackupRecord, backup_id)
    if record is None or (record.deleted_at is not None and not include_deleted):
        raise NotFoundError("备份不存在")
    return record


def list_backups(
    session: Session, *, page: int = 1, page_size: int = 20
) -> dict[str, Any]:
    conditions = [BackupRecord.deleted_at.is_(None)]
    total = int(
        session.scalar(select(func.count()).select_from(BackupRecord).where(*conditions))
        or 0
    )
    rows = session.scalars(
        select(BackupRecord)
        .where(*conditions)
        .order_by(BackupRecord.created_at.desc(), BackupRecord.id.desc())
        .offset((page - 1) * page_size)
        .limit(page_size)
    ).all()
    return {
        "items": [serialize_backup(row) for row in rows],
        "total": total,
        "page": page,
        "page_size": page_size,
    }


def create_backup_task(
    session_factory: sessionmaker[Session],
    *,
    include_uploads: bool | None = None,
    note: str = "",
    backup_type: str = "manual",
) -> dict[str, Any]:
    if backup_type not in BACKUP_TYPES:
        raise ConflictError("不支持的备份类型")
    with session_factory() as session:
        settings_map = get_settings_map(session)
        if include_uploads is None:
            include_uploads = bool(settings_map.get("backup.include_uploads", True))
        backup = BackupRecord(
            id=new_uuid(),
            filename=_new_filename(),
            relative_path="",
            status="pending",
            backup_type=backup_type,
            includes_uploads=1 if include_uploads else 0,
            note=str(note or "").strip() or None,
        )
        backup.relative_path = backup.filename
        session.add(backup)
        session.commit()
        backup_id = backup.id
    task_id = enqueue_task(
        session_factory,
        task_type="backup",
        payload={"backup_id": backup_id},
        related_entity_type="backup",
        related_entity_id=backup_id,
        max_attempts=1,
    )
    with session_factory() as session:
        backup = session.get(BackupRecord, backup_id)
        if backup is not None:
            backup.task_id = task_id
            session.commit()
    with session_factory() as session:
        backup = get_backup_or_404(session, backup_id)
        return {"task_id": task_id, "backup": serialize_backup(backup)}


def _schema_version(connection: sqlite3.Connection) -> str | None:
    try:
        row = connection.execute("SELECT version_num FROM alembic_version").fetchone()
    except sqlite3.Error:
        return None
    return str(row[0]) if row else None


def _sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _upload_members(settings: Settings) -> list[tuple[Path, str, int, str]]:
    root = settings.uploads_dir.resolve()
    items: list[tuple[Path, str, int, str]] = []
    if not root.is_dir():
        return items
    for path in sorted(root.rglob("*")):
        if path.is_symlink() or not path.is_file():
            continue
        try:
            resolved = path.resolve()
            if not resolved.is_relative_to(root):
                continue
        except OSError:
            continue
        relative = resolved.relative_to(root).as_posix()
        items.append((resolved, relative, resolved.stat().st_size, _sha256(resolved)))
    return items


def _snapshot_database(settings: Settings, target: Path) -> None:
    source_path = settings.resolved_database_path
    source = sqlite3.connect(str(source_path), timeout=30)
    try:
        destination = sqlite3.connect(str(target), timeout=30)
        try:
            source.backup(destination)
        finally:
            destination.close()
    finally:
        source.close()


def build_backup_archive(
    settings: Settings,
    *,
    backup_id: str,
    filename: str,
    includes_uploads: bool,
    backup_type: str,
    note: str | None,
) -> dict[str, Any]:
    backups_dir = settings.backups_dir
    backups_dir.mkdir(parents=True, exist_ok=True)
    final_path = backups_dir / filename
    temp_dir = Path(tempfile.mkdtemp(prefix=".backup-", dir=backups_dir))
    temp_zip = backups_dir / f".{filename}.tmp"
    try:
        snapshot = temp_dir / "database.sqlite3"
        _snapshot_database(settings, snapshot)
        connection = sqlite3.connect(str(snapshot))
        try:
            schema_version = _schema_version(connection)
        finally:
            connection.close()
        uploads = _upload_members(settings) if includes_uploads else []
        manifest = {
            "format": 1,
            "app_version": __version__,
            "schema_version": schema_version,
            "created_at": now_ms(),
            "backup_id": backup_id,
            "backup_type": backup_type,
            "includes_uploads": includes_uploads,
            "note": note,
            "database": {
                "filename": "database.sqlite3",
                "size_bytes": snapshot.stat().st_size,
                "sha256": _sha256(snapshot),
            },
            "uploads": {
                "included": includes_uploads,
                "files": [
                    {"path": relative, "size_bytes": size, "sha256": digest}
                    for _path, relative, size, digest in uploads
                ],
            },
        }
        manifest_path = temp_dir / "manifest.json"
        manifest_path.write_text(
            json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf-8"
        )
        with zipfile.ZipFile(temp_zip, "w", compression=zipfile.ZIP_DEFLATED) as archive:
            archive.write(snapshot, arcname="database.sqlite3")
            archive.write(manifest_path, arcname="manifest.json")
            for path, relative, _size, _digest in uploads:
                archive.write(path, arcname=f"uploads/{relative}")
        os.replace(temp_zip, final_path)
        return {
            "backup_id": backup_id,
            "filename": filename,
            "size_bytes": final_path.stat().st_size,
            "sha256": _sha256(final_path),
            "includes_uploads": includes_uploads,
            "manifest": manifest,
        }
    finally:
        temp_zip.unlink(missing_ok=True)
        shutil.rmtree(temp_dir, ignore_errors=True)


def execute_backup(ctx: TaskContext, settings: Settings) -> TaskResult:
    backup_id = ctx.payload.get("backup_id")
    if not isinstance(backup_id, str) or not backup_id:
        raise PermanentTaskError("备份任务缺少 backup_id")
    with ctx.session_factory() as session:
        backup = session.get(BackupRecord, backup_id)
        if backup is None:
            raise PermanentTaskError("备份记录不存在")
        if backup.status == "deleted":
            raise PermanentTaskError("备份已删除")
        backup.status = "running"
        backup.error_message = None
        session.commit()
    try:
        ctx.check_cancelled()
        ctx.set_progress(10)
        result = build_backup_archive(
            settings,
            backup_id=backup_id,
            filename=backup.filename,
            includes_uploads=bool(backup.includes_uploads),
            backup_type=backup.backup_type,
            note=backup.note,
        )
        ctx.check_cancelled()
    except TaskCancelled:
        with ctx.session_factory() as session:
            record = session.get(BackupRecord, backup_id)
            if record is not None and record.status == "running":
                record.status = "failed"
                record.error_message = "备份已取消"
                record.completed_at = now_ms()
                session.commit()
        raise
    except Exception as exc:
        with ctx.session_factory() as session:
            record = session.get(BackupRecord, backup_id)
            if record is not None and record.status in ACTIVE_STATUSES:
                record.status = "failed"
                record.error_message = str(exc) or exc.__class__.__name__
                record.completed_at = now_ms()
                session.commit()
        raise PermanentTaskError(str(exc) or "备份失败") from exc
    with ctx.session_factory() as session:
        record = session.get(BackupRecord, backup_id)
        if record is None:
            raise PermanentTaskError("备份记录缺失")
        record.status = "succeeded"
        record.size_bytes = result["size_bytes"]
        record.sha256 = result["sha256"]
        record.completed_at = now_ms()
        record.error_message = None
        session.commit()
    with ctx.session_factory() as session:
        prune_backups(session, settings, get_settings_map(session))
    return TaskResult(
        status="succeeded",
        result={
            "backup_id": backup_id,
            "filename": result["filename"],
            "size_bytes": result["size_bytes"],
            "sha256": result["sha256"],
        },
        progress=100,
    )


def safe_backup_path(settings: Settings, record: BackupRecord) -> Path:
    root = settings.backups_dir.resolve()
    candidate = (root / record.relative_path).resolve()
    if not candidate.is_relative_to(root):
        raise NotFoundError("备份文件不存在")
    return candidate


def delete_backup(session: Session, settings: Settings, record: BackupRecord) -> BackupRecord:
    if record.deleted_at is not None:
        return record
    if record.status in ACTIVE_STATUSES:
        raise ConflictError("备份任务仍在进行中，不能删除", data={"status": record.status})
    path = safe_backup_path(settings, record)
    if path.is_file():
        path.unlink()
    record.status = "deleted"
    record.deleted_at = now_ms()
    session.commit()
    return record


def prune_backups(
    session: Session, settings: Settings, settings_map: dict[str, Any] | None = None
) -> int:
    settings_map = settings_map or get_settings_map(session)
    keep = max(1, int(settings_map.get("backup.retention_count", 20) or 20))
    rows = session.scalars(
        select(BackupRecord)
        .where(BackupRecord.deleted_at.is_(None))
        .order_by(BackupRecord.created_at.desc(), BackupRecord.id.desc())
    ).all()
    removed = 0
    for record in rows[keep:]:
        if record.status in ACTIVE_STATUSES:
            continue
        path = safe_backup_path(settings, record)
        if path.is_file():
            path.unlink()
        record.status = "deleted"
        record.deleted_at = now_ms()
        removed += 1
    if removed:
        session.commit()
    return removed


def enqueue_auto_backup_if_due(
    session_factory: sessionmaker[Session], settings: Settings
) -> str | None:
    with session_factory() as session:
        settings_map = get_settings_map(session)
        if not settings_map.get("backup.auto_enabled", False):
            return None
        active = session.scalar(
            select(func.count())
            .select_from(BackupRecord)
            .where(
                BackupRecord.deleted_at.is_(None),
                BackupRecord.status.in_(list(ACTIVE_STATUSES)),
            )
        )
        if active:
            return None
        latest = session.scalar(
            select(BackupRecord)
            .where(BackupRecord.deleted_at.is_(None))
            .order_by(BackupRecord.created_at.desc(), BackupRecord.id.desc())
            .limit(1)
        )
        interval_hours = int(settings_map.get("backup.auto_interval_hours", 24) or 24)
        if latest is not None and now_ms() - latest.created_at < interval_hours * 3600 * 1000:
            return None
        include_uploads = bool(settings_map.get("backup.include_uploads", True))
    created = create_backup_task(
        session_factory,
        include_uploads=include_uploads,
        note="自动备份",
        backup_type="auto",
    )
    return created["task_id"]
