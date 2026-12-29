import re

from app.core.config import Settings
from app.core.network import detect_lan_ip, resolve_bind_host


def test_resolve_explicit_and_auto(monkeypatch):
    s = Settings(_env_file=None, host="192.168.1.20")
    assert resolve_bind_host(s) == "192.168.1.20"

    monkeypatch.setattr("app.core.network.detect_lan_ip", lambda: "10.0.0.8")
    s2 = Settings(_env_file=None, host=None)
    assert resolve_bind_host(s2) == "10.0.0.8"
    s3 = Settings(_env_file=None, host="auto")
    assert resolve_bind_host(s3) == "10.0.0.8"
    assert resolve_bind_host(Settings(_env_file=None, host="0.0.0.0")) == "0.0.0.0"


def test_detect_lan_ip_returns_ipv4():
    ip = detect_lan_ip()
    assert re.fullmatch(r"\d+\.\d+\.\d+\.\d+", ip)
