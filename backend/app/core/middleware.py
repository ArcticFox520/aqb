"""ASGI middleware: request ID, security headers, access control and limits."""
from __future__ import annotations

import ipaddress
import logging
import threading
import time
from collections.abc import Callable
from typing import Any
from urllib.parse import urlsplit
from uuid import UUID, uuid4

from fastapi.responses import JSONResponse
from starlette.responses import Response

from app.core.logging import request_id_var
from app.core.settings_defs import DEFAULT_SETTINGS

error_logger = logging.getLogger("aqb.http")

SAFE_METHODS = {"GET", "HEAD", "OPTIONS"}
CORS_METHODS = "GET, POST, PUT, PATCH, DELETE, OPTIONS"

SECURITY_HEADERS = {
    b"x-content-type-options": b"nosniff",
    b"x-frame-options": b"DENY",
    b"referrer-policy": b"no-referrer",
    b"permissions-policy": b"camera=(), microphone=(), geolocation=()",
    b"content-security-policy": (
        b"default-src 'self'; img-src 'self' data: blob:; "
        b"style-src 'self' 'unsafe-inline'; script-src 'self'; font-src 'self'; "
        b"connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'"
    ),
}


def _request_id(scope) -> str:
    state = scope.get("state") or {}
    return str(state.get("request_id", "-"))


def _header(scope, name: bytes) -> str | None:
    for key, value in scope.get("headers", []):
        if key.lower() == name:
            return value.decode("latin-1")
    return None


async def _send_error(
    scope,
    receive,
    send,
    *,
    status_code: int,
    code: int,
    message: str,
    extra_headers: dict[str, str] | None = None,
) -> None:
    response = JSONResponse(
        status_code=status_code,
        content={
            "code": code,
            "message": message,
            "data": None,
            "request_id": _request_id(scope),
        },
        headers=extra_headers or {},
    )
    await response(scope, receive, send)


def _client_ip(scope) -> str | None:
    client = scope.get("client")
    if not client:
        return None
    return client[0]


class RequestIDMiddleware:
    """Assign or reuse a request ID and ensure every response carries it.

    Catches otherwise-unhandled exceptions so a 500 response still has the
    envelope and X-Request-ID headers.
    """

    def __init__(self, app) -> None:
        self.app = app

    async def __call__(self, scope, receive, send) -> None:
        if scope["type"] != "http":
            await self.app(scope, receive, send)
            return

        incoming = None
        for key, value in scope.get("headers", []):
            if key.lower() == b"x-request-id":
                try:
                    incoming = value.decode("latin-1")
                except UnicodeDecodeError:
                    incoming = None
                break

        request_id = None
        if incoming:
            try:
                request_id = str(UUID(incoming))
            except (ValueError, AttributeError):
                request_id = None
        if request_id is None:
            request_id = str(uuid4())

        state = scope.setdefault("state", {})
        state["request_id"] = request_id
        token = request_id_var.set(request_id)
        response_started = False

        async def send_wrapper(message) -> None:
            nonlocal response_started
            if message["type"] == "http.response.start":
                response_started = True
                headers = [
                    (key, value)
                    for key, value in message.get("headers", [])
                    if key.lower() != b"x-request-id"
                ]
                headers.append((b"x-request-id", request_id.encode("ascii")))
                message["headers"] = headers
            await send(message)

        try:
            await self.app(scope, receive, send_wrapper)
        except Exception:
            error_logger.exception("unhandled error on %s", scope.get("path", "-"))
            if not response_started:
                response = JSONResponse(
                    status_code=500,
                    content={
                        "code": 50001,
                        "message": "服务器内部错误",
                        "data": None,
                        "request_id": request_id,
                    },
                )
                await response(scope, receive, send_wrapper)
            else:
                raise
        finally:
            request_id_var.reset(token)


