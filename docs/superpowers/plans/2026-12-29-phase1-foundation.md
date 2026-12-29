# 阶段一：项目初始化与基础架构 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use `subagent-driven-development` (recommended) or `executing-plans` to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.
>
> **本计划只有在用户明确确认设计并授权「开始开发」后才能执行。** 执行中每个阶段结束必须停下等待用户验收。

**Goal:** 搭起可在局域网启动的 FastAPI + SQLite + 原生前端基础架构，包含完整数据库模型/迁移、统一响应与异常、日志、持久化后台任务队列、Worker、访问控制、深浅主题框架与真实数据的仪表盘。

**Architecture:** 单 Uvicorn Web 进程 + 独立 Worker 进程共享 SQLite；API 层薄、service 层承载业务、repository 层做数据访问；后台任务通过 SQLite 表和租约机制领取与执行；前端为原生 ES Modules 单页，静态资源本地托管；所有响应采用统一信封；中间件由外到内为安全响应头 → Request ID → CORS/Origin → CIDR → 限流 → 请求体大小 → 应用。

**Tech Stack:** Python 3.14.11、FastAPI、Uvicorn、SQLAlchemy 2.x、Alembic、SQLite（WAL）、Pydantic / pydantic-settings、pytest、httpx（TestClient）；前端原生 HTML/CSS/JS，无 Node.js。

**Spec:**
- `D:\FOX\Desktop\AGENT.md`（需求主文档）
- `docs/00-implementation-plan.md`
- `docs/01-database-schema.md`
- `docs/02-api-schema.md`
- `docs/03-frontend-pages-components.md`
- `docs/04-feasibility-conflicts.md`

## Global Constraints

- 统一前缀 `/api/v1`；成功响应 `{code:0,message,data,request_id}`；每个响应带 `X-Request-ID`；错误按 `docs/02-api-schema.md` 0.3 的 code。
- 不增加账号、登录、访问密码；不硬编码 API Key；不伪造数据/测试结果；不把未完成项标为完成。
- AI 生成题目一律 `pending_review`；未审核题目不得进入正式题库、练习、考试与统计。
- 只有 `grading_results.is_current=1 AND status='confirmed'` 的成绩可进入正式统计；AI 判分必须等待用户确认；人工改分必须写 `grading_adjustments`（前后分数 + 原因）。
- 数据库按 `docs/01-database-schema.md`：31 张业务表（29 张冻结表 + 2 张待确认的任务表）；UUID 字符串主键；UTC 毫秒整数时间；JSON 存 TEXT；`foreign_keys=ON`、WAL、`busy_timeout=5000`、`synchronous=NORMAL`。
- 资料、题目、答题、评分历史采用软删除/多尝试，不物理覆盖；资料删除不影响题目来源快照。
- 环境变量前缀 `AQB_`；数据目录默认项目根 `data/`；密钥主文件 `data/keys/master.key`，不入库、不进备份、不进日志。
- 服务默认绑定自动探测的私有 IPv4（`AQB_HOST=auto`）；`0.0.0.0` 必须显式配置；客户端受 `security.allowed_cidrs` 限制。
- 后台任务必须支持等待/执行/成功/部分成功/失败/取消/重试/日志；任务处理器不得在长网络调用期间持有数据库事务。
- 前端不使用外部 CDN、不使用构建工具；不使用游戏素材；强调色只做填充（浅色主题不能当文字/线条）；红色只用于删除；圆角为 0；主题默认深色、可切换并记忆。
- 每阶段结束运行测试、回归、更新文档、输出阶段完成报告，**等待用户验收后再进入下一阶段**。

## Review Focus

这些是规范隐含、最容易被漏测的输入/失败模式；对应测试必须落在下面指定任务里：

1. **中间件自己产生的拒绝响应**（403 CIDR/Origin、413 太大、429 限流、503 维护）也必须带统一信封与 `X-Request-ID`，不能只覆盖业务路由（Task 8）。
2. **Worker 崩溃与重复领取**：租约过期回收、并发 claim 不重复执行、取消在 running 状态生效、重试保留日志（Task 7）。
3. **PRAGMA 是否真的在每条连接上生效**：API、Alembic、Worker 的连接都验证 `foreign_keys` / `journal_mode` / `busy_timeout` / `synchronous`（Task 3、Task 5、Task 7）。
4. **Windows 路径与数据目录**：相对路径锚定项目根、含中文/空格的路径、请求体/上传/静态文件的路径穿越，以及数据目录绝不通过静态路由暴露（Task 1、Task 8、Task 9）。
5. **SQLite 写并发**：API 与 Worker 同时写、长 AI 调用不占事务、`busy_timeout` 生效；用并发 claim 或模拟锁测试，而不是只测单线程（Task 7）。

---

### Task 1: 环境、依赖与项目配置骨架

**Files:**
- Create: `requirements.txt`、`requirements-dev.txt`、`.env.example`、`.gitignore`、`README.md`、`pytest.ini`
- Create: `backend/app/__init__.py`、`backend/app/core/__init__.py`、`backend/app/core/config.py`
- Test: `backend/tests/conftest.py`、`backend/tests/test_config.py`

**Interfaces:**
- Produces: `app.core.config.PROJECT_ROOT: Path`、`Settings`（pydantic-settings，`env_prefix="AQB_"`，`.env` 固定为项目根 `.env`）、`Settings.resolved_data_dir`、`resolved_database_path`、`uploads_dir`、`pages_dir`、`answers_dir`、`exports_dir`、`backups_dir`、`logs_dir`、`keys_dir`、`frontend_path`、`worker_heartbeat_path`、`sqlalchemy_url`、`ensure_data_dirs()`。

- [ ] **Step 1: 创建虚拟环境并安装依赖**

```powershell
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install --upgrade pip
.\.venv\Scripts\python.exe -m pip install fastapi uvicorn sqlalchemy alembic pydantic pydantic-settings httpx tenacity pymupdf pillow pytesseract python-docx python-pptx openpyxl python-multipart cryptography
.\.venv\Scripts\python.exe -m pip install pytest pytest-asyncio
.\.venv\Scripts\python.exe -m pip freeze > requirements.lock
```

Expected: 全部成功；记录实际安装版本。随后把直接依赖锁定到 `requirements.txt`（例如 `fastapi==0.170.2` 用实际安装版本），`requirements-dev.txt` 写 pytest 相关锁定版本；`pip freeze` 结果保留为 `requirements.lock`。若某个依赖无法在 Python 3.14 安装，停止并报告包名/错误，提出安装 Python 3.12/3.13 的方案等待用户确认，不擅自安装另一 Python。

- [ ] **Step 2: 写失败的配置测试**

```python
# backend/tests/test_config.py
from pathlib import Path

import pytest
from pydantic import ValidationError

from app.core.config import PROJECT_ROOT, Settings


def test_default_paths_are_anchored_to_project_root(tmp_path, monkeypatch):
    monkeypatch.delenv("AQB_PORT", raising=False)
    s = Settings(_env_file=None, host="127.0.0.1", port=8001)
    assert s.resolved_data_dir == PROJECT_ROOT / "data"
    assert s.resolved_database_path == PROJECT_ROOT / "data" / "database" / "app.db"
    assert s.frontend_path == PROJECT_ROOT / "frontend"
    assert s.worker_heartbeat_path == s.resolved_data_dir / "worker.heartbeat"


def test_absolute_data_dir_creates_all_subdirs(tmp_path):
    s = Settings(_env_file=None, data_dir=tmp_path / "data")
    s.ensure_data_dirs()
    for rel in [
        "database", "uploads/documents", "uploads/pages", "uploads/answers",
        "uploads/exports", "backups", "logs", "keys",
    ]:
        assert (s.resolved_data_dir / rel).is_dir()


def test_env_prefix_overrides():
    import os
    os.environ["AQB_PORT"] = "9123"
    try:
        assert Settings(_env_file=None).port == 9123
    finally:
        del os.environ["AQB_PORT"]


def test_invalid_port_rejected():
    with pytest.raises(ValidationError):
        Settings(_env_file=None, port=70000)
```

