# AQB Phase 0：现有项目审计

- 审计对象：AQB Next 重构前的现有 AQB 仓库（`/root/aqb`）
- 审计日期：2027-01-01
- Git 基线：`main` / `6cb5ec9 Add Windows desktop packaging scaffold (#1)`
- 应用版本：`backend/app/__init__.py` 为 `0.1.0`；Windows 安装器脚本写死 `1.0.0`
- 依据规范：仓库根目录 `AGENT_EXECUTION.md`（Phase 0、第 2–13 节、第 18 节）
- 审计范围：项目文档、后端服务与 API、数据模型与迁移、前端页面、后台任务、AI、文档解析/OCR、桌面壳、打包、CI 与测试基线
- 改动范围：本次只新增 Phase 0 文档；**未修改、移动或删除任何旧项目文件，未开始 Phase 1**

## 0. 审计方法与限制

本次审计采用静态代码核查为主：

1. 通读 `AGENT_EXECUTION.md`、`README.md`、`docs/architecture.md`、`docs/guide.md`、`docs/api.md`，以及桌面/打包/CI 说明。
2. 逐层阅读 `backend/app` 的全部业务模块、模型、迁移、路由、Worker handler 和相关测试；阅读前端 24 个页面模块与共享模块、桌面和打包脚本。
3. 将 `docs/openapi.json` 与 FastAPI 路由装饰器做机器化比对：**99 个 path、128 个 operation，数量与操作集合完全一致**。
4. 静态解析全部 161 个 Python 文件、37 个前端 JS 文件，未发现语法错误；`docs/openapi.json` 是合法 JSON。
5. 对 `AGENT_EXECUTION.md` 的目标要求做差距分析，并核对文档声明与源码实现是否一致。

限制：

- 当前主机只有 Python `3.11.2`，项目要求 Python `3.14`（`README.md:58`、`.github/workflows/build-windows-desktop.yml:23`）；FastAPI、SQLAlchemy、Alembic、pytest、tesserocr、PyMuPDF 等项目依赖均未安装，且没有 `.venv`。
- 因此本轮**没有执行 pytest、没有启动 API/Worker、没有执行浏览器冒烟、没有执行打包**，无法提供旧系统的动态测试通过基线。
- 测试数量、覆盖域、用例意图均来自源码静态阅读；具体动态结果必须在 Phase 1 前于目标 Python 3.14 环境补跑。
- 文档中的“事实”有源码依据；“风险/判断”会明确标注为推断或建议。

---

## 1. 结论摘要

现有项目是一套已经具备完整业务闭环的本地应用，而不是空壳：

- 技术栈：FastAPI + SQLAlchemy + SQLite + Alembic + 独立 Worker；原生 HTML/CSS/ES Modules；PySide6/Qt WebEngine 桌面包。
- 规模：约 22,766 行 Python（含测试/迁移）、13,786 行前端 JS、4,274 行 CSS；**31 张业务表 + `alembic_version`**；**128 个 API 操作**；**24 个前端路由**；**54 个 pytest 测试模块 / 305 个测试函数**。
- 业务覆盖：题库/分类/知识点/标签、题目及版本、资料解析与 OCR、AI 配置/知识点提取/出题/审核、练习与图片作答、规则与 AI 阅卷及人工确认、错题/收藏/SM-2 复习、模拟考试、统计、持久化任务、备份恢复、系统设置。
- 持久化任务、备份恢复、密钥加密、请求 ID、统一错误封装等基础设施已有较扎实实现。

但相对 `AGENT_EXECUTION.md` 的 1.0 目标存在明确的结构性差距：

| 维度 | 现状 | 目标差距 |
|---|---|---|
| 后端 | Python / FastAPI | 必须改为 Rust / Axum，Domain 不依赖 Axum/Tauri/SQLx |
| 前端 | 原生 JS、无构建、无框架 | React 19 + TypeScript + Vite + Tailwind 4 + shadcn/ui Base Nova |
| 桌面 | PySide6/Qt WebEngine + 本机 HTTP 服务 | Tauri 2 + Commands Direct，桌面不启动 localhost HTTP |
| 数据访问 | 每页直接 `fetch('/api/v1')`；桌面同源 HTTP | 统一 `HttpAqbClient` / `TauriAqbClient`，页面不直接访问网络/Tauri API |
| 默认网络 | **默认绑定探测到的 LAN IP** | 默认只监听 `127.0.0.1`，LAN 必须显式开启 |
| 访问控制 | 无账号/Token/配对，仅 CIDR + Origin + 限流 | LAN 模式必须有访问令牌或配对机制、安全日志 |
| API 契约 | 128 个操作，但成功响应 schema 全为空对象 `{}` | OpenAPI 完整 DTO、错误、鉴权描述，尽可能生成 TS 类型 |
| 任务进度 | 前端轮询 | SSE 实时进度 |
| 幂等 | 有限领域自然幂等；无请求级幂等键 | 关键写操作提供明确幂等机制 |
| 数据模型 | 31 表，部分唯一索引/CHECK；大量业务不变量只在服务层 | 新 Schema 可重新设计，不迁移旧库，但必须保留业务规则 |
| 测试/CI | 305 个后端测试未在 CI 执行；前端只有源码字符串断言 | Rust/前端自动化测试、Migration、API、E2E、多平台 CI |
| 跨平台 | 桌面仅 Windows；无 macOS/Linux 桌面包 | Windows/macOS/Linux |
| 审阅完整性 | 审核仅覆盖 AI 生成；导入/手工题免审；无审核流水 | 保留并明确审核门禁；不得静默缩水 |

审计还发现若干旧系统的**实现缺陷/口径不一致**，它们是重写时最需要显式决策的风险，而不是可以照搬的“业务规则”：

1. 默认 `AQB_HOST=auto` 会绑定局域网 IP（`backend/app/core/network.py:24-49`），与目标默认回环相反。
2. 没有 LAN 令牌/配对、无认证；设置、恢复、AI Key 配置接口都可通过 CIDR 内任意客户端访问。
3. 评分人工改分只重算统计/考试，不重新计算错题/复习（`wrong_service.py`、`review_service.py` 按 `last_grading_result_id` 去重）。
4. 统计把同一会话中非最新的历史作答尝试也纳入，但会话摘要/考试对账只取最新尝试。
5. AI 判分把 `AnswerRecord.status` 在“待确认”阶段就置为 `graded`；驳回后不回退。
6. 多题提交循环中 `create_ai_task` 内部会 commit，破坏整个提交事务的原子性。
7. `document_analysis` 是声明的 AI 用途/任务类型，但没有创建入口和注册 handler；`validation_warnings` 恒为空数组。
8. 服务端 `app.theme_default` 对新客户端不生效；文档声称其参与主题控制。
9. 服务健康接口即使 `degraded` 也返回 HTTP 200。

上述问题应在 Phase 1/2 的架构与领域规格中显式处理，不能通过“照旧移植”固化。

---

## 2. 仓库基线与版本

### 2.1 Git 基线

- 当前分支：`main`，HEAD `6cb5ec9`。
- 只有一个项目提交：`Add Windows desktop packaging scaffold (#1)`。
- 工作区只有未跟踪文件 `AGENT_EXECUTION.md`；本次审计前没有其他未提交改动。
- 没有 Cargo workspace、没有 `Cargo.toml`/`rust-toolchain.toml`、没有根 `package.json`/`pnpm-workspace.yaml`、没有 Tauri 配置、没有 React/TS 源码。

### 2.2 当前目录形态

```text
aqb/
├── backend/                       # Python 3.14 / FastAPI / SQLAlchemy / Alembic
│   ├── app/{api,core,db,models,services,workers,ai,document_parser}
│   ├── migrations/versions/0001_initial_schema.py
│   └── tests/                     # 54 个 test_*.py，305 个测试函数
├── frontend/                      # 原生 ES Modules SPA，无构建链
│   ├── index.html
│   ├── css/                       # 14 个 CSS 文件
│   ├── js/{pages,components}      # 24 个页面模块
│   └── assets/{fonts,favicon.svg}
├── desktop/                       # PySide6 + Qt WebEngine + PyInstaller
├── packaging/                     # Inno Setup Windows 安装器
├── scripts/                       # 启动、OpenAPI 导出、浏览器冒烟
├── docs/                          # 架构/使用/API/OpenAPI/截图
├── .github/workflows/             # 仅 Windows 桌面构建
├── requirements*.txt              # Python 依赖
└── README.md / AGENT_EXECUTION.md
```

### 2.3 关键版本与依赖

- 后端应用版本：`0.1.0`（`backend/app/__init__.py:3`）。
- OpenAPI：`3.1.0`，title `AI 智能题库`，version `0.1.0`（`docs/openapi.json:1-5`）。
- 数据库：SQLite，单初始 Alembic revision `initial_schema`（`backend/migrations/versions/0001_initial_schema.py`）。
- Python 直接依赖精确 pin 为 19 项：FastAPI `0.170.2`、Uvicorn `0.58.0`、SQLAlchemy `2.1.10`、Alembic `1.20.1`、Pydantic `2.14.4`、httpx `0.29.0`、PyMuPDF `2.3`、Pillow `13.0.0`、tesserocr `2.13.0`、docfgp-languages `1.0.1`、python-docx/pptx、openpyxl、cryptography 等（`requirements.txt`）。
- 开发依赖：pytest `9.2.0`、pytest-asyncio `1.5.0`。**所有现有测试均为同步 `def test_`，pytest-asyncio 实际未使用**。
- 桌面依赖 `PySide6>=6.8,<7`、`PyInstaller>=6.10,<7` 未锁精确版本；`requirements.lock` 未包含这些桌面依赖，构建脚本也不安装 lock 文件。
- 当前没有版本控制内的数据目录、`.env`、SQLite 文件、上传/备份/密钥文件（`git ls-files` 核查通过）。

