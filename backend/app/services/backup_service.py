"""Backup archives, records and the worker-side backup job."""
from __future__ import annotations

import hashlib
import json
import os
import shutil
import sqlite3
import tempfile
import time
import zipfile
from pathlib import Path, PurePosixPath
from typing import Any
from uuid import uuid4

from alembic import command
from alembic.config import Config
from alembic.script import ScriptDirectory
from sqlalchemy import func, select, text
from sqlalchemy.orm import Session, sessionmaker

from app import __version__
from app.core.config import Settings
from app.core.errors import (
    AppError,
    BusinessValidationError,
    ConflictError,
    NotFoundError,
    UnavailableError,
)
from app.db.base import now_ms, new_uuid
from app.db.seed import seed_default_settings
from app.models import BackupRecord, BackgroundTask
from app.services import maintenance, statistics_service
from app.services.settings_service import get_settings_map
from app.workers.context import (
    PermanentTaskError,
    TaskCancelled,
    TaskContext,
    TaskResult,
)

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
        session.execute(text("BEGIN IMMEDIATE"))
        settings_map = get_settings_map(session)
        if include_uploads is None:
            include_uploads = bool(settings_map.get("backup.include_uploads", True))
        backup, task = _insert_backup_and_task(
            session,
            include_uploads=include_uploads,
            note=note,
            backup_type=backup_type,
        )
        session.commit()
        return {"task_id": task.id, "backup": serialize_backup(backup)}


def _insert_backup_and_task(
    session: Session,
    *,
    include_uploads: bool,
    note: str,
    backup_type: str,
) -> tuple[BackupRecord, BackgroundTask]:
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
    task = BackgroundTask(
        task_type="backup",
        payload_json=json.dumps({"backup_id": backup.id}, ensure_ascii=False),
        related_entity_type="backup",
        related_entity_id=backup.id,
        max_attempts=1,
    )
    session.add(task)
    session.flush()
    backup.task_id = task.id
    return backup, task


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
    try:
        with ctx.session_factory() as session:
            prune_backups(session, settings)
    except Exception:
        import logging

        logging.getLogger("aqb.backup").exception("backup retention failed")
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
    record_id = record.id
    session.rollback()
    session.execute(text("BEGIN IMMEDIATE"))
    record = session.get(BackupRecord, record_id)
    if record is None:
        raise NotFoundError("备份不存在")
    if record.deleted_at is not None:
        session.rollback()
        return record
    if record.status in ACTIVE_STATUSES:
        session.rollback()
        raise ConflictError("备份任务仍在进行中，不能删除", data={"status": record.status})
    path = safe_backup_path(settings, record)
    path.unlink(missing_ok=True)
    record.status = "deleted"
    record.deleted_at = now_ms()
    session.commit()
    return record


def prune_backups(
    session: Session, settings: Settings, settings_map: dict[str, Any] | None = None
) -> int:
    session.rollback()
    session.execute(text("BEGIN IMMEDIATE"))
    settings_map = get_settings_map(session)
    keep = max(1, int(settings_map.get("backup.retention_count", 20) or 20))
    rows = session.scalars(
        select(BackupRecord)
        .where(
            BackupRecord.deleted_at.is_(None),
            BackupRecord.backup_type != "pre_restore",
        )
        .order_by(BackupRecord.created_at.desc(), BackupRecord.id.desc())
    ).all()
    removed = 0
    for record in rows[keep:]:
        if record.status in ACTIVE_STATUSES:
            continue
        path = safe_backup_path(settings, record)
        path.unlink(missing_ok=True)
        record.status = "deleted"
        record.deleted_at = now_ms()
        removed += 1
    if removed:
        session.commit()
    else:
        session.rollback()
    return removed