- [ ] **Step 3: 运行测试确认失败**

Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_config.py -q`
Expected: FAIL，`ModuleNotFoundError: No module named 'app'` 或 `app.core.config` 不存在。

- [ ] **Step 4: 实现项目骨架与配置**

`pytest.ini`：

```ini
[pytest]
testpaths = backend/tests
pythonpath = backend
addopts = -ra
```

`.gitignore` 必须包含：`.venv/`、`__pycache__/`、`*.pyc`、`.pytest_cache/`、`.env`、`data/`、`.dsh-acl-recovery/`、`.tmp/`、`*.log`。

`.env.example`（可选值用注释，避免空串被解析成路径）：

```dotenv
AQB_HOST=auto
AQB_PORT=8000
AQB_LOG_LEVEL=INFO
# AQB_DATA_DIR=D:/path/to/data
# AQB_DATABASE_PATH=D:/path/to/app.db
# AQB_ENCRYPTION_KEY=
# AQB_TESSERACT_CMD=
AQB_WORKER_CONCURRENCY=1
AQB_WORKER_POLL_INTERVAL_MS=1000
AQB_WORKER_LEASE_SECONDS=60
AQB_AUTO_MIGRATE=false
```

`backend/app/core/config.py` 关键签名：

```python
PROJECT_ROOT = Path(__file__).resolve().parents[3]  # backend/app/core/config.py -> 项目根

class Settings(BaseSettings):
    model_config = SettingsConfigDict(
        env_prefix="AQB_", env_file=PROJECT_ROOT / ".env",
        env_file_encoding="utf-8", extra="ignore",
    )
    host: str | None = None
    port: int = Field(default=8000, ge=1, le=65535)
    data_dir: Path = Path("data")
    database_path: Path | None = None
    encryption_key: str | None = None
    log_level: str = "INFO"
    tesseract_cmd: str | None = None
    worker_concurrency: int = Field(default=1, ge=1, le=8)
    worker_poll_interval_ms: int = Field(default=1000, ge=100)
    worker_lease_seconds: int = Field(default=60, ge=10)
    auto_migrate: bool = False
    frontend_dir: Path = Path("frontend")

    @property
    def resolved_data_dir(self) -> Path: ...
    @property
    def resolved_database_path(self) -> Path: ...
    # uploads_dir / pages_dir / answers_dir / exports_dir / backups_dir / logs_dir / keys_dir
    @property
    def frontend_path(self) -> Path: ...
    @property
    def worker_heartbeat_path(self) -> Path: ...
    @property
    def sqlalchemy_url(self) -> str: ...
    def ensure_data_dirs(self) -> None: ...
```

- 规则：相对路径一律锚定 `PROJECT_ROOT`；`database_path` 为空时取 `data_dir/database/app.db`；`encryption_key`、`tesseract_cmd` 为空串时归一化为 `None`（加 `field_validator`）。
- `sqlalchemy_url` 使用 `sqlite+pysqlite:///` + `resolved_database_path.as_posix()`（Windows 也保持绝对路径）。
- `ensure_data_dirs` 创建 `docs/00` 与数据库文档列出的全部子目录（`database`、`uploads/documents`、`uploads/pages`、`uploads/answers`、`uploads/exports`、`backups`、`logs`、`keys`）。
- `README.md` 先写项目简介、目录、环境要求（Python、Tesseract 后续）、不设账号与共享数据风险提示。
- `requirements.txt`/`requirements-dev.txt` 写入实际锁定版本。

- [ ] **Step 5: 运行测试确认通过**

Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_config.py -q`
Expected: PASS。

- [ ] **Step 6: 初始化 Git 并提交**

```powershell
git init
git add .
git commit -m "chore: scaffold project and configuration"
```

---

### Task 2: 应用工厂、统一响应、异常、Request ID 与日志

**Files:**
- Create: `backend/app/core/errors.py`、`backend/app/core/responses.py`、`backend/app/core/middleware.py`、`backend/app/core/logging.py`、`backend/app/main.py`
- Test: `backend/tests/test_app_envelope.py`

**Interfaces:**
- Produces:
  - `AppError(message, *, code=40001, http_status=400, data=None)` 及 `NotFoundError`、`ConflictError`、`BusinessValidationError`、`ForbiddenError`（code 40301）、`UnavailableError`（code 50301）、`RequestValidationFailed`（http 422, code 42200）。
  - `success_response(request, data=None, *, message="success", status_code=200) -> JSONResponse`
  - `error_response(request, *, code, message, http_status, data=None) -> JSONResponse`
  - `RequestIDMiddleware`（纯 ASGI；自定义异常捕获并输出 500 信封）
  - `configure_logging(settings)`、`request_id_var`
  - `create_app(settings: Settings | None = None) -> FastAPI`
- Consumes: Task 1 的 `Settings`。

- [ ] **Step 1: 写失败的测试**

```python
# backend/tests/test_app_envelope.py
from datetime import datetime
from uuid import UUID

from fastapi.testclient import TestClient

from app.core.errors import AppError
from app.core.responses import success_response


def test_success_envelope_and_request_id(tmp_path):
    from app.main import create_app
    from app.core.config import Settings

    app = create_app(Settings(_env_file=None, data_dir=tmp_path / "data"))

    @app.get("/api/v1/_test/ok")
    def ok(request):
        return success_response(request, {"n": 1})

    client = TestClient(app)
    r = client.get("/api/v1/_test/ok")
    assert r.status_code == 200
    body = r.json()
    assert set(body) == {"code", "message", "data", "request_id"}
    assert body["code"] == 0 and body["data"] == {"n": 1}
    assert r.headers["X-Request-ID"] == body["request_id"]
    UUID(body["request_id"])  # 合法 UUID


def test_incoming_request_id_reused_and_invalid_replaced(tmp_path):
    ...  # 合法 UUID 原样返回；非法值被替换为新的合法 UUID


def test_unknown_route_returns_envelope(tmp_path):
    ...  # GET /nope -> 404, body.code == 40401, body.request_id 存在


def test_validation_error_returns_envelope(tmp_path):
    ...  # 测试路由 query 参数 n:int；GET ?n=abc -> 422, code == 42200, data.errors 非空


def test_app_error_is_mapped(tmp_path):
    ...  # 测试路由 raise AppError("x", code=40901, http_status=409) -> 409/40901


def test_unhandled_error_returns_500_envelope_without_traceback(tmp_path):
    ...  # 测试路由 raise RuntimeError("boom")；TestClient(..., raise_server_exceptions=False)
    # 断言 500、code == 50001、request_id 与响应头一致、字符串 "boom" 不在响应体
```

- [ ] **Step 2: 运行确认失败**

Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_app_envelope.py -q`
Expected: FAIL（模块/接口不存在）。

- [ ] **Step 3: 实现错误、响应、日志与中间件**

要求：

- `errors.py` 用常量/枚举集中定义错误码；`AppError` 带 `to_payload()`；不要在各处散落 magic number。
- `responses.py` 从 `request.state.request_id` 取 ID；`data` 原样放 JSON 可序列化值；文件响应不使用它。
- `RequestIDMiddleware`：
  - 只处理 `scope["type"] == "http"`，其他类型透传。
  - 读取 `X-Request-ID`，合法 UUID 复用，否则 `uuid4()`；写入 `scope["state"]["request_id"]`、`request_id_var`（contextvar）。
  - 包装 `send`，在 `http.response.start` 写入/覆盖 `X-Request-ID`。
  - 捕获未处理异常：未开始响应时返回 500 信封（含 request_id）；已开始则重新抛出。异常记录带堆栈与 request_id。**保证 500 也带响应头**。
