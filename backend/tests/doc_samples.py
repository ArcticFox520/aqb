"""Generate real, small documents used by parsing and OCR tests."""
from __future__ import annotations

import io
from pathlib import Path

import pymupdf as fitz
from docx import Document
from openpyxl import Workbook
from PIL import Image, ImageDraw, ImageFont
from pptx import Presentation
from pptx.util import Inches


def cjk_font_path() -> Path | None:
    candidates = [
        Path(r"C:\Windows\Fonts\simhei.ttf"),
        Path(r"C:\Windows\Fonts\msyh.ttc"),
        Path("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
        Path("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc"),
    ]
    for path in candidates:
        if path.is_file():
            return path
    return None


def make_text_image(text: str, font_path: Path, *, width: int = 1200, height: int = 300) -> Image.Image:
    image = Image.new("RGB", (width, height), "white")
    draw = ImageDraw.Draw(image)
    font = ImageFont.truetype(str(font_path), 64)
    draw.text((30, 60), text, font=font, fill="black")
    return image


def _png_bytes(image: Image.Image) -> bytes:
    buffer = io.BytesIO()
    image.save(buffer, format="PNG")
    return buffer.getvalue()


def _pdf_font(text: str) -> str:
    return "china-s" if any(ord(char) > 127 for char in text) else "helv"


def make_scanned_pdf(path: Path, pages: list[str], font_path: Path) -> Path:
    document = fitz.open()
    for text in pages:
        image = make_text_image(text, font_path)
        page = document.new_page(width=image.width / 2, height=image.height / 2)
        page.insert_image(page.rect, stream=_png_bytes(image))
    document.save(path)
    document.close()
    return path


def make_mixed_pdf(path: Path, text_pages: list[str], scanned_text: str, font_path: Path) -> Path:
    document = fitz.open()
    for text in text_pages:
        page = document.new_page()
        page.insert_textbox(
            fitz.Rect(72, 72, 540, 780), text, fontsize=14, fontname=_pdf_font(text)
        )
    image = make_text_image(scanned_text, font_path)
    page = document.new_page(width=image.width / 2, height=image.height / 2)
    page.insert_image(page.rect, stream=_png_bytes(image))
    document.save(path)
    document.close()
    return path


def make_text_pdf(path: Path, pages: list[str]) -> Path:
    document = fitz.open()
    for text in pages:
        page = document.new_page()
        page.insert_textbox(
            fitz.Rect(72, 72, 540, 780), text, fontsize=14, fontname=_pdf_font(text)
        )
    document.save(path)
    document.close()
    return path


def make_encrypted_pdf(path: Path, text: str = "secret") -> Path:
    document = fitz.open()
    page = document.new_page()
    page.insert_textbox(
        fitz.Rect(72, 72, 540, 780), text, fontsize=14, fontname=_pdf_font(text)
    )
    document.save(
        path,
        encryption=fitz.PDF_ENCRYPT_AES_256,
        owner_pw="owner-password",
        user_pw="user-password",
    )
    document.close()
    return path


def make_corrupt_pdf(path: Path) -> Path:
    path.write_bytes(b"%PDF-1.4\nnot a real pdf structure\n")
    return path


def make_docx(
    path: Path,
    pages: list[str],
    *,
    table: list[list[str]] | None = None,
) -> Path:
    document = Document()
    for index, text in enumerate(pages):
        if index > 0:
            document.add_page_break()
        for line in text.splitlines():
            document.add_paragraph(line)
        if index == 0 and table:
            doc_table = document.add_table(rows=len(table), cols=len(table[0]))
            for row_index, row in enumerate(table):
                for column_index, value in enumerate(row):
                    doc_table.cell(row_index, column_index).text = value
    document.save(path)
    return path


def make_pptx(path: Path, slides: list[str]) -> Path:
    presentation = Presentation()
    blank = presentation.slide_layouts[6]
    for text in slides:
        slide = presentation.slides.add_slide(blank)
        box = slide.shapes.add_textbox(Inches(0.5), Inches(0.5), Inches(8), Inches(4))
        box.text_frame.text = text
    presentation.save(path)
    return path


def make_xlsx(path: Path, sheets: dict[str, list[list[object]]]) -> Path:
    workbook = Workbook()
    workbook.remove(workbook.active)
    for name, rows in sheets.items():
        sheet = workbook.create_sheet(title=name)
        for row in rows:
            sheet.append(row)
    workbook.save(path)
    workbook.close()
    return path


def make_image(path: Path, text: str, font_path: Path) -> Path:
    make_text_image(text, font_path).save(path)
    return path
