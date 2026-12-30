"""Minimal OpenAI-compatible chat client with explicit usage events."""
from __future__ import annotations

import json
import time
from dataclasses import dataclass, field
from typing import Any, Callable

import httpx

from app.core.secrets import SecretBox


@dataclass(frozen=True)
class ChatResult:
    text: str
    http_status: int | None
    latency_ms: int | None
    prompt_tokens: int | None
    completion_tokens: int | None
    total_tokens: int | None
    upstream_request_id: str | None = None
    raw: dict[str, Any] = field(default_factory=dict)


@dataclass(frozen=True)
class UsageEvent:
    request_type: str
    status: str
    request_at: int
    response_at: int | None
    latency_ms: int | None
    http_status: int | None
    prompt_tokens: int | None
    completion_tokens: int | None
    total_tokens: int | None
    error_code: str | None
    error_message: str | None
    upstream_request_id: str | None
    provider_id: str | None
    provider_name: str
    model_id: str | None
    model_name: str
    metadata: dict[str, Any] | None = None


class AIClientError(Exception):
    def __init__(
        self,
        message: str,
        *,
        kind: str,
        retryable: bool = False,
        http_status: int | None = None,
    ) -> None:
        super().__init__(message)
        self.message = message
        self.kind = kind
        self.retryable = retryable
        self.http_status = http_status


