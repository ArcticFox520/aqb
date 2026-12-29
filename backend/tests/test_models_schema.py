import pytest
from sqlalchemy import inspect, select, text
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

import app.models  # noqa: F401
from app.core.config import Settings
from app.db.base import Base, now_ms
from app.db.engine import create_db_engine
from app.models import (
    AiModel,
    AiProvider,
    AiTask,
    AnswerAttachment,
    AnswerRecord,
    AppSetting,
    BackgroundTask,
    BackgroundTaskLog,
    BackupRecord,
    Category,
    Document,
    DocumentPage,
    ExamPaper,
    ExamQuestion,
    ExamRecord,
    Favorite,
    GradingAdjustment,
    GradingResult,
    KnowledgePoint,
    LearningDailyStat,
    PracticeSession,
    Question,
    QuestionBank,
    QuestionKnowledgePoint,
    QuestionTag,
    QuestionTagRelation,
    QuestionVersion,
    ReviewRecord,
    WrongQuestion,
)

BUSINESS_TABLES = {
    "question_banks",
    "categories",
    "questions",
    "question_versions",
    "knowledge_points",
    "question_knowledge_points",
    "documents",
    "document_pages",
    "ai_providers",
    "ai_models",
    "ai_tasks",
    "ai_task_logs",
    "ai_usage_logs",
    "practice_sessions",
    "answer_records",
    "answer_attachments",
    "grading_results",
    "wrong_questions",
    "review_records",
    "favorites",
    "exam_papers",
    "exam_questions",
    "exam_records",
    "app_settings",
    "backup_records",
    "question_tags",
    "question_tag_relations",
    "grading_adjustments",
    "learning_daily_stats",
    "background_tasks",
    "background_task_logs",
}

PARTIAL_UNIQUE_INDEXES = [
    "uq_question_banks_name",
    "uq_categories_root_name",
    "uq_categories_sibling_name",
    "uq_knowledge_points_root_name",
    "uq_knowledge_points_sibling_name",
    "uq_ai_providers_name",
    "uq_ai_models_provider_model",
    "uq_answer_records_latest",
    "uq_grading_results_current",
]


@pytest.fixture
def engine(tmp_path):
    settings = Settings(_env_file=None, data_dir=tmp_path / "data")
    eng = create_db_engine(settings)
    Base.metadata.create_all(eng)
    try:
        yield eng
    finally:
        eng.dispose()


def _bank(session, name="Bank"):
    bank = QuestionBank(name=name)
    session.add(bank)
    session.flush()
    return bank


def _question(session, bank, qtype="single_choice", **overrides):
    values = {
        "bank_id": bank.id,
        "type": qtype,
        "stem": "stem",
        "reference_answer": "reference" if qtype in {"short_answer", "calculation", "comprehensive"} else None,
    }
    values.update(overrides)
    question = Question(**values)
    session.add(question)
    session.flush()
    return question


def _version(session, question):
    version = QuestionVersion(
        question_id=question.id,
        version_no=1,
        snapshot_json="{}",
        change_type="create",
    )
    session.add(version)
    session.flush()
    return version


def _practice_session(session):
    ps = PracticeSession(
        session_type="practice",
        mode="random",
        question_refs_json="[]",
        question_count=0,
        started_at=now_ms(),
        last_activity_at=now_ms(),
    )
    session.add(ps)
    session.flush()
    return ps


def test_all_tables_exist(engine):
    available = set(inspect(engine).get_table_names())
    assert available == BUSINESS_TABLES


def test_partial_unique_indexes_present(engine):
    with engine.connect() as conn:
        rows = conn.execute(
            text("SELECT name, sql FROM sqlite_master WHERE type='index' AND sql IS NOT NULL")
        ).fetchall()
    by_name = {name: sql for name, sql in rows}
    for name in PARTIAL_UNIQUE_INDEXES:
        assert name in by_name, f"missing index {name}"
        assert "WHERE" in by_name[name].upper(), f"{name} is not partial"


def test_question_type_check(engine):
    with Session(engine) as session:
        bank = _bank(session)
        bank_id = bank.id
        session.commit()
    with Session(engine) as session:
        session.add(Question(bank_id=bank_id, type="essay", stem="bad"))
        with pytest.raises(IntegrityError):
            session.commit()


