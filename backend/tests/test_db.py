import threading
import time

import pytest
from sqlalchemy import text
from sqlalchemy.exc import IntegrityError

from app.core.config import Settings
from app.db.base import new_uuid, now_ms
from app.db.engine import create_db_engine, create_engine_for_url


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


def test_url_engine_factory_sets_pragmas(tmp_path):
    url = "sqlite+pysqlite:///" + (tmp_path / "url-test.db").as_posix()
    eng = create_engine_for_url(url)
    try:
        with eng.connect() as connection:
            assert connection.execute(text("PRAGMA foreign_keys")).scalar() == 1
            assert connection.execute(text("PRAGMA journal_mode")).scalar().lower() == "wal"
            assert connection.execute(text("PRAGMA busy_timeout")).scalar() == 5000
            assert connection.execute(text("PRAGMA synchronous")).scalar() == 1
    finally:
        eng.dispose()


def test_busy_timeout_waits_for_lock(tmp_path):
    s = Settings(_env_file=None, data_dir=tmp_path / "data")
    eng = create_db_engine(s)
    with eng.begin() as connection:
        connection.execute(text("CREATE TABLE t (id INTEGER PRIMARY KEY)"))

    acquired = threading.Event()

    def lock_writer():
        with eng.connect() as connection:
            connection.exec_driver_sql("BEGIN IMMEDIATE")
            connection.exec_driver_sql("INSERT INTO t (id) VALUES (1)")
            acquired.set()
            time.sleep(0.5)
            connection.commit()

    writer = threading.Thread(target=lock_writer)
    writer.start()
    try:
        assert acquired.wait(timeout=5)
        start = time.monotonic()
        with eng.begin() as connection:
            connection.execute(text("INSERT INTO t (id) VALUES (2)"))
        elapsed = time.monotonic() - start
    finally:
        writer.join(timeout=5)
        eng.dispose()
    assert elapsed >= 0.4
