from dataclasses import dataclass

import pymupdf as fitz
import pytest

from app.core.settings_defs import DEFAULT_SETTINGS
from app.document_parser.images import parse_image
from app.document_parser.ocr import OCRService, OCRUnavailableError
from app.document_parser.office import parse_docx, parse_pptx, parse_xlsx
from app.document_parser.pdf import MAX_PDF_PAGES, parse_pdf
from app.document_parser.pipeline import parse_document
from app.document_parser.types import (
    DocumentParseError,
    ParseOptions,
)
from doc_samples import (
    cjk_font_path,
    make_corrupt_pdf,
    make_docx,
    make_encrypted_pdf,
    make_image,
    make_mixed_pdf,
    make_pptx,
    make_scanned_pdf,
    make_text_pdf,
    make_xlsx,
)


def _ocr(settings) -> OCRService:
    return OCRService.from_settings(dict(DEFAULT_SETTINGS), settings)


def _font():
    font = cjk_font_path()
    if font is None:
        pytest.skip("需要中文字体生成扫描 PDF/图片样本")
    return font


def test_parse_pdf_text_pages(tmp_path, settings):
    source = make_text_pdf(
        tmp_path / "text.pdf",
        [
            "Linear algebra notes for chapter one, 2026.",
            "Second page contains matrix and vector exercises.",
        ],
    )
    progress = []
    outcome = parse_pdf(
        source,
        images_dir=tmp_path / "images",
        images_rel_prefix="pages/doc/task",
        options=ParseOptions(),
        ocr=_ocr(settings),
        on_page=lambda processed, total: progress.append((processed, total)),
    )
    assert outcome.total_pages == 2
    assert [page.page_no for page in outcome.pages] == [1, 2]
    assert all(page.status == "succeeded" for page in outcome.pages)
    assert all(page.extraction_method == "text" for page in outcome.pages)
    assert "Linear algebra" in (outcome.pages[0].content_text or "")
    assert outcome.pages[0].char_count > 20
    assert outcome.pages[0].image_relative_path == "pages/doc/task/page-0001.png"
    assert (tmp_path / "images" / "page-0001.png").is_file()
    assert progress == [(1, 2), (2, 2)]


def test_parse_pdf_scanned_page_uses_ocr(tmp_path, settings):
    font = _font()
    source = make_scanned_pdf(tmp_path / "scan.pdf", ["人工智能 OCR 123"], font)
    outcome = parse_pdf(
        source,
        images_dir=tmp_path / "images",
        images_rel_prefix="pages/doc/task",
        options=ParseOptions(),
        ocr=_ocr(settings),
    )
    assert outcome.total_pages == 1
    page = outcome.pages[0]
    assert page.status == "succeeded"
    assert page.extraction_method == "ocr"
    assert "人工智能" in (page.content_text or "")
    assert page.ocr_confidence is not None
    assert 0 <= page.ocr_confidence <= 1
    assert page.image_relative_path


def test_parse_pdf_encrypted_and_corrupt_raise(tmp_path, settings):
    with pytest.raises(DocumentParseError):
        parse_pdf(
            make_encrypted_pdf(tmp_path / "encrypted.pdf"),
            images_dir=tmp_path / "images",
            images_rel_prefix="pages/doc/task",
            options=ParseOptions(),
            ocr=_ocr(settings),
        )
    with pytest.raises(DocumentParseError):
        parse_pdf(
            make_corrupt_pdf(tmp_path / "corrupt.pdf"),
            images_dir=tmp_path / "images",
            images_rel_prefix="pages/doc/task",
            options=ParseOptions(),
            ocr=_ocr(settings),
        )


def test_pdf_page_count_above_limit_is_rejected(tmp_path, settings):
    source = tmp_path / "too-many-pages.pdf"
    document = fitz.open()
    for _ in range(MAX_PDF_PAGES + 1):
        document.new_page()
    document.save(source)
    document.close()
    with pytest.raises(DocumentParseError, match="页数超过上限"):
        parse_pdf(
            source,
            images_dir=tmp_path / "images",
            images_rel_prefix="pages/doc/task",
            options=ParseOptions(),
            ocr=_ocr(settings),
        )


def test_pdf_oversized_page_fails_without_rendering(tmp_path, settings):
    source = tmp_path / "oversized-page.pdf"
    document = fitz.open()
    page = document.new_page(width=5000, height=5000)
    page.insert_text((20, 40), "oversized page", fontsize=20)
    document.save(source)
    document.close()
    outcome = parse_pdf(
        source,
        images_dir=tmp_path / "images",
        images_rel_prefix="pages/doc/task",
        options=ParseOptions(),
        ocr=_ocr(settings),
    )
    assert outcome.pages[0].status == "failed"
    assert "页面尺寸过大" in (outcome.pages[0].error_message or "")


