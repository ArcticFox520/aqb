"""Tesseract OCR integration.

The default backend is ``tesserocr`` (the Python wheel bundles libtesseract)
with language data from ``docfgp-languages``. An explicit Tesseract CLI path
via ``ocr.tesseract_cmd`` or ``AQB_TESSERACT_CMD`` keeps the pytesseract
backend available for deployments that install the native engine themselves.
"""
from __future__ import annotations

import logging
import json
import os
import shutil
import subprocess
import sys
import threading
from dataclasses import dataclass
from pathlib import Path
from typing import Any, TYPE_CHECKING

from PIL import Image, ImageOps

from app.core.settings_defs import DEFAULT_SETTINGS

if TYPE_CHECKING:  # pragma: no cover
    from app.core.config import Settings

logger = logging.getLogger("aqb.ocr")

DEFAULT_LANGUAGES = str(DEFAULT_SETTINGS.get("ocr.languages", "chi_sim+eng"))
DEFAULT_OCR_CALL_TIMEOUT_SECONDS = 120
_CLI_LOCK = threading.Lock()


class OCRUnavailableError(Exception):
    """The OCR engine or one of its language packs is unavailable."""


class OCRProcessingError(Exception):
    """Tesseract was available but failed while processing an image."""


@dataclass(frozen=True)
class OCRResult:
    text: str
    confidence: float | None
    backend: str


@dataclass(frozen=True)
class OCRDiagnostics:
    ok: bool
    engine: str
    backend: str | None
    version: str | None
    languages: list[str]
    missing_languages: list[str]
    message: str | None

    def as_dict(self) -> dict[str, Any]:
        return {
            "ok": self.ok,
            "engine": self.engine,
            "backend": self.backend,
            "version": self.version,
            "languages": list(self.languages),
            "missing_languages": list(self.missing_languages),
            "message": self.message,
        }


@dataclass(frozen=True)
class _Backend:
    kind: str
    executable: str | None
    tessdata_path: str | None
    configured_command: str | None


def _parse_languages(value: str) -> list[str]:
    return [part.strip() for part in str(value or "").split("+") if part.strip()]


def _env_tessdata() -> str | None:
    value = os.environ.get("TESSDATA_PREFIX", "").strip()
    return value or None


def _bundled_tessdata() -> str | None:
    try:
        import docfgp_languages
    except ImportError:
        return None
    path = Path(docfgp_languages.TESSDATA)
    return str(path) if path.is_dir() else None


def _resolve_executable(command: str) -> str | None:
    value = command.strip()
    if not value:
        return None
    path = Path(value)
    if path.is_absolute() or any(sep in value for sep in ("/", "\\")):
        return str(path) if path.is_file() else None
    return shutil.which(value)


def _resolve_backend(settings_map: dict[str, Any], app_settings: "Settings") -> _Backend:
    configured = str(settings_map.get("ocr.tesseract_cmd") or "").strip()
    if not configured and getattr(app_settings, "tesseract_cmd", None):
        configured = str(app_settings.tesseract_cmd).strip()

    if configured:
        return _Backend(
            kind="cli",
            executable=_resolve_executable(configured),
            tessdata_path=_env_tessdata(),
            configured_command=configured,
        )

    try:
        import tesserocr  # noqa: F401
    except ImportError:
        pass
    else:
        return _Backend(
            kind="tesserocr",
            executable=None,
            tessdata_path=_env_tessdata() or _bundled_tessdata(),
            configured_command=None,
        )

    executable = shutil.which("tesseract")
    if executable:
        return _Backend(
            kind="cli",
            executable=executable,
            tessdata_path=_env_tessdata(),
            configured_command=None,
        )
    return _Backend(
        kind="none",
        executable=None,
        tessdata_path=_env_tessdata(),
        configured_command=None,
    )


def _missing(diagnostics_languages: list[str], required: list[str]) -> list[str]:
    available = set(diagnostics_languages)
    return [language for language in required if language not in available]


