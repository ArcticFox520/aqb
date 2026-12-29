from concurrent.futures import ThreadPoolExecutor
import threading

from app.db.base import now_ms
from app.models import BackgroundTask
from app.workers.queue import claim_next_task, enqueue_task


def test_enqueue_claim_order(session_factory, session):
    low = enqueue_task(session_factory, task_type="backup", payload={"n": 1}, priority=0)
    high = enqueue_task(session_factory, task_type="backup", payload={"n": 2}, priority=5)
    now = now_ms()
    claimed = claim_next_task(
        session_factory, worker_id="w-test", lease_seconds=30, now_ms=now
    )
    assert claimed is not None
    assert claimed.id == high
    assert claimed.status == "running"
    assert claimed.worker_id == "w-test"
    assert claimed.payload == {"n": 2}
    row = session.get(BackgroundTask, high)
    assert row is not None
    assert row.status == "running"
    assert row.started_at == now
    assert row.heartbeat_at == now
    assert row.lease_expires_at == now + 30_000

    second = claim_next_task(
        session_factory, worker_id="w-test", lease_seconds=30, now_ms=now
    )
    assert second is not None and second.id == low


def test_concurrent_claim_never_double(session_factory):
    enqueue_task(session_factory, task_type="backup", payload={})
    barrier = threading.Barrier(2)

    def claim():
        barrier.wait(timeout=5)
        return claim_next_task(
            session_factory, worker_id="w-concurrent", lease_seconds=30
        )

    with ThreadPoolExecutor(max_workers=2) as pool:
        results = list(pool.map(lambda _: claim(), range(2)))
    assert sum(1 for result in results if result is not None) == 1
