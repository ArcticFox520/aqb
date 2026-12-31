"""Background workloads for the Phase 5 learning subsystem."""
from __future__ import annotations

from app.services import statistics_service
from app.services.settings_service import get_settings_map
from app.workers.context import TaskContext, TaskResult
from app.workers.registry import HandlerRegistry


def handle_stats_rebuild(ctx: TaskContext, settings) -> TaskResult:
    with ctx.session_factory() as session:
        count = statistics_service.rebuild_daily_stats(
            session, get_settings_map(session)
        )
    return TaskResult(
        status="succeeded",
        result={"dates": count},
        progress=100,
    )


def register_learning_handlers(registry: HandlerRegistry, settings) -> None:
    registry.register(
        "stats_rebuild",
        lambda ctx: handle_stats_rebuild(ctx, settings),
    )