class SecurityHeadersMiddleware:
    def __init__(self, app) -> None:
        self.app = app

    async def __call__(self, scope, receive, send) -> None:
        if scope["type"] != "http":
            await self.app(scope, receive, send)
            return

        async def send_wrapper(message) -> None:
            if message["type"] == "http.response.start":
                headers = [
                    (key, value)
                    for key, value in message.get("headers", [])
                    if key.lower() not in SECURITY_HEADERS
                ]
                headers.extend(SECURITY_HEADERS.items())
                message["headers"] = headers
            await send(message)

        await self.app(scope, receive, send_wrapper)


class CidrAllowlistMiddleware:
    def __init__(self, app, cache_getter: Callable[[], Any] | None = None) -> None:
        self.app = app
        self.cache_getter = cache_getter

    def _settings(self):
        cache = self.cache_getter() if self.cache_getter else None
        if cache is None:
            return None
        return cache.get()

    async def __call__(self, scope, receive, send) -> None:
        if scope["type"] != "http":
            await self.app(scope, receive, send)
            return
        try:
            settings = self._settings()
        except Exception:
            await _send_error(
                scope, receive, send, status_code=503, code=50301, message="无法读取系统设置"
            )
            return
        if settings is None:
            await self.app(scope, receive, send)
            return

        ip_text = _client_ip(scope)
        try:
            client_ip = ipaddress.ip_address(ip_text) if ip_text else None
        except ValueError:
            client_ip = None
        if client_ip is None:
            await _send_error(
                scope, receive, send, status_code=403, code=40301, message="客户端地址不被允许"
            )
            return
        if client_ip.is_loopback:
            await self.app(scope, receive, send)
            return

        networks = []
        for cidr in settings.get("security.allowed_cidrs", []):
            try:
                networks.append(ipaddress.ip_network(cidr, strict=False))
            except ValueError:
                continue
        if any(client_ip in network for network in networks):
            await self.app(scope, receive, send)
            return
        await _send_error(
            scope, receive, send, status_code=403, code=40301, message="客户端地址不被允许"
        )


def _origin_parts(value: str) -> tuple[str, str, int] | None:
    try:
        parsed = urlsplit(value)
        if parsed.scheme not in {"http", "https"} or not parsed.hostname:
            return None
        if parsed.path not in {"", "/"} or parsed.query or parsed.fragment or parsed.username:
            return None
        port = parsed.port
        if port is None:
            port = 80 if parsed.scheme == "http" else 443
        return parsed.scheme.lower(), parsed.hostname.lower(), port
    except ValueError:
        return None


def _scope_origin(scope) -> tuple[str, str, int] | None:
    host = _header(scope, b"host")
    if not host:
        return None
    return _origin_parts(f"{scope.get('scheme', 'http')}://{host}")