- `logging.py`：
  - 日志器 `aqb`；根/子 logger 均可传播；控制台 + `data/logs/app.log`（UTF-8、RotatingFileHandler）；格式包含 `request_id=%(request_id)s`。
  - 使用 `RequestIdFilter` 从 `request_id_var` 注入；`configure_logging` 重复调用不重复添加 handler；`request_id_var` 默认 `"-"`。
  - 不记录密钥、全文提示词与二进制内容。
- `main.py`：
  - `create_app` 设置 `app.state.settings`；`configure_logging`；添加 `RequestIDMiddleware`。此时它是唯一中间件；Task 8 加入安全响应头/访问控制中间件时统一调整顺序，必须让 Request ID 包住所有会主动返回 403/413/429/503 的中间件。
  - 注册异常处理器：`RequestValidationError` → 422/42200（`data.errors` 为 Pydantic 错误列表，去掉不可序列化对象）；`StarletteHTTPException` → 404/405/其他映射到 `http_status * 100 + 1` 风格（404→40401、405→40501、503→50301），未知 4xx/5xx 仍套信封；`AppError` → 对应 code/http_status；异常处理都必须带 request_id。
  - 暴露模块级 `app = create_app()`（供 uvicorn 使用；此时不连接数据库）。

- [ ] **Step 4: 运行测试确认通过**

Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_app_envelope.py -q`
Expected: PASS。

- [ ] **Step 5: 提交**

```powershell
git add backend/app backend/tests
git commit -m "feat: unified API envelope, errors, request id and logging"
```

---

### Task 3: 数据库引擎、会话与 PRAGMA

**Files:**
- Create: `backend/app/db/__init__.py`、`backend/app/db/base.py`、`backend/app/db/engine.py`
- Test: `backend/tests/test_db.py`

**Interfaces:**
- Produces:
  - `app.db.base.Base`（DeclarativeBase + 命名约定）
  - `new_uuid() -> str`、`now_ms() -> int`
  - `UUIDPrimaryKeyMixin`、`TimestampMixin`、`SoftDeleteMixin`
  - `create_db_engine(settings) -> Engine`
  - `create_session_factory(engine) -> sessionmaker[Session]`
  - `session_scope(session_factory)`（contextmanager，异常回滚、正常 commit、始终 close）
- Consumes: Task 1 的 `Settings`。

- [ ] **Step 1: 写失败测试**

```python
# backend/tests/test_db.py
from sqlalchemy import text
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from app.core.config import Settings
from app.db.engine import create_db_engine, create_session_factory
from app.db.base import Base, new_uuid, now_ms


def test_pragmas_on_each_connection(tmp_path):
    s = Settings(_env_file=None, data_dir=tmp_path / "data")
    eng = create_db_engine(s)
    with eng.connect() as c:
        assert c.execute(text("PRAGMA foreign_keys")).scalar() == 1
        assert c.execute(text("PRAGMA journal_mode")).scalar().lower() == "wal"
        assert c.execute(text("PRAGMA busy_timeout")).scalar() == 5000
        assert c.execute(text("PRAGMA synchronous")).scalar() == 1  # NORMAL
    with eng.connect() as c2:  # 第二条连接也必须生效
        assert c2.execute(text("PRAGMA foreign_keys")).scalar() == 1
    eng.dispose()


def test_foreign_key_enforced(tmp_path):
    s = Settings(_env_file=None, data_dir=tmp_path / "data")
    eng = create_db_engine(s)
    with eng.begin() as c:
        c.execute(text("CREATE TABLE p (id TEXT PRIMARY KEY)"))
        c.execute(text("CREATE TABLE ch (id TEXT PRIMARY KEY, p_id TEXT NOT NULL REFERENCES p(id))"))
    with pytest.raises(IntegrityError):
        with eng.begin() as c:
            c.execute(text("INSERT INTO ch (id, p_id) VALUES ('x','missing')"))
    eng.dispose()


def test_uuid_and_ms_helpers():
    assert len(new_uuid()) == 36
    assert isinstance(now_ms(), int) and now_ms() > 1_700_000_000_000
```

- [ ] **Step 2: 运行确认失败**

Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_db.py -q`
Expected: FAIL。

- [ ] **Step 3: 实现**

- `Base.metadata = MetaData(naming_convention={...})`（`ix`、`uq`、`ck`、`fk`、`pk` 规则齐全，后续手写部分唯一索引名时显式命名）。
- `create_db_engine`：`settings.ensure_data_dirs()`；`sqlalchemy_url`；`connect_args={"check_same_thread": False}`；`pool_pre_ping=True`；用 `event.listens_for(engine, "connect")` 在每条连接上执行 `PRAGMA foreign_keys=ON`、`PRAGMA journal_mode=WAL`、`PRAGMA busy_timeout=5000`、`PRAGMA synchronous=NORMAL`。注意 `journal_mode` 设置失败时抛出明确错误（不要在只读文件上静默继续）。
- `sessionmaker(autoflush=False, expire_on_commit=False)`。
- `session_scope` 的签名与行为写入 docstring；阶段一所有 service 使用它或显式事务。

- [ ] **Step 4: 运行测试确认通过**

Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_db.py -q`
Expected: PASS。

- [ ] **Step 5: 提交**

```powershell
git add backend/app/db backend/tests/test_db.py
git commit -m "feat: SQLite engine with PRAGMAs and session helpers"
```

---

### Task 4: 31 张表的 SQLAlchemy 模型

**Files:**
- Create: `backend/app/models/__init__.py`、`question_bank.py`、`document.py`、`ai.py`、`practice.py`、`exam.py`、`system.py`、`tasks.py`
- Test: `backend/tests/test_models_schema.py`

**Interfaces:**
- Produces（表名 → 类名）：
  - `question_banks→QuestionBank`、`categories→Category`、`questions→Question`、`question_versions→QuestionVersion`、`knowledge_points→KnowledgePoint`、`question_knowledge_points→QuestionKnowledgePoint`
  - `documents→Document`、`document_pages→DocumentPage`
  - `ai_providers→AiProvider`、`ai_models→AiModel`、`ai_tasks→AiTask`、`ai_task_logs→AiTaskLog`、`ai_usage_logs→AiUsageLog`
  - `practice_sessions→PracticeSession`、`answer_records→AnswerRecord`、`answer_attachments→AnswerAttachment`、`grading_results→GradingResult`、`wrong_questions→WrongQuestion`、`review_records→ReviewRecord`、`favorites→Favorite`
  - `exam_papers→ExamPaper`、`exam_questions→ExamQuestion`、`exam_records→ExamRecord`
  - `app_settings→AppSetting`、`backup_records→BackupRecord`、`question_tags→QuestionTag`、`question_tag_relations→QuestionTagRelation`
  - `grading_adjustments→GradingAdjustment`、`learning_daily_stats→LearningDailyStat`
  - `background_tasks→BackgroundTask`、`background_task_logs→BackgroundTaskLog`
  - `app.models` 导入后 `Base.metadata.tables` 含全部 31 张表。
- Consumes: Task 3 的 `Base` 与 mixin。

- [ ] **Step 1: 写失败的模型测试**

```python
# backend/tests/test_models_schema.py（仅列关键断言，完整测试按此写法补齐）
import pytest
from sqlalchemy import inspect, select
from sqlalchemy.exc import IntegrityError

from app.core.config import Settings
from app.db.base import Base
from app.db.engine import create_db_engine, create_session_factory
import app.models  # noqa: F401 必须导入全部模型


