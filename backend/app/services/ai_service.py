"""AI provider, model, capability and purpose-binding persistence."""
from __future__ import annotations

import json
import base64
import io
import time
from typing import Any
from urllib.parse import urlsplit

import httpx
from PIL import Image, ImageDraw, ImageFont
from sqlalchemy import select
from sqlalchemy.orm import Session

from app.ai.client import AIClientError, OpenAICompatibleClient
from app.core.errors import (
    AppError,
    BusinessValidationError,
    ConflictError,
    ErrorCode,
    NotFoundError,
)
from app.core.secrets import SecretBox
from app.core.settings_defs import AI_PURPOSES, DEFAULT_SETTINGS
from app.db.base import now_ms
from app.models import AiModel, AiProvider
from app.services.settings_service import get_settings_map, update_settings
from app.services.ai_usage_service import record_usage


def _loads(raw: str | None) -> Any:
    if not raw:
        return {}
    try:
        return json.loads(raw)
    except (TypeError, ValueError):
        return {}


def _clean_text(value: str | None, *, field: str, required: bool = False) -> str | None:
    if value is None:
        if required:
            raise BusinessValidationError(f"{field} 不能为空")
        return None
    cleaned = str(value).strip()
    if required and not cleaned:
        raise BusinessValidationError(f"{field} 不能为空")
    return cleaned or None


def _validate_base_url(base_url: str) -> str:
    value = _clean_text(base_url, field="base_url", required=True) or ""
    parsed = urlsplit(value)
    if parsed.scheme not in {"http", "https"} or not parsed.netloc:
        raise BusinessValidationError("base_url 必须是 http/https 绝对地址")
    return value.rstrip("/")


def _validate_numbers(timeout_seconds: float, max_retries: int) -> tuple[float, int]:
    if isinstance(timeout_seconds, bool) or not isinstance(timeout_seconds, (int, float)):
        raise BusinessValidationError("timeout_seconds 必须是正数")
    if timeout_seconds <= 0:
        raise BusinessValidationError("timeout_seconds 必须大于 0")
    if isinstance(max_retries, bool) or not isinstance(max_retries, int):
        raise BusinessValidationError("max_retries 必须是整数")
    if max_retries < 0:
        raise BusinessValidationError("max_retries 不能小于 0")
    return float(timeout_seconds), max_retries


def _validate_headers(headers: Any) -> dict[str, str]:
    if headers is None:
        return {}
    if not isinstance(headers, dict):
        raise BusinessValidationError("custom_headers 必须是对象")
    result: dict[str, str] = {}
    for key, value in headers.items():
        if not isinstance(key, str) or not key.strip() or not isinstance(value, str):
            raise BusinessValidationError("custom_headers 必须是字符串键值对象")
        result[key.strip()] = value
    return result


def _normalize_manual_capabilities(capabilities: Any, now: int) -> dict[str, Any]:
    if capabilities is None:
        return {}
    if not isinstance(capabilities, dict):
        raise BusinessValidationError("capabilities 必须是对象")
    result: dict[str, Any] = {}
    for name, raw in capabilities.items():
        if not isinstance(name, str) or not name.strip():
            raise BusinessValidationError("capability 名称必须是非空字符串")
        if not isinstance(raw, dict):
            raise BusinessValidationError(f"{name} 能力必须是对象")
        supported = raw.get("supported")
        if supported not in (True, False, None):
            raise BusinessValidationError(f"{name}.supported 必须是 true、false 或 null")
        note = raw.get("note")
        if note is not None and not isinstance(note, str):
            raise BusinessValidationError(f"{name}.note 必须是字符串")
        result[name.strip()] = {
            "supported": supported,
            "source": "manual",
            "checked_at": now,
            "note": note or "",
        }
    return result


def _capabilities_source(capabilities: dict[str, Any]) -> str:
    sources = {
        entry.get("source")
        for entry in capabilities.values()
        if isinstance(entry, dict) and entry.get("source")
    }
    if not sources:
        return "default"
    if len(sources) == 1:
        return next(iter(sources))
    return "mixed"


def _provider_or_404(session: Session, provider_id: str) -> AiProvider:
    provider = session.get(AiProvider, provider_id)
    if provider is None or provider.deleted_at is not None:
        raise NotFoundError("AI 服务商不存在")
    return provider


def _model_or_404(session: Session, model_id: str) -> AiModel:
    model = session.get(AiModel, model_id)
    if model is None or model.deleted_at is not None:
        raise NotFoundError("AI 模型不存在")
    return model


