from __future__ import annotations

from sqlalchemy import (
    CheckConstraint,
    Float,
    ForeignKey,
    Index,
    Integer,
    String,
    Text,
    text,
)
from sqlalchemy.orm import Mapped, mapped_column

from app.db.base import (
    Base,
    SoftDeleteMixin,
    TimestampMixin,
    UUIDPrimaryKeyMixin,
    now_ms,
)


class AiProvider(UUIDPrimaryKeyMixin, TimestampMixin, SoftDeleteMixin, Base):
    __tablename__ = "ai_providers"

    name: Mapped[str] = mapped_column(Text, nullable=False)
    base_url: Mapped[str] = mapped_column(Text, nullable=False)
    api_key_ciphertext: Mapped[str | None] = mapped_column(Text, nullable=True)
    api_key_hint: Mapped[str | None] = mapped_column(Text, nullable=True)
    key_version: Mapped[int] = mapped_column(Integer, nullable=False, default=1)
    timeout_seconds: Mapped[float] = mapped_column(Float, nullable=False, default=60.0)
    max_retries: Mapped[int] = mapped_column(Integer, nullable=False, default=2)
    custom_headers_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    enabled: Mapped[int] = mapped_column(Integer, nullable=False, default=1)
    last_test_at: Mapped[int | None] = mapped_column(Integer, nullable=True)
    last_test_status: Mapped[str | None] = mapped_column(Text, nullable=True)
    last_test_message: Mapped[str | None] = mapped_column(Text, nullable=True)

    __table_args__ = (
        CheckConstraint(
            "last_test_status IN ('ok','failed') OR last_test_status IS NULL",
            name="last_test_status_valid",
        ),
        CheckConstraint("timeout_seconds > 0", name="timeout_positive"),
        CheckConstraint("max_retries >= 0", name="retries_non_negative"),
        Index(
            "uq_ai_providers_name",
            "name",
            unique=True,
            sqlite_where=text("deleted_at IS NULL"),
        ),
        Index("ix_ai_providers_enabled", "enabled"),
    )


class AiModel(UUIDPrimaryKeyMixin, TimestampMixin, SoftDeleteMixin, Base):
    __tablename__ = "ai_models"

    provider_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("ai_providers.id", ondelete="CASCADE"), nullable=False, index=True
    )
    model_name: Mapped[str] = mapped_column(Text, nullable=False)
    display_name: Mapped[str | None] = mapped_column(Text, nullable=True)
    context_window: Mapped[int | None] = mapped_column(Integer, nullable=True)
    max_output_tokens: Mapped[int | None] = mapped_column(Integer, nullable=True)
    default_temperature: Mapped[float | None] = mapped_column(Float, nullable=True)
    capabilities_json: Mapped[str] = mapped_column(Text, nullable=False, default="{}")
    enabled: Mapped[int] = mapped_column(Integer, nullable=False, default=1)
    last_probe_at: Mapped[int | None] = mapped_column(Integer, nullable=True)
    last_probe_status: Mapped[str | None] = mapped_column(Text, nullable=True)

    __table_args__ = (
        CheckConstraint(
            "last_probe_status IN ('ok','partial','failed') OR last_probe_status IS NULL",
            name="last_probe_status_valid",
        ),
        Index(
            "uq_ai_models_provider_model",
            "provider_id",
            "model_name",
            unique=True,
            sqlite_where=text("deleted_at IS NULL"),
        ),
        Index("ix_ai_models_enabled", "enabled"),
    )


