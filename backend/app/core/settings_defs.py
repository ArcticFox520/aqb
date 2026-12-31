"""Canonical default application settings and validation specs."""
from __future__ import annotations

import ipaddress
import re
from dataclasses import dataclass
from typing import Any, Callable
from urllib.parse import urlsplit
from uuid import UUID
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

from app.core.errors import RequestValidationFailed

AI_PURPOSES = {
    "document_analysis",
    "knowledge_extraction",
    "question_generation",
    "text_grading",
    "image_recognition",
    "image_grading",
}
QUESTION_TYPES = {
    "single_choice",
    "multiple_choice",
    "true_false",
    "fill_blank",
    "short_answer",
    "calculation",
    "comprehensive",
}

DEFAULT_SETTINGS: dict[str, Any] = {
    "security.allowed_cidrs": [
        "127.0.0.0/8",
        "10.0.0.0/8",
        "172.16.0.0/12",
        "192.168.0.0/16",
    ],
    "security.cors_origins": [],
    "security.origin_check": True,
    "security.upload_max_file_mb": 100,
    "security.image_max_file_mb": 20,
    "security.upload_max_request_mb": 200,
    "security.allowed_extensions": [
        "pdf",
        "docx",
        "pptx",
        "xlsx",
        "png",
        "jpg",
        "jpeg",
        "webp",
        "bmp",
        "tiff",
    ],
    "security.rate_limit": {
        "enabled": True,
        "default_per_minute": 120,
        "ai_per_minute": 30,
        "upload_per_minute": 20,
    },
    "ai.purpose_bindings": {},
    "ai.chunk_max_chars": 12000,
    "ocr.languages": "chi_sim+eng",
    "ocr.tesseract_cmd": "",
    "ocr.max_image_side": 4000,
    "ocr.text_threshold_chars": 20,
    "review.strategy": {
        "name": "sm2",
        "initial_interval_days": 1,
        "ease_default": 2.5,
        "min_ease": 1.3,
        "mastered_interval_days": 21,
        "include_exams": False,
        "quality_from_ratio": [
            {"min_ratio": 0.9, "quality": 5},
            {"min_ratio": 0.75, "quality": 4},
            {"min_ratio": 0.5, "quality": 3},
            {"min_ratio": 0.25, "quality": 2},
            {"min_ratio": 0.0, "quality": 1},
        ],
    },
    "review.include_exams": False,
    "stats.timezone": "Asia/Shanghai",
    "stats.subjective_correct_ratio": 0.6,
    "backup.retention_count": 20,
    "backup.auto_enabled": False,
    "backup.auto_interval_hours": 24,
    "backup.include_uploads": True,
    "exam.auto_submit_on_timeout": True,
    "app.theme_default": "dark",
    "generation.defaults": {
        "count": 10,
        "types": ["single_choice", "multiple_choice", "true_false", "short_answer"],
        "difficulty": "medium",
    },
}


@dataclass(frozen=True)
class SettingSpec:
    category: str
    description: str
    validator: Callable[[Any], Any]


def _fail(message: str) -> None:
    raise ValueError(message)


def _is_number(value: Any) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool)


def _bool(value: Any) -> bool:
    if not isinstance(value, bool):
        _fail("必须是布尔值")
    return value


def _int_range(minimum: int, maximum: int) -> Callable[[Any], int]:
    def validate(value: Any) -> int:
        if isinstance(value, bool) or not isinstance(value, int):
            _fail("必须是整数")
        if not minimum <= value <= maximum:
            _fail(f"必须在 {minimum} 到 {maximum} 之间")
        return value

    return validate


def _ratio(value: Any) -> float:
    if not _is_number(value):
        _fail("必须是数字")
    number = float(value)
    if not 0 < number <= 1:
        _fail("必须在 (0, 1] 之间")
    return number


def _number(minimum: float | None = None, maximum: float | None = None) -> Callable[[Any], Any]:
    def validate(value: Any) -> Any:
        if not _is_number(value):
            _fail("必须是数字")
        if minimum is not None and value < minimum:
            _fail(f"必须不小于 {minimum}")
        if maximum is not None and value > maximum:
            _fail(f"必须不大于 {maximum}")
        return value

    return validate


def _string(min_length: int = 0) -> Callable[[Any], str]:
    def validate(value: Any) -> str:
        if not isinstance(value, str):
            _fail("必须是字符串")
        if len(value) < min_length:
            _fail(f"长度必须不少于 {min_length}")
        return value

    return validate


def _enum(values: set[str]) -> Callable[[Any], str]:
    allowed = sorted(values)

    def validate(value: Any) -> str:
        if not isinstance(value, str) or value not in values:
            _fail("必须是以下值之一: " + ", ".join(allowed))
        return value

    return validate


