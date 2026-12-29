import json
import os
import socket
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
BACKEND = ROOT / "backend"


def _free_port():
    sock = socket.socket()
    sock.bind(("127.0.0.1", 0))
    port = sock.getsockname()[1]
    sock.close()
    return port


def test_server_and_worker_start(tmp_path):
    port = _free_port()
    env = os.environ.copy()
    env.update(
        {
            "AQB_DATA_DIR": str(tmp_path / "data"),
            "AQB_AUTO_MIGRATE": "true",
            "AQB_LOG_LEVEL": "WARNING",
        }
    )
    process = subprocess.Popen(
        [
            sys.executable,
            "-m",
            "app.run",
            "--host",
            "127.0.0.1",
            "--port",
            str(port),
        ],
        cwd=str(BACKEND),
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    body = None
    try:
        deadline = time.time() + 40
        while time.time() < deadline:
            if process.poll() is not None:
                pytest.fail(f"server exited early with code {process.returncode}")
            try:
                with urllib.request.urlopen(
                    f"http://127.0.0.1:{port}/api/v1/system/health", timeout=2
                ) as response:
                    body = json.loads(response.read().decode("utf-8"))
                    if body["data"]["checks"]["worker"]["ok"]:
                        break
            except Exception:
                pass
            time.sleep(0.5)
        else:
            pytest.fail("server and worker did not become healthy in time")
        assert body is not None
        assert body["code"] == 0
        assert body["data"]["checks"]["worker"]["ok"] is True
    finally:
        if process.poll() is None:
            subprocess.run(
                ["taskkill", "/PID", str(process.pid), "/T", "/F"],
                check=False,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
