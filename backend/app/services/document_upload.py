"""Streaming upload storage for document materials."""
from __future__ import annotations

import hashlib
from dataclasses import dataclass
from pathlib import Path

from fastapi import UploadFile

from app.core.config import Settings
from app.core.errors import FileTooLargeError, UnsupportedMediaError
from app.db.base import new_uuid
from app.document_parser.validation import (
    MIME_TYPES,
    detect_extension,
    sanitize_original_filename,
    validate_upload_signature,
)

CHUNK_SIZE = 1024 * 1024


@dataclass(frozen=True)
class StoredUpload:
    stored_filename: str
    relative_path: str
    file_ext: str
    mime_type: str
    size_bytes: int
    sha256: str
    original_filename: str


def _allowed_set(allowed_extensions: list[str] | tuple[str, ...] | None) -> set[str]:
    if not allowed_extensions:
        return set()
    return {str(item).lower().lstrip(".") for item in allowed_extensions}


def remove_stored_upload(settings: Settings, relative_path: str) -> None:
    try:
        (settings.uploads_dir / relative_path).unlink(missing_ok=True)
    except OSError:
        pass


def save_upload_file(
    upload: UploadFile,
    *,
    settings: Settings,
    allowed_extensions: list[str] | tuple[str, ...] | None,
    max_bytes: int,
) -> StoredUpload:
    original_filename = sanitize_original_filename(upload.filename)
    ext = detect_extension(original_filename)
    if ext not in MIME_TYPES:
        raise UnsupportedMediaError(f"不支持的文件类型: .{ext or '未知'}")
    allowed = _allowed_set(allowed_extensions)
    if ext not in allowed:
        raise UnsupportedMediaError(f"当前设置不允许上传 .{ext} 文件")

    destination_dir = settings.uploads_dir / "documents"
    destination_dir.mkdir(parents=True, exist_ok=True)
    stored_filename = f"{new_uuid()}.{ext}"
    relative_path = f"documents/{stored_filename}"
    destination = destination_dir / stored_filename

    digest = hashlib.sha256()
    size = 0
    try:
        with destination.open("wb") as handle:
            while True:
                chunk = upload.file.read(CHUNK_SIZE)
                if not chunk:
                    break
                size += len(chunk)
                if size > max_bytes:
                    raise FileTooLargeError(
                        f"文件超过 {max_bytes // (1024 * 1024)} MB 上限"
                    )
                digest.update(chunk)
                handle.write(chunk)
        if size == 0:
            raise UnsupportedMediaError("文件为空")
        mime_type = validate_upload_signature(destination, ext)
    except Exception:
        destination.unlink(missing_ok=True)
        raise

    return StoredUpload(
        stored_filename=stored_filename,
        relative_path=relative_path,
        file_ext=ext,
        mime_type=mime_type,
        size_bytes=size,
        sha256=digest.hexdigest(),
        original_filename=original_filename,
    )
