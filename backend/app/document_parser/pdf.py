"""PDF text extraction, page rendering and scanned-page OCR."""
from __future__ import annotations

from pathlib import Path

import pymupdf as fitz

from app.document_parser.ocr import OCRService
from app.document_parser.types import (
    DocumentParseError,
    OnPage,
    ParsedPage,
    ParseOptions,
    ParseOutcome,
    select_pages,
)


def parse_pdf(
    source: Path,
    *,
    images_dir: Path,
    images_rel_prefix: str,
    options: ParseOptions,
    ocr: OCRService,
    on_page: OnPage | None = None,
) -> ParseOutcome:
    try:
        document = fitz.open(str(source))
    except Exception as exc:
        raise DocumentParseError("文件损坏或不是有效的 PDF") from exc

    try:
        if document.needs_pass or document.is_encrypted:
            raise DocumentParseError("PDF 已加密，请提供无密码文件")
        total_pages = document.page_count
        selected = select_pages(total_pages, options.pages)
        images_dir.mkdir(parents=True, exist_ok=True)
        prefix = images_rel_prefix.rstrip("/")
        pages: list[ParsedPage] = []

        for processed, page_no in enumerate(selected, start=1):
            image_name = f"page-{page_no:04d}.png"
            image_path = images_dir / image_name
            image_rel = f"{prefix}/{image_name}" if prefix else image_name
            image_path.unlink(missing_ok=True)
            width: int | None = None
            height: int | None = None
            try:
                page = document.load_page(page_no - 1)
                pixmap = page.get_pixmap(dpi=options.pdf_render_dpi, alpha=False)
                pixmap.save(str(image_path))
                width = pixmap.width
                height = pixmap.height
                extracted = (page.get_text("text") or "").strip()
                dense_length = len("".join(extracted.split()))
                if options.force_ocr or dense_length < options.text_threshold_chars:
                    recognized = ocr.recognize(image_path)
                    text = recognized.text.strip()
                    parsed = ParsedPage(
                        page_no=page_no,
                        status="succeeded",
                        extraction_method="ocr",
                        content_text=text,
                        ocr_confidence=recognized.confidence,
                        image_relative_path=image_rel,
                        width=width,
                        height=height,
                        char_count=len(text),
                    )
                else:
                    parsed = ParsedPage(
                        page_no=page_no,
                        status="succeeded",
                        extraction_method="text",
                        content_text=extracted,
                        image_relative_path=image_rel,
                        width=width,
                        height=height,
                        char_count=len(extracted),
                    )
            except Exception as exc:
                parsed = ParsedPage(
                    page_no=page_no,
                    status="failed",
                    image_relative_path=image_rel if image_path.is_file() else None,
                    width=width,
                    height=height,
                    error_message=f"第 {page_no} 页解析失败: {exc}",
                )
            pages.append(parsed)
            if on_page is not None:
                on_page(processed, len(selected))

        return ParseOutcome(total_pages=total_pages, pages=pages)
    finally:
        document.close()
