"""Declarative base, naming conventions and shared column mixins."""
from __future__ import annotations

import time
import uuid

from sqlalchemy import Integer, MetaData, String
from sqlalchemy.orm import DeclarativeBase, Mapped, mapped_column

NAMING_CONVENTION = {
    "ix": "ix_%(column_0_label)s",
    "uq": "uq_%(table_name)s_%(column_0_name)s",
    "ck": "ck_%(table_name)s_%(constraint_name)s",
    "fk": "fk_%(table_name)s_%(column_0_name)s_%(referred_table_name)s",
    "pk": "pk_%(table_name)s",
}


def new_uuid() -> str:
    return str(uuid.uuid4())


def now_ms() -> int:
    return int(time.time() * 1000)


class Base(DeclarativeBase):
    metadata = MetaData(naming_convention=NAMING_CONVENTION)


class UUIDPrimaryKeyMixin:
    id: Mapped[str] = mapped_column(String(36), primary_key=True, default=new_uuid)


class TimestampMixin:
    created_at: Mapped[int] = mapped_column(Integer, nullable=False, default=now_ms)
    updated_at: Mapped[int] = mapped_column(
        Integer, nullable=False, default=now_ms, onupdate=now_ms
    )


class SoftDeleteMixin:
    deleted_at: Mapped[int | None] = mapped_column(Integer, nullable=True)