BUSINESS_TABLES = {
    "question_banks", "categories", "questions", "question_versions",
    "knowledge_points", "question_knowledge_points", "documents", "document_pages",
    "ai_providers", "ai_models", "ai_tasks", "ai_task_logs", "ai_usage_logs",
    "practice_sessions", "answer_records", "answer_attachments", "grading_results",
    "wrong_questions", "review_records", "favorites", "exam_papers", "exam_questions",
    "exam_records", "app_settings", "backup_records", "question_tags",
    "question_tag_relations", "grading_adjustments", "learning_daily_stats",
    "background_tasks", "background_task_logs",
}


def test_all_tables_exist(tmp_path):
    ...  # create_all 后 set(inspect(engine).get_table_names()) == BUSINESS_TABLES


def test_partial_unique_indexes_present(tmp_path):
    ...  # 查 sqlite_master：uq_question_banks_name、uq_answer_records_latest、
    # uq_grading_results_current、uq_categories_root_name、uq_categories_sibling_name、
    # uq_knowledge_points_root_name、uq_knowledge_points_sibling_name、uq_ai_providers_name、
    # uq_ai_models_provider_model 等索引 SQL 含 WHERE


def test_question_type_check(tmp_path):
    ...  # questions.type 非法值 -> IntegrityError


def test_bank_name_unique_only_when_not_deleted(tmp_path):
    ...  # 同名两个 active -> IntegrityError；软删除后同名可再建


def test_answer_and_grading_current_uniques(tmp_path):
    ...  # 同一 (session, question) 两条 is_latest=1 -> IntegrityError；is_latest=0 可多条
    ...  # 同一 answer 两条 is_current=1 的 grading_results -> IntegrityError


def test_tags_case_insensitive_unique(tmp_path):
    ...  # "Python" 与 "python" -> IntegrityError


def test_defaults(tmp_path):
    ...  # Question(review_status 默认 approved)、Question.created_via 默认 manual、
    ...  # BackgroundTask.status 默认 pending、ExamPaper.status 默认 published
```

- [ ] **Step 2: 运行确认失败**

Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_models_schema.py -q`
Expected: FAIL（模型不存在）。

- [ ] **Step 3: 实现全部模型**

严格按 `docs/01-database-schema.md` 第 3 章的字段、类型、NOT NULL、CHECK、唯一/部分唯一索引、外键与 ON DELETE 规则实现；每个字段必须与文档一致。额外实现要求：

- 所有类继承 `Base`；PK 使用 `UUIDPrimaryKeyMixin`；`created_at/updated_at` 使用 `TimestampMixin`（在需要时显式覆盖；字段可空性以 Schema 文档为准）。
- 字符串枚举使用 `CheckConstraint`；字段长度至少满足 UUID 36 字符；JSON 字段为 `Text`。
- 部分唯一索引使用 `Index(..., unique=True, sqlite_where=text("..."))`，名称与 Schema 文档一致：`uq_question_banks_name`、`uq_categories_root_name`、`uq_categories_sibling_name`、`uq_knowledge_points_root_name`、`uq_knowledge_points_sibling_name`、`uq_ai_providers_name`、`uq_ai_models_provider_model`、`uq_answer_records_latest`、`uq_grading_results_current`。
- `question_tags.name` 使用 `COLLATE NOCASE` 唯一（如 column `collation="NOCASE"` + `unique=True`）。
- `exam_questions` 唯一 `(paper_id, question_id)` 与 `(paper_id, order_no)`；外键 `exam_records.session_id` 唯一。
- `ai_tasks.background_task_id` 与 `documents.latest_task_id` 指向 `background_tasks`；`answer_records.recognition_task_id`、`answer_attachments.recognition_task_id`、`backup_records.task_id` 同样指向 `background_tasks`。
- `background_tasks.retry_of_task_id` 自引用、`ON DELETE SET NULL`。
- 暂不写 ORM relationship；后续 service 用显式查询；保持模型可 `create_all`。
- `models/__init__.py` 导入所有模块与类，确保 `import app.models` 后 metadata 完整。

- [ ] **Step 4: 运行测试确认通过**

Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_models_schema.py -q`
Expected: PASS。

- [ ] **Step 5: 提交**

```powershell
git add backend/app/models backend/tests/test_models_schema.py
git commit -m "feat: complete 31-table SQLAlchemy schema"
```

---

### Task 5: 初始 Alembic 迁移与设置种子

**Files:**
- Create: `backend/alembic.ini`、`backend/migrations/env.py`、`backend/migrations/script.py.mako`、`backend/migrations/versions/0001_initial_schema.py`、`backend/app/db/seed.py`
- Test: `backend/tests/test_migrations.py`、`backend/tests/test_seed.py`

**Interfaces:**
- Produces:
  - Alembic revision id `initial_schema`，down_revision `None`；`upgrade head` 创建 31 张业务表；`downgrade base` 移除它们（保留 `alembic_version`）。
  - `seed_default_settings(session) -> int`（幂等；返回新增数量）。
  - `app.core.config.Settings` 增加 `alembic_config_path` 若有需要。
- Consumes: Task 4 的 `Base.metadata`；Task 1 的 `Settings`。

- [ ] **Step 1: 写失败测试**

```python
# backend/tests/test_migrations.py
from pathlib import Path
import pytest
from alembic import command
from alembic.config import Config
from sqlalchemy import create_engine, inspect

from app.models import __all__ as _models  # 确保模型已导入
from app.db.base import Base
from app.db.seed import seed_default_settings


def _cfg(db_path: Path) -> Config:
    cfg = Config("backend/alembic.ini")
    cfg.attributes["sqlalchemy_url"] = f"sqlite+pysqlite:///{db_path.as_posix()}"
    return cfg


def test_upgrade_head_creates_all_tables(tmp_path):
    db = tmp_path / "test.db"
    command.upgrade(_cfg(db), "head")
    names = set(inspect(create_engine(f"sqlite:///{db.as_posix()}")).get_table_names())
    assert names == set(Base.metadata.tables) | {"alembic_version"}


def test_downgrade_base_removes_business_tables(tmp_path):
    ...  # command.downgrade(cfg, "base") 后没有任何业务表


def test_seed_is_idempotent_and_complete(tmp_path):
    ...  # 用迁移后的库创建 session，第一次 seed 返回 > 0，第二次返回 0；关键 key 存在且值正确
```

- [ ] **Step 2: 运行确认失败**

Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_migrations.py backend/tests/test_seed.py -q`
Expected: FAIL。

- [ ] **Step 3: 实现 Alembic 配置、迁移与种子**

- `alembic.ini`：`script_location = %(here)s/migrations`、`prepend_sys_path = %(here)s`、`sqlalchemy.url =`（占位，env.py 解析）、`file_template` 可选。
- `env.py`：`target_metadata = Base.metadata`；优先读取 `config.attributes["sqlalchemy_url"]`，否则 `Settings().sqlalchemy_url`；`render_as_batch=True`、`compare_type=True`；对迁移连接设置 `PRAGMA foreign_keys=ON`；使用 `poolclass=pool.NullPool`；在线/离线两种模式均可运行。
- 生成/编写 `0001_initial_schema.py`：完整 31 张表、CHECK、FK、唯一/普通索引、部分唯一索引、nocase 索引。推荐先 `alembic revision --autogenerate -m "initial schema"` 再人工核对补齐（SQLite 自动生成可能漏掉部分索引/CHECK/服务器默认；以 `Base.metadata` 为准）。**必须**在测试里断言所有关键部分唯一索引存在。
- 迁移中的 `op.create_table` 对每个 `created_at/updated_at NOT NULL` 无 server_default 时，不要依赖数据库默认；models 的 Python 默认值负责普通插入；迁移后测试用原生 SQL 插入带时间戳数据。
- `seed.py`：`DEFAULT_SETTINGS` 覆盖 Schema 文档第 3.6 节列出的所有 key；`seed_default_settings` 只补齐缺失 key，不覆盖已有值；value 用 `json.dumps(ensure_ascii=False)`；每行 UUID 主键、`created_at/updated_at=now_ms()`。此文件在 Task 6 与 Settings 校验定义共用默认值，避免重复源（可让 settings defs 从 seed 导入或反之，选一处常量）。

