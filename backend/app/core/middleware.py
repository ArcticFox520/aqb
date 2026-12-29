"""ASGI middleware for request IDs and error safety."""
from __future__ import annotations

import logging
from uuid import UUID, uuid4

from fastapi.responses import JSONResponse

from app.core.logging import request_id_var

error_logger = logging.getLogger("aqb.http")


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