def test_bank_name_unique_only_when_not_deleted(engine):
    with Session(engine) as session:
        session.add(QuestionBank(name="A"))
        session.commit()
    with Session(engine) as session:
        session.add(QuestionBank(name="A"))
        with pytest.raises(IntegrityError):
            session.commit()
    with Session(engine) as session:
        bank = session.scalars(select(QuestionBank).where(QuestionBank.name == "A")).one()
        bank.deleted_at = now_ms()
        session.commit()
    with Session(engine) as session:
        session.add(QuestionBank(name="A"))
        session.commit()


def test_answer_latest_unique(engine):
    with Session(engine) as session:
        bank = _bank(session)
        question = _question(session, bank)
        version = _version(session, question)
        ps = _practice_session(session)
        session_id, question_id, version_id = ps.id, question.id, version.id
        session.commit()

    with Session(engine) as session:
        session.add(
            AnswerRecord(
                session_id=session_id,
                question_id=question_id,
                question_version_id=version_id,
                question_index=0,
                attempt_no=1,
                is_latest=1,
            )
        )
        session.add(
            AnswerRecord(
                session_id=session_id,
                question_id=question_id,
                question_version_id=version_id,
                question_index=0,
                attempt_no=2,
                is_latest=1,
            )
        )
        with pytest.raises(IntegrityError):
            session.commit()

    with Session(engine) as session:
        session.add(
            AnswerRecord(
                session_id=session_id,
                question_id=question_id,
                question_version_id=version_id,
                question_index=0,
                attempt_no=3,
                is_latest=0,
            )
        )
        session.add(
            AnswerRecord(
                session_id=session_id,
                question_id=question_id,
                question_version_id=version_id,
                question_index=0,
                attempt_no=4,
                is_latest=0,
            )
        )
        session.commit()


def test_grading_current_unique(engine):
    with Session(engine) as session:
        bank = _bank(session)
        question = _question(session, bank)
        version = _version(session, question)
        ps = _practice_session(session)
        answer = AnswerRecord(
            session_id=ps.id,
            question_id=question.id,
            question_version_id=version.id,
            question_index=0,
        )
        session.add(answer)
        session.flush()
        answer_id = answer.id
        question_id = question.id
        session.commit()

    with Session(engine) as session:
        session.add(
            GradingResult(
                answer_record_id=answer_id,
                question_id=question_id,
                attempt_no=1,
                is_current=1,
                method="rule",
                status="confirmed",
                raw_score=1.0,
                max_score=1.0,
                final_score=1.0,
            )
        )
        session.add(
            GradingResult(
                answer_record_id=answer_id,
                question_id=question_id,
                attempt_no=2,
                is_current=1,
                method="rule",
                status="confirmed",
                raw_score=1.0,
                max_score=1.0,
                final_score=1.0,
            )
        )
        with pytest.raises(IntegrityError):
            session.commit()


def test_tags_case_insensitive_unique(engine):
    with Session(engine) as session:
        session.add(QuestionTag(name="Python"))
        session.commit()
    with Session(engine) as session:
        session.add(QuestionTag(name="python"))
        with pytest.raises(IntegrityError):
            session.commit()


def test_defaults(engine):
    with Session(engine) as session:
        bank = _bank(session)
        question = _question(session, bank)
        task = BackgroundTask(task_type="backup")
        paper = ExamPaper(
            title="paper",
            assembly_mode="manual",
            total_score=100,
            duration_minutes=60,
            question_count=1,
        )
        session.add_all([task, paper])
        session.flush()
        assert question.review_status == "approved"
        assert question.status == "active"
        assert question.created_via == "manual"
        assert question.ai_generated == 0
        assert question.current_version_no == 1
        assert question.default_score == 1.0
        assert task.status == "pending"
        assert task.progress == 0
        assert task.attempt == 1
        assert task.max_attempts == 3
        assert task.cancel_requested == 0
        assert paper.status == "published"
        assert paper.deleted_at is None
        session.commit()


def test_every_table_has_expected_class():
    model_tables = {mapper.class_.__tablename__ for mapper in Base.registry.mappers}
    assert BUSINESS_TABLES <= model_tables
