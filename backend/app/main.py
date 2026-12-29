"""FastAPI application factory."""
from __future__ import annotations

from fastapi import FastAPI, Request
from fastapi.exceptions import RequestValidationError
from starlette.exceptions import HTTPException as StarletteHTTPException

from app import __version__
from app.core.config import Settings, get_settings
from app.core.errors import AppError, ErrorCode
from app.core.logging import configure_logging
from app.core.middleware import RequestIDMiddleware
from app.core.responses import error_response


def _http_error_code(status_code: int) -> int:
    mapping = {
        400: ErrorCode.BAD_REQUEST,
        403: ErrorCode.FORBIDDEN,
        404: ErrorCode.NOT_FOUND,
        405: ErrorCode.METHOD_NOT_ALLOWED,
        409: ErrorCode.CONFLICT,
        413: ErrorCode.FILE_TOO_LARGE,
        415: ErrorCode.UNSUPPORTED_MEDIA,
        422: ErrorCode.VALIDATION,
        429: ErrorCode.RATE_LIMITED,
        500: ErrorCode.INTERNAL,
        502: ErrorCode.AI_UPSTREAM,
        503: ErrorCode.UNAVAILABLE,
    }
    return int(mapping.get(status_code, status_code * 100 + 1))


def _serialize_validation_errors(errors) -> list[dict]:
    result = []
    for item in errors:
        loc = item.get("loc", ())
        result.append(
            {
                "loc": [str(part) for part in loc],
                "msg": str(item.get("msg", "")),
                "type": str(item.get("type", "")),
            }
        )
    return result


def _register_exception_handlers(app: FastAPI) -> None:
    @app.exception_handler(AppError)
    async def app_error_handler(request: Request, exc: AppError):
        return error_response(
            request,
            code=exc.code,
            message=exc.message,
            http_status=exc.http_status,
            data=exc.data,
        )

    @app.exception_handler(RequestValidationError)
    async def validation_error_handler(request: Request, exc: RequestValidationError):
        return error_response(
            request,
            code=ErrorCode.VALIDATION,
            message="请求参数校验失败",
            http_status=422,
            data={"errors": _serialize_validation_errors(exc.errors())},
        )

    @app.exception_handler(StarletteHTTPException)
    async def http_error_handler(request: Request, exc: StarletteHTTPException):
        default_messages = {
            404: "资源不存在",
            405: "方法不允许",
            403: "禁止访问",
            413: "请求或文件过大",
        }
        message = default_messages.get(exc.status_code)
        if message is None:
            message = exc.detail if isinstance(exc.detail, str) else "请求失败"
        return error_response(
            request,
            code=_http_error_code(exc.status_code),
            message=message,
            http_status=exc.status_code,
        )


def create_app(settings: Settings | None = None) -> FastAPI:
    settings = settings or get_settings()
    configure_logging(settings)

    app = FastAPI(title="AI 智能题库", version=__version__)
    app.state.settings = settings

    _register_exception_handlers(app)
    app.add_middleware(RequestIDMiddleware)
    return app


app = create_app()
