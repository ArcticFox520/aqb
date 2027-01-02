#!/usr/bin/env python3
"""Portable-mode end-to-end smoke for the Linux package.

Runs the packaged server in portable mode (portable.flag next to the binary),
exercises core content/practice/statistics/backup-restore flows, verifies data
root separation, then verifies the default (non-portable) data root mode.
"""

import argparse
import base64
import json
import os
import shutil
import signal
import socket
import sqlite3
import subprocess
import sys
import time
from pathlib import Path

import requests

EXPECTED_VERSION = "1.0.0"


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


class Server:
    def __init__(self, binary, port, log_path, data_dir=None, env=None, web_dir=None):
        self.binary = Path(binary)
        self.port = port
        self.log_path = Path(log_path)
        self.log_handle = open(self.log_path, "wb")
        self.base = f"http://127.0.0.1:{port}/api/v1"
        cmd = [str(self.binary), "--host", "127.0.0.1", "--port", str(port)]
        if data_dir is not None:
            cmd += ["--data-dir", str(data_dir)]
        if web_dir is not None:
            cmd += ["--web-dir", str(web_dir)]
        full_env = os.environ.copy()
        if env:
            full_env.update(env)
        self.proc = subprocess.Popen(
            cmd,
            stdout=self.log_handle,
            stderr=subprocess.STDOUT,
            env=full_env,
        )
        self._wait_ready()

    def _wait_ready(self):
        deadline = time.time() + 20
        while time.time() < deadline:
            if self.proc.poll() is not None:
                raise AssertionError(
                    f"server exited early rc={self.proc.returncode}: {self.read_log()}"
                )
            try:
                response = requests.get(self.base + "/health", timeout=0.5)
                if response.status_code == 200:
                    return
            except requests.RequestException:
                pass
            time.sleep(0.1)
        raise AssertionError(f"server not ready: {self.read_log()}")

    def read_log(self):
        if not self.log_handle.closed:
            self.log_handle.flush()
        return self.log_path.read_text(errors="replace")

    def stop(self):
        if self.proc.poll() is None:
            self.proc.send_signal(signal.SIGTERM)
            try:
                self.proc.wait(timeout=20)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait(timeout=5)
                raise AssertionError("server did not stop gracefully")
        if not self.log_handle.closed:
            self.log_handle.close()
        assert self.proc.returncode == 0, (
            f"server exit code {self.proc.returncode}\n{self.read_log()}"
        )


def envelope(response, expect=(200,)):
    assert response.status_code in expect, (
        f"{response.request.method} {response.url} -> {response.status_code}: {response.text[:2000]}"
    )
    payload = response.json()
    assert payload.get("code") == 0, payload
    return payload["data"]


def call(base, method, path, body=None, params=None, idempotency=None, expect=(200,)):
    headers = {}
    if idempotency:
        headers["Idempotency-Key"] = idempotency
    response = requests.request(
        method, base + path, json=body, params=params, headers=headers, timeout=30
    )
    return envelope(response, expect)


def b64_json(value):
    return base64.b64encode(json.dumps(value, ensure_ascii=False).encode()).decode()


def poll_job(base, job_id, timeout=30):
    deadline = time.time() + timeout
    while time.time() < deadline:
        job = call(base, "GET", f"/jobs/{job_id}")
        if job["status"] in ("succeeded", "partial", "failed", "cancelled"):
            return job
        time.sleep(0.15)
    raise AssertionError(f"job {job_id} did not finish")