def get_provider_or_404(session: Session, provider_id: str) -> AiProvider:
    return _provider_or_404(session, provider_id)


def get_model_or_404(session: Session, model_id: str) -> AiModel:
    return _model_or_404(session, model_id)


def serialize_provider(provider: AiProvider) -> dict[str, Any]:
    return {
        "id": provider.id,
        "name": provider.name,
        "base_url": provider.base_url,
        "api_key_hint": provider.api_key_hint,
        "has_api_key": bool(provider.api_key_ciphertext),
        "timeout_seconds": provider.timeout_seconds,
        "max_retries": provider.max_retries,
        "custom_headers": _loads(provider.custom_headers_json),
        "enabled": bool(provider.enabled),
        "last_test_at": provider.last_test_at,
        "last_test_status": provider.last_test_status,
        "last_test_message": provider.last_test_message,
        "created_at": provider.created_at,
        "updated_at": provider.updated_at,
    }


def serialize_model(model: AiModel, provider: AiProvider | None = None) -> dict[str, Any]:
    capabilities = _loads(model.capabilities_json)
    return {
        "id": model.id,
        "provider_id": model.provider_id,
        "provider_name": provider.name if provider else None,
        "model_name": model.model_name,
        "display_name": model.display_name,
        "context_window": model.context_window,
        "max_output_tokens": model.max_output_tokens,
        "default_temperature": model.default_temperature,
        "capabilities": capabilities,
        "capabilities_source": _capabilities_source(capabilities),
        "enabled": bool(model.enabled),
        "last_probe_at": model.last_probe_at,
        "last_probe_status": model.last_probe_status,
        "created_at": model.created_at,
        "updated_at": model.updated_at,
    }


def list_providers(session: Session, *, enabled: bool | None = None) -> list[AiProvider]:
    statement = select(AiProvider).where(AiProvider.deleted_at.is_(None))
    if enabled is not None:
        statement = statement.where(AiProvider.enabled == (1 if enabled else 0))
    return list(session.scalars(statement.order_by(AiProvider.name)).all())


def list_models(
    session: Session, *, provider_id: str | None = None, enabled: bool | None = None
) -> list[AiModel]:
    statement = select(AiModel).where(AiModel.deleted_at.is_(None))
    if provider_id:
        statement = statement.where(AiModel.provider_id == provider_id)
    if enabled is not None:
        statement = statement.where(AiModel.enabled == (1 if enabled else 0))
    return list(
        session.scalars(statement.order_by(AiModel.provider_id, AiModel.model_name)).all()
    )


def _name_taken(session: Session, name: str, *, exclude_id: str | None = None) -> bool:
    statement = select(AiProvider.id).where(
        AiProvider.name == name, AiProvider.deleted_at.is_(None)
    )
    if exclude_id:
        statement = statement.where(AiProvider.id != exclude_id)
    return session.scalar(statement.limit(1)) is not None


def _model_name_taken(
    session: Session, provider_id: str, model_name: str, *, exclude_id: str | None = None
) -> bool:
    statement = select(AiModel.id).where(
        AiModel.provider_id == provider_id,
        AiModel.model_name == model_name,
        AiModel.deleted_at.is_(None),
    )
    if exclude_id:
        statement = statement.where(AiModel.id != exclude_id)
    return session.scalar(statement.limit(1)) is not None


def create_provider(
    session: Session,
    settings: Any,
    *,
    name: str,
    base_url: str,
    api_key: str | None = None,
    timeout_seconds: float = 60.0,
    max_retries: int = 2,
    custom_headers: dict[str, str] | None = None,
    enabled: bool = True,
) -> AiProvider:
    clean_name = _clean_text(name, field="name", required=True) or ""
    if _name_taken(session, clean_name):
        raise ConflictError("AI 服务商名称已存在")
    clean_url = _validate_base_url(base_url)
    timeout, retries = _validate_numbers(timeout_seconds, max_retries)
    headers = _validate_headers(custom_headers)
    ciphertext = None
    hint = None
    key_value = "" if api_key is None else str(api_key).strip()
    if key_value:
        ciphertext = SecretBox(settings).encrypt(key_value)
        hint = key_value[-4:]
    now = now_ms()
    provider = AiProvider(
        name=clean_name,
        base_url=clean_url,
        api_key_ciphertext=ciphertext,
        api_key_hint=hint,
        timeout_seconds=timeout,
        max_retries=retries,
        custom_headers_json=json.dumps(headers, ensure_ascii=False) if headers else None,
        enabled=1 if enabled else 0,
        created_at=now,
        updated_at=now,
    )
    session.add(provider)
    session.commit()
    return provider