class OriginCorsMiddleware:
    def __init__(self, app, cache_getter: Callable[[], Any] | None = None) -> None:
        self.app = app
        self.cache_getter = cache_getter

    def _settings(self):
        cache = self.cache_getter() if self.cache_getter else None
        if cache is None:
            return None
        return cache.get()

    @staticmethod
    def _cors_headers(origin: str, *, preflight: bool, requested_headers: str | None) -> list[tuple[bytes, bytes]]:
        headers = [
            (b"access-control-allow-origin", origin.encode("latin-1")),
            (b"vary", b"Origin"),
        ]
        if preflight:
            headers.extend(
                [
                    (b"access-control-allow-methods", CORS_METHODS.encode("ascii")),
                    (
                        b"access-control-allow-headers",
                        (requested_headers or "*").encode("latin-1"),
                    ),
                    (b"access-control-max-age", b"600"),
                ]
            )
        return headers

    async def __call__(self, scope, receive, send) -> None:
        if scope["type"] != "http":
            await self.app(scope, receive, send)
            return
        try:
            settings = self._settings()
        except Exception:
            await _send_error(
                scope, receive, send, status_code=503, code=50301, message="无法读取系统设置"
            )
            return
        if settings is None:
            await self.app(scope, receive, send)
            return

        origin = _header(scope, b"origin")
        if not origin:
            await self.app(scope, receive, send)
            return

        method = scope.get("method", "GET").upper()
        origin_parts = _origin_parts(origin)
        request_origin = _scope_origin(scope)
        same_origin = origin_parts is not None and origin_parts == request_origin
        allowed_origins = []
        for item in settings.get("security.cors_origins", []):
            parts = _origin_parts(item)
            if parts is not None:
                allowed_origins.append(parts)
        allowed = same_origin or (origin_parts is not None and origin_parts in allowed_origins)
        origin_check = bool(settings.get("security.origin_check", True))
        preflight = method == "OPTIONS" and _header(scope, b"access-control-request-method") is not None

        if preflight:
            if allowed:
                response = Response(
                    status_code=204,
                    headers={
                        key.decode("ascii"): value.decode("latin-1")
                        for key, value in self._cors_headers(
                            origin,
                            preflight=True,
                            requested_headers=_header(scope, b"access-control-request-headers"),
                        )
                    },
                )
                await response(scope, receive, send)
                return
            if origin_check:
                await _send_error(
                    scope, receive, send, status_code=403, code=40301, message="来源不被允许"
                )
                return
            await self.app(scope, receive, send)
            return

        if method not in SAFE_METHODS and origin_check and not allowed:
            await _send_error(
                scope, receive, send, status_code=403, code=40301, message="来源不被允许"
            )
            return

        if allowed and not same_origin:
            cors_headers = self._cors_headers(origin, preflight=False, requested_headers=None)

            async def send_wrapper(message) -> None:
                if message["type"] == "http.response.start":
                    headers = list(message.get("headers", []))
                    names = {key.lower() for key, _ in headers}
                    for key, value in cors_headers:
                        if key.lower() == b"vary" and b"vary" in names:
                            continue
                        headers.append((key, value))
                    message["headers"] = headers
                await send(message)

            await self.app(scope, receive, send_wrapper)
            return

        await self.app(scope, receive, send)


class MaintenanceMiddleware:
    """Reject mutating requests while a restore owns the data directory."""

    def __init__(self, app, *, settings) -> None:
        self.app = app
        self.settings = settings

    async def __call__(self, scope, receive, send) -> None:
        if scope["type"] == "http" and scope.get("method") not in SAFE_METHODS:
            from app.services.maintenance import is_maintenance

            if is_maintenance(self.settings):
                await _send_error(
                    scope,
                    receive,
                    send,
                    status_code=503,
                    code=50302,
                    message="系统维护中，请稍后再试",
                    extra_headers={"Retry-After": "5"},
                )
                return
        await self.app(scope, receive, send)


