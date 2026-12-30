"""Standalone worker process entry point (`python -m app.worker`)."""
from __future__ import annotations

import logging
import os
import signal
import threading
import time
import uuid

from sqlalchemy import inspect

from app.core.config import Settings
from app.core.logging import configure_logging
from app.db.engine import create_db_engine, create_session_factory, session_scope
from app.db.seed import seed_default_settings
from app.workers.handlers import build_default_registry
from app.workers.runner import TaskWorker

logger = logging.getLogger("aqb.worker")


def main() -> int:
    settings = Settings()
    configure_logging(settings)
    settings.ensure_data_dirs()
    engine = create_db_engine(settings)
    session_factory = create_session_factory(engine)
    try:
        tables = set(inspect(engine).get_table_names())
        if not {"app_settings", "background_tasks"} <= tables:
            logger.error("database schema is not initialized; run alembic upgrade head")
            return 1

        with session_scope(session_factory) as session:
            seed_default_settings(session)

        registry = build_default_registry(settings)
        stop_event = threading.Event()

        def _stop(signum, frame) -> None:
            stop_event.set()

        signal.signal(signal.SIGINT, _stop)
        if hasattr(signal, "SIGTERM"):
            signal.signal(signal.SIGTERM, _stop)

        workers = [
            TaskWorker(
                session_factory,
                registry,
                settings,
                worker_id=f"worker-{index}-{os.getpid()}-{uuid.uuid4().hex[:6]}",
            )
            for index in range(settings.worker_concurrency)
        ]
        threads = [
            threading.Thread(
                target=worker.run_forever,
                kwargs={"stop_event": stop_event},
                daemon=True,
                name=f"aqb-worker-{index}",
            )
            for index, worker in enumerate(workers)
        ]
        for thread in threads:
            thread.start()

        while any(thread.is_alive() for thread in threads):
            time.sleep(0.5)
        for thread in threads:
            thread.join(timeout=5)
        return 0
    finally:
        engine.dispose()


if __name__ == "__main__":
    raise SystemExit(main())
