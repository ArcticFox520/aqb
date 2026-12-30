"""DOCX, PPTX and XLSX parsers."""
from __future__ import annotations

from pathlib import Path
from typing import Iterable

from docx import Document as DocxDocument
from docx.oxml.ns import qn
from docx.table import Table
from docx.text.paragraph import Paragraph
from openpyxl import load_workbook
from pptx import Presentation
from pptx.enum.shapes import MSO_SHAPE_TYPE

from app.document_parser.types import (
    DocumentParseError,
    OnPage,
    ParsedPage,
    ParseOptions,
    ParseOutcome,
    select_pages,
)


def _add_text(pages: list[str], text: str) -> None:
    if not text:
        return
    if pages[-1]:
        pages[-1] += "\n"
    pages[-1] += text


def _paragraph_segments(paragraph: Paragraph) -> list[str]:
    segments = [""]
    for node in paragraph._p.iter():
        tag = node.tag
        if tag == qn("w:t"):
            segments[-1] += node.text or ""
        elif tag == qn("w:tab"):
            segments[-1] += "\t"
        elif tag == qn("w:cr"):
            segments[-1] += "\n"
        elif tag == qn("w:br"):
            if node.get(qn("w:type")) == "page":
                segments.append("")
            else:
                segments[-1] += "\n"
        elif tag == qn("w:lastRenderedPageBreak"):
            segments.append("")
    return segments


def _table_text(table: Table) -> str:
    rows = [
        " | ".join(cell.text.strip() for cell in row.cells)
        for row in table.rows
    ]
    return "\n".join(rows)


def _docx_pages(source: Path) -> list[str]:
    try:
        document = DocxDocument(str(source))
    except Exception as exc:
        raise DocumentParseError("文件损坏或不是有效的 DOCX") from exc
    pages = [""]
    try:
        body = document.element.body
        for child in body.iterchildren():
            if child.tag == qn("w:p"):
                paragraph = Paragraph(child, document)
                if paragraph.paragraph_format.page_break_before and pages[-1].strip():
                    pages.append("")
                segments = _paragraph_segments(paragraph)
                for index, segment in enumerate(segments):
                    _add_text(pages, segment)
                    if index < len(segments) - 1:
                        pages.append("")
            elif child.tag == qn("w:tbl"):
                _add_text(pages, _table_text(Table(child, document)))
    finally:
        # python-docx has no separate close operation; release the file handle
        # by deleting the document reference promptly.
        del document
    return pages


def parse_docx(
    source: Path,
    *,
    options: ParseOptions,
    on_page: OnPage | None = None,
) -> ParseOutcome:
    pages_text = _docx_pages(source)
    selected = select_pages(len(pages_text), options.pages)
    pages = [
        ParsedPage(
            page_no=page_no,
            status="succeeded",
            extraction_method="text",
            content_text=pages_text[page_no - 1],
            char_count=len(pages_text[page_no - 1]),
        )
        for page_no in selected
    ]
    for processed, _page_no in enumerate(selected, start=1):
        if on_page is not None:
            on_page(processed, len(selected))
    return ParseOutcome(total_pages=len(pages_text), pages=pages)


def _shape_texts(shapes: Iterable) -> list[str]:
    texts: list[str] = []
    for shape in shapes:
        if getattr(shape, "shape_type", None) == MSO_SHAPE_TYPE.GROUP:
            texts.extend(_shape_texts(shape.shapes))
            continue
        if getattr(shape, "has_text_frame", False):
            text = shape.text_frame.text.strip()
            if text:
                texts.append(text)
        if getattr(shape, "has_table", False):
            rows = []
            for row in shape.table.rows:
                rows.append(" | ".join(cell.text.strip() for cell in row.cells))
            if rows:
                texts.append("\n".join(rows))
    return texts


def parse_pptx(
    source: Path,
    *,
    options: ParseOptions,
    on_page: OnPage | None = None,
) -> ParseOutcome:
    try:
        presentation = Presentation(str(source))
    except Exception as exc:
        raise DocumentParseError("文件损坏或不是有效的 PPTX") from exc
    pages_text = [
        "\n\n".join(_shape_texts(slide.shapes))
        for slide in presentation.slides
    ]
    if not pages_text:
        raise DocumentParseError("PPTX 没有可解析的幻灯片")
    selected = select_pages(len(pages_text), options.pages)
    pages = [
        ParsedPage(
            page_no=page_no,
            status="succeeded",
            extraction_method="text",
            content_text=pages_text[page_no - 1],
            char_count=len(pages_text[page_no - 1]),
        )
        for page_no in selected
    ]
    for processed, _page_no in enumerate(selected, start=1):
        if on_page is not None:
            on_page(processed, len(selected))
    return ParseOutcome(total_pages=len(pages_text), pages=pages)


def _sheet_text(sheet) -> str:
    lines = [f"工作表: {sheet.title}"]
    for row in sheet.iter_rows(values_only=True):
        values = ["" if value is None else str(value) for value in row]
        if any(value.strip() for value in values):
            lines.append("\t".join(values))
    return "\n".join(lines)


def parse_xlsx(
    source: Path,
    *,
    options: ParseOptions,
    on_page: OnPage | None = None,
) -> ParseOutcome:
    try:
        workbook = load_workbook(str(source), read_only=True, data_only=False)
    except Exception as exc:
        raise DocumentParseError("文件损坏或不是有效的 XLSX") from exc
    try:
        sheets = list(workbook.worksheets)
        if not sheets:
            raise DocumentParseError("XLSX 没有可解析的工作表")
        pages_text = [_sheet_text(sheet) for sheet in sheets]
    finally:
        workbook.close()
    selected = select_pages(len(pages_text), options.pages)
    pages = [
        ParsedPage(
            page_no=page_no,
            status="succeeded",
            extraction_method="text",
            content_text=pages_text[page_no - 1],
            char_count=len(pages_text[page_no - 1]),
        )
        for page_no in selected
    ]
    for processed, _page_no in enumerate(selected, start=1):
        if on_page is not None:
            on_page(processed, len(selected))
    return ParseOutcome(total_pages=len(pages_text), pages=pages)