def enqueue_auto_backup_if_due(
    session_factory: sessionmaker[Session], settings: Settings
) -> str | None:
    with session_factory() as session:
        session.execute(text("BEGIN IMMEDIATE"))
        _reconcile_stale_backups(session)
        settings_map = get_settings_map(session)
        if not settings_map.get("backup.auto_enabled", False):
            session.rollback()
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
            session.rollback()
            return None
        latest = session.scalar(
            select(BackupRecord)
            .where(BackupRecord.deleted_at.is_(None))
            .order_by(BackupRecord.created_at.desc(), BackupRecord.id.desc())
            .limit(1)
        )
        interval_hours = int(settings_map.get("backup.auto_interval_hours", 24) or 24)
        if latest is not None and now_ms() - latest.created_at < interval_hours * 3600 * 1000:
            session.rollback()
            return None
        include_uploads = bool(settings_map.get("backup.include_uploads", True))
        backup, task = _insert_backup_and_task(
            session,
            include_uploads=include_uploads,
            note="自动备份",
            backup_type="auto",
        )
        session.commit()
        return task.id


def _reconcile_stale_backups(session: Session, *, now: int | None = None) -> int:
    now = now if now is not None else now_ms()
    records = session.scalars(
        select(BackupRecord).where(
            BackupRecord.deleted_at.is_(None),
            BackupRecord.status.in_(list(ACTIVE_STATUSES)),
        )
    ).all()
    changed = 0
    for record in records:
        if record.task_id:
            task = session.get(BackgroundTask, record.task_id)
            if task is None or task.status in {"failed", "cancelled"}:
                record.status = "failed"
                record.error_message = (
                    "备份任务不存在或已失败"
                    if task is None
                    else task.error_message or "备份任务已失败"
                )
                record.completed_at = now
                changed += 1
            elif task.status == "succeeded":
                try:
                    result = json.loads(task.result_json or "{}")
                except (TypeError, ValueError):
                    result = {}
                record.status = "succeeded"
                record.size_bytes = result.get("size_bytes")
                record.sha256 = result.get("sha256")
                record.completed_at = task.finished_at or now
                record.error_message = None
                changed += 1
        elif record.status == "running" and now - record.created_at > 10 * 60 * 1000:
            record.status = "failed"
            record.error_message = "备份进程中断，未完成备份"
            record.completed_at = now
            changed += 1
    return changed


def reconcile_stale_backups(
    session_factory: sessionmaker[Session], *, now: int | None = None
) -> int:
    with session_factory() as session:
        session.execute(text("BEGIN IMMEDIATE"))
        count = _reconcile_stale_backups(session, now=now)
        if count:
            session.commit()
        else:
            session.rollback()
        return count


def create_backup_now(
    session_factory: sessionmaker[Session],
    settings: Settings,
    *,
    backup_type: str = "pre_restore",
    note: str = "",
    include_uploads: bool = True,
) -> dict[str, Any]:
    with session_factory() as session:
        backup = BackupRecord(
            id=new_uuid(),
            filename=_new_filename(),
            relative_path="",
            status="running",
            backup_type=backup_type,
            includes_uploads=1 if include_uploads else 0,
            note=note or None,
        )
        backup.relative_path = backup.filename
        session.add(backup)
        session.commit()
        backup_id = backup.id
        filename = backup.filename
    try:
        result = build_backup_archive(
            settings,
            backup_id=backup_id,
            filename=filename,
            includes_uploads=include_uploads,
            backup_type=backup_type,
            note=note or None,
        )
    except Exception as exc:
        with session_factory() as session:
            record = session.get(BackupRecord, backup_id)
            if record is not None:
                record.status = "failed"
                record.error_message = str(exc) or exc.__class__.__name__
                record.completed_at = now_ms()
                session.commit()
        raise
    with session_factory() as session:
        record = session.get(BackupRecord, backup_id)
        if record is None:
            raise NotFoundError("备份记录不存在")
        record.status = "succeeded"
        record.size_bytes = result["size_bytes"]
        record.sha256 = result["sha256"]
        record.completed_at = now_ms()
        session.commit()
        return serialize_backup(record)


def _capture_backup(record: BackupRecord) -> dict[str, Any]:
    return {
        "id": record.id,
        "filename": record.filename,
        "relative_path": record.relative_path,
        "size_bytes": record.size_bytes,
        "sha256": record.sha256,
        "status": record.status,
        "backup_type": record.backup_type,
        "includes_uploads": record.includes_uploads,
        "task_id": record.task_id,
        "note": record.note,
        "created_at": record.created_at,
        "completed_at": record.completed_at,
        "error_message": record.error_message,
        "deleted_at": record.deleted_at,
        "last_restored_at": record.last_restored_at,
        "restore_count": record.restore_count,
    }


