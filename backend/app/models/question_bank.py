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

from app.db.base import Base, SoftDeleteMixin, TimestampMixin, UUIDPrimaryKeyMixin, now_ms


class QuestionBank(UUIDPrimaryKeyMixin, TimestampMixin, SoftDeleteMixin, Base):
    __tablename__ = "question_banks"

    name: Mapped[str] = mapped_column(Text, nullable=False)
    description: Mapped[str | None] = mapped_column(Text, nullable=True)
    sort_order: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    status: Mapped[str] = mapped_column(Text, nullable=False, default="active", index=True)

    __table_args__ = (
        CheckConstraint("status IN ('active','archived')", name="status_valid"),
        Index(
            "uq_question_banks_name",
            "name",
            unique=True,
            sqlite_where=text("deleted_at IS NULL"),
        ),
        Index("ix_question_banks_deleted_at", "deleted_at"),
    )


class Category(UUIDPrimaryKeyMixin, TimestampMixin, SoftDeleteMixin, Base):
    __tablename__ = "categories"

    bank_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("question_banks.id", ondelete="CASCADE"), nullable=False, index=True
    )
    parent_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("categories.id", ondelete="RESTRICT"), nullable=True, index=True
    )
    name: Mapped[str] = mapped_column(Text, nullable=False)
    description: Mapped[str | None] = mapped_column(Text, nullable=True)
    sort_order: Mapped[int] = mapped_column(Integer, nullable=False, default=0)

    __table_args__ = (
        Index(
            "uq_categories_root_name",
            "bank_id",
            "name",
            unique=True,
            sqlite_where=text("parent_id IS NULL AND deleted_at IS NULL"),
        ),
        Index(
            "uq_categories_sibling_name",
            "bank_id",
            "parent_id",
            "name",
            unique=True,
            sqlite_where=text("parent_id IS NOT NULL AND deleted_at IS NULL"),
        ),
    )


class Question(UUIDPrimaryKeyMixin, TimestampMixin, SoftDeleteMixin, Base):
    __tablename__ = "questions"

    bank_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("question_banks.id", ondelete="RESTRICT"), nullable=False, index=True
    )
    category_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("categories.id", ondelete="SET NULL"), nullable=True, index=True
    )
    type: Mapped[str] = mapped_column(Text, nullable=False, index=True)
    stem: Mapped[str] = mapped_column(Text, nullable=False)
    options_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    answer_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    reference_answer: Mapped[str | None] = mapped_column(Text, nullable=True)
    explanation: Mapped[str | None] = mapped_column(Text, nullable=True)
    difficulty: Mapped[str] = mapped_column(Text, nullable=False, default="medium", index=True)
    default_score: Mapped[float] = mapped_column(Float, nullable=False, default=1.0)
    scoring_rubric_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    review_status: Mapped[str] = mapped_column(
        Text, nullable=False, default="approved", index=True
    )
    status: Mapped[str] = mapped_column(Text, nullable=False, default="active", index=True)
    created_via: Mapped[str] = mapped_column(Text, nullable=False, default="manual", index=True)
    ai_generated: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    ai_task_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("ai_tasks.id", ondelete="SET NULL"), nullable=True, index=True
    )
    source_document_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("documents.id", ondelete="SET NULL"), nullable=True, index=True
    )
    source_page_numbers_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    source_excerpt: Mapped[str | None] = mapped_column(Text, nullable=True)
    source_snapshot_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    current_version_no: Mapped[int] = mapped_column(Integer, nullable=False, default=1)
    reviewed_at: Mapped[int | None] = mapped_column(Integer, nullable=True)
    rejected_reason: Mapped[str | None] = mapped_column(Text, nullable=True)

    __table_args__ = (
        CheckConstraint(
            "type IN ('single_choice','multiple_choice','true_false','fill_blank',"
            "'short_answer','calculation','comprehensive')",
            name="type_valid",
        ),
        CheckConstraint("difficulty IN ('easy','medium','hard')", name="difficulty_valid"),
        CheckConstraint("default_score > 0", name="default_score_positive"),
        CheckConstraint(
            "review_status IN ('pending_review','approved','rejected')",
            name="review_status_valid",
        ),
        CheckConstraint("status IN ('active','archived')", name="status_valid"),
        CheckConstraint("created_via IN ('manual','import','ai')", name="created_via_valid"),
        Index("ix_questions_deleted_at", "deleted_at"),
        Index("ix_questions_created_at", "created_at"),
        Index(
            "idx_questions_usable",
            "bank_id",
            "review_status",
            "status",
            "deleted_at",
        ),
    )


