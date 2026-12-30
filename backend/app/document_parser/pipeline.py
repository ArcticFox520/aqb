"""Select the parser for a document and run it."""
from __future__ import annotations

from pathlib import Path
from typing import Protocol

from app.document_parser.images import parse_image
from app.document_parser.ocr import OCRService
from app.document_parser.office import parse_docx, parse_pptx, parse_xlsx
from app.document_parser.pdf import parse_pdf
from app.document_parser.types import (
    DocumentParseError,
    OnPage,
    ParseOptions,
    ParseOutcome,
)

IMAGE_EXTENSIONS = {"png", "jpg", "jpeg", "webp", "bmp", "tiff"}


class DocumentLike(Protocol):
    file_ext: str
    relative_path: str


def parse_document(
    document: DocumentLike,
    *,
    source_path: Path,
    images_dir: Path,
    images_rel_prefix: str,
    options: ParseOptions,
    ocr: OCRService,
    on_page: OnPage | None = None,
) -> ParseOutcome:
    ext = document.file_ext.lower()
    if ext == "pdf":
        return parse_pdf(
            source_path,
            images_dir=images_dir,
            images_rel_prefix=images_rel_prefix,
            options=options,
            ocr=ocr,
            on_page=on_page,
        )
    if ext == "docx":
        return parse_docx(source_path, options=options, on_page=on_page)
    if ext == "pptx":
        return parse_pptx(source_path, options=options, on_page=on_page)
    if ext == "xlsx":
        return parse_xlsx(source_path, options=options, on_page=on_page)
    if ext in IMAGE_EXTENSIONS:
        return parse_image(
            source_path,
            relative_path=document.relative_path,
            options=options,
            ocr=ocr,
            on_page=on_page,
        )
    raise DocumentParseError(f"不支持的资料类型: .{ext or '未知'}")