class AiTask(UUIDPrimaryKeyMixin, TimestampMixin, Base):
    __tablename__ = "ai_tasks"

    task_type: Mapped[str] = mapped_column(Text, nullable=False, index=True)
    status: Mapped[str] = mapped_column(Text, nullable=False, default="pending", index=True)
    provider_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("ai_providers.id", ondelete="SET NULL"), nullable=True, index=True
    )
    model_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("ai_models.id", ondelete="SET NULL"), nullable=True, index=True
    )
    provider_name: Mapped[str | None] = mapped_column(Text, nullable=True)
    model_name: Mapped[str | None] = mapped_column(Text, nullable=True)
    background_task_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("background_tasks.id", ondelete="SET NULL"), nullable=True, index=True
    )
    document_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("documents.id", ondelete="SET NULL"), nullable=True, index=True
    )
    related_entity_type: Mapped[str | None] = mapped_column(Text, nullable=True, index=True)
    related_entity_id: Mapped[str | None] = mapped_column(Text, nullable=True, index=True)
    params_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    result_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    result_count: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    error_code: Mapped[str | None] = mapped_column(Text, nullable=True)
    error_message: Mapped[str | None] = mapped_column(Text, nullable=True)
    started_at: Mapped[int | None] = mapped_column(Integer, nullable=True)
    finished_at: Mapped[int | None] = mapped_column(Integer, nullable=True)

    __table_args__ = (
        CheckConstraint(
            "task_type IN ('document_analysis','knowledge_extraction','question_generation',"
            "'text_grading','image_recognition','image_grading')",
            name="task_type_valid",
        ),
        CheckConstraint(
            "status IN ('pending','running','succeeded','partial','failed','cancelled')",
            name="status_valid",
        ),
    )


class AiTaskLog(UUIDPrimaryKeyMixin, Base):
    __tablename__ = "ai_task_logs"

    ai_task_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("ai_tasks.id", ondelete="CASCADE"), nullable=False
    )
    level: Mapped[str] = mapped_column(Text, nullable=False, default="info")
    message: Mapped[str] = mapped_column(Text, nullable=False)
    details_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    created_at: Mapped[int] = mapped_column(Integer, nullable=False, default=now_ms)

    __table_args__ = (
        CheckConstraint("level IN ('debug','info','warning','error')", name="level_valid"),
        Index("idx_ai_task_logs_task_time", "ai_task_id", "created_at"),
    )


class AiUsageLog(UUIDPrimaryKeyMixin, Base):
    __tablename__ = "ai_usage_logs"

    ai_task_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("ai_tasks.id", ondelete="SET NULL"), nullable=True, index=True
    )
    provider_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("ai_providers.id", ondelete="SET NULL"), nullable=True, index=True
    )
    model_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("ai_models.id", ondelete="SET NULL"), nullable=True, index=True
    )
    provider_name: Mapped[str] = mapped_column(Text, nullable=False)
    model_name: Mapped[str] = mapped_column(Text, nullable=False)
    request_type: Mapped[str] = mapped_column(Text, nullable=False, index=True)
    status: Mapped[str] = mapped_column(Text, nullable=False, index=True)
    request_at: Mapped[int] = mapped_column(Integer, nullable=False)
    response_at: Mapped[int | None] = mapped_column(Integer, nullable=True)
    latency_ms: Mapped[int | None] = mapped_column(Integer, nullable=True)
    http_status: Mapped[int | None] = mapped_column(Integer, nullable=True)
    prompt_tokens: Mapped[int | None] = mapped_column(Integer, nullable=True)
    completion_tokens: Mapped[int | None] = mapped_column(Integer, nullable=True)
    total_tokens: Mapped[int | None] = mapped_column(Integer, nullable=True)
    error_code: Mapped[str | None] = mapped_column(Text, nullable=True)
    error_message: Mapped[str | None] = mapped_column(Text, nullable=True)
    upstream_request_id: Mapped[str | None] = mapped_column(Text, nullable=True)
    related_entity_type: Mapped[str | None] = mapped_column(Text, nullable=True, index=True)
    related_entity_id: Mapped[str | None] = mapped_column(Text, nullable=True, index=True)
    metadata_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    created_at: Mapped[int] = mapped_column(Integer, nullable=False, default=now_ms, index=True)

    __table_args__ = (
        CheckConstraint(
            "request_type IN ('document_analysis','knowledge_extraction','question_generation',"
            "'text_grading','image_recognition','image_grading','connectivity_test','capability_probe')",
            name="request_type_valid",
        ),
        CheckConstraint("status IN ('success','error','timeout','cancelled')", name="status_valid"),
    )