def _unavailable_message(
    backend: str | None,
    missing: list[str],
    *,
    configured: str | None = None,
) -> str:
    if missing:
        return (
            "缺少 Tesseract 语言数据: "
            + ", ".join(missing)
            + "；请安装对应 traineddata 或配置 ocr.languages"
        )
    if backend == "cli":
        if configured:
            return f"配置的 Tesseract 可执行文件不可用: {configured}"
        return "未找到 Tesseract 可执行文件"
    return "未找到 Tesseract OCR；请安装 tesserocr 与 docfgp-languages 或配置 ocr.tesseract_cmd"


class OCRService:
    def __init__(
        self,
        backend: _Backend,
        languages: str,
        max_image_side: int,
        timeout_seconds: float = 0,
    ) -> None:
        self._backend = backend
        self.language_setting = languages
        self.languages = _parse_languages(languages)
        self.max_image_side = max_image_side
        self.timeout_seconds = timeout_seconds
        self._diagnostics: OCRDiagnostics | None = None

    @classmethod
    def from_settings(cls, settings_map: dict[str, Any], app_settings: "Settings") -> "OCRService":
        languages = str(settings_map.get("ocr.languages", DEFAULT_LANGUAGES))
        try:
            max_side = int(settings_map.get("ocr.max_image_side", 4000))
        except (TypeError, ValueError):
            max_side = 4000
        return cls(
            _resolve_backend(settings_map, app_settings),
            languages,
            max_side,
            timeout_seconds=DEFAULT_OCR_CALL_TIMEOUT_SECONDS,
        )

    def export_config(self) -> dict[str, Any]:
        return {
            "backend": {
                "kind": self._backend.kind,
                "executable": self._backend.executable,
                "tessdata_path": self._backend.tessdata_path,
                "configured_command": self._backend.configured_command,
            },
            "languages": self.language_setting,
            "max_image_side": self.max_image_side,
            "timeout_seconds": self.timeout_seconds,
        }

    @classmethod
    def from_config(cls, config: dict[str, Any]) -> "OCRService":
        backend = _Backend(**config["backend"])
        return cls(
            backend,
            str(config.get("languages", DEFAULT_LANGUAGES)),
            int(config.get("max_image_side", 4000)),
            timeout_seconds=float(config.get("timeout_seconds", 0)),
        )

    def diagnose(self, *, refresh: bool = False) -> OCRDiagnostics:
        if self._diagnostics is not None and not refresh:
            return self._diagnostics
        if self._backend.kind == "tesserocr":
            diagnostics = self._diagnose_tesserocr()
        elif self._backend.kind == "cli":
            diagnostics = self._diagnose_cli()
        else:
            diagnostics = OCRDiagnostics(
                ok=False,
                engine="tesseract",
                backend=None,
                version=None,
                languages=[],
                missing_languages=list(self.languages),
                message=_unavailable_message(None, self.languages),
            )
        self._diagnostics = diagnostics
        return diagnostics

    def _diagnose_tesserocr(self) -> OCRDiagnostics:
        try:
            import tesserocr
        except ImportError:
            return OCRDiagnostics(
                ok=False,
                engine="tesseract",
                backend="tesserocr",
                version=None,
                languages=[],
                missing_languages=list(self.languages),
                message=_unavailable_message("tesserocr", self.languages),
            )
        try:
            raw_version = tesserocr.tesseract_version()
            version = raw_version.splitlines()[0].strip() if raw_version else None
            if self._backend.tessdata_path:
                _, available = tesserocr.get_languages(self._backend.tessdata_path)
            else:
                _, available = tesserocr.get_languages()
            languages = [str(item) for item in available]
        except Exception as exc:  # engine/language data initialization failure
            logger.warning("tesserocr diagnostics failed: %s", exc)
            return OCRDiagnostics(
                ok=False,
                engine="tesseract",
                backend="tesserocr",
                version=None,
                languages=[],
                missing_languages=list(self.languages),
                message=f"tesserocr 初始化失败: {exc}",
            )
        missing = _missing(languages, self.languages)
        message = None
        if not version:
            message = _unavailable_message("tesserocr", [])
        elif missing:
            message = _unavailable_message("tesserocr", missing)
        return OCRDiagnostics(
            ok=bool(version) and not missing,
            engine="tesseract",
            backend="tesserocr",
            version=version,
            languages=languages,
            missing_languages=missing,
            message=message,
        )

    def _diagnose_cli(self) -> OCRDiagnostics:
        executable = self._backend.executable
        if not executable:
            expected = self._backend.configured_command
            return OCRDiagnostics(
                ok=False,
                engine="tesseract",
                backend="cli",
                version=None,
                languages=[],
                missing_languages=list(self.languages),
                message=_unavailable_message("cli", self.languages, configured=expected),
            )
        version = None
        languages: list[str] = []
        try:
            completed = subprocess.run(
                [executable, "--version"],
                capture_output=True,
                text=True,
                timeout=5,
                check=False,
            )
            if completed.returncode == 0:
                lines = [line.strip() for line in completed.stdout.splitlines() if line.strip()]
                version = lines[0] if lines else None
            completed_langs = subprocess.run(
                [executable, "--list-langs"],
                capture_output=True,
                text=True,
                timeout=5,
                check=False,
            )
            if completed_langs.returncode == 0:
                languages = [
                    line.strip()
                    for line in completed_langs.stdout.splitlines()[1:]
                    if line.strip()
                ]
        except (OSError, subprocess.TimeoutExpired) as exc:
            logger.warning("tesseract CLI diagnostics failed: %s", exc)
        missing = _missing(languages, self.languages)
        message = None
        if not version:
            message = _unavailable_message(
                "cli",
                self.languages,
                configured=self._backend.configured_command or executable,
            )
        elif missing:
            message = _unavailable_message("cli", missing)
        return OCRDiagnostics(
            ok=bool(version) and not missing,
            engine="tesseract",
            backend="cli",
            version=version,
            languages=languages,
            missing_languages=missing,
            message=message,
        )

    def _prepare_image(self, image_path: Path) -> Image.Image:
        with Image.open(image_path) as source:
            image = ImageOps.exif_transpose(source)
            if image.mode in ("RGBA", "LA") or (
                image.mode == "P" and "transparency" in image.info
            ):
                rgba = image.convert("RGBA")
                background = Image.new("RGB", rgba.size, "white")
                background.paste(rgba, mask=rgba.getchannel("A"))
                image = background
            else:
                image = image.convert("RGB")
        if self.max_image_side > 0 and max(image.size) > self.max_image_side:
            image.thumbnail((self.max_image_side, self.max_image_side), Image.Resampling.LANCZOS)
        return ImageOps.autocontrast(image.convert("L"))

    def recognize(self, image_path: Path) -> OCRResult:
        diagnostics = self.diagnose()
        if not diagnostics.ok:
            raise OCRUnavailableError(diagnostics.message or "OCR 不可用")
        try:
            image = self._prepare_image(Path(image_path))
        except Exception as exc:
            logger.warning("could not read OCR image: %s", exc)
            raise OCRProcessingError("无法读取 OCR 页面图片") from exc

        if diagnostics.backend == "tesserocr":
            return self._recognize_tesserocr(image)
        if diagnostics.backend == "cli":
            return self._recognize_cli(image)
        raise OCRUnavailableError(diagnostics.message or "OCR 不可用")

    def recognize_with_timeout(
        self, image_path: Path, timeout_seconds: float | None = None
    ) -> OCRResult:
        timeout = self.timeout_seconds if timeout_seconds is None else timeout_seconds
        if not timeout or timeout <= 0:
            return self.recognize(image_path)
        package_root = str(Path(__file__).resolve().parents[2])
        env = os.environ.copy()
        env["PYTHONIOENCODING"] = "utf-8"
        env["PYTHONUTF8"] = "1"
        existing = env.get("PYTHONPATH")
        env["PYTHONPATH"] = (
            package_root if not existing else package_root + os.pathsep + existing
        )
        command = [
            sys.executable,
            "-m",
            "app.document_parser.ocr_process",
            "--image",
            str(image_path),
            "--config",
            json.dumps(self.export_config(), ensure_ascii=False),
        ]
        try:
            completed = subprocess.run(
                command,
                cwd=package_root,
                env=env,
                capture_output=True,
                text=True,
                encoding="utf-8",
                timeout=timeout,
            )
        except subprocess.TimeoutExpired as exc:
            raise OCRProcessingError(f"OCR 超过 {int(timeout)} 秒上限") from exc
        except UnicodeDecodeError as exc:
            raise OCRProcessingError("OCR 子进程输出编码异常") from exc
        except OSError as exc:
            raise OCRProcessingError(f"无法启动 OCR 子进程: {exc}") from exc
        if completed.returncode != 0:
            details = (completed.stderr or completed.stdout or "").strip().splitlines()
            logger.warning(
                "OCR subprocess failed with code %s: %s",
                completed.returncode,
                details[-1] if details else "no output",
            )
            raise OCRProcessingError("OCR 子进程处理失败")
        output = (completed.stdout or "").strip()
        if not output:
            raise OCRProcessingError("OCR 子进程没有返回结果")
        try:
            payload = json.loads(output.splitlines()[-1])
        except (json.JSONDecodeError, IndexError) as exc:
            raise OCRProcessingError("OCR 子进程返回了无效结果") from exc
        if not payload.get("ok"):
            message = str(payload.get("message") or "OCR 失败")
            if payload.get("kind") == "unavailable":
                raise OCRUnavailableError(message)
            raise OCRProcessingError(message)
        confidence = payload.get("confidence")
        return OCRResult(
            text=str(payload.get("text") or ""),
            confidence=float(confidence) if confidence is not None else None,
            backend=str(payload.get("backend") or "tesserocr"),
        )

    def _recognize_tesserocr(self, image: Image.Image) -> OCRResult:
        try:
            import tesserocr

            with tesserocr.PyTessBaseAPI(
                path=self._backend.tessdata_path, lang=self.language_setting
            ) as api:
                api.SetImage(image)
                text = api.GetUTF8Text() or ""
                mean_confidence = api.MeanTextConf()
        except Exception as exc:
            raise OCRProcessingError(f"Tesseract OCR 失败: {exc}") from exc
        confidence = None
        if text.strip():
            confidence = max(0.0, min(1.0, float(mean_confidence) / 100.0))
        return OCRResult(text=text, confidence=confidence, backend="tesserocr")

    def _recognize_cli(self, image: Image.Image) -> OCRResult:
        try:
            import pytesseract
        except ImportError as exc:
            raise OCRUnavailableError("pytesseract 未安装") from exc

        config = ""
        if self._backend.tessdata_path:
            config = f'--tessdata-dir "{self._backend.tessdata_path}"'
        with _CLI_LOCK:
            pytesseract.pytesseract.tesseract_cmd = self._backend.executable
            try:
                text = pytesseract.image_to_string(
                    image,
                    lang=self.language_setting,
                    config=config,
                    timeout=self.timeout_seconds,
                )
                data = pytesseract.image_to_data(
                    image,
                    lang=self.language_setting,
                    config=config,
                    output_type=pytesseract.Output.DICT,
                    timeout=self.timeout_seconds,
                )
            except pytesseract.TesseractNotFoundError as exc:
                raise OCRUnavailableError("Tesseract 可执行文件不可用") from exc
            except Exception as exc:
                raise OCRProcessingError(f"Tesseract CLI OCR 失败: {exc}") from exc
        return OCRResult(
            text=text or "",
            confidence=_confidence_from_data(data),
            backend="cli",
        )


def _confidence_from_data(data: dict[str, list]) -> float | None:
    weighted = 0.0
    total = 0
    for token, confidence in zip(data.get("text", []), data.get("conf", [])):
        stripped = str(token).strip()
        if not stripped:
            continue
        try:
            value = float(confidence)
        except (TypeError, ValueError):
            continue
        if value < 0:
            continue
        weight = len(stripped)
        weighted += value * weight
        total += weight
    if total == 0:
        return None
    return max(0.0, min(1.0, weighted / total / 100.0))


def get_ocr_diagnostics(settings_map: dict[str, Any], app_settings: "Settings") -> dict[str, Any]:
    return OCRService.from_settings(settings_map, app_settings).diagnose().as_dict()
