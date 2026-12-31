import hashlib
import json
import os
import sqlite3
import zipfile
from concurrent.futures import ThreadPoolExecutor

from sqlalchemy import text

from app.models import BackgroundTask
from app.services import backup_service, maintenance
from app.workers.queue import claim_next_task
from app.workers.handlers import build_default_registry
from app.workers.queue import enqueue_task
from app.workers.runner import TaskWorker


def _worker(session_factory, settings):
    return TaskWorker(
        session_factory,
        build_default_registry(settings),
        settings,
        worker_id="restore-worker",
    )


def _create(client, **payload):
    response = client.post("/api/v1/backups", json=payload)
    assert response.status_code == 202, response.text
    return response.json()["data"]


def _restore(client, backup_id, **payload):
    return client.post(
        f"/api/v1/backups/{backup_id}/restore",
        json={"confirm": True, **payload},
    )


def test_restore_reverts_database_and_uploads_and_records_safety_backup(
    client, session_factory, settings, engine
):
    before = client.post("/api/v1/banks", json={"name": "恢复前题库"}).json()["data"]
    settings.uploads_dir.mkdir(parents=True, exist_ok=True)
    (settings.uploads_dir / "documents").mkdir(parents=True, exist_ok=True)
    (settings.uploads_dir / "documents" / "before.txt").write_text(
        "before", encoding="utf-8"
    )
    created = _create(client, include_uploads=True, note="恢复测试")
    backup_id = created["backup"]["id"]
    assert _worker(session_factory, settings).run_once() is True
    after = client.post("/api/v1/banks", json={"name": "恢复后题库"}).json()["data"]
    (settings.uploads_dir / "documents" / "after.txt").write_text(
        "after", encoding="utf-8"
    )
    engine.dispose()
    response = _restore(client, backup_id, restore_uploads=True)
    assert response.status_code == 200, response.text
    data = response.json()["data"]
    assert data["restored"] is True
    assert data["backup_id"] == backup_id
    assert data["pre_restore_backup_id"]
    assert not maintenance.is_maintenance(settings)

    names = [
        item["name"]
        for item in client.get("/api/v1/banks").json()["data"]["items"]
    ]
    assert "恢复前题库" in names
    assert "恢复后题库" not in names
    assert (settings.uploads_dir / "documents" / "before.txt").is_file()
    assert not (settings.uploads_dir / "documents" / "after.txt").exists()

    detail = client.get(f"/api/v1/backups/{backup_id}").json()["data"]
    assert detail["restore_count"] == 1
    assert detail["last_restored_at"]
    backups = client.get("/api/v1/backups").json()["data"]["items"]
    pre = next(item for item in backups if item["backup_type"] == "pre_restore")
    assert pre["id"] == data["pre_restore_backup_id"]
    assert pre["status"] == "succeeded"
    assert (settings.backups_dir / pre["filename"]).is_file()


def test_restore_requires_explicit_confirmation(client):
    response = client.post(
        "/api/v1/backups/not-a-real-backup/restore",
        json={"confirm": False},
    )
    assert response.status_code == 400
    assert "确认" in response.json()["message"]


def test_restore_rejects_corrupt_archive_without_changing_data(
    client, session_factory, settings
):
    client.post("/api/v1/banks", json={"name": "损坏前题库"})
    created = _create(client, include_uploads=False)
    backup_id = created["backup"]["id"]
    assert _worker(session_factory, settings).run_once() is True
    client.post("/api/v1/banks", json={"name": "损坏后题库"})
    archive_path = settings.backups_dir / created["backup"]["filename"]
    with archive_path.open("ab") as handle:
        handle.write(b"corrupt")
    response = _restore(client, backup_id)
    assert response.status_code == 400, response.text
    assert not maintenance.is_maintenance(settings)
    names = [
        item["name"]
        for item in client.get("/api/v1/banks").json()["data"]["items"]
    ]
    assert "损坏前题库" in names
    assert "损坏后题库" in names
    backups = client.get("/api/v1/backups").json()["data"]["items"]
    assert not any(item["backup_type"] == "pre_restore" for item in backups)