def check_core_flow(base, pkg):
    health = call(base, "GET", "/health")
    assert health["status"] == "ok" and health["version"] == EXPECTED_VERSION, health
    info = call(base, "GET", "/info")
    assert info["name"] == "AQB Next" and info["version"] == EXPECTED_VERSION, info
    settings = call(base, "GET", "/settings")
    assert settings["read_only"]["entry_mode"] == "server"
    assert settings["read_only"]["schema_version"] == 20270101000007

    bank = call(base, "POST", "/question-banks", {"name": "Portable Bank"}, expect=(201,))
    bank_id = bank["id"]
    rows = [
        {
            "type": "single_choice",
            "stem": "Portable correct question",
            "options": [{"key": "A", "text": "Alpha"}, {"key": "B", "text": "Beta"}],
            "answer_json": "A",
        },
        {
            "type": "true_false",
            "stem": "Portable wrong question",
            "answer_json": True,
        },
    ]
    job = call(base, "POST", "/questions/import-jobs", {
        "bank_id": bank_id,
        "filename": "portable.json",
        "content_base64": b64_json(rows),
    })
    done = poll_job(base, job["id"])
    assert done["status"] == "succeeded" and done["result"]["imported"] == 2, done
    questions = call(base, "GET", "/questions", params={"bank_id": bank_id, "page": 1, "page_size": 20})
    assert questions["total"] == 2, questions
    by_stem = {item["stem"]: item for item in questions["items"]}
    q1 = by_stem["Portable correct question"]["id"]
    q2 = by_stem["Portable wrong question"]["id"]

    session = call(base, "POST", "/practice/sessions", {
        "mode": "custom",
        "bank_id": bank_id,
        "count": 2,
        "question_ids": [q1, q2],
        "title": "Portable Core",
    }, idempotency="portable-create")
    session_id = session["session"]["id"]
    assert session["created"] is True
    call(base, "POST", f"/practice/sessions/{session_id}/answers", {
        "question_id": q1,
        "answer_mode": "text",
        "answer_text": None,
        "answer_json": "A",
        "time_spent_ms": 1000,
    })
    call(base, "POST", f"/practice/sessions/{session_id}/answers", {
        "question_id": q2,
        "answer_mode": "text",
        "answer_text": None,
        "answer_json": False,
        "time_spent_ms": 1000,
    })
    submitted = call(base, "POST", f"/practice/sessions/{session_id}/submit", {
        "question_ids": [q1, q2],
    }, idempotency="portable-submit")
    statuses = {item["question_id"]: item["grading_status"] for item in submitted["submitted"]}
    assert statuses == {q1: "confirmed", q2: "confirmed"}, submitted
    assert submitted["summary"]["submitted_count"] == 2
    mistakes = call(base, "GET", "/mistakes", params={"page": 1, "page_size": 20})
    assert mistakes["total"] >= 1, mistakes
    reviews = call(base, "GET", "/reviews/summary")
    assert isinstance(reviews["due_now"], int)
    overview = call(base, "GET", "/statistics/overview")
    assert overview["answer_count"] == 2 and overview["correct_count"] == 1, overview

    # Settings + backup with pre-restore state marker.
    entry = next(e for e in settings["entries"] if e["key"] == "backup.retention_count")
    updated = call(base, "PUT", "/settings/backup.retention_count", {
        "value": 25,
        "expected_version": entry["version"],
    })
    assert updated["value"] == 25
    backup = call(base, "POST", "/backups", {"note": "portable-smoke", "include_uploads": True})
    assert backup["status"] == "succeeded" and backup["note"] == "portable-smoke"
    backup_id = backup["id"]

    # Post-backup mutation that restore must discard.
    call(base, "PUT", "/settings/backup.retention_count", {
        "value": 30,
        "expected_version": 1,
    })
    call(base, "POST", "/question-banks", {"name": "After Backup Bank"}, expect=(201,))

    prepared = call(base, "POST", f"/backups/{backup_id}/restore")
    assert prepared["restart_required"] is True and prepared["pre_restore_backup_id"]
    return {
        "bank_id": bank_id,
        "question_count": 2,
        "backup_id": backup_id,
    }