---

## 3. 运行架构与启动路径

### 3.1 当前架构

```text
浏览器（原生 HTML/CSS/ES Modules）
        │ 同源 /api/v1
        ▼
FastAPI（Uvicorn，单 API 进程）
  ├─ 中间件：Request ID、安全头、维护模式、Origin/CORS、
  │           CIDR、IP 限流、请求体大小
  ├─ /api/v1 → services → models / SQLAlchemy
  ├─ 静态前端：/css、/js、/assets
  └─ SQLite（WAL、busy_timeout=5000、foreign_keys=ON）
        ▲
独立 Worker 进程（python -m app.worker）
  └─ background_tasks：租约、心跳、取消、重试、日志、恢复
     └─ 文档解析/OCR、AI 任务、导入导出、备份、统计重建

Windows 桌面（PySide6/Qt WebEngine）
  └─ 拉起本机 FastAPI 服务子进程
     └─ 再拉起独立 Worker 子进程
        └─ WebEngine 加载 http://127.0.0.1:<随机端口>
```

证据：`backend/app/main.py:128-200`、`backend/app/run.py:41-97`、`backend/app/worker.py:24-78`、`desktop/main.py:73-144`。

### 3.2 API 启停

- `POST`/`GET` 业务路由几乎全部是同步 `def`，交由 FastAPI 线程池；只有题目导入、答案上传两个 `async def`（`backend/app/api/v1/questions.py:206`、`backend/app/api/v1/answers.py:57`），但这两处仍包含同步文件/DB/图片处理。
- API 启动时加载配置、初始化日志、创建数据目录、无条件清除残留 `maintenance.json`、按需迁移、建 engine、seed 默认设置、创建设置缓存（`backend/app/main.py:150-176`）。
- API 启动不检查完整 schema，只检查 `app_settings` 与 `questions` 两张表；Worker 启动只检查 `app_settings` 与 `background_tasks`（`backend/app/main.py:123-125`、`backend/app/worker.py:29-33`）。
- Worker 以线程方式运行 `worker_concurrency` 个 `TaskWorker`；每个线程独立 claim 任务；心跳文件为 `data/worker.heartbeat`。
- `run.py` 负责启动 API 与 Worker 子进程；默认 `AQB_HOST` 为 `None`，`resolve_bind_host` 将其解析为探测到的局域网 IP（`backend/app/core/network.py:46-49`）。

### 3.3 数据目录

默认相对项目根目录下的 `data/`：

```text
data/
├── database/app.db
├── uploads/
│   ├── documents/
│   ├── pages/
│   ├── answers/
│   ├── exports/
│   └── question_imports/
├── backups/
├── logs/app.log
├── keys/master.key
├── worker.heartbeat
└── maintenance.json
```

- 路径属性见 `backend/app/core/config.py:58-106`。
- 桌面端通过环境变量覆盖 `AQB_DATA_DIR=%LOCALAPPDATA%\AQB\data`（`desktop/main.py:73-80`）。
- 服务器端可配置 `AQB_DATA_DIR`/`AQB_DATABASE_PATH`。
- `master.key` 默认不在备份包中；日志、备份目录、`.env` 也不入备份。

### 3.4 桌面端

- PySide6 `QMainWindow + QWebEngineView`，窗口 1440×920。
- 桌面进程选择本机空闲端口，强制 `AQB_HOST=127.0.0.1`、`AQB_AUTO_MIGRATE=true`，启动 API 子进程；API 再启动 Worker。
- 单实例锁是系统 Temp 目录下的 `aqb-desktop.lock`（`desktop/main.py:85-89`）。
- 与目标差距：不是 Tauri，桌面仍启动 localhost HTTP；浏览器仍使用相对 `/api/v1` 与桌面壳解耦，且没有桌面下载/新窗口处理。

---

## 4. 后端业务模块审计

### 4.1 题库与内容域

模块：`backend/app/services/question_bank_service.py`、`knowledge_service.py`、`question_service.py`、`question_io.py`；路由：`banks.py`、`knowledge.py`、`questions.py`。

**已实现：**

- 题库 CRUD、名称未删除唯一、归档状态、软删除；删除前阻止存在未删除分类或题目。
- 分类树 CRUD，支持父分类同题库校验、防成环、同级同名唯一；根/非根分别使用部分唯一索引。
- 知识点树 CRUD，支持合并；合并迁移题目关联和子节点；同名冲突检查；来源字段记录 AI 任务、资料、页码、摘录。
- 标签全局 CRUD，名称 NOCASE 唯一，题目-标签多对多。
- 七种题型：单选、多选、判断、填空、简答、计算、综合；选项、答案结构、难度、正分值、评分标准、知识点/主知识点、标签、来源校验。
- 题目列表过滤/分页/搜索（题干、解析、参考答案、来源摘录），默认只返回 `approved + active + 未删除`。
- 题目版本：创建/导入/AI 生成/编辑/恢复各生成版本；只有内容或关系变化才递增版本；旧版本不被服务更新/删除。
- 题目导入/导出：JSON / XLSX；异步导入/导出，支持同步导出；逐行部分成功；导入强制 `approved + created_via=import`，导出含 23 列 XLSX。
- AI 生成题目审核：仅 `pending_review` 可确认/驳回；确认前再次校验；驳回原因必填；只能操作该生成批次的题目。

**业务细节：**

- 题目新建时默认为 `approved`（手工/导入）；AI 生成固定为 `pending_review`。数据库没有“AI 来源必须 pending”的组合约束。
- 编辑当前题目不会重置审核状态；确认/驳回不生成版本，也没有审核流水。
- 版本快照保存内容字段与关系 ID，不保存审核/生命周期状态，不保存分类/知识点/标签的名称。标签被硬删除或知识点被合并后，旧版本的引用可能悬空。
- 版本快照的 `change_note` 字段存在，但所有调用点都未传值，实际恒为 NULL。
- 编辑不允许切换题库；导入强制覆盖目标 `bank_id`。
- **没有题目批量删除/移动/打标签接口**；批处理只有导入导出与 AI 批次审核。
- 导入 XLSX 的知识点导出格式为 `名称(id)`，但导入按 `父/子` 名称路径查找，导出的 XLSX 一般不能直接回灌。
- XLSX 解析阶段可能自动创建缺失标签；某行随后失败时标签仍会保留。
- 题型答案结构：

| 题型 | 选项 | 答案 | 参考/规则 |
|---|---|---|---|
| 单选 | 至少 2 项，key 唯一 | 选项 key 字符串 | 规则判分严格相等 |
| 多选 | 至少 2 项 | 非空 key 数组、不重复 | 规则判分集合完全相等 |
| 判断 | 禁止选项 | JSON bool | 规则判分严格相等 |
| 填空 | 禁止选项 | 字符串数组，或仅提供 reference_answer | 逐空位置比较，大小写不敏感；按正确空数比例给分 |
| 简答/计算/综合 | 禁止选项 | 不限制 | 必须提供 reference_answer；AI 评分 |

**缺口/风险：**

- 审核门禁只覆盖 AI 生成批次，没有通用送审/重新送审；被驳回的题目无法通过 API 回到待审。
- 版本不是自包含快照；题目历史可读性依赖外部关系未被删除/合并。
- 缺少批量操作与检索索引（无 FTS/向量检索）。
- 导入导出格式不对称；导入不读取审核/版本/来源快照等字段。
- 并发编辑没有乐观锁/冲突提示。

### 4.2 文档、OCR 与知识提取

模块：`backend/app/services/document_service.py`、`document_state.py`、`document_upload.py`、`recognition_service.py`、`attachment_service.py`；解析器：`backend/app/document_parser/*`；Worker：`document_handlers.py`、`answer_handlers.py`。

**支持格式与限制：**

- 文档上传允许：PDF、DOCX、PPTX、XLSX、PNG、JPG/JPEG、WEBP、BMP、TIFF。
- 单文件默认 100MB；单请求默认 200MB；Office 文件只校验 ZIP 魔数，具体结构由解析器再验证。
- 文件名只保留展示用 basename；落盘名为 UUID；SHA-256 记录但不去重。
- 文档状态：`uploaded / queued / parsing / parsed / partially_parsed / failed / cancelled`。
- 页状态：`pending / succeeded / failed / skipped`；提取方式：`text / ocr`。

**解析实现：**

- PDF：PyMuPDF；最多 2000 页；逐页渲染 PNG（默认 150 DPI），渲染前限制最大边长 16,000、最大像素 40,000,000；文本去空白字符数小于阈值（默认 20）或强制 OCR 时走 OCR；每页异常记为失败并继续。
- DOCX：python-docx；按分页符/`lastRenderedPageBreak` 切逻辑页，抽段落和表格；**不抽图片、不 OCR**；页数不是真实分页。
- PPTX：python-pptx；每张幻灯片一逻辑页，递归组合形状，抽文本框和表格；**忽略图片和备注**。
- XLSX：openpyxl；每个工作表一逻辑页，首行写“工作表: 标题”，逐行制表符分隔；`data_only=False`，公式保留公式文本。
- 图片：一张图片一页，必须 OCR；OCR 失败/损坏仍生成 failed 页。
- 文本只做 strip/截断；没有 Unicode 归一化、页眉页脚去重、句子边界分块、chunk 重叠或持久化 chunk 索引。
- AI 分块在内存中完成：`build_knowledge_chunks` 按 `ai.chunk_max_chars`（默认 12,000 字符，最小 500）硬切，标记页码，不估算 token。
- 文档没有向量/全文索引；`document_chunks` 表不存在于旧 Schema。

