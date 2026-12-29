"""LAN address detection used by the launcher."""
from __future__ import annotations

import ipaddress
import socket

from app.core.config import Settings


def _usable_private(address: str) -> bool:
    try:
        ip = ipaddress.ip_address(address)
    except ValueError:
        return False
    return (
        ip.version == 4
        and ip.is_private
        and not ip.is_loopback
        and not ip.is_link_local
        and not ip.is_unspecified
    )


def detect_lan_ip() -> str:
    probe = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    try:
        probe.connect(("8.8.8.8", 80))
        candidate = probe.getsockname()[0]
        if _usable_private(candidate):
            return candidate
    except OSError:
        pass
    finally:
        probe.close()

    try:
        for info in socket.getaddrinfo(socket.gethostname(), None, socket.AF_INET, socket.SOCK_STREAM):
            candidate = info[4][0]
            if _usable_private(candidate):
                return candidate
    except OSError:
        pass
    return "127.0.0.1"


def resolve_bind_host(settings: Settings) -> str:
    if settings.host and settings.host.strip().lower() != "auto":
        return settings.host.strip()
    return detect_lan_ip()