def test_parse_pdf_page_selection_and_invalid_range(tmp_path, settings):
    source = make_text_pdf(
        tmp_path / "three.pdf",
        ["one page text has enough characters", "two page text has enough characters", "three page text has enough characters"],
    )
    outcome = parse_pdf(
        source,
        images_dir=tmp_path / "images",
        images_rel_prefix="pages/doc/task",
        options=ParseOptions(pages=[2]),
        ocr=_ocr(settings),
    )
    assert outcome.total_pages == 3
    assert [page.page_no for page in outcome.pages] == [2]
    assert (tmp_path / "images" / "page-0002.png").is_file()
    assert not (tmp_path / "images" / "page-0001.png").exists()

    with pytest.raises(DocumentParseError):
        parse_pdf(
            source,
            images_dir=tmp_path / "images-invalid",
            images_rel_prefix="pages/doc/task",
            options=ParseOptions(pages=[4]),
            ocr=_ocr(settings),
        )


def test_parse_pdf_ocr_failure_keeps_page_error(tmp_path, settings):
    font = _font()

    class FailingOCR:
        def recognize(self, image_path):
            raise OCRUnavailableError("Tesseract 未安装")

        def recognize_with_timeout(self, image_path):
            return self.recognize(image_path)

    source = make_mixed_pdf(
        tmp_path / "mixed.pdf",
        ["This text page remains usable even when OCR fails."],
        "人工智能 OCR",
        font,
    )
    outcome = parse_pdf(
        source,
        images_dir=tmp_path / "images",
        images_rel_prefix="pages/doc/task",
        options=ParseOptions(text_threshold_chars=20),
        ocr=FailingOCR(),
    )
    assert outcome.total_pages == 2
    assert outcome.pages[0].status == "succeeded"
    assert outcome.pages[0].extraction_method == "text"
    assert outcome.pages[1].status == "failed"
    assert "Tesseract" in (outcome.pages[1].error_message or "")
    assert outcome.pages[1].image_relative_path


def test_parse_docx_pages_and_table(tmp_path):
    source = make_docx(
        tmp_path / "notes.docx",
        ["第一页正文内容\n第一页第二行", "第二页正文内容"],
        table=[["Name", "Value"], ["A", "1"]],
    )
    outcome = parse_docx(source, options=ParseOptions())
    assert outcome.total_pages == 2
    assert [page.page_no for page in outcome.pages] == [1, 2]
    first = outcome.pages[0].content_text or ""
    assert "第一页正文内容" in first
    assert "Name" in first and "Value" in first
    assert "第二页正文内容" in (outcome.pages[1].content_text or "")
    assert all(page.extraction_method == "text" for page in outcome.pages)


def test_parse_pptx_slides(tmp_path):
    source = make_pptx(tmp_path / "slides.pptx", ["Slide one\nBody one", "Slide two\nBody two"])
    outcome = parse_pptx(source, options=ParseOptions())
    assert outcome.total_pages == 2
    assert "Slide one" in (outcome.pages[0].content_text or "")
    assert "Body two" in (outcome.pages[1].content_text or "")
    assert all(page.extraction_method == "text" for page in outcome.pages)


def test_parse_xlsx_sheets(tmp_path):
    source = make_xlsx(
        tmp_path / "scores.xlsx",
        {
            "成绩": [["姓名", "分数"], ["Alice", 95]],
            "公式": [["A", 1], ["B", "=A2+1"]],
        },
    )
    outcome = parse_xlsx(source, options=ParseOptions())
    assert outcome.total_pages == 2
    first = outcome.pages[0].content_text or ""
    assert "工作表: 成绩" in first
    assert "Alice" in first and "95" in first
    assert "工作表: 公式" in (outcome.pages[1].content_text or "")
    assert "=A2+1" in (outcome.pages[1].content_text or "")


def test_parse_image_uses_ocr(tmp_path, settings):
    font = _font()
    source = make_image(tmp_path / "picture.png", "人工智能 OCR 123", font)
    outcome = parse_image(
        source,
        relative_path="documents/picture.png",
        options=ParseOptions(),
        ocr=_ocr(settings),
    )
    assert outcome.total_pages == 1
    page = outcome.pages[0]
    assert page.status == "succeeded"
    assert page.extraction_method == "ocr"
    assert "人工智能" in (page.content_text or "")
    assert page.image_relative_path == "documents/picture.png"


@dataclass
class _DocumentLike:
    file_ext: str
    relative_path: str


def test_parse_document_dispatches_by_extension(tmp_path, settings):
    source = make_text_pdf(tmp_path / "dispatch.pdf", ["Dispatch works for a text PDF page."])
    document = _DocumentLike(file_ext="pdf", relative_path="documents/source.pdf")
    outcome = parse_document(
        document,
        source_path=source,
        images_dir=tmp_path / "images",
        images_rel_prefix="pages/doc/task",
        options=ParseOptions(),
        ocr=_ocr(settings),
    )
    assert outcome.total_pages == 1
    assert outcome.pages[0].extraction_method == "text"