**OCR 依赖与行为：**

- 后端优先级：`ocr.tesseract_cmd` → `tesserocr` + `docfgp-languages` 内置 TESSDATA → PATH 中的 `tesseract` CLI。
- 默认语言 `chi_sim+eng`；默认 max_image_side 4000；OCR 子进程超时 120 秒；解析任务上限 30 分钟。
- OCR 预处理：EXIF 旋转、透明通道转白、灰度、等比缩放、autocontrast。
- PDF/图片页默认保存预览图；DOCX/PPTX/XLSX 不渲染图片、无页面预览图，因此不能对这些格式触发 OCR。
- OCR 失败后不会自动回退视觉识别；`auto` 识别只在创建任务时判断 OCR 是否可用。

**知识提取：**

- 入口 `POST /api/v1/ai/knowledge-extraction`；要求文档至少成功解析一页、题库存在、页码范围合法、已绑定知识提取用途模型。
- 逐块调用 AI，严格解析 `{knowledge_points: [...]}`；按页验证来源页码；部分块/条目失败可返回 `partial`；全失败则任务失败。
- 只 upsert 根知识点（名称精确匹配 root + active + 未删除）；已存在时只补空 description，不追加来源信息；新知识点 `origin=ai`，带来源资料、页码、摘录（截断至 2000 字符）。

**缺口/风险：**

- Office 文档内嵌图片不 OCR；PPTX 忽略图片/备注。
- 图片/Office 解析和 PDF 使用不同原生库，跨平台打包复杂。
- 删除文档/附件不删除磁盘文件与页图；导入/导出临时文件没有清理路径。
- 解析/OCR 的 handler 几乎把所有异常转成 `PermanentTaskError`，自动重试主要依赖租约过期或手动重试，不是真正的瞬时错误重试。
- 没有持久化分块/索引，生成时每次重新读取全文并可能截断。

### 4.3 AI Provider、任务与生成

模块：`backend/app/ai/*`、`services/ai_service.py`、`ai_task_service.py`、`ai_usage_service.py`、`generation_service.py`、`ai_grading_service.py`；Worker：`ai_handlers.py`。

**Provider/Model：**

- Provider 字段：名称、Base URL、Fernet 加密的 API Key 密文、末 4 位提示、超时、重试次数、自定义 Header、启用状态、测试结果。
- Model 字段：Provider、模型名、显示名、上下文窗口、最大输出、默认温度、能力 JSON、启用状态、探测结果。
- 6 个 AI 用途：`document_analysis / knowledge_extraction / question_generation / text_grading / image_recognition / image_grading`；用途绑定存在 `app_settings` 的 `ai.purpose_bindings`，不是独立表。
- 删除被绑定的 Provider/Model 默认 409；`force=true` 清空绑定并软删除。
- API Key 不返回前端，只返回 `api_key_hint` 与 `has_api_key`；主密钥来源 `AQB_ENCRYPTION_KEY` → `APP_ENCRYPTION_KEY` → `data/keys/master.key`（自动生成、0600）。
- `base_url` 只校验 http/https 绝对地址，不限制私网/回环；存在 SSRF 面。
- `key_version` 存在但无轮换路径。

**AI 协议与能力：**

- 只实现 OpenAI-compatible `POST /chat/completions` 与 `GET /models`；无流式、无 embeddings、无 tools/function calling。
- 请求字段：`model`、`messages`、可选 `temperature`、`max_tokens`、`response_format`；只接受字符串 `choices[0].message.content`。
- 重试：429/5xx/网络/超时重试；401/403/404/其他 4xx 不重试；立即重试，无退避，不处理 `Retry-After`。
- 每次 HTTP 尝试写一条 `ai_usage_logs`；记录 provider/model 快照、请求类型、状态、时间、延迟、HTTP 状态、token、错误、上游请求 ID。
- 能力：`json_mode` 决定运行时是否发送 `response_format={"type":"json_object"}`；`vision` 是图片识别与图片判分的硬门禁；`structured_output` 只探测，不驱动运行时；`context_window` 未使用。
- 连接测试可分别检查 connectivity / structured_output / vision；探针结果写回模型能力。

**题目生成：**

- 入口：`POST /api/v1/ai/generation` 或 `POST /api/v1/documents/{id}/generate`。
- 前置校验：题库、数量 1–50、题型、难度、至少提供 document_id 或 knowledge_point_ids；文档至少成功解析一页；知识点同题库且 active。
- 自动知识提取：当 `auto_extract_knowledge=true` 且未显式选择知识点且有文档时，先对全文分块提取知识点，再基于这些知识点生成。
- 生成来源优先知识点（名称/描述/来源页/摘录）；否则用全部成功页文本；超过 `ai.chunk_max_chars` 截断并标记。
- 单次 chat 生成；逐项校验题型、题干、批量内题干去重、知识点范围、来源页码范围；完整业务校验后写入 `pending_review` 题目，`created_via=ai`、`ai_generated=1`。
- 产出不足请求数返回 `partial`；零有效题任务失败；没有跨批次题干去重，也没有对来源原文一致性的语义校验（除页码范围外）。
- 生成结果 API 的 `validation_warnings` 硬编码为空数组。

**AI 识别/判分：**

- 图片识别可在 draft 阶段用 OCR 或视觉 AI；视觉需要 `vision.supported=true`；结果写附件 `ocr_text` 与答案 `recognized_text`，不自动覆盖 `answer_text`，需人工确认。
- AI 判分用于主观题；客观题固定走规则判分；存在附件或 image/mixed 时使用 `image_grading` 并要求视觉能力。
- AI 评分落库为 `pending_confirmation`，必须人工确认/改分才成为正式分；非法 JSON、缺字段、超满分均使任务失败，不生成占位评分。
- 任务成功会把作答状态置为 `graded`，即使评分尚未确认；驳回不把作答状态回退。

**已知缺口：**

- `document_analysis` 用途与任务类型没有创建入口/注册 handler。
- 生成/知识提取不强制 JSON mode，无修复重试、token 预算、上下文窗口裁剪。
- 没有真实外部 AI 端到端验证；现有测试只用本地假 OpenAI 服务。
- 能力门禁在任务创建时校验；执行时不会重新校验 vision。
- 删除/重试生成 AI 任务后，`related_entity_id` 仍指向旧 AiTask，批次归属存在不一致风险（详见 `task_service.retry_task`）。

### 4.4 学习业务：练习、作答、阅卷、错题、复习、考试、统计

模块：`practice_service.py`、`answer_service.py`、`grading_service.py`、`learning_service.py`、`wrong_service.py`、`favorite_service.py`、`review_service.py`、`review_strategy.py`、`exam_service.py`、`statistics_service.py`、`dashboard_service.py`。

**练习：**

- 8 种模式：`sequential / random / knowledge / difficulty / type / wrong / favorite / custom`。
- 候选条件：`approved + active + 未删除`；支持题库、分类子树、知识点、题型、难度过滤；错题模式额外要求未掌握；收藏模式要求存在收藏。
- 非 custom 模式若候选不足 count，返回 409；custom 要求所有题目可用，忽略 count 且没有 question_ids 数量上限。
- 只有 random 会打乱顺序；其他模式按创建时间/分类排序确定性地取最旧题。
- 会话创建时固定题目版本与本次分值；会话状态 `in_progress / paused / finished / cancelled`；cancelled 没有写入路径。
- 草稿保存：最新记录仍为 draft 时更新；否则新建 attempt，旧记录 `is_latest=0`；保存是整体覆盖，未提供的 answer_json/answer_text 会变为 NULL。
- 提交：只处理最新 draft 作答；客观题规则判分，主观题创建 AI 任务；无绑定 40905 会被静默吞掉，留下“已提交但无评分无任务”；重复提交只返回剩余 draft，无请求幂等键。
- 结束：存在 draft 时要求 `auto_submit=true` 才允许先提交再结束；练习没有服务端倒计时；活跃时长按墙钟累计，没有空闲截断。

**评分：**

- `GradingResult` 每次评分尝试一行；`(answer_record, attempt_no)` 唯一；`is_current=1` 最多一条；状态 `pending_confirmation / confirmed / rejected / superseded`。
- 规则评分创建即 `confirmed`；AI 评分创建 `pending_confirmation`，需确认。
- 确认只接受当前 pending 且 raw_score 非空；改分允许 pending/rejected/confirmed，写 `GradingAdjustment`，即使原为 rejected 也可直接改分确认；驳回只接受 pending，清空 final_score。
- 重判：当前 confirmed 返回 40904；pending 旧评分置 superseded；rejected 旧评分变为非当前但保留 rejected。
- 正式分/错题/复习/统计/考试只认 `is_current=1 AND status=confirmed`。
- 人工改分调用同一 `learning_service`，但错题/复习以 `last_grading_result_id` 去重，**改分不会重新计算错题与复习**；统计和考试会重算。

**错题、收藏、复习：**

