"""Image document parser (one image is one logical page)."""
from __future__ import annotations

import logging
from pathlib import Path

from PIL import Image

from app.document_parser.ocr import OCRProcessingError, OCRService, OCRUnavailableError
from app.document_parser.types import (
    OnPage,
    ParsedPage,
    ParseOptions,
    ParseOutcome,
    select_pages,
)

logger = logging.getLogger("aqb.document_parser.images")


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
        recognized = ocr.recognize_with_timeout(source)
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
    except (OCRUnavailableError, OCRProcessingError) as exc:
        message = str(exc)
        page = ParsedPage(
            page_no=1,
            status="failed",
            image_relative_path=relative_path,
            width=width,
            height=height,
            error_message=f"图片解析失败: {message}",
        )
    except Exception as exc:
        logger.warning("image parse failed: %s", exc)
        page = ParsedPage(
            page_no=1,
            status="failed",
            image_relative_path=relative_path,
            width=width,
            height=height,
            error_message="图片文件损坏或无法识别",
        )
    if on_page is not None:
        on_page(1, 1)
    return ParseOutcome(total_pages=1, pages=[page])
