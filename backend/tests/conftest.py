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