- 错题：每题全局一条；仅当前确认评分且 `final_score < max_score` 时写入；同一 grading 去重；答对不删除错题，只能人工标记掌握；新错误会重新激活。
- 收藏：每题全局一条；只能收藏当前可见题目；支持备注；删除是硬删除。
- 复习：SM-2 当前策略；默认初始间隔 1 天、ease 2.5、min_ease 1.3、掌握阈值 21 天；按得分率映射 quality（>=0.9→5，>=0.75→4，>=0.5→3，>=0.25→2，否则 1）。
- SM-2 现行公式：先更新 ease，再按 quality 计算间隔；q<3 重置 reps 并 lapse+1；q>=3 时 reps=1 用初始间隔、reps=2 用 6 天、之后用旧间隔×新 ease；间隔达到掌握阈值置 mastered；状态为 paused 时保持 paused；`due_at = now + round(interval*86400000)`。
- 所有当前确认评分都会创建/更新复习记录，不只是错题；同一 grading 幂等；人工改分不会刷新复习质量/调度。
- 没有独立的复习历史事件表；只有当前状态 + 最后作答/评分引用；`last_reviewed_at` 是确认评分时间，不是实际复习作答时间。
- 考试是否更新复习由顶层 `review.include_exams` 控制；`review.strategy.include_exams` 是无效重复字段。
- 错题与复习不绑定 `question_version_id`；题目编辑后继续使用当前题目信息。

**考试：**

- 试卷状态 `draft / published / archived`；组卷方式 `manual / random`；手动组卷校验总分、题目去重、每题分值、题目 approved/active；随机组卷按分组选唯一题目，候选不足返回 409。
- 试卷存在考试记录后禁止修改；删除接口是归档；更新接口未禁止归档后重新发布。
- `ExamQuestion` 固定 `question_version_id` 与分值；开始考试时创建练习会话 + `ExamRecord`，复制版本引用和分值，记录 deadline、max_score；允许多个并发 in_progress 尝试。
- 考试作答复用 `/practice/sessions/{id}/answer`；截止后拒绝保存；考试详情不返回正确答案/解析。
- 手动提交检查“客观题图片但无结构化答案”并 400；未答题目在内部提交时创建空 draft 并规则 0 分；主观题未答也走 0 分，不创建 AI 任务；有效主观题创建 AI 任务。
- 考试提交状态机：`in_progress → submitted → confirmed`（全部题目当前确认才 confirmed）；`raw_score` 为所有当前评分 raw 之和，`confirmed_score` 仅 confirmed 之和；`formal` 由 status=confirmed 决定。
- 超时自动交卷由 Worker 每 5 秒扫描；设置关闭时不自动提交；自动提交绕过“客观图片缺少结构化答案”检查。
- 重复提交同一已完成记录返回 409；无幂等键；多 Worker 超时扫描没有原子 claim。
- 结果接口在 `submitted` 阶段就会返回完整答案/解析与 AI 原始分；`cancelled` 状态没有写入路径。
- 提交 `reason` 没有枚举校验，可能把非法值传入数据库 CHECK。

**统计/仪表盘：**

- 统计只使用 `GradingResult.is_current=1 AND status=confirmed AND AnswerRecord.status!='draft'`；但**不限制 `is_latest=1`、不要求会话 finished**，因此同一会话历史尝试也被计入。
- 正确性：客观题必须满分；主观题按 `stats.subjective_correct_ratio`（默认 0.6）判定；填空题部分得分仍计为“错”。
- 日期口径混用：答案按 `submitted_at`；练习会话按 `started_at`；考试按 `confirmed_at`；`stats.timezone` 仅用于本地日界。
- `learning_daily_stats` 是缓存，不是权威源；无题库过滤的趋势直接读缓存，overview 永远实时重算；只有当 `stats.timezone` 变化才会入队 `stats_rebuild`；缓存刷新只更新传入日期，不清理旧日期。
- `dashboard` 全实时查询；与统计口径不同（例如 recent sessions 统计所有 attempts/drafts）。

**核心不一致（必须在新版决定）：**

1. 统计含历史 attempts，摘要/考试只取 latest。
2. 改分不更新错题/复习，但更新统计/考试。
3. AI pending 阶段 `AnswerRecord.status=graded`，驳回不回退；摘要的 pending 计数可能不完整。
4. 提交循环中途 `create_ai_task` commit，导致部分提交。
5. 公开接口 `adjust` 可绕过 confirm 直接把 rejected/pending 改为 confirmed。
6. 考试自动交卷绕过客观图片结构化答案门禁。
7. 考试结果在“正式确认”前就揭露答案和 AI 原始分。
8. 统计缓存与实时口径、阈值变化不触发重建。

### 4.5 任务、备份、设置与安全

模块：`workers/queue.py`、`runner.py`、`context.py`、`registry.py`、`services/task_service.py`、`backup_service.py`、`settings_service.py`、`core/settings_defs.py`、`middleware.py`、`secrets.py`、`maintenance.py`。

**持久化任务：**

- 12 种声明任务类型：`document_parse / ocr / document_analysis / knowledge_extraction / question_generation / question_import / question_export / text_grading / image_recognition / image_grading / backup / stats_rebuild`。
- 实际注册 **11 种 handler**；`document_analysis` 无 handler。
- 表字段：状态、优先级、payload/result、progress、attempt/max_attempts、retry_of、cancel_requested、timeout、关联实体、worker_id、lease/heartbeat、错误、时间戳。
- 状态：`pending / running / succeeded / partial / failed / cancelled`；任务领取按 `priority desc, created_at asc`；用条件 UPDATE 防止双领。
- 租约过期：已请求取消→cancelled；attempt<max_attempts→pending 且 attempt+1；否则 failed；会 reconcile 文档/AI 任务。
- 心跳线程每 lease/3 刷新任务心跳与 worker 心跳；成功/失败/取消写入均带 worker+attempt 栅栏。
- 取消：pending 直接取消；running 只设置 cancel_requested，由 handler 协作检查；终态 409。
- 重试：只允许 failed/cancelled；新建任务；AI 任务会新建 AiTask；文档重试要求旧任务仍是 `latest_task_id`。
- 错误分类：`PermanentTaskError` 直接 failed；`TransientTaskError` 按 max_attempts 重排；未预期异常 failed，不无限重试。
- 没有 SSE/事件流；前端按页面轮询任务详情/日志。

**备份/恢复：**

- `backup_records` 状态 `pending/running/succeeded/failed/deleted`；类型 `manual/auto/pre_restore`。
- 备份归档内容：`database.sqlite3`（SQLite online backup API，一致性快照）、`manifest.json`、可选 `uploads/`。
- manifest format 1 包含 app_version、schema_version、created_at、backup_id/type、includes_uploads、note、数据库哈希、上传文件哈希列表。
- 不包含 keys、logs、旧备份、`.env`；归档原子落盘；zip 整体 SHA-256 回写记录。
- 保留策略只清理非删除、非 pre_restore；pre_restore 永不自动清理；自动备份 Worker 每约 60 秒检查。
- 恢复必须 `confirm=true`；先校验整包哈希、zip、manifest、schema 兼容、数据库 SHA、SQLite integrity、必要表、数据库与 manifest schema 一致、上传文件 SHA；然后独占维护锁、等待运行任务（15 秒超时）、创建 pre_restore 备份、替换数据库/可选上传目录、迁移、重建统计、更新记录；替换后失败回滚。
- 恢复只允许当前 head 或本地已知旧 revision 的备份；会升级到 head。
- 缺口：恢复同步 HTTP，无进度/取消/超时/SSE；zip 中 manifest 未列出的额外 uploads 仍会解压，不校验；无解压大小/成员数上限（zip 炸弹风险）；pre_restore 可无限累积；API 启动无条件删除维护锁；恢复后无业务一致性验证/恢复日志；崩溃无恢复续跑。

**设置：**

- 25 个白名单设置键，默认值与校验器一一对应（`DEFAULT_SETTINGS` 与 `SETTING_SPECS` 有断言）。
- 批量验证后一次性写入；未知键/类型/范围错误 422/42200；保存后失效 API 内存缓存；`stats.timezone` 变化入队 `stats_rebuild`。
- 重复/歧义：`review.strategy.include_exams` 与顶层 `review.include_exams` 同时存在，服务只用顶层；`review.strategy` 和 `generation.defaults` 允许额外未知字段并持久化。
- 无并发控制/版本号/审计历史；其他进程最多 5 秒缓存延迟；设置接口本身无认证。

**安全实现：**

- 中间件：Request ID、安全头/CSP、维护模式、Origin/CORS、CIDR 白名单、IP 限流、请求体大小。
- 默认 CIDR 包含 127/8、10/8、172.16/12、192.168/16；回环永远放行；不信任 `X-Forwarded-For`。
- 限流为进程内固定窗口：default 120/min、ai 30/min、upload 20/min；不跨进程、不持久化；静态与页面图片豁免。
- 上传限制：单文件 100MB、图片 20MB、请求体 200MB；文档扩展名+魔数；答案图片真实图片格式校验。
- 统一响应封装 `{code,message,data,request_id}`；错误码见 `backend/app/core/errors.py:8-28`；请求 ID 可复用合法 UUID。
- API Key Fernet 加密；主密钥 0600；API 不返回密文。
- 缺口：无认证/Token/配对；默认绑定 LAN；安全设置可被任意允许客户端削弱；不支持公网；`/system/info` 返回绝对数据路径/LAN 地址；拒绝分支没有安全审计日志；`/docs` 默认页面会被 CSP 阻止；限流不共享；恢复期间读请求仍可访问。

---

## 5. API 审计

### 5.1 数量与约定