def _cidr_list(value: Any) -> list[str]:
    if not isinstance(value, list) or not all(isinstance(item, str) for item in value):
        _fail("必须是字符串数组")
    result = []
    for item in value:
        try:
            result.append(str(ipaddress.ip_network(item, strict=False)))
        except ValueError as exc:
            _fail(f"不是合法的网段: {item}")
    return result


def _origin_list(value: Any) -> list[str]:
    if not isinstance(value, list) or not all(isinstance(item, str) for item in value):
        _fail("必须是字符串数组")
    result = []
    for item in value:
        parsed = urlsplit(item)
        if (
            parsed.scheme not in {"http", "https"}
            or not parsed.netloc
            or parsed.path not in {"", "/"}
            or parsed.query
            or parsed.fragment
            or "*" in item
            or " " in item
        ):
            _fail(f"不是合法的来源(origin): {item}")
        result.append(item.rstrip("/"))
    return result


_EXTENSION_RE = re.compile(r"^[a-z0-9]+$")


def _extensions(value: Any) -> list[str]:
    if not isinstance(value, list) or not value or not all(isinstance(item, str) for item in value):
        _fail("必须是非空字符串数组")
    result = []
    for item in value:
        normalized = item.lower().strip().lstrip(".")
        if not _EXTENSION_RE.match(normalized):
            _fail(f"不是合法的扩展名: {item}")
        result.append(normalized)
    return sorted(set(result))


def _rate_limit(value: Any) -> dict[str, Any]:
    if not isinstance(value, dict):
        _fail("必须是对象")
    expected = {"enabled", "default_per_minute", "ai_per_minute", "upload_per_minute"}
    if set(value) != expected:
        _fail("必须包含 enabled/default_per_minute/ai_per_minute/upload_per_minute")
    out = {"enabled": _bool(value["enabled"])}
    for key in ("default_per_minute", "ai_per_minute", "upload_per_minute"):
        number = value[key]
        if isinstance(number, bool) or not isinstance(number, int) or not 1 <= number <= 100000:
            _fail(f"{key} 必须是 1 到 100000 之间的整数")
        out[key] = number
    return out


def _purpose_bindings(value: Any) -> dict[str, str | None]:
    if not isinstance(value, dict):
        _fail("必须是对象")
    out: dict[str, str | None] = {}
    for purpose, model_id in value.items():
        if purpose not in AI_PURPOSES:
            _fail(f"未知用途: {purpose}")
        if model_id is None:
            out[purpose] = None
        elif isinstance(model_id, str):
            try:
                out[purpose] = str(UUID(model_id))
            except ValueError:
                _fail(f"{purpose} 的模型 ID 不是合法 UUID")
        else:
            _fail(f"{purpose} 的模型 ID 必须是字符串或 null")
    return out


def _review_strategy(value: Any) -> dict[str, Any]:
    if not isinstance(value, dict):
        _fail("必须是对象")
    required = {
        "name",
        "initial_interval_days",
        "ease_default",
        "min_ease",
        "mastered_interval_days",
        "quality_from_ratio",
    }
    missing = required - set(value)
    if missing:
        _fail("缺少字段: " + ", ".join(sorted(missing)))
    if not isinstance(value["name"], str) or not value["name"]:
        _fail("name 必须是非空字符串")
    if value["name"] != "sm2":
        _fail("阶段五只支持 sm2 复习策略")
    if not _is_number(value["initial_interval_days"]) or value["initial_interval_days"] < 0:
        _fail("initial_interval_days 必须是非负数字")
    if not _is_number(value["ease_default"]) or value["ease_default"] < 1.3:
        _fail("ease_default 必须不小于 1.3")
    if not _is_number(value["min_ease"]) or value["min_ease"] < 1.0:
        _fail("min_ease 必须不小于 1.0")
    if value["min_ease"] > value["ease_default"]:
        _fail("min_ease 不能大于 ease_default")
    if not _is_number(value["mastered_interval_days"]) or value["mastered_interval_days"] < 0:
        _fail("mastered_interval_days 必须是非负数字")
    if "include_exams" in value and not isinstance(value["include_exams"], bool):
        _fail("include_exams 必须是布尔值")
    items = value["quality_from_ratio"]
    if not isinstance(items, list) or not items:
        _fail("quality_from_ratio 必须是非空数组")
    normalized_items = []
    for item in items:
        if not isinstance(item, dict):
            _fail("quality_from_ratio 的元素必须是对象")
        if not _is_number(item.get("min_ratio")) or not 0 <= item["min_ratio"] <= 1:
            _fail("min_ratio 必须在 0 到 1 之间")
        quality = item.get("quality")
        if isinstance(quality, bool) or not isinstance(quality, int) or not 0 <= quality <= 5:
            _fail("quality 必须是 0 到 5 的整数")
        normalized_items.append({"min_ratio": float(item["min_ratio"]), "quality": quality})
    normalized_items.sort(key=lambda item: item["min_ratio"], reverse=True)
    result = dict(value)
    result["quality_from_ratio"] = normalized_items
    return result


