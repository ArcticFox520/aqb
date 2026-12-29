"""Unified API response helpers."""
from __future__ import annotations

from typing import Any

from fastapi.encoders import jsonable_encoder
from fastapi.responses import JSONResponse
from starlette.requests import Request


def get_request_id(request: Request) -> str:
    try:
        return str(request.state.request_id)
    except AttributeError:
        return "-"


def build_envelope(
    data: Any = None,
    *,
    code: int = 0,
    message: str = "success",
    request_id: str = "-",
) -> dict[str, Any]:
    return {
        "code": int(code),
        "message": message,
        "data": jsonable_encoder(data),
        "request_id": request_id,
    }


def success_response(
    request: Request,
    data: Any = None,
    *,
    message: str = "success",
    status_code: int = 200,
) -> JSONResponse:
    return JSONResponse(
        status_code=status_code,
        content=build_envelope(
            data,
            code=0,
            message=message,
            request_id=get_request_id(request),
        ),
    )


def error_response(
    request: Request,
    *,
    code: int,
    message: str,
    http_status: int,
    data: Any = None,
) -> JSONResponse:
    return JSONResponse(
        status_code=http_status,
        content=build_envelope(
            data,
            code=code,
            message=message,
            request_id=get_request_id(request),
        ),
    )