- 前缀：`/api/v1`；17 个路由器；**99 个 path / 128 个 operation**（128 与源码装饰器集合一致）。
- 方法分布：55 GET、46 POST、12 PUT、3 PATCH、12 DELETE。
- 成功封装：`{"code":0,"message":"success","data":...,"request_id":"..."}`。`docs/api.md:8` 与 `docs/architecture.md:85` 描述成功响应不含 `request_id`，**与实现不一致**。
- 错误封装：`{"code":<int>,"message":"...","data":...,"request_id":"..."}`；`X-Request-ID` 响应头始终存在。
- 错误码：0、40001、40301、40401、40501、40901、40903、40904、40905、40906、41301、41501、42200、42901、50001、50201、50301、50302。
- 大量 DTO 没有长度/枚举约束，由 service 二次校验；因此同类错误可能是 400 或 422。
- 分页大小不统一：多数上限 200，评分列表手工夹取到 100，部分列表无分页。
- 文件下载/导出是原始 `FileResponse`/`Response`，不套 JSON 封装，但仍有安全头和请求 ID。

### 5.2 按领域分布

| 领域 | 操作数 |
|---|---:|
| system | 5 |
| documents | 10 |
| tasks | 6 |
| ai | 16 |
| generation | 6 |
| knowledge-points | 5 |
| question-banks（含 categories/tags） | 12 |
| questions | 12 |
| practice | 9 |
| answers | 9 |
| grading | 7 |
| wrong-questions | 3 |
| favorites | 4 |
| review | 5 |
| statistics | 4 |
| exams | 9 |
| backups | 6 |
| **合计** | **128** |

### 5.3 OpenAPI 与契约问题

- `docs/openapi.json` 由 `scripts/export-openapi.py` 在临时数据目录构建应用后导出，内容随仓库提交；没有 CI 校验同步。
- **128 个成功响应 schema 全部是 `{}`**，没有定义响应 DTO，无法直接生成 TypeScript 类型。
- 没有业务错误响应（400/403/404/409/413/415/429/500/502/503）与 SSE 描述；422 使用 FastAPI 默认 `HTTPValidationError`，与实际统一错误封装不一致。
- 无 `securitySchemes`、`servers`、顶层 tags 描述；无幂等头、无版本协商/弃用策略。
- OpenAPI 版本 `3.1.0`，但应用版本仍是 `0.1.0`。
- `/docs`、`/redoc`、`/openapi.json` 未禁用且未列入提交的路径清单；默认 Swagger UI 依赖外部资源，且 CSP `script-src 'self'` 会阻止其加载（推断，基于默认页面与 CSP 组合）。

### 5.4 目标 API 的明确不兼容方向

目标规范要求重新设计 API，不兼容旧接口。建议在 Phase 1/6 采用以下资源前缀（与 `AGENT_EXECUTION.md:769-795` 对齐）：

```text
/api/v1/dashboard
/api/v1/question-banks
/api/v1/questions
/api/v1/categories
/api/v1/knowledge-points
/api/v1/documents
/api/v1/ai/providers
/api/v1/ai/generations
/api/v1/practice/sessions
/api/v1/grading
/api/v1/mistakes
/api/v1/favorites
/api/v1/reviews
/api/v1/exams
/api/v1/statistics
/api/v1/jobs
/api/v1/backups
/api/v1/settings
```

该映射不表示旧接口需要兼容；旧客户端不保证继续工作。

### 5.5 所有现有路由

以下为 `docs/openapi.json` 的全部 128 个操作，按 tag 分组。完整 DTO/响应字段以 `docs/openapi.json` 与各路由源码为准。

#### system（5）

- GET `/api/v1/system/health`
- GET `/api/v1/system/info`
- GET `/api/v1/dashboard`
- GET `/api/v1/settings`
- PUT `/api/v1/settings`

#### documents（10）

- GET `/api/v1/documents`
- POST `/api/v1/documents`
- GET `/api/v1/documents/{document_id}`
- DELETE `/api/v1/documents/{document_id}`
- POST `/api/v1/documents/{document_id}/parse`
- POST `/api/v1/documents/{document_id}/ocr`
- GET `/api/v1/documents/{document_id}/pages`
- GET `/api/v1/documents/{document_id}/pages/{page_no}`
- GET `/api/v1/documents/{document_id}/pages/{page_no}/image`
- POST `/api/v1/documents/{document_id}/generate`

#### tasks（6）

- GET `/api/v1/tasks`
- GET `/api/v1/tasks/{task_id}`
- GET `/api/v1/tasks/{task_id}/logs`
- POST `/api/v1/tasks/{task_id}/cancel`
- POST `/api/v1/tasks/{task_id}/retry`
- GET `/api/v1/tasks/{task_id}/download`

#### ai（16）

- GET `/api/v1/ai/providers`
- POST `/api/v1/ai/providers`
- PUT `/api/v1/ai/providers/{provider_id}`
- DELETE `/api/v1/ai/providers/{provider_id}`
- GET `/api/v1/ai/models`
- POST `/api/v1/ai/models`
- PUT `/api/v1/ai/models/{model_id}`
- DELETE `/api/v1/ai/models/{model_id}`
- GET `/api/v1/ai/bindings`
- PUT `/api/v1/ai/bindings`
- POST `/api/v1/ai/test`
- POST `/api/v1/ai/knowledge-extraction`
- GET `/api/v1/ai/tasks`
- GET `/api/v1/ai/tasks/{task_id}`
- GET `/api/v1/ai/tasks/{task_id}/logs`
- GET `/api/v1/ai/usage`

#### generation（6）

- POST `/api/v1/ai/generation`
- GET `/api/v1/ai/generation`
- GET `/api/v1/ai/generation/{generation_id}`
- GET `/api/v1/ai/generation/{generation_id}/results`
- POST `/api/v1/ai/generation/{generation_id}/confirm`
- POST `/api/v1/ai/generation/{generation_id}/reject`

#### knowledge-points（5）

- GET `/api/v1/knowledge-points`
- POST `/api/v1/knowledge-points`
- PUT `/api/v1/knowledge-points/{point_id}`
- DELETE `/api/v1/knowledge-points/{point_id}`
- POST `/api/v1/knowledge-points/{point_id}/merge`

#### question-banks（12）

- GET `/api/v1/banks`
- POST `/api/v1/banks`
- PUT `/api/v1/banks/{bank_id}`
- DELETE `/api/v1/banks/{bank_id}`
- GET `/api/v1/categories`
- POST `/api/v1/categories`
- PUT `/api/v1/categories/{category_id}`
- DELETE `/api/v1/categories/{category_id}`
- GET `/api/v1/tags`
- POST `/api/v1/tags`
- PUT `/api/v1/tags/{tag_id}`
- DELETE `/api/v1/tags/{tag_id}`

#### questions（12）

- GET `/api/v1/questions`
- POST `/api/v1/questions`
- POST `/api/v1/questions/import`
- GET `/api/v1/questions/export`
- POST `/api/v1/questions/export`
- GET `/api/v1/questions/{question_id}`
- PUT `/api/v1/questions/{question_id}`
- DELETE `/api/v1/questions/{question_id}`
- POST `/api/v1/questions/{question_id}/restore`
- GET `/api/v1/questions/{question_id}/versions`
- GET `/api/v1/questions/{question_id}/versions/{version_no}`
- POST `/api/v1/questions/{question_id}/versions/{version_no}/restore`

#### practice（9）

- POST `/api/v1/practice/start`
- POST `/api/v1/practice/preview`
- GET `/api/v1/practice/sessions`
- GET `/api/v1/practice/sessions/{session_id}`
- POST `/api/v1/practice/sessions/{session_id}/answer`
- POST `/api/v1/practice/sessions/{session_id}/submit`
- POST `/api/v1/practice/sessions/{session_id}/pause`
- POST `/api/v1/practice/sessions/{session_id}/resume`
- POST `/api/v1/practice/sessions/{session_id}/finish`

#### answers（9）

- GET `/api/v1/answers/{answer_id}`
- POST `/api/v1/answers/{answer_id}/attachments`
- POST `/api/v1/answers/{answer_id}/recognize`
- POST `/api/v1/answers/{answer_id}/recognition/confirm`
- POST `/api/v1/answers/{answer_id}/grade`
- PUT `/api/v1/answers/{answer_id}/attachments/reorder`
- PUT `/api/v1/answers/{answer_id}/attachments/{attachment_id}`
- DELETE `/api/v1/answers/{answer_id}/attachments/{attachment_id}`
- GET `/api/v1/answers/{answer_id}/attachments/{attachment_id}/file`

#### grading（7）

- GET `/api/v1/grades`
- POST `/api/v1/grading/batch-confirm`
- GET `/api/v1/grading/{grading_id}`
- POST `/api/v1/grading/{grading_id}/confirm`
- POST `/api/v1/grading/{grading_id}/adjust`
- POST `/api/v1/grading/{grading_id}/reject`
- POST `/api/v1/grading/{grading_id}/regrade`

#### wrong-questions（3）

- GET `/api/v1/wrong-questions`
- PATCH `/api/v1/wrong-questions/{wrong_id}`
- GET `/api/v1/wrong-questions/{wrong_id}/history`

#### favorites（4）

- GET `/api/v1/favorites`
- POST `/api/v1/favorites`
- PATCH `/api/v1/favorites/{favorite_id}`
- DELETE `/api/v1/favorites/{favorite_id}`

#### review（5）

- POST `/api/v1/review/start`
- GET `/api/v1/review/records`
- PATCH `/api/v1/review/records/{record_id}`
- GET `/api/v1/review/summary`
- GET `/api/v1/review/history`

#### statistics（4）

- GET `/api/v1/statistics/overview`
- GET `/api/v1/statistics/trends`
- GET `/api/v1/statistics/knowledge-points`
- GET `/api/v1/statistics/wrong-questions`

#### exams（9）

