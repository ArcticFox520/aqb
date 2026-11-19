#!/usr/bin/env python3
"""SQLite WAL concurrency test for qbank.

Starts a private server instance, creates a bank with questions and hammers the
practice-submit endpoint from several threads (multiple users).  Verifies that:

  * every request succeeds (no SQLITE_BUSY leaks to clients),
  * exactly one attempt row exists per client submission id,
  * wrong-book entries stay unique per (user, question).

Run: python3 tests/concurrency.py [threads] [requests-per-thread]
"""
import json
import os
import random
import shutil
import socket
import sqlite3
import subprocess
import sys
import threading
import time
import http.client

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = os.environ.get("QB_BIN") or os.path.join(ROOT, "build", "qbank")
TMP = os.path.join(ROOT, "tests", "tmp")
THREADS = int(sys.argv[1]) if len(sys.argv) > 1 else 8
PER_THREAD = int(sys.argv[2]) if len(sys.argv) > 2 else 60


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
        conn.close()
        try:
            payload = json.loads(raw)
        except Exception:
            payload = None
        if payload and isinstance(payload, dict) and isinstance(payload.get("data"), dict):
            token = payload["data"].get("csrf_token")
            if token:
                self.csrf = token
        return status, payload

    def req(self, method, path, body=None):
        status, payload = self.raw(method, path, body)
        if status >= 400:
            raise RuntimeError(f"HTTP {status}: {payload}")
        return payload["data"]


def main():
    os.makedirs(TMP, exist_ok=True)
    work = os.path.join(TMP, f"conc-{random.randint(100000, 999999)}")
    os.makedirs(work)
    port = free_port()
    data = os.path.join(work, "data")
    env = dict(os.environ)
    env.update({
        "QB_PORT": str(port),
        "QB_DATA_DIR": data,
        "QB_WEB_DIR": os.path.join(ROOT, "web"),
        "QB_ADMIN_USER": "admin",
        "QB_ADMIN_PASSWORD": "admin12345",
    })
    log = open(os.path.join(work, "server.log"), "w")
    proc = subprocess.Popen([BIN, "serve"], env=env, stdout=log, stderr=subprocess.STDOUT)
    if not wait_port(port):
        proc.kill()
        print(open(os.path.join(work, "server.log")).read())
        sys.exit(1)
    try:
        admin = Client(port)
        admin.req("POST", "/api/auth/login", {"username": "admin", "password": "admin12345"})
        users = []
        for i in range(THREADS):
            name = f"user{i}"
            admin.req("POST", "/api/admin/users", {"username": name, "password": "password123", "role": "user"})
            c = Client(port)
            c.req("POST", "/api/auth/login", {"username": name, "password": "password123"})
            users.append(c)
        bank_ids = []
        question_sets = []
        for c in users:
            bank = c.req("POST", "/api/banks", {"name": "并发题库", "description": "concurrency"})
            bank_ids.append(bank["id"])
            qids = []
            for i in range(20):
                q = c.req("POST", f"/api/banks/{bank['id']}/questions", {
                    "type": "single",
                    "stem": f"并发题 {i}",
                    "options": ["甲", "乙", "丙"],
                    "answer": {"choice": "A"},
                    "explanation": "e",
                })
                qids.append(q["id"])
            question_sets.append(qids)
        sessions = {}
        for idx, c in enumerate(users):
            sessions[idx] = c.req("POST", "/api/practice/sessions", {"bank_id": bank_ids[idx]})["id"]

        errors = []
        lock = threading.Lock()
        counters = {"ok": 0}

        def worker(idx):
            c = users[idx]
            sid = sessions[idx]
            for n in range(PER_THREAD):
                qid = question_sets[idx][n % len(question_sets[idx])]
                choice = "A" if n % 3 else "B"
                body = {
                    "session_id": sid,
                    "question_id": qid,
                    "answer": {"choice": choice},
                    "client_submission_id": f"u{idx}-{n}",
                }
                try:
                    c.req("POST", "/api/practice/submit", body)
                    with lock:
                        counters["ok"] += 1
                except Exception as e:  # noqa: BLE001
                    with lock:
                        errors.append(str(e))

        start = time.time()
        threads = [threading.Thread(target=worker, args=(i,)) for i in range(THREADS)]
        for t in threads:
            t.start()
        for t in threads:
            t.join()
        elapsed = time.time() - start

        db = sqlite3.connect(os.path.join(data, "qbank.db"))
        attempts = db.execute("SELECT COUNT(*) FROM attempts").fetchone()[0]
        dupes = db.execute(
            "SELECT COUNT(*) FROM (SELECT user_id, client_submission_id, COUNT(*) c"
            " FROM attempts WHERE client_submission_id IS NOT NULL"
            " GROUP BY user_id, client_submission_id HAVING c > 1)"
        ).fetchone()[0]
        wrong_dupes = db.execute(
            "SELECT COUNT(*) FROM (SELECT user_id, question_id, COUNT(*) c FROM wrong_entries"
            " GROUP BY user_id, question_id HAVING c > 1)"
        ).fetchone()[0]
        journal = db.execute("PRAGMA journal_mode").fetchone()[0]
        db.close()

        expected = THREADS * PER_THREAD
        print(f"threads={THREADS} per_thread={PER_THREAD} elapsed={elapsed:.2f}s "
              f"throughput={expected/elapsed:.1f} req/s")
        print(f"attempts={attempts} expected={expected} duplicates={dupes} "
              f"wrong_duplicate_groups={wrong_dupes} journal={journal} errors={len(errors)}")
        ok = True
        if errors:
            print("first errors:", errors[:5])
            ok = False
        if attempts != expected:
            ok = False
        if dupes or wrong_dupes:
            ok = False
        if journal.lower() != "wal":
            ok = False
        print("RESULT:", "PASS" if ok else "FAIL")
        sys.exit(0 if ok else 1)
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()
        log.close()
        if os.environ.get("QB_KEEP_TEST_DATA") != "1":
            shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