def _upsert_backup(session: Session, data: dict[str, Any]) -> BackupRecord:
    record = session.get(BackupRecord, data["id"])
    filename = data["filename"]
    relative_path = data.get("relative_path") or filename
    task_id = data.get("task_id")
    if task_id and session.get(BackgroundTask, task_id) is None:
        task_id = None
    if record is None:
        record = BackupRecord(
            id=data["id"],
            filename=filename,
            relative_path=relative_path,
            created_at=data["created_at"],
        )
        session.add(record)
    for field in (
        "filename",
        "size_bytes",
        "sha256",
        "status",
        "backup_type",
        "includes_uploads",
        "note",
        "created_at",
        "completed_at",
        "error_message",
        "deleted_at",
        "last_restored_at",
        "restore_count",
    ):
        if field in data:
            setattr(record, field, data[field])
    record.relative_path = relative_path
    record.task_id = task_id
    return record


def _schema_compatible(settings: Settings, version: str | None) -> bool:
    if not version:
        return False
    script = ScriptDirectory.from_config(Config(str(settings.alembic_config_path)))
    if version == script.get_current_head():
        return True
    try:
        return script.get_revision(version) is not None
    except Exception:
        return False


def _extract_restore_archive(
    settings: Settings,
    archive_path: Path,
    *,
    expected_sha: str | None,
    target_dir: Path,
    restore_uploads: bool,
) -> dict[str, Any]:
    if not archive_path.is_file():
        raise NotFoundError("备份文件不存在")
    if expected_sha and _sha256(archive_path) != expected_sha:
        raise BusinessValidationError("备份文件校验失败")
    try:
        with zipfile.ZipFile(archive_path) as archive:
            raw_manifest = archive.read("manifest.json")
            manifest = json.loads(raw_manifest.decode("utf-8"))
            if not isinstance(manifest, dict) or manifest.get("format") != 1:
                raise BusinessValidationError("备份清单格式不受支持")
            database_info = manifest.get("database")
            if not isinstance(database_info, dict):
                raise BusinessValidationError("备份缺少数据库清单")
            if not _schema_compatible(settings, manifest.get("schema_version")):
                raise BusinessValidationError("备份数据库版本高于或不属于当前应用版本")
            uploads_info = manifest.get("uploads")
            if restore_uploads and not (
                isinstance(uploads_info, dict) and uploads_info.get("included")
            ):
                raise BusinessValidationError("该备份不包含上传文件")
            for name in archive.namelist():
                if name == "manifest.json":
                    continue
                if name != "database.sqlite3" and not name.startswith("uploads/"):
                    continue
                if name.startswith("uploads/") and not restore_uploads:
                    continue
                member = Path(name)
                posix_member = PurePosixPath(name)
                if (
                    posix_member.is_absolute()
                    or ".." in posix_member.parts
                    or member.is_absolute()
                ):
                    raise BusinessValidationError("备份归档包含非法路径")
                destination = target_dir / member
                destination.parent.mkdir(parents=True, exist_ok=True)
                destination.write_bytes(archive.read(name))
    except (zipfile.BadZipFile, KeyError, ValueError, json.JSONDecodeError) as exc:
        raise BusinessValidationError("备份文件已损坏或不是有效备份") from exc
    database_path = target_dir / "database.sqlite3"
    if not database_path.is_file():
        raise BusinessValidationError("备份缺少数据库文件")
    if _sha256(database_path) != database_info.get("sha256"):
        raise BusinessValidationError("备份数据库校验失败")
    connection = sqlite3.connect(str(database_path))
    try:
        integrity = connection.execute("PRAGMA integrity_check").fetchone()
        database_schema_version = _schema_version(connection)
        tables = {
            row[0]
            for row in connection.execute(
                "SELECT name FROM sqlite_master WHERE type='table'"
            )
        }
    finally:
        connection.close()
    if not integrity or integrity[0] != "ok":
        raise BusinessValidationError("备份数据库完整性检查失败")
    if not {"app_settings", "question_banks", "backup_records"} <= tables:
        raise BusinessValidationError("备份数据库缺少必要业务表")
    manifest_version = manifest.get("schema_version")
    if not database_schema_version or not manifest_version:
        raise BusinessValidationError("备份缺少可验证的 Alembic Schema 版本")
    if str(database_schema_version) != str(manifest_version):
        raise BusinessValidationError("备份清单的 Schema 版本与数据库不一致")
    if not _schema_compatible(settings, str(database_schema_version)):
        raise BusinessValidationError("备份数据库版本高于或不属于当前应用版本")
    if restore_uploads:
        uploads_manifest = (manifest.get("uploads") or {}).get("files", [])
        for item in uploads_manifest:
            relative = item.get("path") if isinstance(item, dict) else None
            if not isinstance(relative, str) or not relative:
                raise BusinessValidationError("备份上传文件清单无效")
            upload_path = (target_dir / "uploads" / relative).resolve()
            upload_root = (target_dir / "uploads").resolve()
            if not upload_path.is_relative_to(upload_root) or not upload_path.is_file():
                raise BusinessValidationError("备份上传文件缺失")
            if _sha256(upload_path) != item.get("sha256"):
                raise BusinessValidationError("备份上传文件校验失败")
    return manifest