- GET `/api/v1/exams`
- POST `/api/v1/exams`
- GET `/api/v1/exams/{paper_id}`
- PUT `/api/v1/exams/{paper_id}`
- DELETE `/api/v1/exams/{paper_id}`
- POST `/api/v1/exams/{paper_id}/start`
- POST `/api/v1/exams/{paper_id}/submit`
- GET `/api/v1/exams/{paper_id}/result`
- GET `/api/v1/exams/{paper_id}/records`

#### backups（6）

- GET `/api/v1/backups`
- POST `/api/v1/backups`
- GET `/api/v1/backups/{backup_id}`
- GET `/api/v1/backups/{backup_id}/download`
- DELETE `/api/v1/backups/{backup_id}`
- POST `/api/v1/backups/{backup_id}/restore`

---

## 6. 数据层审计

### 6.1 表清单（31 张业务表）

- 题库/内容：`question_banks`、`categories`、`questions`、`question_versions`、`knowledge_points`、`question_knowledge_points`
- 资料：`documents`、`document_pages`
- AI：`ai_providers`、`ai_models`、`ai_tasks`、`ai_task_logs`、`ai_usage_logs`
- 学习：`practice_sessions`、`answer_records`、`answer_attachments`、`grading_results`、`grading_adjustments`、`wrong_questions`、`review_records`、`favorites`、`learning_daily_stats`
- 考试：`exam_papers`、`exam_questions`、`exam_records`
- 系统/任务：`app_settings`、`backup_records`、`question_tags`、`question_tag_relations`、`background_tasks`、`background_task_logs`
- 另有 Alembic 自带的 `alembic_version`。

源码模型与初始迁移的表名集合一致；测试校验了表集合、9 个部分唯一索引、至少一个 CHECK、NOCASE 标签索引和 PRAGMA，但没有做“模型与迁移全部列/全部约束”的双向自动校验。

### 6.2 通用约定

- 主键 UUID4 字符串 `String(36)`；外键同为字符串；没有 UUID 格式数据库 CHECK。
- 所有时间戳为 UTC epoch 毫秒整数；唯一例外 `learning_daily_stats.stat_date` 是受 `stats.timezone` 影响的日期文本。
- 状态/枚举全部是 `Text + CHECK`；布尔语义用 `Integer 0/1`；JSON 全部是 `Text`，无 `json_valid` 或 schema 校验。
- **所有默认值都在 ORM 侧，迁移 DDL 没有 server_default**；`updated_at` 也是 ORM `onupdate`，没有数据库触发器。Rust 端每条 INSERT 必须显式填默认值。
- 没有 SQLAlchemy `relationship()`；关系由显式查询维护。
- 部分唯一索引依赖 SQLite `WHERE` 语法；标签唯一依赖 `NOCASE`；AI usage 汇总查询使用 SQLite `iif`；这些需要在新 Schema/查询中重新实现或明确保留 SQLite。
- 软删除列存在于 9 张表：题库、分类、题目、知识点、资料、附件、AI Provider/Model、考试试卷；但实现不统一（考试 `deleted_at` 实际不用，文档 `stored_filename` 唯一约束未排除软删除，题目详情不过滤软删除）。

### 6.3 数据库强制 vs 服务层强制

数据库强制：

- 主要外键、唯一键、部分唯一索引（当前最新作答/当前评分、软删除后的名称唯一、文档页/版本/考试题目顺序等）。
- 枚举 CHECK、数值范围 CHECK（题分、满分为非负、置信度 0–1、进度 0–100、尝试次数 ≥1、掌握度 0–5 等）。
- 当前作答至多一条、当前评分至多一条（不保证“至少一条”）。

服务层强制（数据库不保证）：

- 题目内容与选项/答案结构、分类/知识点同题库、主知识点在列表、多选答案不重复、来源页码合法。
- AI 来源必须 `pending_review`；手动/导入默认 approved；题库/分类/知识点树防环、同层同名冲突。
- 题目版本号与版本表一致、编辑只增版本；版本“不改写”是服务约定，没有触发器。
- 评分 `status` 与 `final_score/confirmed_at` 的一致性；`question_id` 必须与作答的题目一致；`is_current` 与 `attempt_no` 的对应。
- 考试会话类型/试卷一致性、题目版本属于同一题、每题分数之和等于总分、正式状态与 confirmed_at 一致。
- 错题/复习/学习统计的派生一致性；同一评分只派生一次。
- JSON 引用完整性（会话 refs、版本快照、考试 bank IDs、AI/任务 related entity 等）。

### 6.4 业务不变量实现程度（摘要）

| 不变量 | 数据库 | 服务 | 结论 |
|---|---|---|---|
| AI 生成题必须 pending_review | 仅枚举，无组合约束 | AI handler 强制 pending；手动/导入另走 approved | 服务强约束，DB 不兜底 |
| 历史答题/考试不随题目修改变化 | 版本行 + 作答/试卷 version FK | 作答/试卷固定 version；历史版本不被服务修改 | 基本成立；版本行无不可变触发器 |
| 重复提交不重复记分 | 当前评分/当前作答部分唯一 | 只处理 draft；错题/复习按 grading 去重 | 领域基本幂等；无请求级幂等 |
| 只有确认当前评分进入正式统计/错题/复习 | 部分唯一 current + CHECK | 查询/写入门禁 | 成立；但人工改分不刷新错题/复习 |
| 考试历史快照/幂等 | version FK + 试卷记录锁 | 开始固定版本/分值；状态机拒绝重复提交 | 基本成立；自动交卷/重试仍有并发风险 |
| 复习可追溯 | 仅当前记录 + last 引用 | 通过作答/评分记录间接推断 | **未完全满足**；无独立复习事件历史 |
| 备份/恢复安全 | 备份清单/哈希/完整性校验 | 维护锁、pre_restore、回滚 | 较强；仍有解压限额/崩溃恢复缺口 |

### 6.5 迁移机制

- 只有一个初始 revision `initial_schema`；无后续升级、无数据迁移脚本。
- 启动默认不自动迁移；启动脚本会先执行 `alembic upgrade head`；桌面强制 `AQB_AUTO_MIGRATE=true`。
- API/Worker 只做“两张表存在”的浅检查；健康接口才比较 `alembic_version` 与 head，版本不一致只显示 `degraded`，不阻止启动。
- 备份恢复要求 manifest schema 与数据库 `alembic_version` 一致，且是本地已知 revision，然后升级到 head；`app_version` 不参与兼容判断。
- 目标规范明确旧数据库迁移不需要、旧 API 兼容不需要；Phase 2 必须从空库建立全新 Schema。

---

## 7. 前端审计

### 7.1 架构

- 零构建原生 ES Modules SPA；`frontend/index.html` 顺序加载 14 个 CSS、主题初始化和 `app.js`。
- `frontend/js/app.js` 静态导入 24 个页面；手写路由 `router.js` 支持 `/path/:id`，不支持通配/嵌套/可选参数；无懒加载。
- 页面使用统一 `api.js` 访问 `/api/v1`；`apiGet/apiPost/apiPut/apiPatch/apiDelete/apiUpload` 统一封装 `fetch`，`uploadDocument` 用 XHR 获取进度。
- 无 React/TS/package.json/构建链；无状态库/缓存层；页面各自保存 loading/filters/items 并在成功后重绘。
- 主题仅由 `localStorage['aqb.theme']` 和 `data-theme` 控制；没有读取服务端 `app.theme_default`，也没有 `prefers-color-scheme`。
- 无前端业务单元测试；测试在 Python 侧对源码做字符串断言。

### 7.2 路由—页面映射（24 个）

| 路由 | 页面 | 主要能力 |
|---|---|---|
| `/` | Dashboard | 待处理队列、健康、已确认学习概况、最近会话/任务 |
| `/documents` | Documents | 上传、状态筛选、分页、解析/OCR/删除、轮询 |
| `/documents/:id` | Document detail | 状态/操作、逐页文本/预览、单页重解析/OCR、任务日志 |
| `/banks` | Question banks | 题库切换/新建、题目筛选/分页、导入导出、待审入口、题目编辑 |
| `/questions/:id` | Question detail | 题目详情、答案/解析/版本、编辑、归档/恢复、收藏、来源 |
| `/ai` | AI providers/config | Provider/Model CRUD、能力探测、用途绑定、用量摘要 |
| `/generate` | AI generation | 参数、资料/知识点范围、提交、轮询、日志 |
| `/generations` | Generation tasks | 生成历史/状态/计数 |
| `/generations/:id` | Generation detail | 结果审核、逐题/批量通过/驳回、日志、校验警告 |
| `/practice` | Practice center | 8 种模式、条件/数量、可用性预览、最近练习 |
| `/practice/sessions/:id` | Practice session | 作答、草稿、提交、暂停/恢复/结束、收藏、AI 判分、图片入口 |
| `/answers/:answerId/images` | Answer images | 多图上传/排序/旋转/裁剪/压缩、OCR/视觉识别、确认、判分 |
| `/grading` | Grading queue | 状态 tab/筛选/分页、批量确认 |
| `/grading/:id` | Grading detail | 题目/作答/评分/调整历史、确认/改分/驳回/重判、学习联动 |
| `/wrong` | Wrong questions | 筛选、历史、重新练习/复习、备注、掌握 |
| `/favorites` | Favorites | 标签筛选/搜索、单题练习、备注、取消收藏 |
| `/review` | Review | 到期/逾期/暂停/掌握汇总、SM-2 策略、开始复习、历史 |
| `/exams` | Exams | 试卷列表、手动/随机组卷、发布草稿、总分/时长 |
| `/exams/:id` | Exam detail | 试卷信息、开始考试、归档、编辑、记录/继续/结果 |
| `/exams/:id/attempt` | Exam attempt | 倒计时、作答/草稿、题号导航、提交 |
| `/exams/:id/result` | Exam result | 正式/非正式成绩、逐题结果、待确认阅卷入口 |
| `/statistics` | Statistics | 日期/题库/粒度筛选、总览/趋势/知识点/错题分布、5 张 SVG 图 |
| `/settings` | Settings | 健康摘要、白名单设置编辑、字段校验、安全二次确认 |
| `/backups` | Backups | 策略、立即备份、列表/轮询、下载、恢复二次确认、删除 |

