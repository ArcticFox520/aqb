"""Application error types and stable business error codes."""
from __future__ import annotations

from enum import IntEnum
from typing import Any


class ErrorCode(IntEnum):
    SUCCESS = 0
    BAD_REQUEST = 40001
    FORBIDDEN = 40301
    NOT_FOUND = 40401
    METHOD_NOT_ALLOWED = 40501
    CONFLICT = 40901
    QUESTION_NOT_APPROVED = 40903
    GRADING_CONFIRMED = 40904
    MODEL_CAPABILITY = 40905
    PENDING_DRAFTS = 40906
    FILE_TOO_LARGE = 41301
    UNSUPPORTED_MEDIA = 41501
    VALIDATION = 42200
    RATE_LIMITED = 42901
    RATE_LIMITED_TOO_MANY = 42901
    INTERNAL = 50001
    AI_UPSTREAM = 50201
    UNAVAILABLE = 50301
    MAINTENANCE = 50302


class AppError(Exception):
    """An error that maps directly to the unified API envelope."""

    def __init__(
        self,
        message: str,
        *,
        code: int = ErrorCode.BAD_REQUEST,
        http_status: int = 400,
        data: Any = None,
    ) -> None:
        super().__init__(message)
        self.message = message
        self.code = int(code)
        self.http_status = int(http_status)
        self.data = data


class BusinessValidationError(AppError):
    def __init__(self, message: str = "请求参数无效", *, data: Any = None) -> None:
        super().__init__(message, code=ErrorCode.BAD_REQUEST, http_status=400, data=data)


class ForbiddenError(AppError):
    def __init__(self, message: str = "禁止访问", *, data: Any = None) -> None:
        super().__init__(message, code=ErrorCode.FORBIDDEN, http_status=403, data=data)


class NotFoundError(AppError):
    def __init__(self, message: str = "资源不存在", *, data: Any = None) -> None:
        super().__init__(message, code=ErrorCode.NOT_FOUND, http_status=404, data=data)


class ConflictError(AppError):
    def __init__(self, message: str = "当前状态不允许该操作", *, data: Any = None) -> None:
        super().__init__(message, code=ErrorCode.CONFLICT, http_status=409, data=data)


class FileTooLargeError(AppError):
    def __init__(self, message: str = "文件过大", *, data: Any = None) -> None:
        super().__init__(message, code=ErrorCode.FILE_TOO_LARGE, http_status=413, data=data)


class UnsupportedMediaError(AppError):
    def __init__(self, message: str = "不支持的文件类型", *, data: Any = None) -> None:
        super().__init__(message, code=ErrorCode.UNSUPPORTED_MEDIA, http_status=415, data=data)


class RateLimitedError(AppError):
    def __init__(self, message: str = "请求过于频繁，请稍后再试", *, data: Any = None) -> None:
        super().__init__(message, code=ErrorCode.RATE_LIMITED, http_status=429, data=data)


class AiUpstreamError(AppError):
    def __init__(self, message: str = "AI 服务请求失败", *, data: Any = None) -> None:
        super().__init__(message, code=ErrorCode.AI_UPSTREAM, http_status=502, data=data)


class UnavailableError(AppError):
    def __init__(self, message: str = "依赖服务不可用", *, data: Any = None) -> None:
        super().__init__(message, code=ErrorCode.UNAVAILABLE, http_status=503, data=data)


class MaintenanceError(AppError):
    def __init__(self, message: str = "系统维护中，请稍后再试", *, data: Any = None) -> None:
        super().__init__(message, code=ErrorCode.MAINTENANCE, http_status=503, data=data)


class RequestValidationFailed(AppError):
    def __init__(self, message: str = "请求参数校验失败", *, data: Any = None) -> None:
        super().__init__(message, code=ErrorCode.VALIDATION, http_status=422, data=data)
