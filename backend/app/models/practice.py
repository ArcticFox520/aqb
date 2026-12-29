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
    text,
)
from sqlalchemy.orm import Mapped, mapped_column

from app.db.base import Base, SoftDeleteMixin, TimestampMixin, UUIDPrimaryKeyMixin


class PracticeSession(UUIDPrimaryKeyMixin, TimestampMixin, Base):
    __tablename__ = "practice_sessions"

    session_type: Mapped[str] = mapped_column(Text, nullable=False, index=True)
    mode: Mapped[str] = mapped_column(Text, nullable=False)
    title: Mapped[str | None] = mapped_column(Text, nullable=True)
    bank_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("question_banks.id", ondelete="SET NULL"), nullable=True, index=True
    )
    exam_paper_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("exam_papers.id", ondelete="SET NULL"), nullable=True, index=True
    )
    status: Mapped[str] = mapped_column(Text, nullable=False, default="in_progress", index=True)
    config_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    question_refs_json: Mapped[str] = mapped_column(Text, nullable=False)
    question_count: Mapped[int] = mapped_column(Integer, nullable=False)
    current_index: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    started_at: Mapped[int] = mapped_column(Integer, nullable=False, index=True)
    last_activity_at: Mapped[int] = mapped_column(Integer, nullable=False, index=True)
    paused_at: Mapped[int | None] = mapped_column(Integer, nullable=True)
    finished_at: Mapped[int | None] = mapped_column(Integer, nullable=True)
    active_duration_ms: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    active_since: Mapped[int | None] = mapped_column(Integer, nullable=True)
    summary_json: Mapped[str | None] = mapped_column(Text, nullable=True)

    __table_args__ = (
        CheckConstraint("session_type IN ('practice','review','exam')", name="session_type_valid"),
        CheckConstraint(
            "mode IN ('sequential','random','knowledge','difficulty','type','wrong','favorite',"
            "'custom','due','manual','paper')",
            name="mode_valid",
        ),
        CheckConstraint(
            "status IN ('in_progress','paused','finished','cancelled')", name="status_valid"
        ),
        CheckConstraint("question_count >= 0", name="question_count_non_negative"),
        Index("ix_practice_sessions_created_at", "created_at"),
    )


class AnswerRecord(UUIDPrimaryKeyMixin, TimestampMixin, Base):
    __tablename__ = "answer_records"

    session_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("practice_sessions.id", ondelete="CASCADE"), nullable=False, index=True
    )
    question_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("questions.id", ondelete="RESTRICT"), nullable=False, index=True
    )
    question_version_id: Mapped[str] = mapped_column(
        String(36),
        ForeignKey("question_versions.id", ondelete="RESTRICT"),
        nullable=False,
        index=True,
    )
    question_index: Mapped[int] = mapped_column(Integer, nullable=False)
    attempt_no: Mapped[int] = mapped_column(Integer, nullable=False, default=1)
    status: Mapped[str] = mapped_column(Text, nullable=False, default="draft", index=True)
    answer_mode: Mapped[str] = mapped_column(Text, nullable=False, default="text")
    answer_text: Mapped[str | None] = mapped_column(Text, nullable=True)
    answer_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    recognition_status: Mapped[str] = mapped_column(Text, nullable=False, default="none")
    recognized_text: Mapped[str | None] = mapped_column(Text, nullable=True)
    recognition_task_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("background_tasks.id", ondelete="SET NULL"), nullable=True
    )
    recognition_confirmed_at: Mapped[int | None] = mapped_column(Integer, nullable=True)
    is_latest: Mapped[int] = mapped_column(Integer, nullable=False, default=1, index=True)
    time_spent_ms: Mapped[int | None] = mapped_column(Integer, nullable=True)
    submitted_at: Mapped[int | None] = mapped_column(Integer, nullable=True, index=True)
    graded_at: Mapped[int | None] = mapped_column(Integer, nullable=True)

    __table_args__ = (
        CheckConstraint("question_index >= 0", name="question_index_non_negative"),
        CheckConstraint("attempt_no >= 1", name="attempt_positive"),
        CheckConstraint(
            "status IN ('draft','submitted','graded','grading_failed','cancelled')",
            name="status_valid",
        ),
        CheckConstraint("answer_mode IN ('text','image','mixed')", name="answer_mode_valid"),
        CheckConstraint(
            "recognition_status IN ('none','pending','recognized','confirmed','failed')",
            name="recognition_status_valid",
        ),
        UniqueConstraint(
            "session_id", "question_id", "attempt_no", name="uq_answer_records_session_question_attempt"
        ),
        Index(
            "uq_answer_records_latest",
            "session_id",
            "question_id",
            unique=True,
            sqlite_where=text("is_latest = 1"),
        ),
    )


