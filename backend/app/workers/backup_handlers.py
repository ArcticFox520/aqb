"""Background backup archive creation."""
from __future__ import annotations

from app.services.backup_service import execute_backup
from app.workers.context import TaskContext, TaskResult
from app.workers.registry import HandlerRegistry


def register_backup_handlers(registry: HandlerRegistry, settings) -> None:
    registry.register(
        "backup",
        lambda ctx: execute_backup(ctx, settings),
    )