class OpenAICompatibleClient:
    def __init__(
        self,
        provider: Any,
        model: Any | None,
        *,
        settings: Any,
        transport: httpx.BaseTransport | None = None,
        usage_sink: Callable[[UsageEvent], None] | None = None,
        request_type: str = "question_generation",
    ) -> None:
        self.provider = provider
        self.model = model
        self.settings = settings
        self.transport = transport
        self.usage_sink = usage_sink
        self.request_type = request_type
        self.base_url = str(provider.base_url).rstrip("/")
        self.timeout = float(getattr(provider, "timeout_seconds", 60.0) or 60.0)
        self.max_retries = max(0, int(getattr(provider, "max_retries", 0) or 0))
        self.model_name = str(getattr(model, "model_name", "") or "")
        headers = {}
        try:
            headers = json.loads(getattr(provider, "custom_headers_json", None) or "{}")
        except (TypeError, ValueError):
            headers = {}
        self.headers = dict(headers) if isinstance(headers, dict) else {}
        self.api_key = None
        if getattr(provider, "api_key_ciphertext", None):
            self.api_key = SecretBox(settings).decrypt(provider.api_key_ciphertext)

    def _url(self, suffix: str) -> str:
        return f"{self.base_url}/{suffix.lstrip('/')}"

    def _headers(self) -> dict[str, str]:
        headers = {str(key): str(value) for key, value in self.headers.items()}
        if self.api_key:
            headers["Authorization"] = f"Bearer {self.api_key}"
        return headers

    def _event(
        self,
        *,
        request_type: str,
        status: str,
        request_at: int,
        response_at: int | None,
        latency_ms: int | None,
        http_status: int | None,
        usage: dict[str, Any] | None = None,
        error_code: str | None = None,
        error_message: str | None = None,
        upstream_request_id: str | None = None,
    ) -> UsageEvent:
        usage = usage or {}
        return UsageEvent(
            request_type=request_type,
            status=status,
            request_at=request_at,
            response_at=response_at,
            latency_ms=latency_ms,
            http_status=http_status,
            prompt_tokens=usage.get("prompt_tokens"),
            completion_tokens=usage.get("completion_tokens"),
            total_tokens=usage.get("total_tokens"),
            error_code=error_code,
            error_message=error_message,
            upstream_request_id=upstream_request_id,
            provider_id=getattr(self.provider, "id", None),
            provider_name=str(getattr(self.provider, "name", "") or ""),
            model_id=getattr(self.model, "id", None) if self.model else None,
            model_name=self.model_name,
        )

    def _emit(self, event: UsageEvent) -> None:
        if self.usage_sink is not None:
            self.usage_sink(event)

    @staticmethod
    def _error_from_response(response: httpx.Response) -> AIClientError:
        status = response.status_code
        message = "AI 服务请求失败"
        try:
            data = response.json()
            if isinstance(data, dict):
                error = data.get("error")
                if isinstance(error, dict):
                    message = str(error.get("message") or message)
                elif isinstance(error, str):
                    message = error
                elif data.get("message"):
                    message = str(data["message"])
        except (ValueError, TypeError):
            message = (response.text or message)[:500]
        if status in {401, 403}:
            return AIClientError(
                "AI 服务鉴权失败，请检查 API Key",
                kind="auth",
                retryable=False,
                http_status=status,
            )
        if status == 404:
            return AIClientError(
                "AI 模型或接口不存在",
                kind="not_found",
                retryable=False,
                http_status=status,
            )
        if status == 429:
            return AIClientError(
                message or "AI 服务限流",
                kind="rate_limit",
                retryable=True,
                http_status=status,
            )
        if status >= 500:
            return AIClientError(
                message or "AI 服务暂时不可用",
                kind="server",
                retryable=True,
                http_status=status,
            )
        return AIClientError(
            message,
            kind="bad_request",
            retryable=False,
            http_status=status,
        )

    def _attempt(
        self,
        *,
        method: str,
        url: str,
        payload: dict[str, Any] | None,
        request_type: str,
    ) -> tuple[httpx.Response, int, int]:
        started = int(time.time() * 1000)
        request_at = started
        try:
            with httpx.Client(
                timeout=self.timeout, transport=self.transport
            ) as client:
                response = client.request(
                    method,
                    url,
                    headers=self._headers(),
                    json=payload,
                )
            response_at = int(time.time() * 1000)
            latency_ms = response_at - request_at
            usage = {}
            if response.status_code < 400:
                try:
                    data = response.json()
                    if isinstance(data, dict):
                        usage = data.get("usage") or {}
                except ValueError:
                    usage = {}
            if response.status_code >= 400:
                error = self._error_from_response(response)
                http_status = response.status_code
                self._emit(
                    self._event(
                        request_type=request_type,
                        status="error",
                        request_at=request_at,
                        response_at=response_at,
                        latency_ms=latency_ms,
                        http_status=http_status,
                        usage=usage if isinstance(usage, dict) else {},
                        error_code=error.kind,
                        error_message=error.message,
                        upstream_request_id=response.headers.get("x-request-id"),
                    )
                )
                raise error
            return response, request_at, latency_ms
        except AIClientError:
            raise
        except httpx.TimeoutException as exc:
            response_at = int(time.time() * 1000)
            self._emit(
                self._event(
                    request_type=request_type,
                    status="timeout",
                    request_at=request_at,
                    response_at=response_at,
                    latency_ms=response_at - request_at,
                    http_status=None,
                    error_code="timeout",
                    error_message=str(exc) or "AI 服务超时",
                )
            )
            raise AIClientError(
                "AI 服务请求超时",
                kind="timeout",
                retryable=True,
            ) from exc
        except httpx.RequestError as exc:
            response_at = int(time.time() * 1000)
            self._emit(
                self._event(
                    request_type=request_type,
                    status="error",
                    request_at=request_at,
                    response_at=response_at,
                    latency_ms=response_at - request_at,
                    http_status=None,
                    error_code="network",
                    error_message=str(exc) or "AI 服务网络错误",
                )
            )
            raise AIClientError(
                "无法连接 AI 服务，请检查 Base URL 与网络",
                kind="network",
                retryable=True,
            ) from exc

    def _run(self, request_type: str, method: str, url: str, payload: dict[str, Any] | None):
        last_error: AIClientError | None = None
        for _ in range(self.max_retries + 1):
            try:
                return self._attempt(
                    method=method, url=url, payload=payload, request_type=request_type
                )
            except AIClientError as exc:
                last_error = exc
                if not exc.retryable:
                    raise
        assert last_error is not None
        raise last_error

    def chat(
        self,
        messages: list[dict[str, Any]],
        *,
        temperature: float | None = None,
        max_tokens: int | None = None,
        response_format: dict[str, Any] | None = None,
        request_type: str | None = None,
    ) -> ChatResult:
        payload: dict[str, Any] = {
            "model": self.model_name,
            "messages": messages,
        }
        temperature_value = (
            temperature
            if temperature is not None
            else getattr(self.model, "default_temperature", None)
        )
        if temperature_value is not None:
            payload["temperature"] = temperature_value
        max_tokens_value = (
            max_tokens
            if max_tokens is not None
            else getattr(self.model, "max_output_tokens", None)
        )
        if max_tokens_value is not None:
            payload["max_tokens"] = max_tokens_value
        if response_format is not None:
            payload["response_format"] = response_format
        request_type = request_type or self.request_type
        response, request_at, latency_ms = self._run(
            request_type,
            "POST",
            self._url("chat/completions"),
            payload,
        )
        response_at = int(time.time() * 1000)
        try:
            data = response.json()
        except ValueError as exc:
            self._emit(
                self._event(
                    request_type=request_type,
                    status="error",
                    request_at=request_at,
                    response_at=response_at,
                    latency_ms=latency_ms,
                    http_status=response.status_code,
                    error_code="invalid_response",
                    error_message="AI 服务返回了无效 JSON",
                )
            )
            raise AIClientError(
                "AI 服务返回了无效 JSON",
                kind="invalid_response",
                http_status=response.status_code,
            ) from exc
        if not isinstance(data, dict):
            self._emit(
                self._event(
                    request_type=request_type,
                    status="error",
                    request_at=request_at,
                    response_at=response_at,
                    latency_ms=latency_ms,
                    http_status=response.status_code,
                    error_code="invalid_response",
                    error_message="AI 服务响应结构无效",
                )
            )
            raise AIClientError(
                "AI 服务响应结构无效",
                kind="invalid_response",
                http_status=response.status_code,
            )
        choices = data.get("choices")
        content = None
        if isinstance(choices, list) and choices:
            first = choices[0]
            if isinstance(first, dict):
                message = first.get("message")
                if isinstance(message, dict):
                    content = message.get("content")
        if not isinstance(content, str):
            self._emit(
                self._event(
                    request_type=request_type,
                    status="error",
                    request_at=request_at,
                    response_at=response_at,
                    latency_ms=latency_ms,
                    http_status=response.status_code,
                    usage=data.get("usage") if isinstance(data.get("usage"), dict) else {},
                    error_code="invalid_response",
                    error_message="AI 响应缺少文本内容",
                    upstream_request_id=data.get("id")
                    or response.headers.get("x-request-id"),
                )
            )
            raise AIClientError(
                "AI 响应缺少文本内容",
                kind="invalid_response",
                http_status=response.status_code,
            )
        usage = data.get("usage") if isinstance(data.get("usage"), dict) else {}
        upstream_id = response.headers.get("x-request-id") or data.get("id")
        self._emit(
            self._event(
                request_type=request_type,
                status="success",
                request_at=request_at,
                response_at=response_at,
                latency_ms=latency_ms,
                http_status=response.status_code,
                usage=usage,
                upstream_request_id=upstream_id,
            )
        )
        return ChatResult(
            text=content,
            http_status=response.status_code,
            latency_ms=latency_ms,
            prompt_tokens=usage.get("prompt_tokens"),
            completion_tokens=usage.get("completion_tokens"),
            total_tokens=usage.get("total_tokens"),
            upstream_request_id=upstream_id,
            raw=data,
        )

    def list_models(self, *, request_type: str | None = None) -> list[dict[str, Any]]:
        request_type = request_type or self.request_type
        response, request_at, latency_ms = self._run(
            request_type, "GET", self._url("models"), None
        )
        response_at = int(time.time() * 1000)
        try:
            data = response.json()
        except ValueError as exc:
            self._emit(
                self._event(
                    request_type=request_type,
                    status="error",
                    request_at=request_at,
                    response_at=response_at,
                    latency_ms=latency_ms,
                    http_status=response.status_code,
                    error_code="invalid_response",
                    error_message="AI 服务返回了无效 JSON",
                )
            )
            raise AIClientError(
                "AI 服务返回了无效 JSON",
                kind="invalid_response",
                http_status=response.status_code,
            ) from exc
        models = data.get("data") if isinstance(data, dict) else None
        if not isinstance(models, list):
            self._emit(
                self._event(
                    request_type=request_type,
                    status="error",
                    request_at=request_at,
                    response_at=response_at,
                    latency_ms=latency_ms,
                    http_status=response.status_code,
                    error_code="invalid_response",
                    error_message="AI 模型列表结构无效",
                )
            )
            raise AIClientError(
                "AI 模型列表结构无效",
                kind="invalid_response",
                http_status=response.status_code,
            )
        self._emit(
            self._event(
                request_type=request_type,
                status="success",
                request_at=request_at,
                response_at=response_at,
                latency_ms=latency_ms,
                http_status=response.status_code,
                upstream_request_id=response.headers.get("x-request-id"),
            )
        )
        return [item for item in models if isinstance(item, dict)]