def update_provider(
    session: Session,
    settings: Any,
    provider: AiProvider,
    *,
    fields: dict[str, Any],
    api_key: str | None = None,
    api_key_provided: bool = False,
) -> AiProvider:
    if "name" in fields and fields["name"] is not None:
        clean_name = _clean_text(fields["name"], field="name", required=True) or ""
        if _name_taken(session, clean_name, exclude_id=provider.id):
            raise ConflictError("AI 服务商名称已存在")
        provider.name = clean_name
    if "base_url" in fields and fields["base_url"] is not None:
        provider.base_url = _validate_base_url(fields["base_url"])
    if "timeout_seconds" in fields and fields["timeout_seconds"] is not None:
        timeout, retries = _validate_numbers(
            fields["timeout_seconds"],
            fields.get("max_retries", provider.max_retries),
        )
        provider.timeout_seconds = timeout
        provider.max_retries = retries
    elif "max_retries" in fields and fields["max_retries"] is not None:
        _timeout, retries = _validate_numbers(provider.timeout_seconds, fields["max_retries"])
        provider.max_retries = retries
    if "custom_headers" in fields and fields["custom_headers"] is not None:
        headers = _validate_headers(fields["custom_headers"])
        provider.custom_headers_json = (
            json.dumps(headers, ensure_ascii=False) if headers else None
        )
    if "enabled" in fields and fields["enabled"] is not None:
        provider.enabled = 1 if fields["enabled"] else 0
    if api_key_provided and api_key is not None:
        key_value = str(api_key).strip()
        if key_value:
            provider.api_key_ciphertext = SecretBox(settings).encrypt(key_value)
            provider.api_key_hint = key_value[-4:]
        else:
            provider.api_key_ciphertext = None
            provider.api_key_hint = None
    provider.updated_at = now_ms()
    session.commit()
    return provider


def _bindings(session: Session) -> dict[str, str | None]:
    stored = get_settings_map(session).get("ai.purpose_bindings", {}) or {}
    return {purpose: stored.get(purpose) for purpose in sorted(AI_PURPOSES)}


def _models_in_provider(session: Session, provider_id: str) -> list[AiModel]:
    return list(
        session.scalars(
            select(AiModel).where(AiModel.provider_id == provider_id)
        ).all()
    )


def _delete_bindings(session: Session, model_ids: set[str]) -> None:
    current = get_settings_map(session).get(
        "ai.purpose_bindings", DEFAULT_SETTINGS["ai.purpose_bindings"]
    )
    next_bindings = {
        purpose: (model_id if model_id not in model_ids else None)
        for purpose, model_id in (current or {}).items()
    }
    if next_bindings != (current or {}):
        update_settings(session, {"ai.purpose_bindings": next_bindings})


def delete_provider(
    session: Session, settings: Any, provider: AiProvider, *, force: bool = False
) -> None:
    models = _models_in_provider(session, provider.id)
    model_ids = {model.id for model in models}
    bindings = get_settings_map(session).get("ai.purpose_bindings", {}) or {}
    bound_purposes = [
        purpose for purpose, model_id in bindings.items() if model_id in model_ids
    ]
    if bound_purposes and not force:
        raise ConflictError(
            "该服务商的模型仍被用途绑定，请先解除绑定或使用 force=true",
            data={"purposes": bound_purposes},
        )
    if bound_purposes:
        _delete_bindings(session, model_ids)
    now = now_ms()
    for model in models:
        if model.deleted_at is None:
            model.deleted_at = now
            model.updated_at = now
    provider.deleted_at = now
    provider.updated_at = now
    session.commit()


def delete_model(
    session: Session, settings: Any, model: AiModel, *, force: bool = False
) -> None:
    bindings = get_settings_map(session).get("ai.purpose_bindings", {}) or {}
    bound_purposes = [
        purpose for purpose, model_id in bindings.items() if model_id == model.id
    ]
    if bound_purposes and not force:
        raise ConflictError(
            "该模型仍被用途绑定，请先解除绑定或使用 force=true",
            data={"purposes": bound_purposes},
        )
    if bound_purposes:
        _delete_bindings(session, {model.id})
    now = now_ms()
    model.deleted_at = now
    model.updated_at = now
    session.commit()


