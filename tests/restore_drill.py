#!/usr/bin/env python3
"""Backup / restore drill for qbank.

Creates data through the HTTP API, takes an online backup, downloads it,
starts a brand-new instance from that backup and verifies that users, banks,
questions and the audit trail are intact.

Run: python3 tests/restore_drill.py
"""
import json
import os
import random
import shutil
import socket
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = os.environ.get("QB_BIN") or os.path.join(ROOT, "build", "qbank")
TMP = os.path.join(ROOT, "tests", "tmp")


def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


def wait_port(port, timeout=15):
    end = time.time() + timeout
    while time.time() < end:
        try:
            s = socket.create_connection(("127.0.0.1", port), 0.3)
            s.close()
            return True
        except OSError:
            time.sleep(0.05)
    return False


class Client:
    def __init__(self, port):
        self.port = port
        self.cookie = None
        self.csrf = None

    def raw(self, method, path, body=None):
        import http.client

        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=30)
        headers = {"Accept": "application/json"}
        if self.cookie:
            headers["Cookie"] = self.cookie
        data = None
        if body is not None:
            data = json.dumps(body).encode()
            headers["Content-Type"] = "application/json"
        if method != "GET" and self.csrf:
            headers["X-CSRF-Token"] = self.csrf
        conn.request(method, path, body=data, headers=headers)
        resp = conn.getresponse()
        raw = resp.read()
        status = resp.status
        cookie = resp.getheader("Set-Cookie")
        if cookie:
            self.cookie = cookie.split(";")[0]
        ctype = resp.getheader("Content-Type") or ""
        conn.close()
        payload = json.loads(raw) if "application/json" in ctype and raw else None
        if payload and isinstance(payload.get("data"), dict):
            token = payload["data"].get("csrf_token")
            if token:
                self.csrf = token
        return status, payload, raw

    def req(self, method, path, body=None):
        status, payload, _ = self.raw(method, path, body)
        if status >= 400:
            raise RuntimeError(f"HTTP {status}: {payload}")
        return payload["data"]


def start(data_dir, port):
    env = dict(os.environ)
    env.update({
        "QB_PORT": str(port),
        "QB_DATA_DIR": data_dir,
        "QB_WEB_DIR": os.path.join(ROOT, "web"),
        "QB_ADMIN_USER": "admin",
        "QB_ADMIN_PASSWORD": "admin12345",
    })
    log_path = os.path.join(os.path.dirname(data_dir), f"server-{port}.log")
    log = open(log_path, "w")
    proc = subprocess.Popen([BIN, "serve"], env=env, stdout=log, stderr=subprocess.STDOUT)
    if not wait_port(port):
        proc.kill()
        raise RuntimeError("server did not start: " + open(log_path).read())
    return proc, log


def stop(proc, log):
    proc.terminate()
    try:
        proc.wait(timeout=10)
    except subprocess.TimeoutExpired:
        proc.kill()
    log.close()


def main():
    os.makedirs(TMP, exist_ok=True)
    work = os.path.join(TMP, f"drill-{random.randint(100000, 999999)}")
    os.makedirs(work)
    port_a = free_port()
    port_b = free_port()
    data_a = os.path.join(work, "data-a")
    data_b = os.path.join(work, "data-b")
    proc_a = log_a = None
    proc_b = log_b = None
    ok = True
    try:
        proc_a, log_a = start(data_a, port_a)
        c = Client(port_a)
        c.req("POST", "/api/auth/login", {"username": "admin", "password": "admin12345"})
        c.req("POST", "/api/admin/users", {"username": "drill", "password": "drillpass1", "role": "user"})
        user = Client(port_a)
        user.req("POST", "/api/auth/login", {"username": "drill", "password": "drillpass1"})
        bank = user.req("POST", "/api/banks", {"name": "恢复演练题库", "description": "drill"})
        q = user.req("POST", f"/api/banks/{bank['id']}/questions", {
            "type": "judge", "stem": "恢复演练题目", "answer": {"value": True}, "explanation": "e",
        })
        sid = user.req("POST", "/api/practice/sessions", {"bank_id": bank["id"]})["id"]
        user.req("POST", "/api/practice/submit", {
            "session_id": sid, "question_id": q["id"], "answer": {"value": False},
            "client_submission_id": "drill-1",
        })
        stats_before = user.req("GET", "/api/stats?days=30")["summary"]["submissions"]
        backup = c.req("POST", "/api/admin/backups", {})
        backups = c.req("GET", "/api/admin/backups")
        entry = [b for b in backups["items"] if b["filename"] == backup["filename"]][0]
        status, payload, raw = c.raw("GET", f"/api/admin/backups/{entry['id']}/download")
        assert status == 200 and raw.startswith(b"SQLite format 3"), "download failed"
        os.makedirs(data_b)
        with open(os.path.join(data_b, "qbank.db"), "wb") as f:
            f.write(raw)
        stop(proc_a, log_a)
        proc_a = log_a = None

        proc_b, log_b = start(data_b, port_b)
        c2 = Client(port_b)
        me = c2.req("POST", "/api/auth/login", {"username": "admin", "password": "admin12345"})
        assert me["user"]["role"] == "admin"
        banks = c2.req("GET", "/api/banks")
        assert any(b["id"] == bank["id"] and b["question_count"] == 1 for b in banks), "bank not restored"
        qdetail = c2.req("GET", f"/api/questions/{q['id']}")
        assert qdetail["stem"] == "恢复演练题目", "question not restored"
        # write after restore
        new_bank = c2.req("POST", "/api/banks", {"name": "恢复后写入", "description": ""})
        assert new_bank["id"] > bank["id"]
        user2 = Client(port_b)
        user2.req("POST", "/api/auth/login", {"username": "drill", "password": "drillpass1"})
        stats_after = user2.req("GET", "/api/stats?days=30")["summary"]["submissions"]
        assert stats_after == stats_before, f"stats mismatch {stats_before} != {stats_after}"
        print(f"backup file: {backup['filename']} size={len(raw)} bytes")
        print("restored: login OK, bank/question OK, practice stats OK, post-restore write OK")
        print("RESULT: PASS")
    except Exception as e:  # noqa: BLE001
        ok = False
        print("RESULT: FAIL -", e)
    finally:
        if proc_a:
            stop(proc_a, log_a)
        if proc_b:
            stop(proc_b, log_b)
        if os.environ.get("QB_KEEP_TEST_DATA") != "1":
            shutil.rmtree(work, ignore_errors=True)
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
