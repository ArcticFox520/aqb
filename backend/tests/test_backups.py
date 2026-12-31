import hashlib
import json
import sqlite3
import zipfile
from concurrent.futures import ThreadPoolExecutor

from app.db.base import now_ms
from app.models import BackupRecord
from app.services import backup_service
from app.workers.handlers import build_default_registry
from app.workers.runner import TaskWorker


def _worker(session_factory, settings):
    return TaskWorker(
        session_factory,
        build_default_registry(settings),
        settings,
        worker_id="backup-worker",
    )


def _create(client, **payload):
    response = client.post("/api/v1/backups", json=payload)
    assert response.status_code == 202, response.text
    return response.json()["data"]


def test_backup_worker_creates_consistent_archive_with_manifest_and_uploads(
    client, session_factory, settings
):
    first_bank = client.post("/api/v1/banks", json={"name": "备份前题库"}).json()["data"]
    settings.uploads_dir.mkdir(parents=True, exist_ok=True)
    (settings.uploads_dir / "documents").mkdir(parents=True, exist_ok=True)
    (settings.uploads_dir / "documents" / "backup-sample.txt").write_text(
        "真实上传文件", encoding="utf-8"
    )
    settings.keys_dir.mkdir(parents=True, exist_ok=True)
    (settings.keys_dir / "master.key").write_text("SECRET-MASTER-KEY", encoding="utf-8")
    settings.logs_dir.mkdir(parents=True, exist_ok=True)
    (settings.logs_dir / "app.log").write_text("log-secret", encoding="utf-8")

    created = _create(client, include_uploads=True, note="阶段六备份")
    task_id = created["task_id"]
    backup_id = created["backup"]["id"]
    assert created["backup"]["status"] == "pending"
    assert task_id

    assert _worker(session_factory, settings).run_once() is True
    detail = client.get(f"/api/v1/backups/{backup_id}").json()["data"]
    assert detail["status"] == "succeeded", detail
    assert detail["includes_uploads"] is True
    assert detail["sha256"]
    assert detail["size_bytes"] > 0
    archive_path = settings.backups_dir / detail["filename"]
    assert archive_path.is_file()
    assert hashlib.sha256(archive_path.read_bytes()).hexdigest() == detail["sha256"]

    with zipfile.ZipFile(archive_path) as archive:
        names = set(archive.namelist())
        assert "database.sqlite3" in names
        assert "manifest.json" in names
        assert "uploads/documents/backup-sample.txt" in names
        assert not any(name.startswith("keys/") for name in names)
        assert not any(name.startswith("logs/") for name in names)
        manifest = json.loads(archive.read("manifest.json").decode("utf-8"))
        assert manifest["backup_type"] == "manual"
        assert manifest["includes_uploads"] is True
        assert manifest["note"] == "阶段六备份"
        assert manifest["database"]["sha256"]
        assert manifest["uploads"]["files"][0]["path"] == "documents/backup-sample.txt"
        snapshot_path = archive_path.parent / f"inspect-{backup_id}.db"
        snapshot_path.write_bytes(archive.read("database.sqlite3"))
        try:
            connection = sqlite3.connect(snapshot_path)
            try:
                assert connection.execute("select name from question_banks").fetchall() == [
                    ("备份前题库",)
                ]
            finally:
                connection.close()
        finally:
            snapshot_path.unlink(missing_ok=True)

    second_bank = client.post("/api/v1/banks", json={"name": "备份后题库"}).json()["data"]
    assert second_bank["id"] != first_bank["id"]

    download = client.get(f"/api/v1/backups/{backup_id}/download")
    assert download.status_code == 200
    assert download.content == archive_path.read_bytes()
    assert download.headers["content-type"].startswith("application/zip")

    listed = client.get("/api/v1/backups").json()["data"]
    assert listed["total"] >= 1
    assert listed["items"][0]["id"] == backup_id


def test_delete_backup_removes_file_and_keeps_audit_record(
    client, session_factory, settings
):
    created = _create(client, include_uploads=False)
    backup_id = created["backup"]["id"]
    assert _worker(session_factory, settings).run_once() is True
    detail = client.get(f"/api/v1/backups/{backup_id}").json()["data"]
    archive_path = settings.backups_dir / detail["filename"]
    assert archive_path.is_file()
    deleted = client.delete(f"/api/v1/backups/{backup_id}")
    assert deleted.status_code == 200
    assert deleted.json()["data"]["status"] == "deleted"
    assert not archive_path.exists()
    assert client.get("/api/v1/backups").json()["data"]["total"] == 0
    audit = client.get(f"/api/v1/backups/{backup_id}")
    assert audit.status_code == 200
    assert audit.json()["data"]["status"] == "deleted"