class AnswerAttachment(UUIDPrimaryKeyMixin, TimestampMixin, SoftDeleteMixin, Base):
    __tablename__ = "answer_attachments"

    answer_record_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("answer_records.id", ondelete="CASCADE"), nullable=False, index=True
    )
    sort_order: Mapped[int] = mapped_column(Integer, nullable=False, default=0, index=True)
    original_filename: Mapped[str] = mapped_column(Text, nullable=False)
    original_relative_path: Mapped[str] = mapped_column(Text, nullable=False)
    processed_relative_path: Mapped[str | None] = mapped_column(Text, nullable=True)
    mime_type: Mapped[str] = mapped_column(Text, nullable=False)
    size_bytes: Mapped[int] = mapped_column(Integer, nullable=False)
    sha256: Mapped[str] = mapped_column(Text, nullable=False)
    width: Mapped[int | None] = mapped_column(Integer, nullable=True)
    height: Mapped[int | None] = mapped_column(Integer, nullable=True)
    rotation_degrees: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    crop_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    compress_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    recognition_status: Mapped[str] = mapped_column(Text, nullable=False, default="none")
    ocr_text: Mapped[str | None] = mapped_column(Text, nullable=True)
    ocr_confidence: Mapped[float | None] = mapped_column(Float, nullable=True)
    recognition_source: Mapped[str | None] = mapped_column(Text, nullable=True)
    recognition_task_id: Mapped[str | None] = mapped_column(
        String(36),
        ForeignKey("background_tasks.id", ondelete="SET NULL"),
        nullable=True,
        index=True,
    )

    __table_args__ = (
        CheckConstraint("size_bytes >= 0", name="size_non_negative"),
        CheckConstraint("rotation_degrees IN (0,90,180,270)", name="rotation_valid"),
        CheckConstraint(
            "recognition_status IN ('none','pending','recognized','failed')",
            name="recognition_status_valid",
        ),
        CheckConstraint(
            "ocr_confidence BETWEEN 0 AND 1 OR ocr_confidence IS NULL",
            name="ocr_confidence_range",
        ),
        CheckConstraint(
            "recognition_source IN ('ocr','vision_ai') OR recognition_source IS NULL",
            name="recognition_source_valid",
        ),
        Index("ix_answer_attachments_deleted_at", "deleted_at"),
    )


class GradingResult(UUIDPrimaryKeyMixin, TimestampMixin, Base):
    __tablename__ = "grading_results"

    answer_record_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("answer_records.id", ondelete="CASCADE"), nullable=False, index=True
    )
    question_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("questions.id", ondelete="RESTRICT"), nullable=False, index=True
    )
    attempt_no: Mapped[int] = mapped_column(Integer, nullable=False, default=1)
    is_current: Mapped[int] = mapped_column(Integer, nullable=False, default=1, index=True)
    method: Mapped[str] = mapped_column(Text, nullable=False)
    status: Mapped[str] = mapped_column(Text, nullable=False, index=True)
    raw_score: Mapped[float | None] = mapped_column(Float, nullable=True)
    max_score: Mapped[float] = mapped_column(Float, nullable=False)
    final_score: Mapped[float | None] = mapped_column(Float, nullable=True)
    scoring_points_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    reason: Mapped[str | None] = mapped_column(Text, nullable=True)
    loss_reason: Mapped[str | None] = mapped_column(Text, nullable=True)
    reference_answer: Mapped[str | None] = mapped_column(Text, nullable=True)
    suggestions: Mapped[str | None] = mapped_column(Text, nullable=True)
    confidence: Mapped[float | None] = mapped_column(Float, nullable=True)
    provider_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("ai_providers.id", ondelete="SET NULL"), nullable=True
    )
    model_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("ai_models.id", ondelete="SET NULL"), nullable=True
    )
    provider_name: Mapped[str | None] = mapped_column(Text, nullable=True)
    model_name: Mapped[str | None] = mapped_column(Text, nullable=True)
    ai_task_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("ai_tasks.id", ondelete="SET NULL"), nullable=True, index=True
    )
    confirmed_at: Mapped[int | None] = mapped_column(Integer, nullable=True, index=True)
    rejected_at: Mapped[int | None] = mapped_column(Integer, nullable=True)
    reject_reason: Mapped[str | None] = mapped_column(Text, nullable=True)

    __table_args__ = (
        CheckConstraint("attempt_no >= 1", name="attempt_positive"),
        CheckConstraint("method IN ('rule','ai')", name="method_valid"),
        CheckConstraint(
            "status IN ('pending_confirmation','confirmed','rejected','superseded')",
            name="status_valid",
        ),
        CheckConstraint("max_score >= 0", name="max_score_non_negative"),
        CheckConstraint(
            "confidence BETWEEN 0 AND 1 OR confidence IS NULL", name="confidence_range"
        ),
        UniqueConstraint(
            "answer_record_id", "attempt_no", name="uq_grading_results_answer_attempt"
        ),
        Index(
            "uq_grading_results_current",
            "answer_record_id",
            unique=True,
            sqlite_where=text("is_current = 1"),
        ),
        Index("ix_grading_results_created_at", "created_at"),
    )