- [ ] **Step 4: 运行测试确认通过**

Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_migrations.py backend/tests/test_seed.py -q`
Expected: PASS。

- [ ] **Step 5: 手工验证 CLI 迁移**

```powershell
cd backend
..\.venv\Scripts\python.exe -m alembic -c alembic.ini upgrade head
..\.venv\Scripts\python.exe -m alembic -c alembic.ini downgrade base
..\.venv\Scripts\python.exe -m alembic -c alembic.ini upgrade head
```

Expected: 均成功；`AQB_DATA_DIR` 指向临时目录避免污染项目数据。测试后清理临时目录。

- [ ] **Step 6: 提交**

```powershell
git add backend/alembic.ini backend/migrations backend/app/db/seed.py backend/tests
git commit -m "feat: initial Alembic migration and default settings seed"
```

---

### Task 6: 设置校验服务与系统接口

**Files:**
- Create: `backend/app/core/settings_defs.py`、`backend/app/services/settings_service.py`、`backend/app/services/dashboard_service.py`、`backend/app/api/__init__.py`、`backend/app/api/deps.py`、`backend/app/api/v1/__init__.py`、`backend/app/api/v1/system.py`
- Modify: `backend/app/main.py`（lifespan、数据库引擎/会话工厂、路由、静态前端预留）、`backend/app/db/seed.py`（复用 settings defs 默认值）
- Test: `backend/tests/test_settings_service.py`、`backend/tests/test_system_api.py`、`backend/tests/conftest.py`（增加数据库/app 夹具）

**Interfaces:**
- Produces:
  - `app.core.settings_defs.DEFAULT_SETTINGS: dict[str, Any]`、`SETTING_SPECS: dict[str, SettingSpec]`、`validate_setting(key, value)`
  - `get_settings_map(session) -> dict[str, Any]`
  - `update_settings(session, changes: dict[str, Any]) -> dict[str, Any]`（未知 key/非法值抛 `RequestValidationFailed`，HTTP 422/42200）
  - `get_db`（FastAPI 依赖，`request.app.state.session_factory`）
  - 路由：`GET /api/v1/system/health`、`GET /api/v1/system/info`、`GET /api/v1/dashboard`、`GET /api/v1/settings`、`PUT /api/v1/settings`
  - `create_app` 生命周期：`ensure_data_dirs` → 建 engine/session factory → 若 `AQB_AUTO_MIGRATE=true` 执行 `alembic upgrade head` → `seed_default_settings` → 运行；关闭时 dispose engine。
- Consumes: Task 1 Settings、Task 5 迁移/种子、Task 2 响应/错误。

- [ ] **Step 1: 写失败测试**

```python
# backend/tests/test_settings_service.py
import pytest
from app.core.errors import RequestValidationFailed
from app.services.settings_service import get_settings_map, update_settings


def test_defaults_and_update(session):
    mp = get_settings_map(session)
    assert mp["security.upload_max_file_mb"] == 100
    update_settings(session, {"security.upload_max_file_mb": 50, "review.include_exams": True})
    assert get_settings_map(session)["security.upload_max_file_mb"] == 50


def test_rejects_unknown_key_and_bad_values(session):
    with pytest.raises(RequestValidationFailed):
        update_settings(session, {"not.a.key": 1})
    with pytest.raises(RequestValidationFailed):
        update_settings(session, {"security.allowed_cidrs": ["not-a-cidr"]})
    with pytest.raises(RequestValidationFailed):
        update_settings(session, {"stats.timezone": "Mars/Phobos"})
    with pytest.raises(RequestValidationFailed):
        update_settings(session, {"stats.subjective_correct_ratio": 2})
```

```python
# backend/tests/test_system_api.py（关键断言）
def test_health_envelope_and_checks(client):
    r = client.get("/api/v1/system/health")
    assert r.status_code == 200
    body = r.json()
    assert body["code"] == 0
    assert body["data"]["checks"]["database"]["ok"] is True
    assert "worker" in body["data"]["checks"] and "ocr" in body["data"]["checks"]

def test_health_degraded_without_worker_heartbeat(client):
    ...  # 删除 heartbeat 文件 -> status == "degraded"、worker.ok is False

def test_info_has_no_secrets(client):
    data = client.get("/api/v1/system/info").json()["data"]
    assert "api_key" not in str(data).lower()
    assert data["app_version"]

def test_dashboard_counts_real_rows(client, session):
    ...  # 插入 bank、1 个 approved 题、1 个 pending_review 题、1 个未掌握错题、1 个待确认评分
    ...  # 断言 counts.questions_approved == 1、questions_pending_review == 1 等

def test_settings_get_put(client):
    ...  # GET 返回 items；PUT 修改 upload_max_file_mb 后 GET 反映；非法值 422/42200
```

- [ ] **Step 2: 运行确认失败**

Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_settings_service.py backend/tests/test_system_api.py -q`
Expected: FAIL。

- [ ] **Step 3: 实现**

- `settings_defs.py`：定义每个 key 的默认值、类型/合法范围验证函数；验证覆盖 Schema 文档所列全部 key（CIDR 用 `ipaddress.ip_network`，时区用 `zoneinfo.ZoneInfo`，比例 0–1，整数范围，枚举合法值，JSON 结构基本校验）。`DEFAULT_SETTINGS` 与 seed 共用同一来源。`
- `settings_service.py`：查询/更新 `app_settings`；更新使用短事务；保留 `updated_at`；返回完整 map；错误带字段名。
- `dashboard_service.py`：只做计数查询（approved/pending questions、documents、parsing/failed、wrong active、due reviews、pending gradings、pending/failed tasks 24h、recent sessions/tasks）；不得写死示例数字；查询表可能为空但结构正确。
- `api/deps.py`：`get_db` 生成器，使用 `request.app.state.session_factory`，finally close。
- `system.py`：
  - health：`SELECT 1` 数据库检查；Worker 心跳从 `data/worker.heartbeat`（文件内容为毫秒时间戳；超过 30 秒视为不健康）；OCR 检测 `shutil.which(tesseract_cmd or "tesseract")`；storage 目录可写检查；迁移 current/head（Alembic `ScriptDirectory`/`MigrationContext`）；子项失败时 `status="degraded"`，数据库失败 HTTP 503/code 50301。
  - info：版本从 `app.__version__`（设为 `"0.1.0"`）、Python/platform、网段、上传限制、扩展名、OCR、AI 计数、worker 状态、时区、主题默认值；**不返回密钥和环境变量全集**。
  - settings、dashboard 路由按 API 文档。
- `main.py` 生命周期：创建 `data/`、engine、session factory；auto_migrate 时运行 alembic；seed；`app.state` 保存 `settings/session_factory/engine`；关闭 dispose。`create_app` 接受测试注入的 Settings（不读用户真实 data 目录）。注册路由器 `/api/v1`。Request ID 必须包住后续 Task 8 加入的、会主动拒绝请求的中间件。
- 夹具：`session`/`client`；测试库可用 `Base.metadata.create_all` + seed（迁移另有测试）；确保每个测试临时目录互不影响。

- [ ] **Step 4: 运行测试确认通过**

Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_settings_service.py backend/tests/test_system_api.py -q`
Expected: PASS。

- [ ] **Step 5: 提交**

```powershell
git add backend/app backend/tests
git commit -m "feat: settings validation and system/dashboard APIs"
```

---

### Task 7: 后台任务队列、Worker 与任务接口

**Files:**
- Create: `backend/app/workers/__init__.py`、`queue.py`、`context.py`、`registry.py`、`runner.py`、`handlers.py`（空注册）、`backend/app/worker.py`、`backend/app/api/v1/tasks.py`
- Modify: `backend/app/main.py`（注册 tasks 路由）
- Test: `backend/tests/test_task_queue.py`、`test_worker.py`、`test_tasks_api.py`

