from pathlib import Path

import pytest

from app.core.errors import UnsupportedMediaError
from app.document_parser.validation import (
    detect_extension,
    sanitize_original_filename,
    validate_upload_signature,
)


@pytest.mark.parametrize(
    ("raw", "expected"),
    [
        ("../../evil.pdf", "evil.pdf"),
        (r"..\..\evil.pdf", "evil.pdf"),
        ("  report 2026 .pdf ", "report 2026 .pdf"),
        ("", "upload"),
    ],
)
def test_sanitize_original_filename(raw, expected):
    assert sanitize_original_filename(raw) == expected


def test_sanitize_original_filename_preserves_extension_when_truncating():
    filename = "a" * 300 + ".pdf"
    sanitized = sanitize_original_filename(filename)
    assert len(sanitized) == 255
    assert sanitized.endswith(".pdf")


def test_detect_extension_is_case_insensitive():
    assert detect_extension("Document.PDF") == "pdf"
    assert detect_extension("no-extension") == ""


@pytest.mark.parametrize(
    ("suffix", "content"),
    [
        ("pdf", b"%PDF-1.4\n"),
        ("png", b"\x89PNG\r\n\x1a\n"),
        ("jpg", b"\xff\xd8\xff\xe0"),
        ("webp", b"RIFF\x00\x00\x00\x00WEBP"),
        ("bmp", b"BM\x00\x00"),
        ("tiff", b"II*\x00"),
        ("docx", b"PK\x03\x04"),
        ("pptx", b"PK\x03\x04"),
        ("xlsx", b"PK\x03\x04"),
    ],
)
def test_validate_upload_signature_accepts_container_magic(tmp_path, suffix, content):
    path = tmp_path / f"sample.{suffix}"
    path.write_bytes(content)
    mime = validate_upload_signature(path, suffix)
    assert mime


@pytest.mark.parametrize(
    ("suffix", "content"),
    [
        ("pdf", b"not a pdf"),
        ("docx", b"not a zip"),
        ("png", b"not a png"),
    ],
)
def test_validate_upload_signature_rejects_wrong_magic(tmp_path, suffix, content):
    path = tmp_path / f"wrong.{suffix}"
    path.write_bytes(content)
    with pytest.raises(UnsupportedMediaError):
        validate_upload_signature(path, suffix)


def test_validate_upload_signature_rejects_empty_file(tmp_path):
    path = tmp_path / "empty.pdf"
    path.write_bytes(b"")
    with pytest.raises(UnsupportedMediaError):
        validate_upload_signature(path, "pdf")