class QuestionVersion(UUIDPrimaryKeyMixin, Base):
    __tablename__ = "question_versions"

    question_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("questions.id", ondelete="RESTRICT"), nullable=False, index=True
    )
    version_no: Mapped[int] = mapped_column(Integer, nullable=False)
    snapshot_json: Mapped[str] = mapped_column(Text, nullable=False)
    change_type: Mapped[str] = mapped_column(Text, nullable=False)
    change_note: Mapped[str | None] = mapped_column(Text, nullable=True)
    created_at: Mapped[int] = mapped_column(Integer, nullable=False, default=now_ms)

    __table_args__ = (
        CheckConstraint("version_no > 0", name="version_positive"),
        CheckConstraint(
            "change_type IN ('create','edit','import','ai_generate','restore')",
            name="change_type_valid",
        ),
        UniqueConstraint("question_id", "version_no", name="uq_question_versions_question_version"),
    )


class KnowledgePoint(UUIDPrimaryKeyMixin, TimestampMixin, SoftDeleteMixin, Base):
    __tablename__ = "knowledge_points"

    bank_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("question_banks.id", ondelete="RESTRICT"), nullable=False, index=True
    )
    parent_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("knowledge_points.id", ondelete="RESTRICT"), nullable=True, index=True
    )
    name: Mapped[str] = mapped_column(Text, nullable=False)
    description: Mapped[str | None] = mapped_column(Text, nullable=True)
    origin: Mapped[str] = mapped_column(Text, nullable=False, default="manual")
    ai_task_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("ai_tasks.id", ondelete="SET NULL"), nullable=True
    )
    source_document_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("documents.id", ondelete="SET NULL"), nullable=True
    )
    source_page_numbers_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    source_snapshot_json: Mapped[str | None] = mapped_column(Text, nullable=True)
    source_excerpt: Mapped[str | None] = mapped_column(Text, nullable=True)
    status: Mapped[str] = mapped_column(Text, nullable=False, default="active", index=True)
    merged_into_id: Mapped[str | None] = mapped_column(
        String(36), ForeignKey("knowledge_points.id", ondelete="SET NULL"), nullable=True
    )
    sort_order: Mapped[int] = mapped_column(Integer, nullable=False, default=0)

    __table_args__ = (
        CheckConstraint("origin IN ('manual','ai','import')", name="origin_valid"),
        CheckConstraint("status IN ('active','merged','archived')", name="status_valid"),
        Index(
            "uq_knowledge_points_root_name",
            "bank_id",
            "name",
            unique=True,
            sqlite_where=text("parent_id IS NULL AND deleted_at IS NULL AND status = 'active'"),
        ),
        Index(
            "uq_knowledge_points_sibling_name",
            "bank_id",
            "parent_id",
            "name",
            unique=True,
            sqlite_where=text("parent_id IS NOT NULL AND deleted_at IS NULL AND status = 'active'"),
        ),
        Index("ix_knowledge_points_deleted_at", "deleted_at"),
    )


class QuestionKnowledgePoint(UUIDPrimaryKeyMixin, Base):
    __tablename__ = "question_knowledge_points"

    question_id: Mapped[str] = mapped_column(
        String(36), ForeignKey("questions.id", ondelete="CASCADE"), nullable=False
    )
    knowledge_point_id: Mapped[str] = mapped_column(
        String(36),
        ForeignKey("knowledge_points.id", ondelete="CASCADE"),
        nullable=False,
        index=True,
    )
    is_primary: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    created_at: Mapped[int] = mapped_column(Integer, nullable=False, default=now_ms)

    __table_args__ = (
        UniqueConstraint("question_id", "knowledge_point_id", name="uq_question_kp"),
    )