def test_restore_rejects_future_schema_before_maintenance(
    client, session_factory, settings
):
    client.post("/api/v1/banks", json={"name": "未来版本题库"})
    created = _create(client, include_uploads=False)
    backup_id = created["backup"]["id"]
    assert _worker(session_factory, settings).run_once() is True
    archive_path = settings.backups_dir / created["backup"]["filename"]
    temp_zip = archive_path.with_suffix(".rewrite")
    with zipfile.ZipFile(archive_path) as source, zipfile.ZipFile(
        temp_zip, "w", compression=zipfile.ZIP_DEFLATED
    ) as target:
        for name in source.namelist():
            content = source.read(name)
            if name == "manifest.json":
                manifest = json.loads(content.decode("utf-8"))
                manifest["schema_version"] = "future_schema"
                content = json.dumps(manifest, ensure_ascii=False).encode("utf-8")
            target.writestr(name, content)
    os.replace(temp_zip, archive_path)
    with session_factory() as session:
        record = backup_service.get_backup_or_404(session, backup_id)
        record.sha256 = hashlib.sha256(archive_path.read_bytes()).hexdigest()
        session.commit()
    with session_factory() as session:
        before_names = [
            row[0]
            for row in session.execute(
                text("select name from question_banks")
            ).fetchall()
        ]
    response = _restore(client, backup_id)
    assert response.status_code == 400, response.text
    assert not maintenance.is_maintenance(settings)
    with session_factory() as session:
        after_names = [
            row[0]
            for row in session.execute(
                text("select name from question_banks")
            ).fetchall()
        ]
    assert after_names == before_names


def test_restore_rejects_database_version_mismatching_manifest(
    client, session_factory, settings
):
    created = _create(client, include_uploads=False)
    backup_id = created["backup"]["id"]
    assert _worker(session_factory, settings).run_once() is True
    archive_path = settings.backups_dir / created["backup"]["filename"]
    temp_db = settings.resolved_data_dir / "inspect-version.db"
    with zipfile.ZipFile(archive_path) as archive:
        temp_db.write_bytes(archive.read("database.sqlite3"))
    connection = sqlite3.connect(temp_db)
    try:
        connection.execute(
            "UPDATE alembic_version SET version_num='future_schema'"
        )
        connection.commit()
    finally:
        connection.close()
    new_db_sha = hashlib.sha256(temp_db.read_bytes()).hexdigest()
    rewrite_path = archive_path.with_suffix(".version-rewrite")
    with zipfile.ZipFile(archive_path) as source, zipfile.ZipFile(
        rewrite_path, "w", compression=zipfile.ZIP_DEFLATED
    ) as target:
        for name in source.namelist():
            content = source.read(name)
            if name == "database.sqlite3":
                content = temp_db.read_bytes()
            elif name == "manifest.json":
                manifest = json.loads(content.decode("utf-8"))
                manifest["database"]["sha256"] = new_db_sha
                content = json.dumps(manifest, ensure_ascii=False).encode("utf-8")
            target.writestr(name, content)
    os.replace(rewrite_path, archive_path)
    temp_db.unlink(missing_ok=True)
    with session_factory() as session:
        record = backup_service.get_backup_or_404(session, backup_id)
        record.sha256 = hashlib.sha256(archive_path.read_bytes()).hexdigest()
        session.commit()
    response = _restore(client, backup_id)
    assert response.status_code == 400, response.text
    assert "Schema" in response.json()["message"] or "版本" in response.json()["message"]