**Interfaces:**
- Produces:
  - `enqueue_task(session_factory, *, task_type, payload, related_entity_type=None, related_entity_id=None, priority=0, max_attempts=3, timeout_seconds=None, retry_of_task_id=None) -> str`
  - `claim_next_task(session_factory, *, worker_id, lease_seconds, now_ms=None) -> TaskRow | None`
  - `reclaim_expired_tasks(session_factory, now_ms=None) -> int`
  - `TaskContext`：`task_id`、`payload: dict`、`session_factory`、`log(level, message, details=None)`、`set_progress(value)`、`check_cancelled()`（取消时抛 `TaskCancelled`）、`heartbeat()`
  - `TaskResult(status="succeeded"|"partial", result: dict | None = None, progress: int = 100)`
  - `TransientTaskError`、`PermanentTaskError`、`TaskCancelled`
  - `HandlerRegistry.register(task_type, handler)` / `.get(task_type)`
  - `TaskWorker(session_factory, registry, settings, worker_id=...)`：`run_once() -> bool`、`run_forever(stop_event=None)`、写 `worker.heartbeat`
  - 路由：`GET /tasks`、`GET /tasks/{id}`、`GET /tasks/{id}/logs`、`POST /tasks/{id}/cancel`、`POST /tasks/{id}/retry`、`GET /tasks/{id}/download`（无文件 404）
  - `python -m app.worker` 入口（阶段一可无业务处理器；测试通过 registry 注入）
- Consumes: Task 3/4/6 的 engine/session/模型/中间件；Task 2 的错误信封。

- [ ] **Step 1: 写失败测试（队列与 Worker）**

```python
# backend/tests/test_task_queue.py
def test_enqueue_claim_order(session_factory):
    t_low = enqueue_task(session_factory, task_type="backup", payload={}, priority=0)
    t_high = enqueue_task(session_factory, task_type="backup", payload={}, priority=5)
    # claim: 先 high；claim 后为 running，写 worker_id/lease/started_at；再 claim 为空

def test_concurrent_claim_never_double(session_factory):
    # 两个线程同时 claim_next_task，总计只能有 1 个成功（SQLite 短事务 + 条件 UPDATE）
```

```python
# backend/tests/test_worker.py
def test_handler_success_logs_progress(session_factory, settings):
    # 注册 handler：ctx.log("info","started")，set_progress(50)，返回 TaskResult(result={"x":1})
    # worker.run_once() -> task status succeeded, progress 100, result_json 含 x，日志按时间可查

def test_transient_retry_then_fail(session_factory):
    # max_attempts=2；handler 每次 raise TransientTaskError("net")
    # 第一次 run_once -> pending/attempt=2；第二次 -> failed，error_message 含 net

def test_permanent_and_unknown_errors_fail(session_factory):
    # PermanentTaskError 与 RuntimeError 都直接 failed（不无限重试）

def test_cancel_pending_and_running(session_factory):
    # pending 任务 request_cancel -> cancelled
    # running handler 循环调用 ctx.check_cancelled；另一线程调用 cancel -> TaskCancelled -> cancelled

def test_expired_lease_reclaimed(session_factory):
    # 手动将任务置 running 且 lease_expires_at 过去；reclaim 后回 pending 且 attempt+1；
    # 超过 max_attempts 则 failed
```

- [ ] **Step 2: 运行确认失败**

Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_task_queue.py backend/tests/test_worker.py -q`
Expected: FAIL。

- [ ] **Step 3: 实现队列、Worker、处理器注册与 API**

关键实现要求：

- claim：单条带条件的 `UPDATE ... WHERE status='pending' AND id = (SELECT ... ORDER BY priority DESC, created_at ASC LIMIT 1) ... RETURNING id`，或等价的事务内条件更新；必须保证并发下同一任务只被领取一次；SQLite 写冲突按 `busy_timeout` 等待；不持有事务执行 handler。
- 租约/心跳：`lease_expires_at`、`heartbeat_at`、`worker_id`、`started_at`；执行时后台心跳线程续租并读取 `cancel_requested`；`reclaim_expired_tasks` 扫描过期任务：若 `attempt < max_attempts` → `pending` 且 `attempt+1`、清 worker/lease、写日志；否则 `failed`。日志写明回收原因。
- 取消：pending 直接 cancelled；running 置 `cancel_requested=1`，由 `TaskContext.check_cancelled()` 在检查点抛出；处理器必须定期检查（在实现文档/指令中说明）。API 取消 running 返回 200 且状态仍为 running（已请求取消），终态后变 cancelled。
- 错误：未知异常默认 `failed`；只有 `TransientTaskError` 才自动重试；`TaskResult.partial` 写 `partial`；进度 0–100 校验。
- 任务日志：`ctx.log` 写 `background_task_logs`；Worker 自身记录领取、失败、重试、取消；日志不得含密钥。
- 处理器注册表：阶段一在 `handlers.py` 提供 `build_default_registry()`（当前为空）；Worker 未找到处理器时 `failed`，error_code=`handler_missing`，日志明确。
- Worker 入口：读取 Settings、建 engine/session factory、注册表、写心跳文件、轮询 `run_once`，收到 SIGINT/SIGTERM/KeyboardInterrupt 停止；心跳文件每轮更新。
- API：分页列表、详情、日志（按时间升序）、取消/重试（终态校验）、download 404；返回统一信封。
- `TaskRow` 可用 dataclass 或 ORM（expire_on_commit=False）；`run_once` 测试可同步调用。
- 记录任务时关联 `related_entity_type/id` 与 `retry_of_task_id`。

- [ ] **Step 4: 运行测试确认通过**

Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_task_queue.py backend/tests/test_worker.py backend/tests/test_tasks_api.py -q`
Expected: PASS。

- [ ] **Step 5: 提交**

```powershell
git add backend/app backend/tests
git commit -m "feat: SQLite-backed task queue, worker and task APIs"
```

---

### Task 8: 访问控制中间件、局域网启动与 Worker 入口

**Files:**
- Create: `backend/app/core/settings_cache.py`、`backend/app/core/middleware.py`（扩展）、`backend/app/core/network.py`、`backend/app/run.py`、`scripts/start.ps1`、`scripts/start.bat`
- Modify: `backend/app/main.py`、`backend/app/worker.py`、`backend/app/api/v1/system.py`（设置变更失效缓存）
- Test: `backend/tests/test_security_middleware.py`、`backend/tests/test_network.py`、`backend/tests/test_startup.py`

**Interfaces:**
- Produces:
  - `SettingsCache(session_factory, ttl_seconds=5.0)`：`get() -> dict[str, Any]`（只读、线程安全、可 `invalidate()`）；DB 不可用时抛 `UnavailableError`。
  - 中间件：`CidrAllowlistMiddleware`、`OriginCorsMiddleware`、`RateLimitMiddleware`、`BodySizeLimitMiddleware`、`SecurityHeadersMiddleware`
  - `detect_lan_ip() -> str`、`resolve_bind_host(settings) -> str`
  - `app.run` CLI：`--host`、`--port`、`--no-worker`；启动 Worker 子进程、Uvicorn、打印访问地址、退出时终止 Worker。
- Consumes: Task 6 的 Settings 缓存/接口、Task 7 Worker、Task 2 响应/错误。

- [ ] **Step 1: 写失败测试**