def test_delete_backup_tolerates_an_already_missing_file(
    client, session_factory, settings
):
    created = _create(client, include_uploads=False)
    backup_id = created["backup"]["id"]
    assert _worker(session_factory, settings).run_once() is True
    detail = client.get(f"/api/v1/backups/{backup_id}").json()["data"]
    (settings.backups_dir / detail["filename"]).unlink()
    deleted = client.delete(f"/api/v1/backups/{backup_id}")
    assert deleted.status_code == 200
    assert deleted.json()["data"]["status"] == "deleted"


def test_delete_backup_conflicts_while_task_is_active(client, session_factory, settings):
    created = _create(client, include_uploads=False)
    backup_id = created["backup"]["id"]
    conflict = client.delete(f"/api/v1/backups/{backup_id}")
    assert conflict.status_code == 409
    assert conflict.json()["code"] == 40901
    assert _worker(session_factory, settings).run_once() is True
    assert client.delete(f"/api/v1/backups/{backup_id}").status_code == 200


def test_auto_backup_is_due_only_when_enabled_and_not_active(
    client, session_factory, settings
):
    assert client.put(
        "/api/v1/settings",
        json={"settings": {"backup.auto_enabled": True, "backup.auto_interval_hours": 1}},
    ).status_code == 200
    assert backup_service.enqueue_auto_backup_if_due(session_factory, settings)
    assert backup_service.enqueue_auto_backup_if_due(session_factory, settings) is None
    assert _worker(session_factory, settings).run_once() is True
    detail = client.get("/api/v1/backups").json()["data"]["items"][0]
    assert detail["backup_type"] == "auto"
    assert backup_service.enqueue_auto_backup_if_due(session_factory, settings) is None
    with session_factory() as session:
        record = session.get(BackupRecord, detail["id"])
        record.created_at = now_ms() - 2 * 3600 * 1000
        session.commit()
    assert backup_service.enqueue_auto_backup_if_due(session_factory, settings)


def test_successful_backups_apply_retention_and_keep_newest(
    client, session_factory, settings
):
    assert client.put(
        "/api/v1/settings", json={"settings": {"backup.retention_count": 2}}
    ).status_code == 200
    ids = []
    for _ in range(3):
        created = _create(client, include_uploads=False)
        ids.append(created["backup"]["id"])
        assert _worker(session_factory, settings).run_once() is True
    listed = client.get("/api/v1/backups").json()["data"]
    assert listed["total"] == 2
    assert ids[0] not in {item["id"] for item in listed["items"]}
    oldest = client.get(f"/api/v1/backups/{ids[0]}").json()["data"]
    assert oldest["status"] == "deleted"
    with session_factory() as session:
        assert session.query(BackupRecord).count() == 3
        assert (
            session.query(BackupRecord)
            .filter(BackupRecord.status == "deleted")
            .count()
            == 1
        )


def test_pre_restore_backups_are_never_pruned_by_retention(
    client, session_factory, settings
):
    assert client.put(
        "/api/v1/settings", json={"settings": {"backup.retention_count": 1}}
    ).status_code == 200
    pre = backup_service.create_backup_now(
        session_factory,
        settings,
        backup_type="pre_restore",
        note="安全保底",
        include_uploads=False,
    )
    for _ in range(2):
        _create(client, include_uploads=False)
        assert _worker(session_factory, settings).run_once() is True
    listed = client.get("/api/v1/backups").json()["data"]
    assert any(item["id"] == pre["id"] for item in listed["items"])
    assert (settings.backups_dir / pre["filename"]).is_file()


def test_auto_backup_enqueue_is_serialized_across_threads(
    client, session_factory, settings
):
    assert client.put(
        "/api/v1/settings",
        json={"settings": {"backup.auto_enabled": True, "backup.auto_interval_hours": 1}},
    ).status_code == 200
    with ThreadPoolExecutor(max_workers=2) as pool:
        results = list(
            pool.map(
                lambda _: backup_service.enqueue_auto_backup_if_due(
                    session_factory, settings
                ),
                range(2),
            )
        )
    assert len([item for item in results if item]) == 1
    assert client.get("/api/v1/backups").json()["data"]["total"] == 1


def test_stale_running_backup_record_is_reconciled(
    client, session_factory, settings
):
    with session_factory() as session:
        session.add(
            BackupRecord(
                id=__import__("uuid").uuid4().hex,
                filename="stale.zip",
                relative_path="stale.zip",
                status="running",
                backup_type="pre_restore",
                includes_uploads=0,
                created_at=now_ms() - 11 * 60 * 1000,
            )
        )
        session.commit()
    assert backup_service.reconcile_stale_backups(session_factory) == 1
    record = client.get("/api/v1/backups").json()["data"]["items"][0]
    assert record["status"] == "failed"
    assert "中断" in record["error_message"]