def test_maintenance_blocks_writes_and_worker_claims(client, session_factory, settings):
    maintenance.enter_maintenance(settings, "test")
    try:
        blocked = client.post("/api/v1/banks", json={"name": "维护中写入"})
        assert blocked.status_code == 503
        assert blocked.json()["code"] == 50302
        assert blocked.headers["X-Request-ID"] == blocked.json()["request_id"]
        assert client.get("/api/v1/system/health").status_code == 200
        task_id = enqueue_task(
            session_factory, task_type="stats_rebuild", payload={}, max_attempts=1
        )
        assert (
            claim_next_task(
                session_factory,
                worker_id="maintenance-check",
                lease_seconds=60,
                blocked=lambda: maintenance.is_maintenance(settings),
            )
            is None
        )
        assert _worker(session_factory, settings).run_once() is False
        with session_factory() as session:
            assert session.get(BackgroundTask, task_id).status == "pending"
    finally:
        maintenance.leave_maintenance(settings)


def test_restore_failure_after_replacement_rolls_back_pre_restore(
    client, session_factory, settings, engine, monkeypatch
):
    client.post("/api/v1/banks", json={"name": "回滚前题库"})
    created = _create(client, include_uploads=False)
    backup_id = created["backup"]["id"]
    assert _worker(session_factory, settings).run_once() is True
    client.post("/api/v1/banks", json={"name": "回滚后题库"})

    def fail_finalize(*args, **kwargs):
        raise RuntimeError("forced finalize failure")

    monkeypatch.setattr(backup_service, "finalize_restore", fail_finalize)
    engine.dispose()
    response = _restore(client, backup_id)
    assert response.status_code == 503, response.text
    assert not maintenance.is_maintenance(settings)
    names = [
        item["name"]
        for item in client.get("/api/v1/banks").json()["data"]["items"]
    ]
    assert "回滚后题库" in names
    assert "回滚前题库" in names


def test_restore_failure_after_uploads_move_rolls_back_uploads(
    client, session_factory, settings, engine, monkeypatch
):
    client.post("/api/v1/banks", json={"name": "上传回滚题库"})
    settings.uploads_dir.mkdir(parents=True, exist_ok=True)
    (settings.uploads_dir / "documents").mkdir(parents=True, exist_ok=True)
    (settings.uploads_dir / "documents" / "before.txt").write_text(
        "before", encoding="utf-8"
    )
    created = _create(client, include_uploads=True)
    backup_id = created["backup"]["id"]
    assert _worker(session_factory, settings).run_once() is True
    (settings.uploads_dir / "documents" / "after.txt").write_text(
        "after", encoding="utf-8"
    )

    def fail_upload_install(*args, **kwargs):
        raise OSError("forced uploads installation failure")

    monkeypatch.setattr(
        backup_service, "_install_extracted_uploads", fail_upload_install
    )
    engine.dispose()
    response = _restore(client, backup_id, restore_uploads=True)
    assert response.status_code == 503, response.text
    assert not maintenance.is_maintenance(settings)
    assert (settings.uploads_dir / "documents" / "before.txt").is_file()
    assert (settings.uploads_dir / "documents" / "after.txt").is_file()


def test_maintenance_acquire_is_exclusive_and_owner_checked(settings):
    assert maintenance.acquire_maintenance(settings, "test-a", "owner-a")
    assert not maintenance.acquire_maintenance(settings, "test-b", "owner-b")
    assert maintenance.is_maintenance(settings)
    assert not maintenance.release_maintenance(settings, "owner-b")
    assert maintenance.is_maintenance(settings)
    assert maintenance.release_maintenance(settings, "owner-a")
    assert not maintenance.is_maintenance(settings)


def test_concurrent_maintenance_acquire_allows_only_one(settings):
    def attempt(owner):
        return maintenance.acquire_maintenance(settings, "race", owner)

    with ThreadPoolExecutor(max_workers=2) as pool:
        results = list(pool.map(attempt, ["owner-1", "owner-2"]))
    assert sorted(results) == [False, True]
    assert maintenance.is_maintenance(settings)
    maintenance.leave_maintenance(settings)
