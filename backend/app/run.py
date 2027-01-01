"""Supervisor entry point: run migrations, worker and the LAN HTTP server."""
from __future__ import annotations

import argparse
import logging
import os
import subprocess
import sys
from pathlib import Path

import uvicorn
from alembic import command
from alembic.config import Config

from app.core.config import Settings
from app.core.logging import configure_logging
from app.core.network import detect_lan_ip, resolve_bind_host

logger = logging.getLogger("aqb.run")
BACKEND_DIR = (
    Path(getattr(sys, "_MEIPASS")).resolve() / "backend"
    if getattr(sys, "frozen", False)
    else Path(__file__).resolve().parents[1]
)


def _parse_args(argv: list[str] | None = None):
    parser = argparse.ArgumentParser(description="Run the AI question bank server")
    parser.add_argument("--host", default=None, help="bind address (default: AQB_HOST or auto LAN IP)")
    parser.add_argument("--port", type=int, default=None, help="port (default: AQB_PORT)")
    parser.add_argument("--no-worker", action="store_true", help="do not start the worker process")
    return parser.parse_args(argv)


def _run_migrations(settings: Settings) -> None:
    config = Config(str(settings.alembic_config_path))
    config.attributes["sqlalchemy_url"] = settings.sqlalchemy_url
    command.upgrade(config, "head")


def main(argv: list[str] | None = None) -> int:
    args = _parse_args(argv)
    settings = Settings()
    updates: dict = {}
    if args.host is not None:
        updates["host"] = args.host
    if args.port is not None:
        if not 1 <= args.port <= 65535:
            raise SystemExit("port must be between 1 and 65535")
        updates["port"] = args.port
    if updates:
        settings = settings.model_copy(update=updates)

    settings.ensure_data_dirs()
    configure_logging(settings)

    if settings.auto_migrate:
        _run_migrations(settings)
        settings = settings.model_copy(update={"auto_migrate": False})
        os.environ["AQB_AUTO_MIGRATE"] = "false"

    from app.main import create_app

    app = create_app(settings)
    bind_host = resolve_bind_host(settings)
    display_host = bind_host if bind_host != "0.0.0.0" else detect_lan_ip()

    worker_process: subprocess.Popen | None = None
    if not args.no_worker:
        worker_command = (
            [sys.executable, "--aqb-worker"]
            if getattr(sys, "frozen", False)
            else [sys.executable, "-m", "app.worker"]
        )
        worker_process = subprocess.Popen(
            worker_command,
            cwd=str(BACKEND_DIR),
            env=os.environ.copy(),
        )

    logger.info("starting server on %s:%s", display_host, settings.port)
    print(f"AI 智能题库: http://{display_host}:{settings.port}")
    try:
        uvicorn.run(
            app,
            host=bind_host,
            port=settings.port,
            log_level=settings.log_level.lower(),
        )
    finally:
        if worker_process is not None and worker_process.poll() is None:
            worker_process.terminate()
            try:
                worker_process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                worker_process.kill()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
