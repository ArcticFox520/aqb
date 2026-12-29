import pytest
from alembic import command
from alembic.config import Config
from sqlalchemy import create_engine, event, inspect, text

import app.models  # noqa: F401
import app.db.engine as engine_module
from app.db.base import Base
from app.db.seed import seed_default_settings


def _config(db_path):
    cfg = Config("backend/alembic.ini")
    cfg.attributes["sqlalchemy_url"] = "sqlite+pysqlite:///" + db_path.as_posix()
    return cfg


def _engine(db_path):
    return create_engine(
        "sqlite+pysqlite:///" + db_path.as_posix(), connect_args={"check_same_thread": False}
    )


PARTIAL_INDEXES = [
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


def test_upgrade_head_creates_all_tables(tmp_path):
    db = tmp_path / "test.db"
    command.upgrade(_config(db), "head")
    engine = _engine(db)
    try:
        names = set(inspect(engine).get_table_names())
        assert names == set(Base.metadata.tables) | {"alembic_version"}
    finally:
        engine.dispose()


def test_downgrade_base_removes_business_tables(tmp_path):
    db = tmp_path / "test.db"
    cfg = _config(db)
    command.upgrade(cfg, "head")
    command.downgrade(cfg, "base")
    engine = _engine(db)
    try:
        names = set(inspect(engine).get_table_names())
        assert names.isdisjoint(set(Base.metadata.tables))
    finally:
        engine.dispose()


def test_migration_contains_partial_unique_indexes(tmp_path):
    db = tmp_path / "test.db"
    command.upgrade(_config(db), "head")
    engine = _engine(db)
    try:
        with engine.connect() as conn:
            rows = conn.execute(
                text("SELECT name, sql FROM sqlite_master WHERE type='index' AND sql IS NOT NULL")
            ).fetchall()
        by_name = {name: sql for name, sql in rows}
        for name in PARTIAL_INDEXES:
            assert name in by_name, f"missing index {name}"
            assert "WHERE" in by_name[name].upper(), f"{name} is not partial"
    finally:
        engine.dispose()


def test_migration_contains_check_constraints(tmp_path):
    db = tmp_path / "test.db"
    command.upgrade(_config(db), "head")
    engine = _engine(db)
    try:
        with engine.connect() as conn:
            sql = conn.execute(
                text("SELECT sql FROM sqlite_master WHERE type='table' AND name='questions'")
            ).scalar_one()
        assert "CHECK" in sql.upper()
    finally:
        engine.dispose()


def test_migration_contains_nocase_tag_index(tmp_path):
    db = tmp_path / "test.db"
    command.upgrade(_config(db), "head")
    engine = _engine(db)
    try:
        with engine.connect() as conn:
            sql = conn.execute(
                text("SELECT sql FROM sqlite_master WHERE type='table' AND name='question_tags'")
            ).scalar_one()
        assert "NOCASE" in sql.upper()
    finally:
        engine.dispose()


def test_seed_after_migration(tmp_path):
    db = tmp_path / "test.db"
    command.upgrade(_config(db), "head")
    engine = _engine(db)
    try:
        from sqlalchemy.orm import Session

        with Session(engine) as session:
            added = seed_default_settings(session)
            session.commit()
            assert added > 0
            added_again = seed_default_settings(session)
            session.commit()
            assert added_again == 0
    finally:
        engine.dispose()


def test_alembic_connection_has_pragmas(tmp_path, monkeypatch):
    observed = []
    original = engine_module.create_engine_for_url

    def wrapped(url, **kwargs):
        engine = original(url, **kwargs)

        @event.listens_for(engine, "connect")
        def capture(dbapi_connection, connection_record):
            cursor = dbapi_connection.cursor()
            try:
                cursor.execute("PRAGMA foreign_keys")
                foreign_keys = cursor.fetchone()[0]
                cursor.execute("PRAGMA journal_mode")
                journal_mode = cursor.fetchone()[0]
                cursor.execute("PRAGMA busy_timeout")
                busy_timeout = cursor.fetchone()[0]
                observed.append((foreign_keys, str(journal_mode).lower(), busy_timeout))
            finally:
                cursor.close()

        return engine

    monkeypatch.setattr(engine_module, "create_engine_for_url", wrapped)
    db = tmp_path / "alembic-pragmas.db"
    command.upgrade(_config(db), "head")
    assert observed
    assert all(item == (1, "wal", 5000) for item in observed)