def _wait_for_running_tasks(
    session_factory: sessionmaker[Session], timeout_seconds: float = 15.0
) -> None:
    deadline = time.monotonic() + timeout_seconds
    idle_checks = 0
    while True:
        with session_factory() as session:
            running = session.scalars(
                select(BackgroundTask.id).where(BackgroundTask.status == "running")
            ).all()
        if not running:
            idle_checks += 1
            if idle_checks >= 2:
                return
            if time.monotonic() >= deadline:
                return
            time.sleep(0.15)
            continue
        idle_checks = 0
        if time.monotonic() >= deadline:
            raise ConflictError(
                "仍有后台任务运行，请等待完成后再恢复",
                data={"running_task_ids": list(running)},
            )
        time.sleep(0.2)


def _run_pending_migrations(settings: Settings) -> None:
    database_path = settings.resolved_database_path
    connection = sqlite3.connect(str(database_path))
    try:
        has_alembic = connection.execute(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='alembic_version'"
        ).fetchone()
    finally:
        connection.close()
    if not has_alembic:
        return
    config = Config(str(settings.alembic_config_path))
    config.attributes["sqlalchemy_url"] = settings.sqlalchemy_url
    command.upgrade(config, "head")


def _install_extracted_uploads(settings: Settings, work_dir: Path) -> None:
    extracted_uploads = work_dir / "uploads"
    if extracted_uploads.exists():
        os.replace(extracted_uploads, settings.uploads_dir)
    else:
        settings.uploads_dir.mkdir(parents=True, exist_ok=True)


def _replace_database(settings: Settings, engine, new_database: Path) -> None:
    engine.dispose()
    database_path = settings.resolved_database_path
    deadline = time.monotonic() + 6.0
    while True:
        try:
            for suffix in ("-wal", "-shm"):
                Path(f"{database_path}{suffix}").unlink(missing_ok=True)
            os.replace(new_database, database_path)
            return
        except OSError:
            if time.monotonic() >= deadline:
                raise
            time.sleep(0.2)


def finalize_restore(
    session_factory: sessionmaker[Session],
    settings: Settings,
    restored_record: dict[str, Any],
    pre_restore_record: dict[str, Any],
) -> None:
    with session_factory() as session:
        seed_default_settings(session)
        session.flush()
        statistics_service.rebuild_daily_stats(
            session, get_settings_map(session)
        )
        _upsert_backup(session, restored_record)
        _upsert_backup(session, pre_restore_record)
        session.commit()