def create_model(
    session: Session,
    *,
    provider_id: str,
    model_name: str,
    display_name: str | None = None,
    context_window: int | None = None,
    max_output_tokens: int | None = None,
    default_temperature: float | None = None,
    capabilities: dict[str, Any] | None = None,
    enabled: bool = True,
) -> AiModel:
    provider = _provider_or_404(session, provider_id)
    clean_model_name = _clean_text(model_name, field="model_name", required=True) or ""
    if _model_name_taken(session, provider.id, clean_model_name):
        raise ConflictError("该服务商下模型名称已存在")
    if context_window is not None and (isinstance(context_window, bool) or context_window <= 0):
        raise BusinessValidationError("context_window 必须大于 0")
    if max_output_tokens is not None and (
        isinstance(max_output_tokens, bool) or max_output_tokens <= 0
    ):
        raise BusinessValidationError("max_output_tokens 必须大于 0")
    if default_temperature is not None and not 0 <= float(default_temperature) <= 2:
        raise BusinessValidationError("default_temperature 必须在 0 到 2 之间")
    now = now_ms()
    model = AiModel(
        provider_id=provider.id,
        model_name=clean_model_name,
        display_name=_clean_text(display_name, field="display_name"),
        context_window=context_window,
        max_output_tokens=max_output_tokens,
        default_temperature=default_temperature,
        capabilities_json=json.dumps(
            _normalize_manual_capabilities(capabilities, now), ensure_ascii=False
        ),
        enabled=1 if enabled else 0,
        created_at=now,
        updated_at=now,
    )
    session.add(model)
    session.commit()
    return model


def update_model(
    session: Session,
    model: AiModel,
    *,
    fields: dict[str, Any],
) -> AiModel:
    provider_id = fields.get("provider_id", model.provider_id)
    if provider_id is not None and provider_id != model.provider_id:
        provider = _provider_or_404(session, provider_id)
        model.provider_id = provider.id
    if "model_name" in fields and fields["model_name"] is not None:
        clean_name = _clean_text(fields["model_name"], field="model_name", required=True) or ""
        if _model_name_taken(session, model.provider_id, clean_name, exclude_id=model.id):
            raise ConflictError("该服务商下模型名称已存在")
        model.model_name = clean_name
    for field in ("display_name", "context_window", "max_output_tokens", "default_temperature"):
        if field in fields:
            setattr(model, field, fields[field])
    if "capabilities" in fields and fields["capabilities"] is not None:
        model.capabilities_json = json.dumps(
            _normalize_manual_capabilities(fields["capabilities"], now_ms()),
            ensure_ascii=False,
        )
    if "enabled" in fields and fields["enabled"] is not None:
        model.enabled = 1 if fields["enabled"] else 0
    model.updated_at = now_ms()
    session.commit()
    return model


def get_bindings(session: Session) -> dict[str, str | None]:
    return _bindings(session)


def get_binding_payload(session: Session) -> dict[str, Any]:
    models = []
    for model in list_models(session, enabled=True):
        provider = session.get(AiProvider, model.provider_id)
        if provider is None or provider.deleted_at is not None or not provider.enabled:
            continue
        models.append(
            {
                "id": model.id,
                "provider_id": model.provider_id,
                "provider_name": provider.name,
                "model_name": model.model_name,
                "display_name": model.display_name,
                "enabled": True,
            }
        )
    return {
        "bindings": _bindings(session),
        "purposes": sorted(AI_PURPOSES),
        "models": models,
    }


def set_bindings(session: Session, changes: dict[str, Any]) -> dict[str, str | None]:
    if not isinstance(changes, dict):
        raise BusinessValidationError("bindings 必须是对象")
    current = _bindings(session)
    for purpose, model_id in changes.items():
        if purpose not in AI_PURPOSES:
            raise BusinessValidationError(f"未知用途: {purpose}")
        if model_id is None:
            current[purpose] = None
            continue
        if not isinstance(model_id, str):
            raise BusinessValidationError(f"{purpose} 的模型 ID 必须是字符串或 null")
        model = _model_or_404(session, model_id)
        provider = session.get(AiProvider, model.provider_id)
        if provider is None or provider.deleted_at is not None:
            raise ConflictError("模型所属服务商不可用")
        if not model.enabled or not provider.enabled:
            raise ConflictError("模型或服务商未启用，不能绑定用途")
        current[purpose] = model.id
    update_settings(session, {"ai.purpose_bindings": current})
    return get_bindings(session)


