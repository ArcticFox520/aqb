import pytest
from sqlalchemy import text
from sqlalchemy.exc import IntegrityError

from app.core.config import Settings
from app.db.base import new_uuid, now_ms
from app.db.engine import create_db_engine


def test_pragmas_on_each_connection(tmp_path):
    s = Settings(_env_file=None, data_dir=tmp_path / "data")
    eng = create_db_engine(s)
    try:
        with eng.connect() as c:
            assert c.execute(text("PRAGMA foreign_keys")).scalar() == 1
            assert c.execute(text("PRAGMA journal_mode")).scalar().lower() == "wal"
            assert c.execute(text("PRAGMA busy_timeout")).scalar() == 5000
            assert c.execute(text("PRAGMA synchronous")).scalar() == 1  # NORMAL
        with eng.connect() as c2:
            assert c2.execute(text("PRAGMA foreign_keys")).scalar() == 1
    finally:
        eng.dispose()


def test_foreign_key_enforced(tmp_path):
    s = Settings(_env_file=None, data_dir=tmp_path / "data")
    eng = create_db_engine(s)
    try:
        with eng.begin() as c:
            c.execute(text("CREATE TABLE p (id TEXT PRIMARY KEY)"))
            c.execute(
                text("CREATE TABLE ch (id TEXT PRIMARY KEY, p_id TEXT NOT NULL REFERENCES p(id))")
            )
        with pytest.raises(IntegrityError):
            with eng.begin() as c:
                c.execute(text("INSERT INTO ch (id, p_id) VALUES ('x','missing')"))
    finally:
        eng.dispose()


def test_uuid_and_ms_helpers():
    assert len(new_uuid()) == 36
    assert isinstance(now_ms(), int)
    assert now_ms() > 1_700_000_000_000