导航有 15 个顶层入口；详情/答题/尝试等路由由业务页进入。

### 7.3 前端缺失/不一致

- 后端有分类/标签/知识点 CRUD、知识点合并、任务列表/取消/重试/下载、AI 知识点提取、异步题目导出、资料生成路由等能力，**前端没有对应完整入口**。
- 目标要求的独立 `Categories`、`Knowledge Points`、`Jobs` 页面不存在；`AI Providers` 是 `/ai` 页内区块而非独立页面。
- `/questions/:id` 的导航高亮失效：`NAV_ITEMS` 的 `activePaths` 没有写入 DOM，`setActiveNav` 读不到它（`frontend/js/shell.js:6,34-38,59-72`）。
- 移动端导航是横向滚动条，不是 Drawer；没有表格卡片化；仅 390px 冒烟覆盖 15 个顶层路由。
- 无 KaTeX 本地资源，所有公式退化为 LaTeX 源文本；题库/审核/题目详情甚至不使用公式渲染函数，显示不一致。
- 本地仅内置 Saira 字体；中文依赖系统字体（Noto Sans SC、Microsoft YaHei 等）。
- 无 Service Worker / PWA；离线依赖本机服务常驻。
- 生成/审核/题目详情等页面把题目当纯文本显示；只有答题/结果/阅卷等使用 `renderMathText`。
- 多个时间显示使用浏览器本地时区，而统计/复习按 `stats.timezone` 计算，可能不一致。

### 7.4 前端架构目标映射

- 页面代码不可直接迁移到 React/Tauri；可复用资产是页面行为、文案、交互语义、API 行为、CSS 视觉 token 和现有测试用例的业务意图。
- 目标必须实现 `HttpAqbClient` / `TauriAqbClient` 同一业务接口；页面不得直接 `fetch` 或调用 Tauri API。
- Tauri 直接命令模式下，旧同源 `/api/v1` 方案不可用；桌面和浏览器都要统一的数据层与错误/缓存管理。
- 目标页面至少覆盖 18 项：Dashboard、Question Banks、Questions、Categories、Knowledge Points、Documents、AI Generation、AI Providers、Practice、Grading、Mistakes、Favorites、Spaced Review、Exams、Statistics、Jobs、Settings、Backups。

---

## 8. 桌面、打包与 CI

### 8.1 当前桌面

- PySide6 + Qt WebEngine，加载本机 HTTP；不是 Tauri。
- 启动链为桌面进程 → API 子进程 → Worker 子进程；关闭窗口时终止 API 进程树。
- 数据根目录 `%LOCALAPPDATA%\AQB`，数据在 `AQB/data`，日志 `AQB/logs`；安装目录在 `%LOCALAPPDATA%\Programs\AQB`，升级数据分离。
- 单实例锁使用 Temp 下的 `aqb-desktop.lock`。
- 桌面有 POSIX 进程分支，但无 Linux/macOS 打包脚本、安装器、构建 CI。

### 8.2 桌面风险

- `QWebEngineView` 未显式配置持久化 Profile；PySide6 版本范围未锁，较新 Qt WebEngine 默认可能是 off-the-record，导致 `localStorage`/`sessionStorage` 重启丢失（需实机验证，风险推断）。
- 未处理 `downloadRequested` 和 `createWindow`；备份下载、题目导出、`target="_blank"` 的图片链接在桌面 WebEngine 中可能不工作。
- 当前 CSP 与同源方案将在 Tauri 打包页/直接命令模式下不适用，需要重新设计。
- 桌面依赖 PySide6、PyInstaller 无精确 pin，构建可复现性不足。

### 8.3 打包与发布

- PyInstaller onedir：打入 `frontend/`、`backend/migrations/`、`alembic.ini`、`docfgp_languages`、`tesserocr`；`console=False`；仓库没有 `desktop/aqb.ico`，当前构建无自定义图标。
- Inno Setup：固定 AppId、`MyAppVersion 1.0.0`、x64-only、最低权限、安装到 localappdata、可选桌面快捷方式。
- `desktop/README.md` 的构建命令有转义损坏（`.desktopuild.ps1`、`packagingAQB.iss`），按字面无法执行。
- 版本不一致：安装器 1.0.0，应用 0.1.0。
- 没有签名、校验和、自动更新、仓库根 LICENSE/NOTICE；只有 Saira 的 OFL。

### 8.4 CI

- 只有一个 `.github/workflows/build-windows-desktop.yml`：Windows runner、Python 3.14 x64、运行 `desktop\build.ps1`、装 Inno Setup、上传便携 zip 和安装器。
- 不执行 pytest、不执行前端检查、不执行浏览器冒烟、不执行 lint/格式/类型检查、无多平台构建、无依赖锁校验、无签名/发布。
- 触发条件：PR 到 main、`desktop-v*` tag、手动。
- 这是一条“打包烟囱”，不是质量门禁。

---

## 9. 测试与验证基线

### 9.1 测试清单

- 54 个 `test_*.py` 模块、305 个测试函数；pytest 配置 `backend/tests`、`pythonpath=backend`、关闭缓存。
- 主要覆盖域（按测试文件名和静态阅读）：

| 领域 | 覆盖内容 |
|---|---|
| 题库/题目/知识 | 题库 CRUD、分类树、知识点合并、标签大小写、题目 7 种题型、版本、导入导出、审核门禁 |
| 文档/OCR | PDF/DOCX/PPTX/XLSX/图片解析、扫描 PDF、OCR、页范围/上限、重试、取消、任务租约、状态对账 |
| AI | 客户端鉴权/重试/超时/JSON、Provider/Model 配置、能力探测、生成、知识提取、文本/图片判分、用量 |
| 学习 | 8 种练习模式、草稿/提交/重复提交、答题生命周期、图片附件处理、评分确认/改分/驳回/重判/批量、错题、收藏、SM-2、考试、统计 |
| 系统/安全 | 响应封装、错误码、请求 ID、CSP、Origin/CORS、CIDR、限流、Body 限制、设置、密钥、维护模式、备份/恢复与回滚 |
| 前端静态 | 路由/导航/资源接线、真实 API 字符串、禁止 innerHTML/TODO/占位链接、本地资源、主题/字体存在、SVG 图表字符串 |

- 测试以 TestClient API 集成 + service/Worker 级为主，不是纯 mock 单元测试；使用临时数据目录和真实 SQLite。
- 文档解析使用真实生成的样本；扫描 PDF/图片用例在缺少中文字体时跳过。
- AI 使用本地假 OpenAI-compatible 服务/客户端；真实外部 AI 未覆盖。

### 9.2 本轮实际执行

- `python3` 逐文件编译检查：161 个 Python 文件（含测试/迁移）语法通过。
- `node --input-type=module --check`：37 个前端 JS 文件语法通过。
- `docs/openapi.json` JSON 解析通过；99 path / 128 operation 与路由装饰器集合一致。
- 未执行 pytest/API/Worker/浏览器/桌面/打包（环境限制，见第 0 节）。

### 9.3 测试缺口

- 前端只有源码字符串断言，无 JS 单测、无组件测试、无浏览器行为测试（设置/备份除外）。
- 浏览器冒烟是唯一页面级验证，依赖外部已启动 Chrome + API + 隔离数据目录，且会修改业务数据；不覆盖详情页、上传、生成、练习、阅卷、考试、统计等主流程。
- 没有真实外部 AI、Tesseract 多平台、第二台 LAN 设备、断网、真实数据规模、升级保留数据、安装器卸载等验证。
- 没有 CI 自动化执行任何测试。
- 当前环境无法复现 305 个用例，必须在 Phase 1 前补建 Python 3.14 环境并记录实际通过/跳过基线。

---

## 10. 安全与离线能力

### 10.1 安全现状

已实现：

- 默认只绑定私有 IPv4（但这是目标的反面）；回环始终放行；不信任转发头。
- Origin/CORS 校验、CIDR 白名单、IP 限流、请求体/单文件/图片大小限制、安全响应头、CSP、请求 ID、统一错误封装。
- 上传路径保护、数据目录不静态挂载、备份/导出/附件路径均做 `is_relative_to` 校验。
- AI Key Fernet 加密，主密钥独立文件权限 0600，不进入备份/日志。
- 备份校验/维护锁/pre_restore/回滚。
- 维护模式下读写分离；Worker 停止领取任务。

关键缺口：

- **无认证/Token/配对**；任何允许网段内客户端可读写全部数据、修改安全设置、触发恢复。
- 默认暴露 LAN；LAN 模式下 CIDR 白名单包含整个私网段。
- 设置接口可削弱安全设置（改 CIDR、关闭 Origin、放宽限流/上传限制），无二次鉴权。
- 无安全审计日志（拒绝分支只记录异常日志）。
- `/system/info` 泄露绝对数据路径、数据库路径、LAN 地址等；任务详情会暴露 payload/result/本地相对路径。
- 限流进程内、不共享、不持久化；多实例服务器模式不可用。
- AI Base URL 不限制私网/回环，存在 SSRF 面；custom_headers 明文返回。
- 备份恢复无解压大小/成员数限制；额外未声明上传文件仍会写入；无恢复后一致性校验；无签名/加密。
- 无 TLS/HSTS；定位为可信局域网，但目标要求 LAN 安全机制。