def _rollback_restore(
    session_factory: sessionmaker[Session],
    settings: Settings,
    engine,
    pre_restore_record: dict[str, Any],
    old_uploads: Path | None,
    uploads_changed: bool,
) -> None:
    rollback_dir = Path(
        tempfile.mkdtemp(prefix=".rollback-", dir=settings.resolved_data_dir)
    )
    try:
        _extract_restore_archive(
            settings,
            settings.backups_dir / pre_restore_record["filename"],
            expected_sha=pre_restore_record.get("sha256"),
            target_dir=rollback_dir,
            restore_uploads=True,
        )
        _replace_database(settings, engine, rollback_dir / "database.sqlite3")
        if uploads_changed:
            if old_uploads is not None and old_uploads.is_dir():
                if settings.uploads_dir.exists():
                    shutil.rmtree(settings.uploads_dir)
                os.replace(old_uploads, settings.uploads_dir)
            elif settings.uploads_dir.exists():
                shutil.rmtree(settings.uploads_dir)
        _run_pending_migrations(settings)
        with session_factory() as session:
            seed_default_settings(session)
            _upsert_backup(
                session, {**pre_restore_record, "status": "succeeded"}
            )
            session.commit()
    finally:
        shutil.rmtree(rollback_dir, ignore_errors=True)


def restore_backup(
    session_factory: sessionmaker[Session],
    settings: Settings,
    engine,
    backup_id: str,
    *,
    restore_uploads: bool = False,
) -> dict[str, Any]:
    with session_factory() as session:
        record = get_backup_or_404(session, backup_id)
        if record.deleted_at is not None:
            raise NotFoundError("备份已删除")
        if record.status != "succeeded":
            raise ConflictError("只有已完成的备份可以恢复", data={"status": record.status})
        restored_record = _capture_backup(record)
        archive_path = safe_backup_path(settings, record)
    work_dir = Path(
        tempfile.mkdtemp(prefix=".restore-", dir=settings.resolved_data_dir)
    )
    entered = False
    database_replaced = False
    uploads_changed = False
    maintenance_owner = uuid4().hex
    old_uploads: Path | None = None
    pre_restore_record: dict[str, Any] | None = None
    try:
        _extract_restore_archive(
            settings,
            archive_path,
            expected_sha=restored_record.get("sha256"),
            target_dir=work_dir,
            restore_uploads=restore_uploads,
        )
        if not maintenance.acquire_maintenance(
            settings, "restore", maintenance_owner
        ):
            raise ConflictError("已有恢复或维护操作进行中")
        entered = True
        _wait_for_running_tasks(session_factory)
        pre_restore_record = create_backup_now(
            session_factory,
            settings,
            backup_type="pre_restore",
            note=f"恢复 {backup_id} 前自动备份",
            include_uploads=True,
        )
        _replace_database(settings, engine, work_dir / "database.sqlite3")
        database_replaced = True
        if restore_uploads:
            old_uploads = settings.uploads_dir.with_name(
                f"uploads.pre-restore-{uuid4().hex[:8]}"
            )
            if settings.uploads_dir.exists():
                os.replace(settings.uploads_dir, old_uploads)
                uploads_changed = True
            _install_extracted_uploads(settings, work_dir)
            uploads_changed = True
        _run_pending_migrations(settings)
        restored_record = {
            **restored_record,
            "status": "succeeded",
            "last_restored_at": now_ms(),
            "restore_count": int(restored_record.get("restore_count") or 0) + 1,
        }
        finalize_restore(
            session_factory, settings, restored_record, pre_restore_record
        )
        if old_uploads is not None and old_uploads.is_dir():
            shutil.rmtree(old_uploads, ignore_errors=True)
            old_uploads = None
        return {
            "restored": True,
            "backup_id": backup_id,
            "pre_restore_backup_id": pre_restore_record["id"],
        }
    except Exception as exc:
        if database_replaced and pre_restore_record is not None:
            try:
                _rollback_restore(
                    session_factory,
                    settings,
                    engine,
                    pre_restore_record,
                    old_uploads,
                    uploads_changed,
                )
            except Exception as rollback_exc:
                raise UnavailableError(
                    "恢复失败，且回滚失败，请人工检查数据目录",
                    data={"error": str(exc), "rollback_error": str(rollback_exc)},
                ) from exc
        if isinstance(exc, AppError):
            raise
        raise UnavailableError(
            "恢复失败，已回滚到恢复前状态", data={"error": str(exc)}
        ) from exc
    finally:
        if entered:
            maintenance.release_maintenance(settings, maintenance_owner)
        shutil.rmtree(work_dir, ignore_errors=True)
