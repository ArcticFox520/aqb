"""Shared types for document parsing."""
from __future__ import annotations

from dataclasses import dataclass
from typing import Callable

OnPage = Callable[[int, int], None]


class DocumentParseError(Exception):
    """The whole document cannot be parsed (open/encryption/structure error)."""


@dataclass
class ParsedPage:
    page_no: int
    status: str = "succeeded"
    extraction_method: str | None = None
    content_text: str | None = None
    ocr_confidence: float | None = None
    image_relative_path: str | None = None
    width: int | None = None
    height: int | None = None
    char_count: int = 0
    error_message: str | None = None


@dataclass
class ParseOutcome:
    total_pages: int
    pages: list[ParsedPage]


@dataclass
class ParseOptions:
    force_ocr: bool = False
    pages: list[int] | None = None
    ocr_languages: str = "chi_sim+eng"
    text_threshold_chars: int = 20
    pdf_render_dpi: int = 150
    max_image_side: int = 4000


def select_pages(total_pages: int, pages: list[int] | None) -> list[int]:
    if total_pages <= 0:
        raise DocumentParseError("文档没有可解析的页面")
    if pages is None:
        return list(range(1, total_pages + 1))
    selected = sorted({int(page) for page in pages})
    if not selected:
        raise DocumentParseError("至少选择一页进行解析")
    if any(page < 1 or page > total_pages for page in selected):
        raise DocumentParseError(f"页面范围无效：文档共 {total_pages} 页")
    return selected