```python
# backend/tests/test_security_middleware.py（核心断言）
def test_cidr_denies_external_and_allows_private(app_settings, client_factory):
    ...  # TestClient(app, client=("203.0.113.5", 1234)) -> 403, code 40301, request_id 存在
    ...  # 设为 allowed_cidrs=["203.0.113.0/24"] 后同一 IP 通过

def test_origin_check_and_preflight(app_settings):
    ...  # POST JSON，Origin http://evil.example -> 403；同源 Origin 正常
    ...  # OPTIONS 预检对允许来源返回 204 + ACAO，对不允许来源 403

def test_rate_limit_returns_429_with_retry_after(app_settings):
    ...  # 把 default_per_minute 设为 2，连发 3 次业务写入 -> 第 3 次 429/42901 + Retry-After

def test_body_limit_returns_413(app_settings):
    ...  # upload_max_request_mb=1，POST 1.1MB -> 413/41301，仍有信封与 request_id

def test_security_headers_on_all_responses(app_settings):
    ...  # 200、403、404、500 都含 X-Content-Type-Options、CSP、X-Frame-Options、Referrer-Policy

def test_error_responses_have_request_id(app_settings):
    ...  # 403/413/429/503 都具有 X-Request-ID == body.request_id
```

```python
# backend/tests/test_network.py
def test_resolve_explicit_and_auto(monkeypatch):
    s = Settings(_env_file=None, host="192.168.1.20")
    assert resolve_bind_host(s) == "192.168.1.20"
    monkeypatch.setattr("app.core.network.detect_lan_ip", lambda: "10.0.0.8")
    s2 = Settings(_env_file=None, host=None)
    assert resolve_bind_host(s2) == "10.0.0.8"
    assert resolve_bind_host(Settings(_env_file=None, host="0.0.0.0")) == "0.0.0.0"

def test_detect_lan_ip_returns_ipv4():
    ip = detect_lan_ip()
    assert re.fullmatch(r"\d+\.\d+\.\d+\.\d+", ip)
```

```python
# backend/tests/test_startup.py（集成烟雾）
def test_server_and_worker_start(tmp_path):
    # 绑定空闲端口；env 设置 AQB_DATA_DIR/AQB_DATABASE_PATH/AQB_AUTO_MIGRATE=true；
    # 启动 .venv\Scripts\python.exe -m app.run --host 127.0.0.1 --port <port>
    # 轮询 /api/v1/system/health 直至 200 且 worker.ok is True（超时 30s）；
    # 终止进程树并清理。Windows 用 taskkill /T /F 或创建新的进程组。
```

- [ ] **Step 2: 运行确认失败**

Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_security_middleware.py backend/tests/test_network.py -q`
Expected: FAIL。

- [ ] **Step 3: 实现**

**中间件顺序（Starlette：后添加者更靠外）：** 依次添加 `BodySizeLimitMiddleware` → `RateLimitMiddleware` → `CidrAllowlistMiddleware` → `OriginCorsMiddleware` → `RequestIDMiddleware` → `SecurityHeadersMiddleware`。最终由外到内：安全响应头 → Request ID → CORS/Origin → CIDR → 限流 → 请求体大小 → 路由。安全响应头在最外层，使 Request ID 自己产生的 500 响应也带安全头；Request ID 包住所有会主动返回 403/413/429/503 的中间件。若实际框架顺序与此不符，以中间件栈真实顺序为准并补齐测试。

- CIDR：客户端 IP 取 ASGI `scope["client"][0]`，不信任 `X-Forwarded-For`；回环 `127.0.0.1/::1` 始终允许（便于本机健康检查）；`security.allowed_cidrs` 变更后通过缓存失效生效（PUT settings 调用 `settings_cache.invalidate()`）。缓存读取失败时返回 503（50301）而不是放开。
- Origin/CORS：只处理带 `Origin` 的请求；安全方法放行；非安全方法若 Origin 同源（与请求 scheme + Host 匹配）或命中 `security.cors_origins` 放行并回写 `Access-Control-Allow-Origin`，否则 403。`OPTIONS` 预检在允许来源时返回 204（含 Methods/Headers），否则 403。`security.origin_check=false` 时关闭校验但仍按允许来源输出 CORS 头。
- 限流：按客户端 IP + 类别（上传：POST /documents、POST /answers/*/attachments；AI：/ai/*、/answers/*/recognize、/answers/*/grade、/answers/*/recognition；其余默认）固定窗口/令牌桶；配置 `security.rate_limit`；超限 429 + `Retry-After`；内存实现需定期清理。限流响应同样带 envelope 与 request_id。
- 请求体大小：`security.upload_max_request_mb`；Content-Length 超限直接 413；unwrap receive 计数，读取过程中超限返回 413（若响应已开始则无法撤回，写明确日志）。不把上传内容读入内存后长期保留。
- 安全头：`X-Content-Type-Options: nosniff`、`X-Frame-Options: DENY`、`Referrer-Policy: no-referrer`、`Permissions-Policy`（最小化）、`Content-Security-Policy`（`default-src 'self'; img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; script-src 'self'; font-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'`）。作用于静态与 API 响应，包括错误。
- `SettingsCache`：短 TTL（5 秒）+ 显式失效；线程锁；使用独立 session；不可用时抛错。
- `detect_lan_ip`：socket UDP connect 技巧（不实际发包）获取首选地址；若为私有 IPv4 且非回环则返回；否则扫描 `socket.getaddrinfo(socket.gethostname(), None, AF_INET)` 选私有地址；否则回退 `127.0.0.1`。不要把公网 IP 当默认绑定。
- `app.run`：
  - 设置 `AQB_` 环境，`Settings`，`ensure_data_dirs`，必要时 `auto_migrate`；
  - host 解析顺序：CLI `--host` > `AQB_HOST`（`auto`/空调用 detect）> 自动；
  - 启动 Worker 子进程（`sys.executable -m app.worker`，cwd 与当前一致）；
  - `uvicorn.run(app, host=host, port=port, log_level=...)`；打印 `http://<host>:<port>` 与 `http://<lan_ip>:<port>`；
  - 负责终止 Worker、清理；`--no-worker` 供测试/调试。
- `scripts/start.ps1` 与 `start.bat`：切换到 `backend/` 后调用 venv python `-m app.run`，转发参数；不要求用户手动激活 venv。
- Worker 入口：保持 `python -m app.worker` 可直接运行；启动时 seed 设置、校验迁移（缺失表给出明确错误），写心跳文件；收到停止信号退出。
- system API 的 `PUT /settings` 成功后失效缓存；`/system/health` 使用缓存。

- [ ] **Step 4: 运行测试确认通过**

Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_security_middleware.py backend/tests/test_network.py -q`
Expected: PASS。

- [ ] **Step 5: 运行启动烟雾（可标 slow，单独运行）**

Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_startup.py -q`
Expected: PASS（如环境无法启动子进程，记录原因并人工按以下命令验证，不伪造通过）:

```powershell
cd backend
$env:AQB_AUTO_MIGRATE="true"
$env:AQB_DATA_DIR="$env:TEMP\aqb-smoke-data"
..\.venv\Scripts\python.exe -m app.run --host 127.0.0.1 --port 8123
# 另一个终端：
curl http://127.0.0.1:8123/api/v1/system/health
```

- [ ] **Step 6: 提交**

```powershell
git add backend scripts backend/tests
git commit -m "feat: security middleware, LAN binding and worker entrypoint"
```

---

### Task 9: 前端外壳、主题框架与真实仪表盘