def verify_restored(base, state):
    status = call(base, "GET", "/backups/restore/status")
    assert status["phase"] == "completed" and status["restart_required"] is False, status
    settings = call(base, "GET", "/settings")
    entry = next(e for e in settings["entries"] if e["key"] == "backup.retention_count")
    assert entry["value"] == 25 and entry["version"] == 1, entry
    banks = call(base, "GET", "/question-banks", params={"page": 1, "page_size": 50})
    assert [bank["name"] for bank in banks["items"]] == ["Portable Bank"], banks
    questions = call(base, "GET", "/questions", params={
        "bank_id": state["bank_id"], "page": 1, "page_size": 20
    })
    assert questions["total"] == state["question_count"], questions
    overview = call(base, "GET", "/statistics/overview")
    assert overview["answer_count"] == 2 and overview["correct_count"] == 1, overview
    mistakes = call(base, "GET", "/mistakes", params={"page": 1, "page_size": 20})
    assert mistakes["total"] >= 1
    return {
        "restore_phase": status["phase"],
        "retention_count": entry["value"],
        "bank_names": [bank["name"] for bank in banks["items"]],
        "question_total": questions["total"],
        "answer_count": overview["answer_count"],
    }


def sqlite_checks(db_path):
    connection = sqlite3.connect(db_path)
    integrity = connection.execute("PRAGMA integrity_check").fetchone()[0]
    foreign_keys = connection.execute("PRAGMA foreign_key_check").fetchall()
    connection.close()
    assert integrity == "ok", integrity
    assert foreign_keys == [], foreign_keys


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--pkg", required=True)
    parser.add_argument("--work", required=True)
    args = parser.parse_args()
    pkg = Path(args.pkg).resolve()
    work = Path(args.work).resolve()
    work.mkdir(parents=True, exist_ok=True)

    summary = {"checks": []}
    portable_xdg = work / "xdg-portable"
    portable_env = {"XDG_DATA_HOME": str(portable_xdg)}
    web_dir = pkg / "web"
    port = free_port()
    server = Server(
        pkg / "aqb-server",
        port,
        work / "server-portable-1.log",
        env=portable_env,
        web_dir=web_dir,
    )
    try:
        state = check_core_flow(server.base, pkg)
    finally:
        # restore prepare triggers automatic graceful shutdown
        deadline = time.time() + 20
        while server.proc.poll() is None and time.time() < deadline:
            time.sleep(0.1)
        assert server.proc.poll() is not None, "restore prepare did not stop server"
        server.stop()

    portable_root = pkg / "aqb-data" / "server"
    portable_db = portable_root / "data" / "aqb.db"
    assert portable_db.is_file(), "portable server DB was not created next to executable"
    assert not (portable_xdg / "aqb-next" / "data" / "aqb.db").exists(), (
        "portable mode wrote the system default server data root"
    )
    assert not (pkg / "aqb-data" / "desktop").exists(), (
        "server must not create the desktop portable root"
    )
    sqlite_checks(portable_db)
    summary["checks"].append("portable server root and core flow")

    port2 = free_port()
    server2 = Server(
        pkg / "aqb-server",
        port2,
        work / "server-portable-2.log",
        env=portable_env,
        web_dir=web_dir,
    )
    try:
        summary["restore"] = verify_restored(server2.base, state)
    finally:
        server2.stop()
    assert server2.proc.returncode == 0
    sqlite_checks(portable_db)
    summary["checks"].append("restore restart and data snapshot")

    # Default (non-portable) mode: use a binary dir without portable.flag.
    default_bin = work / "default-bin"
    default_bin.mkdir(parents=True, exist_ok=True)
    shutil.copy2(pkg / "aqb-server", default_bin / "aqb-server")
    default_xdg = work / "xdg-default"
    port3 = free_port()
    default_env = {"XDG_DATA_HOME": str(default_xdg)}
    default_server = Server(
        default_bin / "aqb-server",
        port3,
        work / "server-default.log",
        env=default_env,
        web_dir=web_dir,
    )
    try:
        health = call(default_server.base, "GET", "/health")
        assert health["version"] == EXPECTED_VERSION, health
    finally:
        default_server.stop()
    default_db = default_xdg / "aqb-next" / "data" / "aqb.db"
    assert default_db.is_file(), "default mode did not use the platform data root"
    assert not (default_bin / "aqb-data").exists(), (
        "non-portable mode unexpectedly created a portable root"
    )
    shutil.rmtree(default_bin)
    assert default_db.is_file(), "removing the binary directory deleted default user data"
    summary["checks"].append("default data root survives portable/binary directory removal")

    print(json.dumps(summary, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
