#!/usr/bin/env python3
"""End-to-end API tests for qbank.

Run with:  python3 tests/test_api.py            (from the repository root)
The suite starts a private server instance and a mock OpenAI-compatible HTTPS
endpoint, then exercises authentication, permissions, grading rules, wrong-book
mastery, exams, AI generation, appeals, statistics, admin and security rules.
"""
import base64
import http.client
import json
import os
import random
import shutil
import socket
import sqlite3
import ssl
import subprocess
import sys
import time
import unittest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = os.environ.get("QB_BIN") or os.path.join(ROOT, "build", "qbank")
WEB = os.path.join(ROOT, "web")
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
            time.sleep(0.1)
    return False


class ApiError(Exception):
    def __init__(self, status, payload):
        self.status = status
        self.payload = payload
        super().__init__(f"HTTP {status}: {payload}")


class Client:
    def __init__(self, port):
        self.port = port
        self.cookie = None
        self.csrf = None

    def raw(self, method, path, body=None, headers=None, form=None):
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=30)
        hdrs = {"Accept": "application/json"}
        if headers:
            hdrs.update(headers)
        if self.cookie:
            hdrs["Cookie"] = self.cookie
        data = None
        if body is not None:
            data = json.dumps(body).encode()
            hdrs["Content-Type"] = "application/json"
        if method in ("POST", "PUT", "PATCH", "DELETE") and self.csrf:
            hdrs["X-CSRF-Token"] = self.csrf
        conn.request(method, path, body=data, headers=hdrs)
        resp = conn.getresponse()
        raw = resp.read()
        status = resp.status
        newcookie = resp.getheader("Set-Cookie")
        if newcookie:
            self.cookie = newcookie.split(";")[0]
        ctype = resp.getheader("Content-Type") or ""
        conn.close()
        payload = None
        if "application/json" in ctype and raw:
            try:
                payload = json.loads(raw)
            except Exception:
                payload = {"raw": raw.decode(errors="replace")}
        return status, payload, raw

    def req(self, method, path, body=None, expect=None):
        status, payload, raw = self.raw(method, path, body)
        if expect is not None and status != expect:
            raise ApiError(status, payload)
        return payload

    def get(self, path, expect=200):
        return self.req("GET", path, None, expect)

    def post(self, path, body=None, expect=200):
        return self.req("POST", path, body, expect)

    def patch(self, path, body=None, expect=200):
        return self.req("PATCH", path, body, expect)

    def delete(self, path, body=None, expect=200):
        return self.req("DELETE", path, body, expect)

    def login(self, username, password):
        data = self.req("POST", "/api/auth/login", {"username": username, "password": password}, 200)["data"]
        self.csrf = data["csrf_token"]
        return data

    def me(self):
        return self.get("/api/auth/me")["data"]


def q_single(stem="单选题", options=None, answer="A", **kw):
    q = {
        "type": "single",
        "stem": stem,
        "options": options or ["选项A", "选项B", "选项C"],
        "answer": {"choice": answer},
        "explanation": "解析内容",
        "knowledge_points": ["知识点1"],
    }
    q.update(kw)
    return q


def q_multi(stem="多选题", answer=None, **kw):
    q = {
        "type": "multi",
        "stem": stem,
        "options": ["甲", "乙", "丙", "丁"],
        "answer": {"choices": answer or ["A", "C"]},
        "explanation": "多选解析",
        "knowledge_points": ["知识点2"],
    }
    q.update(kw)
    return q


def q_judge(stem="判断题", value=True, **kw):
    q = {
        "type": "judge",
        "stem": stem,
        "answer": {"value": value},
        "explanation": "判断解析",
        "knowledge_points": ["知识点3"],
    }
    q.update(kw)
    return q


def q_fill(stem="填空题", blanks=None, **kw):
    q = {
        "type": "fill",
        "stem": stem,
        "answer": {"blanks": blanks or [["Hello World"], ["颜色"]]},
        "explanation": "填空解析",
        "knowledge_points": ["知识点4"],
    }
    q.update(kw)
    return q


def q_short(stem="简答题", reference="参考答案内容", **kw):
    q = {
        "type": "short",
        "stem": stem,
        "answer": {"reference": reference},
        "explanation": "简答解析",
        "grading_criteria": "答出要点即可",
        "knowledge_points": ["知识点5"],
    }
    q.update(kw)
    return q


class QbankTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        os.makedirs(TMP, exist_ok=True)
        cls.work = os.path.join(TMP, f"run-{random.randint(100000, 999999)}")
        os.makedirs(cls.work)
        cls.port = free_port()
        cls.mock_port = free_port()
        cls.data = os.path.join(cls.work, "data")
        cls.cert = os.path.join(cls.work, "cert.pem")
        cls.key = os.path.join(cls.work, "key.pem")
        subprocess.run(
            [
                "openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes",
                "-keyout", cls.key, "-out", cls.cert, "-days", "2",
                "-subj", "/CN=127.0.0.1",
                "-addext", "subjectAltName=IP:127.0.0.1",
                "-addext", "basicConstraints=critical,CA:TRUE",
            ],
            check=True, capture_output=True,
        )
        cls.mock = subprocess.Popen(
            [sys.executable, os.path.join(ROOT, "tests", "mock_ai.py"), str(cls.mock_port),
             cls.cert, cls.key],
            stdout=subprocess.DEVNULL, stderr=subprocess.STDOUT,
        )
        assert wait_port(cls.mock_port), "mock ai did not start"
        env = dict(os.environ)
        env.update({
            "QB_PORT": str(cls.port),
            "QB_DATA_DIR": cls.data,
            "QB_WEB_DIR": WEB,
            "QB_ADMIN_USER": "admin",
            "QB_ADMIN_PASSWORD": "admin12345",
            "QB_AI_ALLOW_PRIVATE": "1",
            "QB_AI_PORTS": str(cls.mock_port),
            "QB_CA_FILE": cls.cert,
            "QB_AI_TIMEOUT": "20",
            "QB_LOG_LEVEL": "info",
        })
        cls.log = open(os.path.join(cls.work, "server.log"), "w")
        cls.proc = subprocess.Popen([BIN, "serve"], env=env, stdout=cls.log, stderr=subprocess.STDOUT)
        if not wait_port(cls.port):
            cls.proc.kill()
            raise RuntimeError("qbank did not start: " + open(os.path.join(cls.work, "server.log")).read())
        cls.admin = Client(cls.port)
        cls.admin.login("admin", "admin12345")
        cls.alice = Client(cls.port)
        cls.bob = Client(cls.port)
        cls.db_path = os.path.join(cls.data, "qbank.db")

    @classmethod
    def tearDownClass(cls):
        cls.proc.terminate()
        try:
            cls.proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            cls.proc.kill()
        cls.mock.terminate()
        try:
            cls.mock.wait(timeout=5)
        except subprocess.TimeoutExpired:
            cls.mock.kill()
        cls.log.close()
        if os.environ.get("QB_KEEP_TEST_DATA") != "1":
            shutil.rmtree(cls.work, ignore_errors=True)

    # ---------------------------------------------------------------- util
    def mk_bank(self, client, name=None):
        name = name or f"题库{random.randint(1000, 9999)}"
        data = client.post("/api/banks", {"name": name, "description": "测试题库"})["data"]
        return data["id"], name

    def mk_question(self, client, bank_id, payload):
        return client.post(f"/api/banks/{bank_id}/questions", payload)["data"]

    def submit(self, client, sid, qid, answer, cid=None):
        body = {
            "session_id": sid,
            "question_id": qid,
            "answer": answer,
            "client_submission_id": cid or f"c-{random.randint(1, 10**9)}",
        }
        return client.post("/api/practice/submit", body)["data"]

    def new_session(self, client, bank_id):
        return client.post("/api/practice/sessions", {"bank_id": bank_id})["data"]["id"]

    def poll_task(self, client, task_id, timeout=25):
        end = time.time() + timeout
        while time.time() < end:
            data = client.get(f"/api/ai/tasks/{task_id}")["data"]
            if data["status"] in ("success", "failed", "cancelled"):
                return data
            time.sleep(0.2)
        self.fail(f"task {task_id} did not finish")

    def sql(self, query, params=()):
        conn = sqlite3.connect(self.db_path, timeout=10)
        conn.row_factory = sqlite3.Row
        cur = conn.execute(query, params)
        rows = cur.fetchall()
        conn.commit()
        conn.close()
        return rows

    # ---------------------------------------------------------------- tests
    def test_01_health_and_auth_required(self):
        c = Client(self.port)
        self.assertEqual(c.get("/api/health")["data"]["status"], "ok")
        status, payload, _ = c.raw("GET", "/api/banks")
        self.assertEqual(status, 401)
        self.assertEqual(payload["error"]["code"], "unauthorized")
        status, payload, _ = c.raw("GET", "/api/admin/users")
        self.assertEqual(status, 401)
        status, payload, _ = c.raw("POST", "/api/auth/login",
                                   {"username": "admin", "password": "wrong"})
        self.assertEqual(status, 401)
        self.assertEqual(payload["error"]["code"], "invalid_credentials")

    def test_02_admin_creates_users(self):
        self.admin.post("/api/admin/users", {"username": "alice", "password": "alicepass1", "role": "user"})
        self.admin.post("/api/admin/users", {"username": "bob", "password": "bobpass123", "role": "user"})
        status, payload, _ = self.admin.raw("POST", "/api/admin/users",
                                            {"username": "alice", "password": "alicepass1"})
        self.assertEqual(status, 409)
        data = self.alice.login("alice", "alicepass1")
        self.assertEqual(data["user"]["role"], "user")
        self.bob.login("bob", "bobpass123")
        # 普通用户不能访问管理接口
        status, payload, _ = self.alice.raw("GET", "/api/admin/users")
        self.assertEqual(status, 403)
        # 用户不能自行注册
        status, payload, _ = Client(self.port).raw("POST", "/api/auth/register",
                                                   {"username": "x", "password": "12345678"})
        self.assertEqual(status, 404)
        me = self.alice.me()
        self.assertEqual(me["user"]["username"], "alice")
        self.assertEqual(me["settings"]["wrong_threshold"], 3)
        self.assertFalse(me["settings"]["derived_enabled"])

    def test_03_bank_and_question_crud(self):
        bank_id, name = self.mk_bank(self.alice)
        banks = self.alice.get("/api/banks")["data"]
        self.assertTrue(any(b["id"] == bank_id and b["name"] == name for b in banks))
        # 用户隔离：bob 看不到 alice 的题库
        self.assertFalse(any(b["id"] == bank_id for b in self.bob.get("/api/banks")["data"]))
        self.bob.get(f"/api/banks/{bank_id}", expect=404)
        # 更新题库
        self.alice.patch(f"/api/banks/{bank_id}", {"name": name + "改"})
        self.assertEqual(self.alice.get(f"/api/banks/{bank_id}")["data"]["name"], name + "改")
        # 创建五种题型
        q_single_id = self.mk_question(self.alice, bank_id, q_single())["id"]
        q_multi_id = self.mk_question(self.alice, bank_id, q_multi())["id"]
        q_judge_id = self.mk_question(self.alice, bank_id, q_judge())["id"]
        q_fill_id = self.mk_question(self.alice, bank_id, q_fill())["id"]
        q_short_id = self.mk_question(self.alice, bank_id, q_short())["id"]
        for qid in (q_single_id, q_multi_id, q_judge_id, q_fill_id, q_short_id):
            self.assertTrue(self.alice.get(f"/api/questions/{qid}")["data"]["id"] == qid)
        # 校验：单选答案必须属于选项
        status, payload, _ = self.alice.raw(
            "POST", f"/api/banks/{bank_id}/questions",
            q_single(answer="Z"))
        self.assertEqual(status, 422)
        # 校验：多选题不能没有答案
        bad = q_multi()
        bad["answer"] = {"choices": []}
        status, payload, _ = self.alice.raw("POST", f"/api/banks/{bank_id}/questions", bad)
        self.assertEqual(status, 422)
        # 校验：填空必须提供可接受答案
        bad = q_fill()
        bad["answer"] = {"blanks": []}
        status, payload, _ = self.alice.raw("POST", f"/api/banks/{bank_id}/questions", bad)
        self.assertEqual(status, 422)
        self.__class__.bank_id = bank_id
        self.__class__.questions = {
            "single": q_single_id, "multi": q_multi_id, "judge": q_judge_id,
            "fill": q_fill_id, "short": q_short_id,
        }

    def test_04_practice_grading_rules(self):
        sid = self.new_session(self.alice, self.bank_id)
        # 练习题目不得泄露答案与解析
        items = self.alice.get(f"/api/practice/sessions/{sid}/questions")["data"]["items"]
        self.assertTrue(len(items) >= 5)
        for it in items:
            self.assertNotIn("answer", it)
            self.assertNotIn("explanation", it)
        qs = self.questions
        # 单选
        r = self.submit(self.alice, sid, qs["single"], {"choice": "A"})
        self.assertTrue(r["correct"], r)
        self.assertEqual(r["correct_answer"]["choice"], "A")
        r = self.submit(self.alice, sid, qs["single"], {"choice": "B"})
        self.assertFalse(r["correct"])
        # 多选：完整正确
        r = self.submit(self.alice, sid, qs["multi"], {"choices": ["A", "C"]})
        self.assertTrue(r["correct"])
        # 多选：漏选、错选均错
        self.assertFalse(self.submit(self.alice, sid, qs["multi"], {"choices": ["A"]})["correct"])
        self.assertFalse(self.submit(self.alice, sid, qs["multi"],
                                     {"choices": ["A", "B", "C"]})["correct"])
        # 判断
        self.assertTrue(self.submit(self.alice, sid, qs["judge"], {"value": True})["correct"])
        self.assertFalse(self.submit(self.alice, sid, qs["judge"], {"value": False})["correct"])
        # 填空：大小写、标点、同义词
        r = self.submit(self.alice, sid, qs["fill"],
                        {"blanks": ["hello, world!", "颜色。"]})
        self.assertTrue(r["correct"], r)
        r = self.submit(self.alice, sid, qs["fill"], {"blanks": ["HELLO WORLD", "颜色"]})
        self.assertTrue(r["correct"])
        r = self.submit(self.alice, sid, qs["fill"], {"blanks": ["hello world", "别的"]})
        self.assertFalse(r["correct"])
        self.assertEqual(r["graded_by"], "rule")
        # 简答未配置 AI：明确提示
        status, payload, _ = self.alice.raw(
            "POST", "/api/practice/submit",
            {"session_id": sid, "question_id": qs["short"],
             "answer": {"text": "我的答案"}, "client_submission_id": "short-1"})
        self.assertEqual(status, 422)
        self.assertEqual(payload["error"]["code"], "ai_required")

    def test_05_idempotent_submission(self):
        sid = self.new_session(self.alice, self.bank_id)
        body = {
            "session_id": sid,
            "question_id": self.questions["single"],
            "answer": {"choice": "A"},
            "client_submission_id": "dup-1",
        }
        r1 = self.alice.post("/api/practice/submit", body)["data"]
        before = self.sql("SELECT COUNT(*) c FROM attempts WHERE client_submission_id='dup-1'")[0]["c"]
        r2 = self.alice.post("/api/practice/submit", body)["data"]
        after = self.sql("SELECT COUNT(*) c FROM attempts WHERE client_submission_id='dup-1'")[0]["c"]
        self.assertEqual(before, 1)
        self.assertEqual(after, 1)
        self.assertEqual(r1["attempt_id"], r2["attempt_id"])
        # 错题记录不因重复提交重复累加
        before = self.sql("SELECT wrong_count FROM wrong_entries WHERE question_id=?",
                          (self.questions["multi"],))[0]["wrong_count"]
        sid2 = self.new_session(self.alice, self.bank_id)
        wrong_body = {
            "session_id": sid2,
            "question_id": self.questions["multi"],
            "answer": {"choices": ["A"]},
            "client_submission_id": "dup-2",
        }
        self.alice.post("/api/practice/submit", wrong_body)
        self.alice.post("/api/practice/submit", wrong_body)
        rows = self.sql("SELECT wrong_count FROM wrong_entries WHERE question_id=?",
                        (self.questions["multi"],))
        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0]["wrong_count"], before + 1)

    def test_06_wrongbook_mastery(self):
        sid = self.new_session(self.alice, self.bank_id)
        qid = self.questions["judge"]
        self.submit(self.alice, sid, qid, {"value": False})  # 错
        entries = self.alice.get("/api/wrongbook?kind=normal")["data"]["items"]
        entry = [e for e in entries if e["question_id"] == qid]
        self.assertEqual(len(entry), 1)
        self.assertEqual(entry[0]["streak_correct"], 0)
        self.assertTrue(entry[0]["active"])
        # 连续答对 3 次（N=3）后移出活跃错题本
        for _ in range(3):
            r = self.submit(self.alice, sid, qid, {"value": True})
            self.assertTrue(r["correct"])
        entries = self.alice.get("/api/wrongbook?kind=normal&status=all")["data"]["items"]
        entry = [e for e in entries if e["question_id"] == qid][0]
        self.assertTrue(entry["mastered"])
        self.assertFalse(entry["active"])
        active = self.alice.get("/api/wrongbook?kind=normal")["data"]["items"]
        self.assertFalse(any(e["question_id"] == qid for e in active))
        # 再次答错可以重新进入
        self.submit(self.alice, sid, qid, {"value": False})
        active = self.alice.get("/api/wrongbook?kind=normal")["data"]["items"]
        entry = [e for e in active if e["question_id"] == qid][0]
        self.assertEqual(entry["streak_correct"], 0)
        # 修改阈值
        self.alice.patch("/api/me/settings", {"wrong_threshold": 2})
        self.assertEqual(self.alice.me()["settings"]["wrong_threshold"], 2)
        self.alice.patch("/api/me/settings", {"wrong_threshold": 3})

    def test_07_ai_config(self):
        # 拒绝非 https
        status, payload, _ = self.alice.raw("PUT", "/api/ai/config", {
            "base_url": "http://127.0.0.1:%d" % self.mock_port,
            "api_key": "sk-test", "model": "mock"})
        self.assertEqual(status, 422)
        status, payload, _ = self.alice.raw("PUT", "/api/ai/config", {
            "base_url": "https://169.254.169.254", "api_key": "sk-test", "model": "mock"})
        self.assertEqual(status, 422)
        data = self.alice.req("PUT", "/api/ai/config", {
            "base_url": f"https://127.0.0.1:{self.mock_port}/v1",
            "api_key": "sk-secret-key-123456",
            "model": "mock-model",
        }, 200)["data"]
        self.assertTrue(data["configured"])
        self.assertNotIn("sk-secret", json.dumps(data))
        test = self.alice.post("/api/ai/config/test")["data"]
        self.assertEqual(test["message"], "ok")
        # 数据库中只保存密文
        rows = self.sql("SELECT api_key_enc FROM ai_configs WHERE user_id=2")
        self.assertTrue(rows)
        self.assertNotIn("sk-secret", rows[0]["api_key_enc"])

    def test_07b_admin_ai_config_override(self):
        # 管理员为用户设置配置（不强制）：用户自己的配置优先
        self.admin.post("/api/admin/users/2/ai-config", {
            "base_url": f"https://127.0.0.1:{self.mock_port}/v1",
            "api_key": "admin-key-123",
            "model": "admin-model",
            "force": False,
        })
        cfg = self.alice.get("/api/ai/config")["data"]
        self.assertEqual(cfg["source"], "user")
        self.assertEqual(cfg["model"], "mock-model")
        rows = self.sql("SELECT scope FROM ai_configs WHERE user_id=2 ORDER BY scope")
        self.assertEqual([r["scope"] for r in rows], ["admin", "user"])
        # 强制覆盖：删除用户配置，管理员配置生效
        self.admin.post("/api/admin/users/2/ai-config", {
            "base_url": f"https://127.0.0.1:{self.mock_port}/v1",
            "api_key": "admin-key-123",
            "model": "admin-model",
            "force": True,
        })
        cfg = self.alice.get("/api/ai/config")["data"]
        self.assertEqual(cfg["source"], "admin")
        self.assertEqual(cfg["model"], "admin-model")
        rows = self.sql("SELECT scope FROM ai_configs WHERE user_id=2")
        self.assertEqual([r["scope"] for r in rows], ["admin"])
        # 用户重新覆盖管理员配置
        self.alice.req("PUT", "/api/ai/config", {
            "base_url": f"https://127.0.0.1:{self.mock_port}/v1",
            "api_key": "sk-secret-key-123456",
            "model": "mock-model",
        }, 200)
        cfg = self.alice.get("/api/ai/config")["data"]
        self.assertEqual(cfg["source"], "user")
        self.assertEqual(cfg["model"], "mock-model")
        # 管理员无法读取用户密钥明文
        logs = self.admin.get("/api/admin/ai-logs")["data"]["items"]
        self.assertNotIn("admin-key-123", json.dumps(logs))
        self.assertNotIn("sk-secret", json.dumps(logs))

    def test_08_short_grading_and_appeal(self):
        sid = self.new_session(self.alice, self.bank_id)
        qid = self.questions["short"]
        ok = self.submit(self.alice, sid, qid, {"text": "正常答案"})
        self.assertTrue(ok["correct"])
        self.assertEqual(ok["graded_by"], "ai")
        self.assertTrue(ok["ai_reason"])
        bad = self.submit(self.alice, sid, qid, {"text": "BAD_ANSWER"})
        self.assertFalse(bad["correct"])
        # AI 失败不应记为一次错误
        before = self.sql("SELECT COUNT(*) c FROM attempts WHERE question_id=?", (qid,))[0]["c"]
        status, payload, _ = self.alice.raw(
            "POST", "/api/practice/submit",
            {"session_id": sid, "question_id": qid,
             "answer": {"text": "FAIL_AI"}, "client_submission_id": "fail-1"})
        self.assertEqual(status, 502)
        after = self.sql("SELECT COUNT(*) c FROM attempts WHERE question_id=?", (qid,))[0]["c"]
        self.assertEqual(before, after)
        # 申诉
        appeal = self.alice.post("/api/appeals", {
            "attempt_id": bad["attempt_id"], "reason": "我认为答案正确"})["data"]
        admin_list = self.admin.get("/api/admin/appeals?status=pending")["data"]
        mine = [a for a in admin_list["items"] if a["id"] == appeal["id"]]
        self.assertEqual(len(mine), 1)
        self.admin.post(f"/api/admin/appeals/{appeal['id']}/resolve",
                        {"accept": True, "resolution": "人工复核通过"})
        row = self.sql("SELECT is_correct FROM attempts WHERE id=?", (bad["attempt_id"],))[0]
        self.assertEqual(row["is_correct"], 1)
        entries = self.alice.get("/api/wrongbook?kind=normal&status=all")["data"]["items"]
        entry = [e for e in entries if e["question_id"] == qid][0]
        self.assertGreaterEqual(entry["streak_correct"], 1)
        # 重复处理
        status, payload, _ = self.admin.raw(
            "POST", f"/api/admin/appeals/{appeal['id']}/resolve",
            {"accept": True, "resolution": "again"})
        self.assertEqual(status, 409)

    def test_09_fill_ai_fallback(self):
        sid = self.new_session(self.alice, self.bank_id)
        r = self.submit(self.alice, sid, self.questions["fill"],
                        {"blanks": ["完全不匹配的内容", "也不匹配"]})
        self.assertTrue(r["correct"])
        self.assertEqual(r["graded_by"], "ai")
        self.assertTrue(r["ai_reason"])

    def test_10_text_generation_flow(self):
        bank_id, _ = self.mk_bank(self.alice, "AI生成目标题库")
        task = self.alice.post("/api/ai/generate/text", {
            "filename": "notes.md",
            "content": "这里是一段用于生成题目的资料。知识点：测试。",
            "keep_file": False,
            "bank_id": bank_id,
            "count": 3,
            "types": ["single", "judge"],
        })["data"]
        data = self.poll_task(self.alice, task["task_id"])
        self.assertEqual(data["status"], "success")
        self.assertEqual(len(data["items"]), 3)
        for item in data["items"]:
            self.assertIn(item["type"], ("single", "judge"))
        # 逐题编辑
        self.alice.patch(f"/api/ai/tasks/{task['task_id']}/items/0",
                         {"stem": "修改后的题干", "explanation": "修改后的解析"})
        # 逐题删除
        self.alice.delete(f"/api/ai/tasks/{task['task_id']}/items/2")
        data = self.alice.get(f"/api/ai/tasks/{task['task_id']}")["data"]
        self.assertEqual(len(data["items"]), 2)
        self.assertEqual(data["items"][0]["stem"], "修改后的题干")
        confirmed = self.alice.post(f"/api/ai/tasks/{task['task_id']}/confirm")["data"]
        self.assertEqual(confirmed["created"], 2)
        self.assertEqual(confirmed["bank_id"], bank_id)
        questions = self.alice.get(f"/api/banks/{bank_id}/questions")["data"]["items"]
        self.assertEqual(len(questions), 2)
        for q in questions:
            self.assertEqual(q["source_type"], "ai_text")
        # 已入库任务不能再次确认
        status, payload, _ = self.alice.raw("POST", f"/api/ai/tasks/{task['task_id']}/confirm", {})
        self.assertEqual(status, 409)

    def test_10b_large_generation(self):
        bank_id, _ = self.mk_bank(self.alice, "大批量生成题库")
        task = self.alice.post("/api/ai/generate/text", {
            "filename": "large.txt",
            "content": "这是一段用于大批量生成题目的资料。",
            "keep_file": False,
            "bank_id": bank_id,
            "count": 500,
            "types": ["judge"],
        })["data"]
        data = self.poll_task(self.alice, task["task_id"], timeout=60)
        self.assertEqual(data["status"], "success")
        self.assertEqual(len(data["items"]), 500)
        self.assertTrue(all(it["type"] == "judge" for it in data["items"]))
        self.assertEqual(data["total"], 500)
        # 超过上限的值应被拒绝
        status, payload, _ = self.alice.raw("POST", "/api/ai/generate/text", {
            "filename": "large.txt", "content": "x", "count": 501, "types": ["judge"]})
        self.assertEqual(status, 422)

    def test_11_text_generation_cancel(self):
        bank_id, _ = self.mk_bank(self.alice, "取消测试题库")
        task = self.alice.post("/api/ai/generate/text", {
            "filename": "big.txt",
            "content": "SLOW_AI 资料内容" * 200,
            "keep_file": True,
            "bank_id": bank_id,
            "count": 5,
            "types": ["single"],
        })["data"]
        self.alice.post(f"/api/ai/tasks/{task['task_id']}/cancel")
        data = self.poll_task(self.alice, task["task_id"])
        self.assertIn(data["status"], ("cancelled", "success"))
        if data["status"] == "cancelled":
            self.assertEqual(data["items"], [])
            status, payload, _ = self.alice.raw("POST", f"/api/ai/tasks/{task['task_id']}/confirm", {})
            self.assertEqual(status, 409)
        # 不保留文件时不应残留上传文件
        uploads = self.sql("SELECT COUNT(*) c FROM uploads WHERE keep_file=0")
        self.assertEqual(uploads[0]["c"], 0)

    def test_12_derived_questions(self):
        self.alice.patch("/api/me/settings", {"derived_enabled": True, "wrong_threshold": 1})
        obank, _ = self.mk_bank(self.alice, "衍生源题库")
        origin = self.mk_question(self.alice, obank, q_multi(stem="衍生源题目"))["id"]
        sid = self.new_session(self.alice, obank)
        self.submit(self.alice, sid, origin, {"choices": ["A"]})
        task = self.alice.post("/api/ai/derive", {
            "question_ids": [origin], "types": ["single"]})["data"]
        data = self.poll_task(self.alice, task["task_id"])
        self.assertEqual(data["status"], "success")
        self.assertEqual(len(data["items"]), 1)
        self.assertEqual(data["items"][0]["origin_question_id"], origin)
        confirmed = self.alice.post(f"/api/ai/tasks/{task['task_id']}/confirm")["data"]
        derived_id = confirmed["bank_id"]
        banks = self.alice.get("/api/banks")["data"]
        derived_bank = [b for b in banks if b["id"] == derived_id][0]
        self.assertEqual(derived_bank["kind"], "derived")
        questions = self.alice.get(f"/api/banks/{derived_id}/questions")["data"]["items"]
        self.assertEqual(len(questions), 1)
        derived_q = questions[0]["id"]
        self.assertEqual(questions[0]["source_type"], "ai_derived")
        self.assertEqual(questions[0]["origin_question_id"], origin)
        # 衍生题不能再次衍生
        status, payload, _ = self.alice.raw("POST", "/api/ai/derive", {
            "question_ids": [derived_q], "types": ["single"]})
        self.assertEqual(status, 422)
        # 衍生题错误进入专属错题本；两次折算为原题一次错误
        sid_d = self.new_session(self.alice, derived_id)
        r = self.submit(self.alice, sid_d, derived_q, {"choice": "B"})
        self.assertFalse(r["correct"])
        derived_wrong = self.alice.get("/api/wrongbook?kind=derived")["data"]["items"]
        self.assertTrue(any(e["question_id"] == derived_q for e in derived_wrong))
        normal_wrong = self.alice.get("/api/wrongbook?kind=normal")["data"]["items"]
        origin_entry = [e for e in normal_wrong if e["question_id"] == origin]
        self.assertEqual(origin_entry[0]["wrong_count"], 1)  # 之前练习错过一次
        # 第二次衍生错误 -> 折算一次原题错误
        self.submit(self.alice, sid_d, derived_q, {"choice": "C"})
        normal_wrong = self.alice.get("/api/wrongbook?kind=normal")["data"]["items"]
        origin_entry = [e for e in normal_wrong if e["question_id"] == origin][0]
        self.assertEqual(origin_entry["wrong_count"], 2)
        # 衍生题累计答对 2N 次（N=1 -> 2 次）达到掌握阈值
        sid_d2 = self.new_session(self.alice, derived_id)
        for _ in range(2):
            self.submit(self.alice, sid_d2, derived_q, {"choice": "A"})
        origins = self.alice.get("/api/wrongbook/origins")["data"]["items"]
        group = [o for o in origins if o["origin_id"] == origin][0]
        self.assertTrue(group["mastered"])
        self.assertGreaterEqual(group["correct_total"], 2)
        # 衍生题页面必须标记来源
        detail = self.alice.get(f"/api/questions/{derived_q}")["data"]
        self.assertEqual(detail["source_type"], "ai_derived")
        self.assertTrue(detail["origin_stem"])
        self.alice.patch("/api/me/settings", {"derived_enabled": False, "wrong_threshold": 3})

    def test_13_exams(self):
        bank_id, _ = self.mk_bank(self.alice, "考试题库")
        ids = []
        for i in range(4):
            ids.append(self.mk_question(self.alice, bank_id, q_single(stem=f"考试题{i}"))["id"])
        exam = self.alice.post("/api/exams", {
            "bank_id": bank_id, "question_count": 10, "duration_minutes": 30})["data"]
        self.assertTrue(exam["adjusted"])
        self.assertEqual(exam["question_count"], 4)
        exam_id = exam["id"]
        # 同一时间只能有一场未完成考试
        status, payload, _ = self.alice.raw("POST", "/api/exams", {
            "bank_id": bank_id, "question_count": 2, "duration_minutes": 10})
        self.assertEqual(status, 409)
        view = self.alice.get(f"/api/exams/{exam_id}")["data"]
        self.assertEqual(view["status"], "in_progress")
        self.assertEqual(len(view["items"]), 4)
        for it in view["items"]:
            self.assertNotIn("correct_answer", it)
            self.assertNotIn("explanation", it)
        # 保存作答（不判分）
        items = view["items"]
        self.alice.patch(f"/api/exams/{exam_id}/answers", {"answers": [
            {"item_id": items[0]["id"], "answer": {"choice": "A"}},
            {"item_id": items[1]["id"], "answer": {"choice": "B"}},
        ]})
        # 提前交卷需要确认
        status, payload, _ = self.alice.raw("POST", f"/api/exams/{exam_id}/submit", {})
        self.assertEqual(status, 400)
        result = self.alice.post(f"/api/exams/{exam_id}/submit", {"confirm": True})["data"]
        self.assertEqual(result["status"], "submitted")
        self.assertEqual(result["total"], 4)
        # 未作答按错误处理；已作答按判分
        self.assertEqual(result["correct_count"], 1)
        self.assertEqual(len(result["items"]), 4)
        for it in result["items"]:
            self.assertIn("correct_answer", it)
            self.assertIn("explanation", it)
        # 重复交卷幂等
        again = self.alice.post(f"/api/exams/{exam_id}/submit", {"confirm": True})["data"]
        self.assertEqual(again["status"], "submitted")
        # 超时自动交卷
        exam2 = self.alice.post("/api/exams", {
            "bank_id": bank_id, "question_count": 2, "duration_minutes": 1})["data"]
        conn = sqlite3.connect(self.db_path)
        conn.execute("UPDATE exams SET ends_at=? WHERE id=?", (int(time.time()) - 5, exam2["id"]))
        conn.commit()
        conn.close()
        data = self.alice.get(f"/api/exams/{exam2['id']}")["data"]
        self.assertEqual(data["status"], "submitted")
        self.assertTrue(data["auto_submitted"])

    def test_14_stats(self):
        data = self.alice.get("/api/stats?days=30")["data"]
        summary = data["summary"]
        self.assertGreater(summary["submissions"], 0)
        self.assertGreater(summary["distinct_questions"], 0)
        self.assertIsNotNone(summary["accuracy"])
        self.assertTrue(0 <= summary["accuracy"] <= 1)
        self.assertTrue(data["by_type"])
        self.assertTrue(data["daily"])
        self.assertIn("derived", data)
        self.assertIn("origins", data)
        # 无数据的用户正确率为 null
        bob_stats = self.bob.get("/api/stats")["data"]
        self.assertEqual(bob_stats["summary"]["submissions"], 0)
        self.assertIsNone(bob_stats["summary"]["accuracy"])

    def test_15_admin_and_export_backup(self):
        overview = self.admin.get("/api/admin/overview")["data"]
        self.assertGreaterEqual(overview["users"], 3)
        # 禁用用户后不能登录
        self.admin.patch("/api/admin/users/3", {"status": "disabled"})
        status, payload, _ = Client(self.port).raw("POST", "/api/auth/login",
                                                   {"username": "bob", "password": "bobpass123"})
        self.assertEqual(status, 403)
        self.admin.patch("/api/admin/users/3", {"status": "active"})
        # AI 日志与错误不包含密钥
        logs = self.admin.get("/api/admin/ai-logs")["data"]["items"]
        self.assertTrue(logs)
        self.assertNotIn("sk-secret", json.dumps(logs))
        audit = self.admin.get("/api/admin/audit-logs")["data"]["items"]
        self.assertTrue(audit)
        # 导出：不含密码哈希与密钥明文
        status, payload, raw = self.admin.raw("GET", "/api/admin/export")
        self.assertEqual(status, 200)
        text = raw.decode()
        self.assertNotIn("sk-secret", text)
        self.assertNotIn("password_hash", text)
        export = json.loads(text)
        self.assertIn("users", export)
        self.assertIn("questions", export)
        self.assertTrue(export["questions"])
        # 备份与下载
        backup = self.admin.post("/api/admin/backups", {})["data"]
        self.assertTrue(backup["filename"].startswith("qbank-"))
        backups = self.admin.get("/api/admin/backups")["data"]
        self.assertTrue(any(b["filename"] == backup["filename"] for b in backups["items"]))
        bid = [b["id"] for b in backups["items"] if b["filename"] == backup["filename"]][0]
        status, payload, raw = self.admin.raw("GET", f"/api/admin/backups/{bid}/download")
        self.assertEqual(status, 200)
        self.assertTrue(raw.startswith(b"SQLite format 3"))
        # 普通用户不能下载备份
        status, payload, _ = self.alice.raw("GET", f"/api/admin/backups/{bid}/download")
        self.assertEqual(status, 403)

    def test_16_security(self):
        # CSRF：缺少令牌的写操作被拒绝
        c = Client(self.port)
        c.login("alice", "alicepass1")
        c.csrf = None
        status, payload, _ = c.raw("POST", "/api/banks", {"name": "csrf"})
        self.assertEqual(status, 403)
        self.assertEqual(payload["error"]["code"], "csrf_failed")
        # 越权访问其他用户题库（禁用/启用会清理会话，需要重新登录）
        self.bob.login("bob", "bobpass123")
        status, payload, _ = self.bob.raw("GET", f"/api/banks/{self.bank_id}")
        self.assertEqual(status, 404)
        # 路径穿越
        status, payload, _ = self.alice.raw("GET", "/%2e%2e/%2e%2e/etc/passwd")
        self.assertEqual(status, 404)
        # 非法上传类型
        status, payload, _ = self.alice.raw("POST", "/api/ai/generate/text", {
            "filename": "bad.exe", "content": "test", "count": 1, "types": ["single"]})
        self.assertEqual(status, 422)
        # 超过 1MB 的文本
        status, payload, _ = self.alice.raw("POST", "/api/ai/generate/text", {
            "filename": "big.txt", "content": "A" * (1024 * 1024 + 10),
            "count": 1, "types": ["single"]})
        self.assertEqual(status, 413)
        # 无效 JSON 与无效题型
        status, payload, _ = self.alice.raw("POST", f"/api/banks/{self.bank_id}/questions",
                                            {"type": "essay", "stem": "x", "answer": {}})
        self.assertEqual(status, 422)

    def test_17_static_assets(self):
        status, payload, raw = self.alice.raw("GET", "/")
        self.assertEqual(status, 200)
        self.assertIn(b"qbank", raw)
        status, payload, raw = self.alice.raw("GET", "/js/app.js")
        self.assertEqual(status, 200)
        status, payload, raw = self.alice.raw("GET", "/css/app.css")
        self.assertEqual(status, 200)
        # 未知前端路由回退到 SPA 页面
        status, payload, raw = self.alice.raw("GET", "/some/spa/route")
        self.assertEqual(status, 200)
        self.assertIn(b"<!DOCTYPE html>", raw)

    def test_18_question_edit_resets_history(self):
        bank_id, _ = self.mk_bank(self.alice, "编辑重置题库")
        qid = self.mk_question(self.alice, bank_id, q_single(stem="将被编辑的题目"))["id"]
        sid = self.new_session(self.alice, bank_id)
        self.submit(self.alice, sid, qid, {"choice": "B"})
        self.assertTrue(self.sql("SELECT COUNT(*) c FROM attempts WHERE question_id=?", (qid,))[0]["c"] > 0)
        self.assertTrue(self.sql("SELECT COUNT(*) c FROM wrong_entries WHERE question_id=?", (qid,))[0]["c"] > 0)
        self.alice.patch(f"/api/questions/{qid}", q_single(stem="编辑后的题干", answer="B"))
        self.assertEqual(self.sql("SELECT COUNT(*) c FROM attempts WHERE question_id=?", (qid,))[0]["c"], 0)
        self.assertEqual(self.sql("SELECT COUNT(*) c FROM wrong_entries WHERE question_id=?", (qid,))[0]["c"], 0)
        detail = self.alice.get(f"/api/questions/{qid}")["data"]
        self.assertEqual(detail["stem"], "编辑后的题干")

    def test_19_stats_knowledge_dimension(self):
        data = self.alice.get("/api/stats?days=30")["data"]
        self.assertTrue(data["by_knowledge"], "knowledge point statistics should not be empty")
        self.assertTrue(all("name" in k and "wrong" in k for k in data["by_knowledge"]))
        self.assertTrue(data["by_bank"])

    def test_20_login_rate_limit(self):
        c = Client(self.port)
        limited = False
        for i in range(15):
            status, payload, _ = c.raw("POST", "/api/auth/login",
                                       {"username": "alice", "password": "bad"})
            if status == 429:
                limited = True
                break
        self.assertTrue(limited, "login rate limiting not triggered")


if __name__ == "__main__":
    unittest.main(verbosity=2)
