from __future__ import annotations

from logging.config import fileConfig

from alembic import context
from sqlalchemy import pool

import app.models  # noqa: F401  populate metadata
from app.core.config import Settings
from app.db.base import Base
from app.db.engine import create_engine_for_url

config = context.config

if config.config_file_name is not None:
    fileConfig(config.config_file_name, disable_existing_loggers=False)

target_metadata = Base.metadata


def _database_url() -> str:
    configured = config.attributes.get("sqlalchemy_url")
    if configured:
        return str(configured)
    settings = Settings()
    settings.ensure_data_dirs()
    return settings.sqlalchemy_url


def _make_engine(url: str):
    return create_engine_for_url(url, poolclass=pool.NullPool)


def run_migrations_offline() -> None:
    context.configure(
        url=_database_url(),
        target_metadata=target_metadata,
        literal_binds=True,
        dialect_opts={"paramstyle": "named"},
        render_as_batch=True,
        compare_type=True,
    )
    with context.begin_transaction():
        context.run_migrations()


def run_migrations_online() -> None:
    passed_connection = config.attributes.get("connection")
    if passed_connection is not None:
        with passed_connection.begin():
            context.configure(
                connection=passed_connection,
                target_metadata=target_metadata,
                render_as_batch=True,
                compare_type=True,
            )
            with context.begin_transaction():
                context.run_migrations()
        return

    connectable = _make_engine(_database_url())
    try:
        with connectable.connect() as connection:
            context.configure(
                connection=connection,
                target_metadata=target_metadata,
                render_as_batch=True,
                compare_type=True,
            )
            with context.begin_transaction():
                context.run_migrations()
    finally:
        connectable.dispose()


if context.is_offline_mode():
    run_migrations_offline()
else:
    run_migrations_online()
