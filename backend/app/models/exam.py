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

from app.db.base import Base, SoftDeleteMixin, TimestampMixin, UUIDPrimaryKeyMixin, now_ms


class ExamPaper(UUIDPrimaryKeyMixin, TimestampMixin, SoftDeleteMixin, Base):
    __tablename__ = "exam_papers"

    title: Mapped[str] = mapped_column(Text, nullable=False)
    description: Mapped[str | None] = mapped_column(Text, nullable=True)
    bank_ids_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    status: Mapped[str] = mapped_column(Text, nullable=False, default="published", index=True)
    assembly_mode: Mapped[str] = mapped_column(Text, nullable=False)
    assembly_config_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    total_score: Mapped[float] = mapped_column(Float, nullable=False)
    duration_minutes: Mapped[int] = mapped_column(Integer, nullable=False)
    question_count: Mapped[int] = mapped_column(Integer, nullable=False)

    __table_args__ = (
        CheckConstraint("status IN ('draft','published','archived')", name="status_valid"),
        CheckConstraint("assembly_mode IN ('manual','random')", name="assembly_mode_valid"),
        CheckConstraint("total_score > 0", name="total_score_positive"),
        CheckConstraint("duration_minutes > 0", name="duration_positive"),
        CheckConstraint("question_count > 0", name="question_count_positive"),
        Index("ix_exam_papers_created_at", "created_at"),
        Index("ix_exam_papers_deleted_at", "deleted_at"),
    )


class ExamQuestion(UUIDPrimaryKeyMixin, Base):
    __tablename__ = "exam_questions"

    paper_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("exam_papers.id", ondelete="CASCADE"), nullable=False, index=True
    )
    question_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("questions.id", ondelete="RESTRICT"), nullable=False, index=True
    )
    question_version_id: Mapped[str] = mapped_column(
        String(36),
        ForeignKey("question_versions.id", ondelete="RESTRICT"),
        nullable=False,
    )
    order_no: Mapped[int] = mapped_column(Integer, nullable=False)
    score: Mapped[float] = mapped_column(Float, nullable=False)
    created_at: Mapped[int] = mapped_column(Integer, nullable=False, default=now_ms)

    __table_args__ = (
        CheckConstraint("order_no >= 1", name="order_positive"),
        CheckConstraint("score > 0", name="score_positive"),
        UniqueConstraint("paper_id", "question_id", name="uq_exam_questions_paper_question"),
        UniqueConstraint("paper_id", "order_no", name="uq_exam_questions_paper_order"),
    )


class ExamRecord(UUIDPrimaryKeyMixin, TimestampMixin, Base):
    __tablename__ = "exam_records"

    paper_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("exam_papers.id", ondelete="RESTRICT"), nullable=False, index=True
    )
    session_id: Mapped[str] = mapped_column(
        String(36),
        ForeignKey("practice_sessions.id", ondelete="RESTRICT"),
        nullable=False,
        unique=True,
    )
    status: Mapped[str] = mapped_column(Text, nullable=False, default="in_progress", index=True)
    submit_reason: Mapped[str | None] = mapped_column(Text, nullable=True)
    started_at: Mapped[int] = mapped_column(Integer, nullable=False, index=True)
    deadline_at: Mapped[int] = mapped_column(Integer, nullable=False)
    submitted_at: Mapped[int | None] = mapped_column(Integer, nullable=True)
    duration_ms: Mapped[int | None] = mapped_column(Integer, nullable=True)
    max_score: Mapped[float] = mapped_column(Float, nullable=False)
    raw_score: Mapped[float | None] = mapped_column(Float, nullable=True)
    confirmed_score: Mapped[float | None] = mapped_column(Float, nullable=True)
    confirmed_at: Mapped[int | None] = mapped_column(Integer, nullable=True, index=True)

    __table_args__ = (
        CheckConstraint(
            "status IN ('in_progress','submitted','confirmed','cancelled')", name="status_valid"
        ),
        CheckConstraint(
            "submit_reason IN ('manual','timeout') OR submit_reason IS NULL",
            name="submit_reason_valid",
        ),
    )
