from __future__ import annotations

from sqlalchemy import CheckConstraint, ForeignKey, Index, Integer, String, Text
from sqlalchemy.orm import Mapped, mapped_column

from app.db.base import Base, TimestampMixin, UUIDPrimaryKeyMixin, now_ms


class BackgroundTask(UUIDPrimaryKeyMixin, TimestampMixin, Base):
    __tablename__ = "background_tasks"

    task_type: Mapped[str] = mapped_column(Text, nullable=False)
    status: Mapped[str] = mapped_column(Text, nullable=False, default="pending")
    priority: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    payload_json: Mapped[str] = mapped_column(Text, nullable=False, default="{}")
    result_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    progress: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    attempt: Mapped[int] = mapped_column(Integer, nullable=False, default=1)
    max_attempts: Mapped[int] = mapped_column(Integer, nullable=False, default=3)
    retry_of_task_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("background_tasks.id", ondelete="SET NULL"), nullable=True
    )
    cancel_requested: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    timeout_seconds: Mapped[int | None] = mapped_column(Integer, nullable=True)
    related_entity_type: Mapped[str | None] = mapped_column(Text, nullable=True)
    related_entity_id: Mapped[str | None] = mapped_column(Text, nullable=True)
    worker_id: Mapped[str | None] = mapped_column(Text, nullable=True)
    lease_expires_at: Mapped[int | None] = mapped_column(Integer, nullable=True)
    heartbeat_at: Mapped[int | None] = mapped_column(Integer, nullable=True)
    error_code: Mapped[str | None] = mapped_column(Text, nullable=True)
    error_message: Mapped[str | None] = mapped_column(Text, nullable=True)
    started_at: Mapped[int | None] = mapped_column(Integer, nullable=True)
    finished_at: Mapped[int | None] = mapped_column(Integer, nullable=True)

    __table_args__ = (
        CheckConstraint(
            "task_type IN ('document_parse','ocr','document_analysis','knowledge_extraction',"
            "'question_generation','question_import','question_export','text_grading',"
            "'image_recognition','image_grading','backup','stats_rebuild')",
            name="task_type_valid",
        ),
        CheckConstraint(
            "status IN ('pending','running','succeeded','partial','failed','cancelled')",
            name="status_valid",
        ),
        CheckConstraint("progress BETWEEN 0 AND 100", name="progress_range"),
        CheckConstraint("attempt >= 1", name="attempt_positive"),
        CheckConstraint("max_attempts >= 1", name="max_attempts_positive"),
        Index("idx_bg_tasks_claim", "status", "priority", "created_at"),
        Index("idx_bg_tasks_type", "task_type"),
        Index("idx_bg_tasks_related", "related_entity_type", "related_entity_id"),
        Index("idx_bg_tasks_lease", "status", "lease_expires_at"),
        Index("idx_bg_tasks_retry_of", "retry_of_task_id"),
        Index("idx_bg_tasks_created_at", "created_at"),
    )


class BackgroundTaskLog(UUIDPrimaryKeyMixin, Base):
    __tablename__ = "background_task_logs"

    task_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("background_tasks.id", ondelete="CASCADE"), nullable=False, index=True
    )
    level: Mapped[str] = mapped_column(Text, nullable=False, default="info")
    message: Mapped[str] = mapped_column(Text, nullable=False)
    details_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    created_at: Mapped[int] = mapped_column(Integer, nullable=False, default=now_ms)

    __table_args__ = (
        CheckConstraint("level IN ('debug','info','warning','error')", name="level_valid"),
        Index("idx_bg_task_logs_task_time", "task_id", "created_at"),
    )