def _timezone(value: Any) -> str:
    if not isinstance(value, str) or not value.strip():
        _fail("必须是时区字符串")
    try:
        ZoneInfo(value)
    except (ZoneInfoNotFoundError, ValueError):
        _fail(f"未知时区: {value}")
    return value


def _generation_defaults(value: Any) -> dict[str, Any]:
    if not isinstance(value, dict):
        _fail("必须是对象")
    count = value.get("count")
    if isinstance(count, bool) or not isinstance(count, int) or not 1 <= count <= 50:
        _fail("count 必须是 1 到 50 的整数")
    types = value.get("types")
    if not isinstance(types, list) or not types or not all(isinstance(item, str) for item in types):
        _fail("types 必须是非空字符串数组")
    if not set(types) <= QUESTION_TYPES:
        _fail("types 包含未知题型")
    if value.get("difficulty") not in {"easy", "medium", "hard"}:
        _fail("difficulty 必须是 easy/medium/hard")
    return dict(value)


def _ocr_languages(value: Any) -> str:
    text = _string(1)(value)
    return text


def _tesseract_cmd(value: Any) -> str:
    return _string(0)(value)


SETTING_SPECS: dict[str, SettingSpec] = {
    "security.allowed_cidrs": SettingSpec("security", "允许访问的客户端网段（CIDR）", _cidr_list),
    "security.cors_origins": SettingSpec("security", "额外允许的浏览器来源", _origin_list),
    "security.origin_check": SettingSpec("security", "校验浏览器写请求来源", _bool),
    "security.upload_max_file_mb": SettingSpec(
        "security", "单个文件大小上限（MB）", _int_range(1, 10240)
    ),
    "security.image_max_file_mb": SettingSpec(
        "security", "单张答案图片大小上限（MB）", _int_range(1, 10240)
    ),
    "security.upload_max_request_mb": SettingSpec(
        "security", "单次请求大小上限（MB）", _int_range(1, 10240)
    ),
    "security.allowed_extensions": SettingSpec(
        "security", "允许上传的文件扩展名", _extensions
    ),
    "security.rate_limit": SettingSpec("security", "按 IP 的限流配置", _rate_limit),
    "ai.purpose_bindings": SettingSpec("ai", "AI 用途到模型的绑定", _purpose_bindings),
    "ai.chunk_max_chars": SettingSpec("ai", "长文档分块最大字符数", _int_range(500, 2_000_000)),
    "ocr.languages": SettingSpec("ocr", "Tesseract OCR 语言", _ocr_languages),
    "ocr.tesseract_cmd": SettingSpec(
        "ocr",
        "外部 Tesseract 可执行文件路径（空=使用 tesserocr 内置引擎）",
        _tesseract_cmd,
    ),
    "ocr.max_image_side": SettingSpec("ocr", "OCR 前图片最大边长（像素）", _int_range(256, 20000)),
    "ocr.text_threshold_chars": SettingSpec(
        "ocr", "判定 PDF 页面需要 OCR 的最小文本字符数", _int_range(0, 10000)
    ),
    "review.strategy": SettingSpec("review", "间隔复习策略参数", _review_strategy),
    "review.include_exams": SettingSpec("review", "考试成绩是否更新复习调度", _bool),
    "stats.timezone": SettingSpec("stats", "统计日期使用的时区", _timezone),
    "stats.subjective_correct_ratio": SettingSpec(
        "stats", "主观题判定为正确的得分率阈值", _ratio
    ),
    "backup.retention_count": SettingSpec("backup", "保留的备份数量", _int_range(1, 1000)),
    "backup.auto_enabled": SettingSpec("backup", "是否启用自动备份", _bool),
    "backup.auto_interval_hours": SettingSpec(
        "backup", "自动备份间隔（小时）", _int_range(1, 8760)
    ),
    "backup.include_uploads": SettingSpec("backup", "备份默认包含上传文件", _bool),
    "exam.auto_submit_on_timeout": SettingSpec("exam", "考试超时是否自动交卷", _bool),
    "app.theme_default": SettingSpec(
        "app", "新浏览器默认主题", _enum({"dark", "light"})
    ),
    "generation.defaults": SettingSpec("generation", "题目生成默认参数", _generation_defaults),
}

assert set(SETTING_SPECS) == set(DEFAULT_SETTINGS), "settings specs and defaults drifted"


def validate_setting(key: str, value: Any) -> Any:
    spec = SETTING_SPECS.get(key)
    if spec is None:
        raise RequestValidationFailed(
            f"未知设置项: {key}",
            data={"errors": [{"key": key, "message": "未知设置项"}]},
        )
    try:
        return spec.validator(value)
    except (ValueError, TypeError, KeyError) as exc:
        raise RequestValidationFailed(
            str(exc) or "设置值无效",
            data={"errors": [{"key": key, "message": str(exc) or "设置值无效"}]},
        ) from exc
