"""Image document parser (one image is one logical page)."""
from __future__ import annotations

from pathlib import Path

from PIL import Image

from app.document_parser.ocr import OCRService
from app.document_parser.types import (
    OnPage,
    ParsedPage,
    ParseOptions,
    ParseOutcome,
    select_pages,
)


def parse_image(
    source: Path,
    *,
    relative_path: str,
    options: ParseOptions,
    ocr: OCRService,
    on_page: OnPage | None = None,
) -> ParseOutcome:
    select_pages(1, options.pages)
    width: int | None = None
    height: int | None = None
    try:
        with Image.open(source) as image:
            width, height = image.size
        recognized = ocr.recognize(source)
        text = recognized.text.strip()
        page = ParsedPage(
            page_no=1,
            status="succeeded",
            extraction_method="ocr",
            content_text=text,
            ocr_confidence=recognized.confidence,
            image_relative_path=relative_path,
            width=width,
            height=height,
            char_count=len(text),
        )
    except Exception as exc:
        page = ParsedPage(
            page_no=1,
            status="failed",
            image_relative_path=relative_path,
            width=width,
            height=height,
            error_message=f"图片解析失败: {exc}",
        )
    if on_page is not None:
        on_page(1, 1)
    return ParseOutcome(total_pages=1, pages=[page])
