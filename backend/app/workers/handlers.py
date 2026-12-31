"""Built-in task handlers."""
from __future__ import annotations

from app.core.config import Settings, get_settings
from app.workers.ai_handlers import register_ai_handlers
from app.workers.answer_handlers import register_answer_handlers
from app.workers.backup_handlers import register_backup_handlers
from app.workers.document_handlers import register_document_handlers
from app.workers.learning_handlers import register_learning_handlers
from app.workers.question_handlers import register_question_handlers
from app.workers.registry import HandlerRegistry


def build_default_registry(settings: Settings | None = None) -> HandlerRegistry:
    registry = HandlerRegistry()
    register_document_handlers(registry, settings or get_settings())
    register_ai_handlers(registry, settings or get_settings())
    register_question_handlers(registry, settings or get_settings())
    register_answer_handlers(registry, settings or get_settings())
    register_learning_handlers(registry, settings or get_settings())
    register_backup_handlers(registry, settings or get_settings())
    return registry
