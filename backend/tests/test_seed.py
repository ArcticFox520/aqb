import json
import threading

from sqlalchemy import event, select
from sqlalchemy.orm import Session

from app.core.config import Settings
from app.core.settings_defs import DEFAULT_SETTINGS
from app.db.base import Base
from app.db.engine import create_db_engine
from app.db.seed import seed_default_settings
from app.models import AppSetting


def test_seed_inserts_defaults_and_is_idempotent(tmp_path):
    settings = Settings(_env_file=None, data_dir=tmp_path / "data")
    engine = create_db_engine(settings)
    Base.metadata.create_all(engine)
    try:
        with Session(engine) as session:
            added = seed_default_settings(session)
            session.commit()
            assert added == len(DEFAULT_SETTINGS)

        with Session(engine) as session:
            assert seed_default_settings(session) == 0
            session.commit()

        with Session(engine) as session:
            rows = session.scalars(select(AppSetting)).all()
            keys = {row.key for row in rows}
            assert keys == set(DEFAULT_SETTINGS)
            by_key = {row.key: json.loads(row.value_json) for row in rows}
            assert by_key["security.upload_max_file_mb"] == 100
            assert by_key["stats.timezone"] == "Asia/Shanghai"
            assert by_key["app.theme_default"] == "dark"
    finally:
        engine.dispose()


def test_seed_does_not_overwrite_existing(tmp_path):
    settings = Settings(_env_file=None, data_dir=tmp_path / "data")
    engine = create_db_engine(settings)
    Base.metadata.create_all(engine)
    try:
        with Session(engine) as session:
            seed_default_settings(session)
            session.commit()

        with Session(engine) as session:
            row = session.scalars(
                select(AppSetting).where(AppSetting.key == "security.upload_max_file_mb")
            ).one()
            row.value_json = json.dumps(50)
            session.commit()

        with Session(engine) as session:
            seed_default_settings(session)
            session.commit()

        with Session(engine) as session:
            row = session.scalars(
                select(AppSetting).where(AppSetting.key == "security.upload_max_file_mb")
            ).one()
            assert json.loads(row.value_json) == 50
    finally:
        engine.dispose()


def test_concurrent_seed_is_safe(engine, session_factory):
    barrier = threading.Barrier(2, timeout=10)
    local = threading.local()
    errors = []
    results = []

    def before_insert(conn, cursor, statement, parameters, context, executemany):
        if "INSERT INTO app_settings" not in statement:
            return
        if getattr(local, "waited", False):
            return
        local.waited = True
        barrier.wait()

    event.listen(engine, "before_cursor_execute", before_insert)

    def run():
        try:
            with session_factory() as session:
                results.append(seed_default_settings(session))
                session.commit()
        except Exception as exc:  # noqa: BLE001
            errors.append(exc)

    threads = [threading.Thread(target=run) for _ in range(2)]
    try:
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join(timeout=10)
    finally:
        event.remove(engine, "before_cursor_execute", before_insert)

    assert not errors
    assert all(not thread.is_alive() for thread in threads)
    assert sum(results) == len(DEFAULT_SETTINGS)
    with session_factory() as session:
        keys = set(session.scalars(select(AppSetting.key)).all())
    assert keys == set(DEFAULT_SETTINGS)
