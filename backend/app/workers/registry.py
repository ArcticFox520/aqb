"""Task handler registry."""
from __future__ import annotations

from collections.abc import Callable
from threading import Lock

from app.workers.context import TaskContext, TaskResult

TaskHandler = Callable[[TaskContext], TaskResult | None]


class HandlerRegistry:
    def __init__(self) -> None:
        self._handlers: dict[str, TaskHandler] = {}
        self._lock = Lock()

    def register(self, task_type: str, handler: TaskHandler) -> None:
        with self._lock:
            self._handlers[task_type] = handler

    def get(self, task_type: str) -> TaskHandler | None:
        with self._lock:
            return self._handlers.get(task_type)

    def registered_types(self) -> list[str]:
        with self._lock:
            return sorted(self._handlers)