def resolve_model_for_purpose(
    session: Session, purpose: str, model_id: str | None = None
) -> tuple[AiProvider, AiModel]:
    """Resolve an explicit model or the configured purpose binding, validating availability."""
    if purpose not in AI_PURPOSES:
        raise BusinessValidationError(f"未知 AI 用途: {purpose}")
    if model_id is None:
        model_id = get_bindings(session).get(purpose)
    if not model_id:
        raise AppError(
            "未绑定该用途的 AI 模型，请先在模型配置中完成绑定",
            code=ErrorCode.MODEL_CAPABILITY,
            http_status=409,
            data={"purpose": purpose},
        )
    model = _model_or_404(session, model_id)
    provider = session.get(AiProvider, model.provider_id)
    if provider is None or provider.deleted_at is not None:
        raise NotFoundError("模型所属 AI 服务商不存在")
    if not model.enabled or not provider.enabled:
        raise AppError(
            "AI 模型或服务商未启用",
            code=ErrorCode.MODEL_CAPABILITY,
            http_status=409,
            data={"purpose": purpose},
        )
    return provider, model


def provider_api_key(provider: AiProvider, settings: Any) -> str | None:
    if not provider.api_key_ciphertext:
        return None
    return SecretBox(settings).decrypt(provider.api_key_ciphertext)


def _probe_images_data_url() -> str:
    image = Image.new("RGB", (360, 180), "white")
    draw = ImageDraw.Draw(image)
    try:
        font = ImageFont.truetype("arial.ttf", 120)
    except OSError:
        try:
            font = ImageFont.load_default(size=120)
        except TypeError:
            font = ImageFont.load_default()
    draw.text((100, 20), "42", fill="black", font=font)
    buffer = io.BytesIO()
    image.save(buffer, format="PNG")
    return "data:image/png;base64," + base64.b64encode(buffer.getvalue()).decode("ascii")


def _structured_output_probe(client: OpenAICompatibleClient) -> tuple[dict[str, Any], dict[str, Any]]:
    messages = [
        {
            "role": "system",
            "content": "Return only a JSON object with the boolean key ok set to true.",
        },
        {"role": "user", "content": "Return the JSON object now."},
    ]
    schema = {
        "type": "json_schema",
        "json_schema": {
            "name": "aqb_probe",
            "strict": True,
            "schema": {
                "type": "object",
                "properties": {"ok": {"type": "boolean"}},
                "required": ["ok"],
                "additionalProperties": False,
            },
        },
    }
    try:
        result = client.chat(
            messages,
            temperature=0,
            max_tokens=64,
            response_format=schema,
            request_type="capability_probe",
        )
    except AIClientError as exc:
        if exc.kind != "bad_request":
            return (
                {"ok": False, "supported": None, "error": exc.message},
                {},
            )
        json_mode = _json_mode_probe(client)
        return (
            {"ok": False, "supported": False, "error": exc.message},
            {"structured_output": False, "json_mode": json_mode},
        )
    try:
        parsed = json.loads(result.text)
    except (TypeError, ValueError):
        return (
            {"ok": False, "supported": False, "error": "模型未返回有效 JSON"},
            {"structured_output": False, "json_mode": False},
        )
    if not isinstance(parsed, dict):
        return (
            {"ok": False, "supported": False, "error": "模型返回的不是 JSON 对象"},
            {"structured_output": False, "json_mode": False},
        )
    return (
        {"ok": True, "supported": True, "error": None},
        {"structured_output": True, "json_mode": True},
    )


def _json_mode_probe(client: OpenAICompatibleClient) -> bool | None:
    try:
        result = client.chat(
            [
                {
                    "role": "system",
                    "content": "Return only a JSON object with the boolean key ok set to true.",
                },
                {"role": "user", "content": "Return the JSON object now."},
            ],
            temperature=0,
            max_tokens=64,
            response_format={"type": "json_object"},
            request_type="capability_probe",
        )
    except AIClientError as exc:
        if exc.kind == "bad_request":
            return False
        return None
    try:
        parsed = json.loads(result.text)
    except (TypeError, ValueError):
        return False
    return isinstance(parsed, dict)


