"""Shared test fixtures.

Pytest's built-in tmp_path uses tempfile.mkdtemp (mode 0700). This sandbox denies
writes into 0700 directories created under the workspace, so tests use a
workspace-local directory created with default permissions instead.
"""
from __future__ import annotations

import shutil
import uuid
from pathlib import Path

import pytest

from app.core.config import PROJECT_ROOT


@pytest.fixture
def tmp_path():
    base = PROJECT_ROOT / ".test-tmp" / uuid.uuid4().hex
    base.mkdir(parents=True, exist_ok=False)
    try:
        yield base
    finally:
        shutil.rmtree(base, ignore_errors=True)


@pytest.fixture
def settings(tmp_path):
    from app.core.config import Settings

    return Settings(
        _env_file=None,
        data_dir=tmp_path / "data",
        host="127.0.0.1",
        port=8000,
        auto_migrate=False,
    )


@pytest.fixture
def engine(settings):
    import app.models  # noqa: F401  ensure all tables are registered before create_all
    from app.db.base import Base
    from app.db.engine import create_db_engine

    eng = create_db_engine(settings)
    Base.metadata.create_all(eng)
    from sqlalchemy import text

    with eng.begin() as connection:
        connection.execute(
            text(
                "CREATE TABLE IF NOT EXISTS alembic_version "
                "(version_num VARCHAR(32) NOT NULL, "
                "CONSTRAINT alembic_version_pkc PRIMARY KEY (version_num))"
            )
        )
        connection.execute(text("DELETE FROM alembic_version"))
        connection.execute(
            text("INSERT INTO alembic_version (version_num) VALUES ('initial_schema')")
        )
    try:
        yield eng
    finally:
        eng.dispose()


@pytest.fixture
def session_factory(engine):
    from app.db.engine import create_session_factory

    return create_session_factory(engine)


@pytest.fixture
def session(session_factory):
    from app.db.seed import seed_default_settings

    db = session_factory()
    try:
        seed_default_settings(db)
        db.commit()
        yield db
    finally:
        db.close()


@pytest.fixture
def client(settings, engine):
    from fastapi.testclient import TestClient

    from app.main import create_app

    with TestClient(create_app(settings), client=("127.0.0.1", 12345)) as test_client:
        yield test_client
