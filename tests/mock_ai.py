#!/usr/bin/env python3
"""Mock OpenAI-compatible chat completions server used by the integration tests.

It speaks HTTPS with a self-signed certificate (the test server trusts it via
QB_CA_FILE) and returns deterministic structured answers for the prompts used
by qbank (text generation, derivation, fill-in grading, short-answer grading).
"""
import json
import re
import ssl
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

REQUESTS = []
LOCK = threading.Lock()


def make_question(qtype, idx):
    stem = f"模拟题目 {idx}（{qtype}）"
    if qtype == "single":
        return {
            "type": "single",
            "stem": stem,
            "options": ["选项甲", "选项乙", "选项丙"],
            "answer": {"choice": "A"},
            "explanation": "模拟解析",
            "knowledge_points": ["测试知识点"],
        }
    if qtype == "multi":
        return {
            "type": "multi",
            "stem": stem,
            "options": ["选项甲", "选项乙", "选项丙"],
            "answer": {"choices": ["A", "B"]},
            "explanation": "模拟解析",
            "knowledge_points": ["测试知识点"],
        }
    if qtype == "judge":
        return {
            "type": "judge",
            "stem": stem,
            "answer": {"value": True},
            "explanation": "模拟解析",
            "knowledge_points": ["测试知识点"],
        }
    if qtype == "fill":
        return {
            "type": "fill",
            "stem": stem + "，请填空：____ 和 ____",
            "answer": {"blanks": [["答案一", "同义词一"], ["答案二"]]},
            "explanation": "模拟解析",
            "knowledge_points": ["测试知识点"],
        }
    return {
        "type": "short",
        "stem": stem + "，请简要说明。",
        "answer": {"reference": "参考答案内容"},
        "explanation": "模拟解析",
        "knowledge_points": ["测试知识点"],
    }


def generate_items(prompt):
    m = re.search(r"生成\s*(\d+)\s*道题目", prompt)
    count = int(m.group(1)) if m else 3
    types_m = re.search(r"允许的题型:\s*([a-z,]+)", prompt)
    types = types_m.group(1).split(",") if types_m else ["single"]
    types = [t for t in types if t]
    items = [make_question(types[i % len(types)], i + 1) for i in range(count)]
    return json.dumps(items, ensure_ascii=False)


def derive_item(prompt):
    types_m = re.search(r"允许的题型:\s*([a-z,]+)", prompt)
    types = types_m.group(1).split(",") if types_m else ["single"]
    qtype = types[0] if types else "single"
    return json.dumps([make_question(qtype, 99)], ensure_ascii=False)


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):
        pass

    def _send(self, status, payload):
        data = json.dumps(payload, ensure_ascii=False).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        raw = self.rfile.read(length)
        try:
            body = json.loads(raw)
        except Exception:
            self._send(400, {"error": "bad json"})
            return
        prompt = ""
        for msg in body.get("messages", []):
            if msg.get("role") == "user":
                prompt = msg.get("content", "")
        with LOCK:
            REQUESTS.append(
                {
                    "path": self.path,
                    "authorization": self.headers.get("Authorization", ""),
                    "prompt": prompt,
                    "model": body.get("model"),
                }
            )
        if "FAIL_AI" in prompt:
            self._send(500, {"error": "mock failure"})
            return
        if "简答题评分" in prompt:
            bad = "BAD_ANSWER" in prompt
            content = json.dumps(
                {
                    "pass": not bad,
                    "reason": "模拟评分理由",
                    "reference_answer": "参考答案内容",
                },
                ensure_ascii=False,
            )
        elif "判断用户填空作答" in prompt:
            content = json.dumps({"matched": True, "reason": "模拟判分理由"}, ensure_ascii=False)
        elif "生成 1 道考查相似知识点" in prompt:
            content = derive_item(prompt)
        elif "请根据以下资料生成" in prompt:
            content = generate_items(prompt)
        else:
            content = "ok"
        if "SLOW_AI" in prompt:
            time.sleep(1.0)
        self._send(
            200,
            {
                "id": "chatcmpl-mock",
                "object": "chat.completion",
                "model": body.get("model", "mock"),
                "choices": [{"index": 0, "message": {"role": "assistant", "content": content}}],
            },
        )


def main():
    port = int(sys.argv[1])
    cert = sys.argv[2]
    key = sys.argv[3]
    server = ThreadingHTTPServer(("127.0.0.1", port), Handler)
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.load_cert_chain(cert, key)
    server.socket = ctx.wrap_socket(server.socket, server_side=True)
    print("mock-ai listening", port, flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
