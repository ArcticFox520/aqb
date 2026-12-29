from app.models import BackgroundTask, BackgroundTaskLog
from app.workers.queue import enqueue_task


def test_task_list_detail_logs_and_cancel(client, session_factory, session):
    task_id = enqueue_task(
        session_factory,
        task_type="backup",
        payload={"reason": "manual"},
        related_entity_type="document",
        related_entity_id="doc-1",
    )
    with session_factory() as db:
        db.add(BackgroundTaskLog(task_id=task_id, level="info", message="hello"))
        db.commit()

    response = client.get("/api/v1/tasks")
    assert response.status_code == 200
    body = response.json()
    assert body["code"] == 0
    assert body["data"]["total"] >= 1
    assert body["data"]["items"][0]["id"] == task_id

    response = client.get(f"/api/v1/tasks/{task_id}")
    assert response.status_code == 200
    detail = response.json()["data"]
    assert detail["payload"] == {"reason": "manual"}
    assert detail["related_entity_id"] == "doc-1"

    response = client.get(f"/api/v1/tasks/{task_id}/logs")
    assert response.status_code == 200
    logs = response.json()["data"]["items"]
    assert any(item["message"] == "hello" for item in logs)

    response = client.post(f"/api/v1/tasks/{task_id}/cancel")
    assert response.status_code == 200
    assert response.json()["data"]["status"] == "cancelled"

    response = client.post(f"/api/v1/tasks/{task_id}/retry")
    assert response.status_code == 202
    retry_body = response.json()["data"]
    assert retry_body["retry_of_task_id"] == task_id
    assert retry_body["status"] == "pending"


def test_retry_only_terminal_and_download_404(client, session_factory):
    task_id = enqueue_task(session_factory, task_type="backup", payload={})
    with session_factory() as session:
        task = session.get(BackgroundTask, task_id)
        task.status = "succeeded"
        session.commit()

    response = client.post(f"/api/v1/tasks/{task_id}/retry")
    assert response.status_code == 409
    assert response.json()["code"] == 40901

    response = client.get(f"/api/v1/tasks/{task_id}/download")
    assert response.status_code == 404
    assert response.json()["code"] == 40401


def test_missing_task_returns_404(client):
    response = client.get("/api/v1/tasks/00000000-0000-0000-0000-000000000000")
    assert response.status_code == 404
    assert response.json()["code"] == 40401
