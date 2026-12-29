"""SQLite engine construction and session helpers."""
from __future__ import annotations

from collections.abc import Iterator
from contextlib import contextmanager

from sqlalchemy import create_engine, event
from sqlalchemy.engine import Engine
from sqlalchemy.orm import Session, sessionmaker

from app.core.config import Settings


def create_engine_for_url(url: str, *, poolclass=None) -> Engine:
    """Create an SQLite engine with the project's standard PRAGMAs.

    Shared by the API, the worker and Alembic so every connection enforces
    foreign keys, WAL, busy_timeout and synchronous=NORMAL.
    """
    kwargs: dict = {
        "connect_args": {"check_same_thread": False},
        "pool_pre_ping": True,
    }
    if poolclass is not None:
        kwargs["poolclass"] = poolclass
    engine = create_engine(url, **kwargs)

    @event.listens_for(engine, "connect")
    def _configure_sqlite(dbapi_connection, connection_record) -> None:
        cursor = dbapi_connection.cursor()
        try:
            cursor.execute("PRAGMA foreign_keys=ON")
            cursor.execute("PRAGMA journal_mode=WAL")
            cursor.execute("PRAGMA busy_timeout=5000")
            cursor.execute("PRAGMA synchronous=NORMAL")
        finally:
            cursor.close()

    return engine


def create_db_engine(settings: Settings) -> Engine:
    settings.ensure_data_dirs()
    return create_engine_for_url(settings.sqlalchemy_url)


def create_session_factory(engine: Engine) -> sessionmaker[Session]:
    return sessionmaker(bind=engine, autoflush=False, expire_on_commit=False, class_=Session)


@contextmanager
def session_scope(factory: sessionmaker[Session]) -> Iterator[Session]:
    session = factory()
    try:
        yield session
        session.commit()
    except Exception:
        session.rollback()
        raise
    finally:
        session.close()