class WrongQuestion(UUIDPrimaryKeyMixin, TimestampMixin, Base):
    __tablename__ = "wrong_questions"

    question_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("questions.id", ondelete="CASCADE"), nullable=False, unique=True
    )
    question_version_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("question_versions.id", ondelete="SET NULL"), nullable=True
    )
    wrong_count: Mapped[int] = mapped_column(Integer, nullable=False, default=1, index=True)
    first_wrong_at: Mapped[int] = mapped_column(Integer, nullable=False)
    last_wrong_at: Mapped[int] = mapped_column(Integer, nullable=False, index=True)
    last_answer_record_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("answer_records.id", ondelete="SET NULL"), nullable=True
    )
    last_grading_result_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("grading_results.id", ondelete="SET NULL"), nullable=True
    )
    last_session_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("practice_sessions.id", ondelete="SET NULL"), nullable=True
    )
    wrong_reason: Mapped[str | None] = mapped_column(Text, nullable=True)
    user_note: Mapped[str | None] = mapped_column(Text, nullable=True)
    mastered: Mapped[int] = mapped_column(Integer, nullable=False, default=0, index=True)
    mastered_at: Mapped[int | None] = mapped_column(Integer, nullable=True)

    __table_args__ = (CheckConstraint("wrong_count >= 1", name="wrong_count_positive"),)


class ReviewRecord(UUIDPrimaryKeyMixin, TimestampMixin, Base):
    __tablename__ = "review_records"

    question_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("questions.id", ondelete="CASCADE"), nullable=False, unique=True
    )
    due_at: Mapped[int] = mapped_column(Integer, nullable=False, index=True)
    interval_days: Mapped[float] = mapped_column(Float, nullable=False, default=1.0)
    ease_factor: Mapped[float] = mapped_column(Float, nullable=False, default=2.5)
    repetitions: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    lapses: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    mastery_level: Mapped[int] = mapped_column(Integer, nullable=False, default=0, index=True)
    last_reviewed_at: Mapped[int | None] = mapped_column(Integer, nullable=True, index=True)
    last_quality: Mapped[int | None] = mapped_column(Integer, nullable=True)
    last_answer_record_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("answer_records.id", ondelete="SET NULL"), nullable=True
    )
    last_grading_result_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("grading_results.id", ondelete="SET NULL"), nullable=True
    )
    strategy: Mapped[str] = mapped_column(Text, nullable=False, default="sm2")
    status: Mapped[str] = mapped_column(Text, nullable=False, default="active", index=True)

    __table_args__ = (
        CheckConstraint("interval_days >= 0", name="interval_non_negative"),
        CheckConstraint("ease_factor >= 1.3", name="ease_floor"),
        CheckConstraint("repetitions >= 0", name="repetitions_non_negative"),
        CheckConstraint("lapses >= 0", name="lapses_non_negative"),
        CheckConstraint("mastery_level BETWEEN 0 AND 5", name="mastery_range"),
        CheckConstraint("last_quality BETWEEN 0 AND 5 OR last_quality IS NULL", name="quality_range"),
        CheckConstraint("status IN ('active','paused','mastered')", name="status_valid"),
    )


class Favorite(UUIDPrimaryKeyMixin, TimestampMixin, Base):
    __tablename__ = "favorites"

    question_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("questions.id", ondelete="CASCADE"), nullable=False, unique=True
    )
    note: Mapped[str | None] = mapped_column(Text, nullable=True)

    __table_args__ = (Index("ix_favorites_created_at", "created_at"),)
