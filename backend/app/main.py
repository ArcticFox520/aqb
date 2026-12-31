"""FastAPI application factory."""
from __future__ import annotations

import logging
from contextlib import asynccontextmanager
from pathlib import Path

from alembic import command
from alembic.config import Config
from fastapi import FastAPI, Request
from fastapi.exceptions import RequestValidationError
from fastapi.responses import FileResponse
from fastapi.staticfiles import StaticFiles
from sqlalchemy import inspect
from starlette.exceptions import HTTPException as StarletteHTTPException

from app import __version__
from app.api.v1 import api_router
from app.core.config import Settings, get_settings
from app.core.errors import AppError, ErrorCode
from app.core.logging import configure_logging
from app.core.middleware import (
    BodySizeLimitMiddleware,
    CidrAllowlistMiddleware,
    MaintenanceMiddleware,
    OriginCorsMiddleware,
    RateLimitMiddleware,
    RequestIDMiddleware,
    SecurityHeadersMiddleware,
)
from app.core.responses import error_response
from app.core.settings_cache import SettingsCache
from app.db.engine import create_db_engine, create_session_factory, session_scope
from app.db.seed import seed_default_settings

logger = logging.getLogger("aqb.main")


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
        if exc.status_code == 404 and request.method == "GET" and not request.url.path.startswith("/api"):
            settings = getattr(request.app.state, "settings", None)
            if settings is not None and not Path(request.url.path).suffix:
                index_file = settings.frontend_path / "index.html"
                if index_file.is_file():
                    return FileResponse(index_file)
        return error_response(
            request,
            code=_http_error_code(exc.status_code),
            message=message,
            http_status=exc.status_code,
        )


def _run_migrations(settings: Settings) -> None:
    config = Config(str(settings.alembic_config_path))
    config.attributes["sqlalchemy_url"] = settings.sqlalchemy_url
    command.upgrade(config, "head")


def _schema_ready(engine) -> bool:
    tables = set(inspect(engine).get_table_names())
    return {"app_settings", "questions"} <= tables


def _add_frontend(app: FastAPI, settings: Settings) -> None:
    frontend = settings.frontend_path
    index_file = frontend / "index.html"
    if not frontend.is_dir() or not index_file.is_file():
        return

    for name in ("css", "js", "assets"):
        directory = frontend / name
        if directory.is_dir():
            app.mount(
                f"/{name}",
                StaticFiles(directory=str(directory)),
                name=f"frontend-{name}",
            )

    @app.get("/", include_in_schema=False)
    def frontend_index():
        return FileResponse(index_file)


def _lifespan(settings: Settings):
    @asynccontextmanager
    async def lifespan(app: FastAPI):
        settings.ensure_data_dirs()
        from app.services.maintenance import leave_maintenance

        leave_maintenance(settings)
        if settings.auto_migrate:
            _run_migrations(settings)
        engine = create_db_engine(settings)
        session_factory = create_session_factory(engine)
        app.state.engine = engine
        app.state.session_factory = session_factory
        schema_ready = _schema_ready(engine)
        app.state.schema_ready = schema_ready
        if schema_ready:
            with session_scope(session_factory) as session:
                seed_default_settings(session)
            app.state.settings_cache = SettingsCache(session_factory)
        else:
            app.state.settings_cache = None
            logger.warning("database schema is not initialized; run alembic upgrade head")
        try:
            yield
        finally:
            app.state.settings_cache = None
            engine.dispose()

    return lifespan


def create_app(settings: Settings | None = None) -> FastAPI:
    settings = settings or get_settings()
    configure_logging(settings)

    app = FastAPI(
        title="AI 智能题库",
        version=__version__,
        lifespan=_lifespan(settings),
    )
    app.state.settings = settings
    app.state.schema_ready = False
    app.state.settings_cache = None

    _register_exception_handlers(app)
    cache_getter = lambda: getattr(app.state, "settings_cache", None)
    app.add_middleware(BodySizeLimitMiddleware, cache_getter=cache_getter)
    app.add_middleware(RateLimitMiddleware, cache_getter=cache_getter)
    app.add_middleware(CidrAllowlistMiddleware, cache_getter=cache_getter)
    app.add_middleware(OriginCorsMiddleware, cache_getter=cache_getter)
    app.add_middleware(MaintenanceMiddleware, settings=settings)
    app.add_middleware(RequestIDMiddleware)
    app.add_middleware(SecurityHeadersMiddleware)
    app.include_router(api_router)
    _add_frontend(app, settings)
    return app


app = create_app()
