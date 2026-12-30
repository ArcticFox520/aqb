import subprocess
from pathlib import Path
from types import SimpleNamespace

import pytest
from PIL import Image, ImageDraw, ImageFont

from app.core.settings_defs import DEFAULT_SETTINGS
from app.document_parser.ocr import (
    OCRProcessingError,
    OCRService,
    OCRUnavailableError,
)


def _settings_map(**overrides):
    values = dict(DEFAULT_SETTINGS)
    values.update(overrides)
    return values


def _make_text_image(path: Path, text: str) -> Path:
    font_path = Path(r"C:\Windows\Fonts\simhei.ttf")
    if not font_path.is_file():
        pytest.skip("需要可用的中文字体来生成 OCR 测试图片")
    image = Image.new("RGB", (1200, 220), "white")
    draw = ImageDraw.Draw(image)
    font = ImageFont.truetype(str(font_path), 64)
    draw.text((30, 40), text, font=font, fill="black")
    image.save(path)
    return path


def test_ocr_diagnostics_uses_bundled_tesserocr(settings):
    service = OCRService.from_settings(_settings_map(), settings)
    diagnostics = service.diagnose()
    assert diagnostics.ok is True
    assert diagnostics.backend == "tesserocr"
    assert diagnostics.version
    assert "chi_sim" in diagnostics.languages
    assert "eng" in diagnostics.languages
    assert diagnostics.missing_languages == []


def test_ocr_reads_chinese_and_english(settings, tmp_path):
    image_path = _make_text_image(tmp_path / "chinese-ocr.png", "人工智能 OCR 123")
    service = OCRService.from_settings(_settings_map(), settings)
    result = service.recognize(image_path)
    assert "人工智能" in result.text
    assert "123" in result.text
    assert result.confidence is not None
    assert 0 <= result.confidence <= 1


def test_ocr_missing_language_is_clear(settings, tmp_path):
    image_path = _make_text_image(tmp_path / "missing-lang.png", "OCR")
    service = OCRService.from_settings(
        _settings_map(**{"ocr.languages": "zzz_missing"}), settings
    )
    diagnostics = service.diagnose()
    assert diagnostics.ok is False
    assert "zzz_missing" in diagnostics.missing_languages
    assert diagnostics.message and "zzz_missing" in diagnostics.message
    with pytest.raises(OCRUnavailableError):
        service.recognize(image_path)


def test_ocr_respects_invalid_configured_cli(settings, tmp_path):
    missing = tmp_path / "missing-tesseract.exe"
    service = OCRService.from_settings(
        _settings_map(**{"ocr.tesseract_cmd": str(missing)}), settings
    )
    diagnostics = service.diagnose()
    assert diagnostics.ok is False
    assert diagnostics.backend == "cli"
    assert diagnostics.message and "tesseract" in diagnostics.message.lower()
    with pytest.raises(OCRUnavailableError):
        service.recognize(_make_text_image(tmp_path / "cli.png", "OCR"))


def test_health_reports_ocr_available(client):
    response = client.get("/api/v1/system/health")
    assert response.status_code == 200
    ocr = response.json()["data"]["checks"]["ocr"]
    assert ocr["ok"] is True
    assert ocr["backend"] == "tesserocr"


def test_ocr_text_threshold_setting_default():
    assert DEFAULT_SETTINGS["ocr.text_threshold_chars"] == 20


def test_ocr_subprocess_timeout_is_clear(settings, tmp_path, monkeypatch):
    service = OCRService.from_settings(_settings_map(), settings)

    def timed_out(*args, **kwargs):
        raise subprocess.TimeoutExpired(args[0], kwargs.get("timeout"))

    monkeypatch.setattr("app.document_parser.ocr.subprocess.run", timed_out)
    with pytest.raises(OCRProcessingError, match="超过 1 秒上限"):
        service.recognize_with_timeout(tmp_path / "too-slow.png", timeout_seconds=1)


def test_ocr_subprocess_forces_utf8_child_output(settings, tmp_path, monkeypatch):
    service = OCRService.from_settings(_settings_map(), settings)
    captured = {}

    def completed(*args, **kwargs):
        captured.update(kwargs)
        return SimpleNamespace(
            returncode=0,
            stdout='{"ok": true, "text": "中文", "confidence": 0.9, "backend": "tesserocr"}',
            stderr="",
        )

    monkeypatch.setattr("app.document_parser.ocr.subprocess.run", completed)
    result = service.recognize_with_timeout(tmp_path / "utf8.png", timeout_seconds=5)
    assert captured["env"]["PYTHONIOENCODING"] == "utf-8"
    assert captured["env"]["PYTHONUTF8"] == "1"
    assert result.text == "中文"
