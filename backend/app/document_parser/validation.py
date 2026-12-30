"""Upload filename, extension and magic-byte validation."""
from __future__ import annotations

from pathlib import Path

from app.core.errors import UnsupportedMediaError

MIME_TYPES: dict[str, str] = {
    "pdf": "application/pdf",
    "docx": "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "pptx": "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    "xlsx": "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "png": "image/png",
    "jpg": "image/jpeg",
    "jpeg": "image/jpeg",
    "webp": "image/webp",
    "bmp": "image/bmp",
    "tiff": "image/tiff",
}

SUPPORTED_DOCUMENT_EXTENSIONS = MIME_TYPES


def sanitize_original_filename(filename: str | None) -> str:
    """Keep only a safe display basename; never use it as a storage path."""
    raw = str(filename or "").replace("\\", "/").rsplit("/", 1)[-1]
    raw = "".join(char for char in raw if char.isprintable()).strip().strip(".")
    if not raw:
        return "upload"
    if len(raw) > 255:
        stem, separator, extension = raw.rpartition(".")
        if separator and stem and len(extension) < 250:
            return stem[: 255 - len(extension) - 1] + "." + extension
    return raw[:255]


def detect_extension(filename: str | None) -> str:
    name = str(filename or "").replace("\\", "/").rsplit("/", 1)[-1].strip()
    if "." not in name:
        return ""
    return name.rsplit(".", 1)[1].strip().lower()


def _is_zip(head: bytes) -> bool:
    return head.startswith((b"PK\x03\x04", b"PK\x05\x06", b"PK\x07\x08"))


def _magic_matches(head: bytes, ext: str) -> bool:
    if ext == "pdf":
        return head.startswith(b"%PDF-")
    if ext in {"docx", "pptx", "xlsx"}:
        return _is_zip(head)
    if ext == "png":
        return head.startswith(b"\x89PNG\r\n\x1a\n")
    if ext in {"jpg", "jpeg"}:
        return head.startswith(b"\xff\xd8\xff")
    if ext == "webp":
        return len(head) >= 12 and head[:4] == b"RIFF" and head[8:12] == b"WEBP"
    if ext == "bmp":
        return head.startswith(b"BM")
    if ext == "tiff":
        return head.startswith((b"II*\x00", b"MM\x00*"))
    return False


def validate_upload_signature(path: Path, ext: str) -> str:
    if ext not in MIME_TYPES:
        raise UnsupportedMediaError(f"不支持的文件类型: .{ext or '未知'}")
    try:
        size = path.stat().st_size
        if size == 0:
            raise UnsupportedMediaError("文件为空")
        with path.open("rb") as handle:
            head = handle.read(16)
    except OSError as exc:
        raise UnsupportedMediaError("无法读取上传文件") from exc
    if not _magic_matches(head, ext):
        raise UnsupportedMediaError(f"文件内容与扩展名 .{ext} 不符")
    return MIME_TYPES[ext]
