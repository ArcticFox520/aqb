"""Application logging configuration with request-id context."""
from __future__ import annotations

import logging
import sys
from contextvars import ContextVar
from logging.handlers import RotatingFileHandler

from app.core.config import Settings

request_id_var: ContextVar[str] = ContextVar("request_id", default="-")

_LOGGER_NAME = "aqb"
_LOG_FORMAT = "%(asctime)s %(levelname)s %(name)s request_id=%(request_id)s %(message)s"
_LOG_DATE_FORMAT = "%Y-%m-%dT%H:%M:%S%z"


class RequestIdFilter(logging.Filter):
    def filter(self, record: logging.LogRecord) -> bool:
        record.request_id = request_id_var.get("-")
        return True


def configure_logging(settings: Settings) -> logging.Logger:
    """Configure the `aqb` logger; safe to call repeatedly (reconfigures)."""
    logger = logging.getLogger(_LOGGER_NAME)
    logger.setLevel(settings.log_level.upper())
    logger.propagate = False

    for handler in list(logger.handlers):
        if getattr(handler, "_aqb_handler", False):
            logger.removeHandler(handler)
            handler.close()

    formatter = logging.Formatter(_LOG_FORMAT, datefmt=_LOG_DATE_FORMAT)
    settings.logs_dir.mkdir(parents=True, exist_ok=True)

    file_handler = RotatingFileHandler(
        settings.logs_dir / "app.log",
        maxBytes=5_000_000,
        backupCount=5,
        encoding="utf-8",
    )
    file_handler.setFormatter(formatter)
    file_handler.addFilter(RequestIdFilter())
    file_handler._aqb_handler = True  # type: ignore[attr-defined]

    console_handler = logging.StreamHandler(sys.stderr)
    console_handler.setFormatter(formatter)
    console_handler.addFilter(RequestIdFilter())
    console_handler._aqb_handler = True  # type: ignore[attr-defined]

    logger.addHandler(file_handler)
    logger.addHandler(console_handler)
    return logger
