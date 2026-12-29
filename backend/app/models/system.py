from __future__ import annotations

from sqlalchemy import (
    CheckConstraint,
    Float,
    ForeignKey,
    Index,
    Integer,
    String,
    Text,
    UniqueConstraint,
)
from sqlalchemy.orm import Mapped, mapped_column

from app.db.base import Base, TimestampMixin, UUIDPrimaryKeyMixin, now_ms


class AppSetting(UUIDPrimaryKeyMixin, TimestampMixin, Base):
    __tablename__ = "app_settings"

    key: Mapped[str] = mapped_column(Text, nullable=False)
    value_json: Mapped[str] = mapped_column(Text, nullable=False)
    category: Mapped[str] = mapped_column(Text, nullable=False, default="general", index=True)
    description: Mapped[str | None] = mapped_column(Text, nullable=True)

    __table_args__ = (UniqueConstraint("key", name="uq_app_settings_key"),)


class BackupRecord(UUIDPrimaryKeyMixin, Base):
    __tablename__ = "backup_records"

    filename: Mapped[str] = mapped_column(Text, nullable=False)
    relative_path: Mapped[str] = mapped_column(Text, nullable=False)
    size_bytes: Mapped[int | None] = mapped_column(Integer, nullable=True)
    sha256: Mapped[str | None] = mapped_column(Text, nullable=True)
    status: Mapped[str] = mapped_column(Text, nullable=False, default="pending", index=True)
    backup_type: Mapped[str] = mapped_column(Text, nullable=False, default="manual")
    includes_uploads: Mapped[int] = mapped_column(Integer, nullable=False, default=1)
    task_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("background_tasks.id", ondelete="SET NULL"), nullable=True, index=True
    )
    note: Mapped[str | None] = mapped_column(Text, nullable=True)
    error_message: Mapped[str | None] = mapped_column(Text, nullable=True)
    created_at: Mapped[int] = mapped_column(Integer, nullable=False, default=now_ms, index=True)
    completed_at: Mapped[int | None] = mapped_column(Integer, nullable=True)
    deleted_at: Mapped[int | None] = mapped_column(Integer, nullable=True, index=True)
    last_restored_at: Mapped[int | None] = mapped_column(Integer, nullable=True)
    restore_count: Mapped[int] = mapped_column(Integer, nullable=False, default=0)

    __table_args__ = (
        CheckConstraint(
            "status IN ('pending','running','succeeded','failed','deleted')", name="status_valid"
        ),
        CheckConstraint(
            "backup_type IN ('manual','auto','pre_restore')", name="backup_type_valid"
        ),
    )


class QuestionTag(UUIDPrimaryKeyMixin, TimestampMixin, Base):
    __tablename__ = "question_tags"

    name: Mapped[str] = mapped_column(Text(collation="NOCASE"), nullable=False)

    __table_args__ = (
        Index("uq_question_tags_name_nocase", "name", unique=True),
    )


class QuestionTagRelation(UUIDPrimaryKeyMixin, Base):
    __tablename__ = "question_tag_relations"

    question_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("questions.id", ondelete="CASCADE"), nullable=False
    )
    tag_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("question_tags.id", ondelete="CASCADE"), nullable=False, index=True
    )
    created_at: Mapped[int] = mapped_column(Integer, nullable=False, default=now_ms)

    __table_args__ = (
        UniqueConstraint("question_id", "tag_id", name="uq_question_tag_relations"),
    )


class GradingAdjustment(UUIDPrimaryKeyMixin, Base):
    __tablename__ = "grading_adjustments"

    grading_result_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("grading_results.id", ondelete="CASCADE"), nullable=False, index=True
    )
    answer_record_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("answer_records.id", ondelete="CASCADE"), nullable=False, index=True
    )
    before_score: Mapped[float] = mapped_column(Float, nullable=False)
    after_score: Mapped[float] = mapped_column(Float, nullable=False)
    reason: Mapped[str] = mapped_column(Text, nullable=False)
    adjusted_at: Mapped[int] = mapped_column(Integer, nullable=False, index=True)
    created_at: Mapped[int] = mapped_column(Integer, nullable=False, default=now_ms)

    __table_args__ = ()


class LearningDailyStat(UUIDPrimaryKeyMixin, Base):
    __tablename__ = "learning_daily_stats"

    stat_date: Mapped[str] = mapped_column(Text, nullable=False, unique=True)
    practice_session_count: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    review_session_count: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    exam_count: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    answer_count: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    correct_count: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    wrong_count: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    review_count: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    study_duration_ms: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    confirmed_score_sum: Mapped[float] = mapped_column(Float, nullable=False, default=0.0)
    max_score_sum: Mapped[float] = mapped_column(Float, nullable=False, default=0.0)
    type_breakdown_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    knowledge_point_breakdown_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    computed_at: Mapped[int] = mapped_column(Integer, nullable=False)