def _vision_probe(
    client: OpenAICompatibleClient,
) -> tuple[bool | None, str | None]:
    data_url = _probe_images_data_url()
    try:
        result = client.chat(
            [
                {
                    "role": "user",
                    "content": [
                        {
                            "type": "text",
                            "text": "What number is shown in this image? Answer with only the number.",
                        },
                        {
                            "type": "image_url",
                            "image_url": {"url": data_url},
                        },
                    ],
                }
            ],
            temperature=0,
            max_tokens=32,
            request_type="capability_probe",
        )
    except AIClientError as exc:
        if exc.kind == "bad_request":
            return False, exc.message
        if exc.kind in {
            "network",
            "timeout",
            "server",
            "auth",
            "rate_limit",
            "not_found",
        }:
            return None, exc.message
        return False, exc.message
    if "42" in result.text.strip():
        return True, None
    return False, "模型未识别测试图片中的数字"


def test_connection(
    session: Session,
    settings: Any,
    provider: AiProvider,
    model: AiModel | None,
    checks: list[str],
    *,
    transport: httpx.BaseTransport | None = None,
) -> dict[str, Any]:
    allowed = {"connectivity", "structured_output", "vision"}
    selected: list[str] = []
    for check in checks or ["connectivity"]:
        if check not in allowed:
            raise BusinessValidationError(f"未知的检查项: {check}")
        if check not in selected:
            selected.append(check)
    if any(check in {"structured_output", "vision"} for check in selected) and model is None:
        raise BusinessValidationError("结构化输出和视觉检查需要 model_id")
    if model is not None and model.provider_id != provider.id:
        raise BusinessValidationError("模型不属于该服务商")

    sink = lambda event: record_usage(
        session,
        event,
        related_entity_type="ai_provider",
        related_entity_id=provider.id,
    )
    client = OpenAICompatibleClient(
        provider,
        model,
        settings=settings,
        transport=transport,
        usage_sink=sink,
    )
    results: dict[str, Any] = {}
    capability_updates: dict[str, bool | None] = {}

    if "connectivity" in selected:
        if model is None:
            started = time.time()
            try:
                client.list_models(request_type="connectivity_test")
                results["connectivity"] = {
                    "ok": True,
                    "latency_ms": int((time.time() - started) * 1000),
                    "error": None,
                }
            except AIClientError as exc:
                results["connectivity"] = {
                    "ok": False,
                    "latency_ms": None,
                    "error": exc.message,
                }
        else:
            try:
                result = client.chat(
                    [{"role": "user", "content": "Reply with OK."}],
                    temperature=0,
                    max_tokens=16,
                    request_type="connectivity_test",
                )
                results["connectivity"] = {
                    "ok": True,
                    "latency_ms": result.latency_ms,
                    "error": None,
                }
            except AIClientError as exc:
                results["connectivity"] = {
                    "ok": False,
                    "latency_ms": None,
                    "error": exc.message,
                }

    if "structured_output" in selected and model is not None:
        structured, updates = _structured_output_probe(client)
        results["structured_output"] = structured
        capability_updates.update(
            {key: value for key, value in updates.items() if value is not None}
        )

    if "vision" in selected and model is not None:
        vision, error = _vision_probe(client)
        results["vision"] = {
            "ok": vision is True,
            "supported": vision,
            "error": error,
        }
        if vision is not None:
            capability_updates["vision"] = vision

    if model is not None:
        capabilities = _loads(model.capabilities_json)
        now = now_ms()
        for name, supported in capability_updates.items():
            capabilities[name] = {
                "supported": supported,
                "source": "probe",
                "checked_at": now,
                "note": "",
            }
        model.capabilities_json = json.dumps(capabilities, ensure_ascii=False)
        model.last_probe_at = now
        if "connectivity" in results and not results["connectivity"]["ok"]:
            model.last_probe_status = "failed"
        elif any(
            isinstance(result, dict)
            and result.get("supported") is None
            and "supported" in result
            for result in results.values()
        ):
            model.last_probe_status = "partial"
        else:
            model.last_probe_status = "ok"
        model.updated_at = now

    now = now_ms()
    connectivity_result = results.get("connectivity")
    if connectivity_result is not None or model is None:
        provider_ok = (
            bool(connectivity_result.get("ok"))
            if connectivity_result is not None
            else bool(results) and all(item.get("ok") for item in results.values())
        )
        provider.last_test_at = now
        provider.last_test_status = "ok" if provider_ok else "failed"
        provider.last_test_message = (
            "连接检查通过" if provider_ok else "检查未通过，请查看逐项结果"
        )
        provider.updated_at = now
    session.commit()
    return {
        "ok": bool(results)
        and all(item.get("ok") for item in results.values()),
        "checks": results,
        "capabilities_saved": bool(capability_updates),
    }
