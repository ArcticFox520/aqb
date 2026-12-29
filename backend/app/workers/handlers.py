"""Built-in task handlers.

Later phases register document, AI, grading, import/export and backup handlers
here. Phase 1 ships the queue and worker without business handlers.
"""
from __future__ import annotations

from app.workers.registry import HandlerRegistry


def build_default_registry() -> HandlerRegistry:
    return HandlerRegistry()