class RateLimitMiddleware:
    def __init__(self, app, cache_getter: Callable[[], Any] | None = None) -> None:
        self.app = app
        self.cache_getter = cache_getter
        self._lock = threading.Lock()
        self._windows: dict[tuple[str, str], tuple[int, int]] = {}

    def _settings(self):
        cache = self.cache_getter() if self.cache_getter else None
        if cache is None:
            return None
        return cache.get()

    @staticmethod
    def _category(scope) -> str:
        path = scope.get("path", "")
        method = scope.get("method", "GET").upper()
        if method == "POST" and (
            path == "/api/v1/documents"
            or (path.startswith("/api/v1/answers/") and path.endswith("/attachments"))
        ):
            return "upload"
        if path.startswith("/api/v1/ai/") or (
            path.startswith("/api/v1/answers/")
            and (path.endswith("/recognize") or path.endswith("/grade") or "/recognition" in path)
        ):
            return "ai"
        return "default"

    @staticmethod
    def _exempt(scope) -> bool:
        """Static files and rendered page images are not API operations."""
        path = scope.get("path", "")
        method = scope.get("method", "GET").upper()
        if not path.startswith("/api/"):
            return True
        return (
            method in {"GET", "HEAD"}
            and path.startswith("/api/v1/documents/")
            and "/pages/" in path
            and path.endswith("/image")
        )

    async def __call__(self, scope, receive, send) -> None:
        if scope["type"] != "http":
            await self.app(scope, receive, send)
            return
        if self._exempt(scope):
            await self.app(scope, receive, send)
            return
        try:
            settings = self._settings()
        except Exception:
            await _send_error(
                scope, receive, send, status_code=503, code=50301, message="无法读取系统设置"
            )
            return
        if settings is None:
            await self.app(scope, receive, send)
            return
        limits = settings.get("security.rate_limit") or {}
        if not limits.get("enabled", True):
            await self.app(scope, receive, send)
            return

        category = self._category(scope)
        limit_key = {"ai": "ai_per_minute", "upload": "upload_per_minute"}.get(
            category, "default_per_minute"
        )
        limit = int(limits.get(limit_key, 120))
        ip = _client_ip(scope) or "unknown"
        window = int(time.monotonic() // 60)
        key = (ip, category)
        with self._lock:
            if len(self._windows) > 2048:
                self._windows = {
                    k: v for k, v in self._windows.items() if v[0] >= window - 2
                }
            previous = self._windows.get(key)
            count = previous[1] if previous and previous[0] == window else 0
            if count >= limit:
                allowed = False
            else:
                self._windows[key] = (window, count + 1)
                allowed = True
        if not allowed:
            retry_after = max(1, int(60 - (time.monotonic() % 60)))
            await _send_error(
                scope,
                receive,
                send,
                status_code=429,
                code=42901,
                message="请求过于频繁，请稍后再试",
                extra_headers={"Retry-After": str(retry_after)},
            )
            return
        await self.app(scope, receive, send)


class _BodyTooLarge(Exception):
    pass


class BodySizeLimitMiddleware:
    def __init__(self, app, cache_getter: Callable[[], Any] | None = None) -> None:
        self.app = app
        self.cache_getter = cache_getter

    def _settings(self):
        cache = self.cache_getter() if self.cache_getter else None
        if cache is None:
            return None
        return cache.get()

    def _max_bytes(self, settings: dict[str, Any] | None) -> int:
        if settings is None:
            settings = DEFAULT_SETTINGS
        mb = settings.get("security.upload_max_request_mb", 200)
        try:
            return int(mb) * 1024 * 1024
        except (TypeError, ValueError):
            return 200 * 1024 * 1024

    async def __call__(self, scope, receive, send) -> None:
        if scope["type"] != "http":
            await self.app(scope, receive, send)
            return
        try:
            settings = self._settings()
        except Exception:
            await _send_error(
                scope, receive, send, status_code=503, code=50301, message="无法读取系统设置"
            )
            return
        max_bytes = self._max_bytes(settings)
        content_length = _header(scope, b"content-length")
        if content_length is not None:
            try:
                if int(content_length) > max_bytes:
                    await _send_error(
                        scope,
                        receive,
                        send,
                        status_code=413,
                        code=41301,
                        message="请求体过大",
                    )
                    return
            except ValueError:
                pass

        received = 0
        response_started = False

        async def receive_wrapper():
            nonlocal received
            message = await receive()
            if message["type"] == "http.request":
                received += len(message.get("body", b""))
                if received > max_bytes:
                    raise _BodyTooLarge()
            return message

        async def send_wrapper(message) -> None:
            nonlocal response_started
            if message["type"] == "http.response.start":
                response_started = True
            await send(message)

        try:
            await self.app(scope, receive_wrapper, send_wrapper)
        except _BodyTooLarge:
            if response_started:
                raise
            await _send_error(
                scope,
                receive,
                send,
                status_code=413,
                code=41301,
                message="请求体过大",
            )
