"""A tiny local OpenAI-compatible server for worker/integration tests."""
from __future__ import annotations

import json
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any, Callable


class FakeOpenAI:
    def __init__(self, responder: Callable[[dict[str, Any]], dict[str, Any] | tuple[int, dict[str, Any]]] | None = None):
        self.responder = responder or (lambda payload: _success("OK"))
        self.requests: list[dict[str, Any]] = []
        outer = self

        class Handler(BaseHTTPRequestHandler):
            def _send(self, status: int, body: dict[str, Any]) -> None:
                raw = json.dumps(body, ensure_ascii=False).encode("utf-8")
                self.send_response(status)
                self.send_header("Content-Type", "application/json; charset=utf-8")
                self.send_header("Content-Length", str(len(raw)))
                self.end_headers()
                self.wfile.write(raw)

            def do_GET(self) -> None:  # noqa: N802
                outer.requests.append(
                    {"method": "GET", "path": self.path, "payload": None}
                )
                if self.path.endswith("/models"):
                    self._send(200, {"data": [{"id": "fake-model"}]})
                else:
                    self._send(404, {"error": {"message": "not found"}})

            def do_POST(self) -> None:  # noqa: N802
                length = int(self.headers.get("Content-Length", "0") or 0)
                raw = self.rfile.read(length)
                try:
                    payload = json.loads(raw.decode("utf-8"))
                except (UnicodeDecodeError, json.JSONDecodeError):
                    self._send(400, {"error": {"message": "invalid json"}})
                    return
                outer.requests.append(
                    {
                        "method": "POST",
                        "path": self.path,
                        "payload": payload,
                        "authorization": self.headers.get("Authorization"),
                    }
                )
                if not self.path.endswith("/chat/completions"):
                    self._send(404, {"error": {"message": "not found"}})
                    return
                try:
                    result = outer.responder(payload)
                except Exception as exc:  # pragma: no cover - defensive
                    self._send(500, {"error": {"message": str(exc)}})
                    return
                if isinstance(result, tuple):
                    status, body = result
                else:
                    status, body = 200, result
                self._send(status, body)

            def log_message(self, format: str, *args: Any) -> None:  # noqa: A003
                return

        self.httpd = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.thread = threading.Thread(target=self.httpd.serve_forever, daemon=True)

    @property
    def base_url(self) -> str:
        host, port = self.httpd.server_address[:2]
        return f"http://{host}:{port}/v1"

    def start(self) -> None:
        self.thread.start()

    def stop(self) -> None:
        self.httpd.shutdown()
        self.httpd.server_close()
        self.thread.join(timeout=5)

    def __enter__(self) -> "FakeOpenAI":
        self.start()
        return self

    def __exit__(self, *args: Any) -> None:
        self.stop()


def _success(content: str, *, usage: dict[str, int] | None = None) -> dict[str, Any]:
    return {
        "id": "fake-response",
        "choices": [
            {"message": {"role": "assistant", "content": content}}
        ],
        "usage": usage or {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15},
    }


def json_content(payload: dict[str, Any]) -> dict[str, Any]:
    return _success(json.dumps(payload, ensure_ascii=False))