**Files:**
- Create: `frontend/index.html`、`frontend/css/tokens.css`、`theme.css`、`base.css`、`components.css`、`app.css`
- Create: `frontend/js/theme-init.js`、`theme.js`、`api.js`、`router.js`、`shell.js`、`app.js`、`pages/dashboard.js`、`components/notice.js`
- Create: `frontend/assets/fonts/Saira.ttf`（从 `C:\Users\ASUS\.dsh\skills\endfield-ui-skill-main\templates\flutter\fonts\` 复制）与 `OFL.txt`；`frontend/assets/vendor/endfield/endfield.css`（可选，按需适配）与许可说明。
- Modify: `backend/app/main.py`（静态资源 + SPA 回退）
- Test: `backend/tests/test_frontend_static.py`

**Interfaces:**
- Produces:
  - 静态路由：`/css/*`、`/js/*`、`/assets/*`；`GET /` 返回 `frontend/index.html`；非 `/api` 的未知路径若不存在静态文件则回退 `index.html`（支持 SPA）；`/api/*` 未知路径始终返回 JSON 404 信封。
  - 前端：`index.html`（无内联脚本/样式）、主题初始化、哈希/History 路由（当前只有 `/`）、AppShell、真实 `GET /api/v1/dashboard` 与 `GET /api/v1/system/health` 渲染。
- Consumes: Task 6/8 的 API。

- [ ] **Step 1: 写失败测试**

```python
# backend/tests/test_frontend_static.py
def test_index_and_assets(client):
    r = client.get("/")
    assert r.status_code == 200 and "text/html" in r.headers["content-type"]
    assert 'src="/js/app.js"' in r.text
    assert "AI 智能题库" in r.text
    assert '<script>' not in r.text  # 无内联脚本，符合 CSP
    assert client.get("/css/tokens.css").status_code == 200
    assert client.get("/js/app.js").status_code == 200
    assert client.get("/assets/fonts/Saira.ttf").status_code == 200

def test_spa_fallback_but_not_for_api(client):
    assert client.get("/some/spa/route").status_code == 200
    r = client.get("/api/v1/does-not-exist")
    assert r.status_code == 404 and r.json()["code"] == 40401

def test_theme_toggle_memory_assets_present():
    # 读取 frontend/js/theme-init.js 与 theme.js：包含 localStorage key "aqb.theme"、
    # 设置 documentElement.dataset.theme；index.html 引用 theme-init.js
```

- [ ] **Step 2: 运行确认失败**

Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_frontend_static.py -q`
Expected: FAIL。

- [ ] **Step 3: 实现前端外壳与静态服务**

- **变体卡落地：** `<html lang="zh-CN" data-theme="dark" data-ef-variant="nightshift">`（或等价 data-ef-* 属性 + CSS 变量）；默认深色；主题初始化脚本在首屏前读取 `localStorage['aqb.theme']`，仅接受 `dark`/`light`；切换按钮更新 `data-theme`、`aria-pressed`、`aria-label` 并写入 localStorage。
- **视觉：** 采用 Endfield 规则：单一 lime 强调色、纸/板/墨分层、无圆角、可点击元素切角、细线分区、宽体英文眉标 `// OVERVIEW` + 中文标题、真实数字（来自 API）；红色仅删除（阶段一无删除）；主视觉为仪表盘「待处理队列」真实计数；不使用外部字体 CDN/图标库；Saira 自托管（OFL 随附），中文走系统黑体栈。
- **应用壳：** 顶栏（品牌、当前页、主题切换）、桌面左导航（当前只有「总览」；后续阶段加入页面）、移动端抽屉导航；不显示点击无效的占位入口。
- **API 客户端：** `apiGet(path)` 与后续写请求的基础实现；解析 `{code,message,data,request_id}`；非 0 code 抛包含 code/message/request_id 的错误；网络错误提示；不把密钥/敏感信息写入日志。
- **路由：** History API；当前 `/` 渲染仪表盘；404 时显示可返回总览的空态/错误页，不使用假内容。
- **仪表盘：** 真实展示 `/dashboard` 的 counts（待审核题目、待确认阅卷、今日到期复习、解析中任务、错题数等）与 `/system/health` 状态；无数据时显示空态说明与下一步（例如「还没有资料，去上传」但本阶段上传页未实现——只说明将在此开始，不放不可用按钮）；最近会话/任务列表来自真实数据；待确认数量标注「未计入正式成绩」。
- **静态服务：** 使用 `StaticFiles` 挂载 `css/js/assets`；`GET /` 返回 index；catch-all 先解析路径并限制在 `frontend/` 内（防路径穿越），只返回存在的静态文件或 index.html；`/api/` 前缀不参与回退。`data/` 目录不挂载、不可直接访问。
- 页面与 CSS 必须支持 360px 宽、键盘焦点可见、`prefers-reduced-motion`。

- [ ] **Step 4: 运行测试确认通过**

Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_frontend_static.py -q`
Expected: PASS。

- [ ] **Step 5: 手工验证（必须执行并记录结果）**

Start server as in Task 8. Open `http://127.0.0.1:8123/`; 确认：
- 仪表盘显示真实数字（空库时为 0），无假数据；健康状态可见；
- 切换深/浅主题，刷新后保持；`localStorage['aqb.theme']` 更新；
- 360px/390px 宽度无横向滚动；
- 键盘可操作主题按钮与导航（如接受，截屏/记录）。

- [ ] **Step 6: 提交**

```powershell
git add frontend backend/app/main.py backend/tests/test_frontend_static.py
git commit -m "feat: frontend shell, theme framework and real dashboard"
```

---

### Task 10: 阶段一验证、文档与完成报告

**Files:**
- Modify: `README.md`、`.env.example`（与最终实现一致）、`docs/00-implementation-plan.md` / `docs/02-api-schema.md`（若实现中产生需说明的差异，先更新设计文档）
- Create: `docs/phase-reports/phase-1.md`

**Interfaces:**
- Consumes: 全部 Task 1–9 的交付物。

- [ ] **Step 1: 运行全部测试**

```powershell
.\.venv\Scripts\python.exe -m pytest backend/tests -q
```

Expected: 全部 PASS；记录命令、时间、通过/跳过数量。

- [ ] **Step 2: 运行迁移回归与启动检查**

```powershell
cd backend
..\.venv\Scripts\python.exe -m alembic -c alembic.ini upgrade head
..\.venv\Scripts\python.exe -m alembic -c alembic.ini downgrade base
..\.venv\Scripts\python.exe -m alembic -c alembic.ini upgrade head
```

并再次按 Task 8 Step 5 启动服务、访问 `/api/v1/system/health`、`/api/v1/system/info`、`/`。记录实际输出；失败不勾选。

- [ ] **Step 3: 核对本阶段验收清单**

- [ ] 服务能正常启动（API + Worker，`AQB_AUTO_MIGRATE=true` 初始化成功）。
- [ ] 前后端通信：仪表盘真实读取 API。
- [ ] 数据库可读写：迁移 + seed + settings 更新 + 任务队列测试。
- [ ] 浅色/深色主题切换并记忆。
- [ ] 任务支持等待/执行/成功/部分成功/失败/取消/重试/日志。
- [ ] 网络安全中间件、上传大小配置、CIDR、Origin/CORS、限流已验证。
- [ ] 无账号/无硬编码 Key/无假数据/无占位按钮。
- [ ] 未审核题目/未确认评论的查询门禁在阶段一 schema 查询（dashboard 计数）中体现。

- [ ] **Step 4: 写阶段完成报告（按 AGENT.md 第十五章）**

`docs/phase-reports/phase-1.md` 必含：

- 阶段名称、完成状态；
- 本阶段完成内容（逐项）；
- 修改/新增文件清单（主要文件）；
- 数据库变更（31 张表、迁移 `initial_schema`、种子设置）；
- 测试情况（实际执行的命令与结果，不伪造）；
- 未解决问题（当前已知：Tesseract 未安装、AI 未配置、前端只有总览页；
- 风险提示；
- 下一阶段计划。

- [ ] **Step 5: 更新 README**

写明：环境要求、虚拟环境安装、依赖版本文件、启动命令、自动迁移、默认端口与访问地址、Tesseract 前置（阶段二需要）、**无账号导致的局域网数据共享/操作不可归属风险**、API Key 与主密钥独立保存、备份不含主密钥（后续阶段实现）。

- [ ] **Step 6: 提交并停止**

```powershell
git add .
git commit -m "docs: phase 1 verification and completion report"
```

**停止**：运行测试、汇报阶段一结果，等待用户验收。不得开始阶段二。