### 10.2 离线能力

正向：

- 前端无 CDN/外链；Saira 字体、SVG 图表、图标、favicon 全部本地。
- 文档解析、OCR 资源、数据库、备份均在本地；AI 是唯一外部网络依赖。
- OCR 默认使用 `tesserocr` + `docfgp-languages`，也可外部 CLI。
- AI 未绑定/不可达时核心业务（题库、资料、练习、主观/客观判分、复习、考试、统计、备份）不依赖 AI；只是 AI 生成/评分/识别功能失败。
- 现有测试覆盖 AI 未绑定、无效 JSON、失败不生成假数据等行为。

缺口：

- 无 KaTeX 本地资源，公式始终显示源文本；目标若重新引入公式渲染，必须打包资源并调整 CSP。
- 中文依赖系统字体；Linux/精简系统可能缺字。
- OCR 原生依赖和语言包只验证 Windows；Linux/macOS 需重新打包。
- 没有 Service Worker/PWA；离线等价于本机服务常驻。
- 没有离线安装方案/资源清单文档（目标要求提供 OCR 资源、文档解析依赖的离线安装方案）。
- 生成/评分可能需要联网，断网时页面必须可恢复；现有测试只在服务层覆盖错误，不覆盖页面级断网体验。

---

## 11. 目标差距与风险清单

### 11.1 结构性差距（P0）

| 编号 | 风险/差距 | 影响 | 建议处置 |
|---|---|---|---|
| G-01 | 默认绑定 LAN，无认证/配对 | 安装即向整个私网暴露全部数据与恢复接口 | Phase 1 立即改为默认 127.0.0.1；LAN 显式开启并强制 Token/配对；安全日志 |
| G-02 | 默认 `settings_cache=None` 时中间件 fail-open | 异常启动窗口可能绕过 CIDR/Origin/限流 | 目标安全中间件默认拒绝，缺失配置即失败关闭 |
| G-03 | 无 SSE、任务只有轮询 | 体验差、实时状态缺失、目标验收不满足 | Phase 1 定义 Job 事件模型；Phase 6 SSE；保留 REST 快照兜底 |
| G-04 | 无请求级幂等 | 网络重试造成重复生成/备份/恢复/会话 | Phase 2 为关键写操作设计 Idempotency-Key 存储/冲突语义 |
| G-05 | OpenAPI 成功 schema 全空 | 无法生成 TS 类型/契约测试 | Phase 1 统一 DTO/错误模型；Phase 6 校验 OpenAPI 生成与 diff |
| G-06 | 旧数据模型大量业务不变量仅服务层 | Rust 重写若漏守卫会破坏数据 | Phase 2 新 Schema 显式约束；Domain 层单元测试覆盖全部不变量 |
| G-07 | 评分/统计/错题/复习口径不一致 | 数据可信度与用户信任问题 | 在 DOMAIN_SPECIFICATION 中冻结口径；Phase 2/5 以测试锁定 |
| G-08 | 提交多题中途 commit、AI 任务创建副作用 | 部分提交、重试重复判分、状态撕裂 | Rust 用例保证单事务/outbox；禁止 handler 内部隐式 commit |
| G-09 | 审核只覆盖 AI 生成，无审核流水 | 版本/审核追溯不完整 | 明确目标审核范围；保留 AI 强制 pending；补审核事件/版本策略 |
| G-10 | 版本快照不自包含、标签可硬删 | 历史版本无法完整恢复或解释 | 新模型保存不可变快照/软删除引用；明确版本与外部对象关系 |
| G-11 | 复习无历史表 | “复习记录可追溯”未完全满足 | 建议 append-only ReviewEvent + 当前 ReviewSchedule |
| G-12 | 文档无持久化 chunk/索引 | 长文生成每次重读/截断、无检索 | Phase 4 设计 `document_chunks` 或索引；明确离线资源 |
| G-13 | 原生 OCR/PDF/Office 依赖跨平台 | Windows-only 构建，macOS/Linux 缺方案 | Phase 4 做技术 spike；Phase 7 各平台打包、许可证、离线资源 |
| G-14 | 前端无法直接复用；缺失多个目标页面 | UI 重构面大，易功能缩水 | Phase 1 先建应用壳/数据层；按 FEATURE_MATRIX 逐项验收 |
| G-15 | 测试基线未动态建立 | 无法证明旧系统当前全绿 | Phase 1 前在 Python 3.14 环境补跑 305 用例并记录跳过/失败 |
| G-16 | CI 只构建桌面，不跑测试 | 回归无门禁 | Phase 1 起加 Rust/TS/lint/typecheck/test/migration/多平台 CI |

### 11.2 旧系统实现缺陷（需在目标规格中显式决策）

- 统计包含历史 attempts（不要求 `is_latest`）而摘要/考试只取 latest。
- 改分不刷新错题/复习；统计/考试却刷新。
- AI pending 阶段回答 status=graded；reject 不回退；摘要 pending 计数不完整。
- 自动交卷绕过客观图片结构化答案门禁；考试提交 `reason` 未枚举校验。
- 考试结果在正式确认前显示答案/解析/AI 原始分。
- 统计缓存只在部分事件更新，阈值变化不重建，旧缓存行不清理。
- 导入 XLSX 无法直接回灌知识点；标签创建副作用。
- `document_analysis` 死路径；`validation_warnings` 占位；`review.strategy.include_exams` 无效。
- 主题默认值不生效；导航高亮缺陷；`renderQuestionStem` 死代码。
- 格式化/审核/生命周期操作无审计流水。
- 多处异常转 PermanentTaskError，自动重试名存实亡。
- 下载/附件/文档删除不清理应用文件；孤儿文件。
- 图片/Office 文档内嵌图片不 OCR；PDF 页图与 Office 预览能力不一致。
- API 详情暴露路径/任务 payload；错误码 400/422 双轨且不一致。
- 运行时依赖最新 PySide6 范围，桌面持久化行为不确定。

---

## 12. 文档与实现漂移清单

| 文档声明 | 实际实现 | 证据 |
|---|---|---|
| 成功响应不包含 `request_id`（`docs/api.md:8`、`docs/architecture.md:85`） | 成功响应总是包含 `request_id` | `backend/app/core/responses.py:18-48` |
| 深色/浅色主题由 localStorage 和服务端默认主题控制（`docs/architecture.md:93`） | 前端只读 localStorage，不消费 `/system/info.theme_default` | `frontend/js/theme-init.js`、`backend/app/services/system_service.py:176` |
| 当前桌面构建命令 `.desktopuild.ps1` / `packagingAQB.iss`（`desktop/README.md:11-15`） | 正确应为 `.\desktop\build.ps1` / `packaging\AQB.iss` | `desktop/README.md` |
| 桌面/服务/应用版本均为 1.0 的发布意图 | 安装器写 1.0.0，应用实际 0.1.0 | `packaging/AQB.iss:3`、`backend/app/__init__.py:3` |
| “AI 题目只能以 pending_review 写入，正式查询必须 approved/active/未删除” | 这是服务层规则；DB 无组合约束；旧离线查询/直接 SQL 可绕过 | `docs/architecture.md:40`、模型 CHECK |
| “题目、版本、答题和评分历史不覆盖” | 草稿会被覆盖；题目主行会原地更新（靠版本行保留历史）；版本行无触发器 | `answer_service.py:166-186`、`question_service.py:527-589` |
| “复习记录可追溯” | 只有当前 `review_records` + last 引用，无复习事件历史 | `review_service.py`、`practice.py:254-285` |
| “文档索引”能力 | 没有 `document_chunks` 表/持久化索引；仅请求内内存分块 | 模型清单、`ai/prompts.py` |
| “所有统计仅采用已确认评分” | 正确，但未限制 latest attempt、日期口径混用、缓存可能过期 | `statistics_service.py:75-126,529-688` |
| “无账号/登录” | 与当前实现一致，但不符合目标 LAN Token/配对要求 | `docs/api.md:10`、`AGENT_EXECUTION.md:853-861` |

---

## 13. 审计结论与验收对照

| Phase 0 验收项 | 证据/结果 |
|---|---|
| 所有核心业务模块都有记录 | 第 4 节覆盖题库/分类/知识点/标签/题目/版本/资料/OCR/AI/练习/作答/阅卷/错题/收藏/复习/考试/统计/任务/备份/设置/安全；第 6 节覆盖 31 表；第 7 节覆盖 24 路由 |
| 每项旧功能有明确的新版本对应方案 | `docs/FEATURE_MATRIX.md` 逐项给出目标 crate/API/页面/阶段/验收 |
| 重要业务规则已经记录 | `docs/DOMAIN_SPECIFICATION.md` 给出实体、状态机、不变量、公式、幂等、时区与开放决策 |
| 已识别原生依赖和跨平台风险 | 第 4、7、8、10、11 节列出 OCR/PDF/Office/桌面/Qt/WebEngine/打包/字体/公式/CI/测试风险；`MIGRATION_PLAN.md` 给出缓解路线 |

**结论：** 旧项目不是需要简单翻译的骨架，而是一套已经实现大量业务规则、同时带有多处口径和技术债的完整应用。新版本的正确做法是“以旧代码为业务规格、以目标架构重新实现”，而不是逐行翻译或直接复用旧 UI/桌面壳。Phase 0 信息足够进入设计确认；在用户确认前不进入 Phase 1。
