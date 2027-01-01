# AQB Next

AQB Next 的 Rust + React 重构实现。旧项目（`backend/`、`frontend/`、`desktop/`、`packaging/`）原样保留，继续作为 Phase 0 审计和业务参考；本文件只描述新实现。

- Phase 0：项目审计与迁移计划
- Phase 1：可运行工程骨架
- Phase 2：数据库与基础设施
- Phase 3：题库核心（本文件当前阶段，已完成）
- Phase 4：资料解析与 AI 生成（本文件当前阶段，已完成）
- Phase 5–7：尚未开始

要求：Rust 1.94+（SQLx 0.9.1 的最低版本要求；本地以 Rust 1.101 验证）、Node 24、pnpm 12.23.0。

## Phase 4 已完成

- **资料与解析**：PDF（Poppler 文本 + 页图 + 扫描页 OCR）、图片（PNG/JPG/WEBP/BMP/TIFF，必须 OCR）、DOCX/PPTX/XLSX（Rust OOXML）；Base64 上传、魔数/扩展名/大小/页数限制、UUID 落盘、SHA-256、软删除；页状态/提取方式/OCR 置信度/页图与 `document_chunks`；`GET /documents/capabilities` 与设置页只读引擎诊断。外部引擎缺失时给出可读诊断，不伪装成功。
- **持久化任务**：Migration 5 增加幂等键与任务列表索引；worker 支持领取/租约/心跳/进度/日志/协作取消/重试/重启恢复；文档解析、OCR、知识点提取与题目生成共用同一 worker，服务器与桌面共享 bootstrap 与处理器。
- **AI 配置**：Provider/Model CRUD、API Key 使用主密钥加密、列表只返回 `has_api_key`/末 4 位提示；用途绑定、连接/结构化输出/视觉探测、模型能力（`probe`/`manual`/`default`）、每次 HTTP 尝试的 `ai_usage_logs`。Key 不会出现在响应、日志、用量或 Web 状态中。
- **知识点提取与题目生成**：资料/知识点来源、页范围、模型覆盖、数量/题型/难度/自动提取知识点；严格 JSON/领域校验、候选跳过原因、部分成功/失败语义、幂等请求、`pending_review` 生成题、来源页码/摘录快照。
- **审核闭环**：单题 `POST /questions/{id}/review` 与历史 `GET /questions/{id}/reviews`；生成批次批量确认/驳回（原因必填）、`skipped` 与实时 counts；审核同步 questions、`ai_generation_items`、`question_review_events`；确认前重新校验；默认列表/导出仍隐藏未审核/拒绝题。
- **来源选择**：题目编辑器创建模式支持资料下拉、逗号/空格页码（1..page_count）与摘录；编辑模式来源只读；AI 生成题来源由 worker 写入并在详情展示。
- **HTTP API 与 Tauri Commands**：`/documents`、`/jobs`、`/ai/providers`、`/ai/models`、`/ai/bindings`、`/ai/usage`、`/ai/knowledge-extractions`、`/ai/generations`（含 confirm/reject）、题目审核；对应 Tauri 命令与共享 DTO；错误码新增 413/415/40905，统一 envelope/错误状态映射沿用 Phase 3。
- **Web 页面**：`/documents`、`/documents/:id`、`/generate`、`/generations`、`/generations/:id`、`/ai/providers`、`/jobs`、设置页引擎诊断；统一 `AqbClient`（HTTP/Tauri）、TanStack Query 轮询（仅非终态）、审核与取消操作、空/错误/加载态、无明文 Key/路径/payload 展示。
- **测试与证据**：Rust 全量测试、Clippy/格式门禁、Web 149/149（24 文件）、真实 Poppler/Tesseract fixture 验证、本地假 OpenAI-compatible 全流程 HTTP 取证（含取消与重启恢复）、Tauri Xvfb 页面截图见 [docs/PHASE_4_REPORT.md](docs/PHASE_4_REPORT.md) 与 [docs/DOCUMENT_ENGINES.md](docs/DOCUMENT_ENGINES.md)。

Phase 4 明确延期：Office 内嵌图片 OCR/公式、页子集解析/单页重解析/全文搜索/FTS、SSE、异步导入导出 job、OpenAPI 同步、真实外部 AI 凭据验收、Settings 完整配置与审计、文档物理删除/孤儿备份。详见 [docs/PHASE_4_REPORT.md](docs/PHASE_4_REPORT.md) 第 8/9 节。

## Phase 3 已完成

- **题库核心数据**：题库、分类、知识点、标签、题目、题目版本、题目-知识点/标签关系；Migration 4 增加 `revision` 乐观并发列、审核事件表、不可变/防环/AI 门禁/跨库引用等 20 个触发器与 7 个索引。
- **7 种题型**：`single_choice`、`multiple_choice`、`true_false`、`fill_blank`、`short_answer`、`calculation`、`comprehensive`；选项/答案/参考答案/评分标准/默认分值校验在 Domain 层，数据库/仓储/API/Tauri/Web 共享同一规则。
- **版本与来源**：题目版本 append-only；仅内容/关系变化生成版本；恢复旧版本生成新版本 `change_type=restore`，已合并知识点按 `merged_into_id` 解析到 active 目标；来源资料快照与页码/摘录随版本保存。
- **审核门禁**：手动/导入题 `approved`；AI 题必须 `pending_review`；仅 pending 可 confirm/reject，reject 需原因；审核写 `question_review_events` 且不生成版本。Phase 3 只在领域/仓储/DB 强制门禁，通用审核 API/UI 留待 Phase 4。
- **知识点合并**：同题库 active 源/目标；禁止自身/后代；迁移题目关联并合并主知识点；源保留 `merged_into_id`。
- **导入导出（同步）**：JSON 与 XLSX；JSON 解码后上限 10 MiB/5000 行；XLSX v2 共 28 列并兼容旧 23 列布局与 v1 题型/难度/`name(id)` 知识点引用；分类 `/`、标签 `;`；导入强制目标题库、`approved`、`created_via=import`，忽略输入 ID/版本/审核状态，逐行独立报告行错误。无异步 job/进度/下载端点。
- **HTTP API**：`/api/v1/question-banks`、`/categories`、`/knowledge-points`（含 `/{id}/merge`）、`/tags`、`/questions`（含 `/{id}/restore`、`/{id}/versions`、导入/导出）；统一 envelope 与错误码映射。
- **Tauri Commands**：33 个内容命令（32 个异步业务命令 + `save_question_export`）；与服务器共用 `ContentService`；导出保存校验纯文件名、Base64、`create_new` 不覆盖。
- **Web 页面**：题库、分类树、知识点树/合并、题目列表（服务端筛选/排序/分页、归档/恢复、导入导出报告、标签管理）、题目编辑器（7 题型表单、校验、409 刷新）、题目详情与版本历史/恢复、来源展示。
- **测试与证据**：Rust 107/107、Web 74/74（16 文件）；真实 HTTP 运行取证、Tauri Xvfb 页面截图见 [docs/PHASE_3_REPORT.md](docs/PHASE_3_REPORT.md)。

Phase 3 明确延期：异步导入导出 job、批量编辑、题目编辑页资料选择器、通用审核 API/Tauri/Web、AI Provider/生成/worker、OpenAPI 同步更新。这些在 [docs/PHASE_3_REPORT.md](docs/PHASE_3_REPORT.md) 第 8/9 节逐项列出。

### Phase 2 基础（保留）

- SQLite + SQLx（WAL、外键、5 秒 busy_timeout、嵌入迁移、`DataPaths` 隔离目录）；Migration 1–3 建立初始 33 张业务表、备份字段与评分/考试不变量触发器；Phase 3 的 Migration 4 在其上增量扩展。
- Settings / Jobs / Backups Repository、`FileStorage`（UUID 落盘、SHA-256、路径安全）、`SecretStore`（主密钥、ChaCha20-Poly1305）、备份基础（`VACUUM INTO` + zip + manifest）。
- 服务器与 Tauri 的独立数据根、启动迁移与健康检查；桌面通过 Commands 调用 Rust，不启动 localhost HTTP。

## 目录

```text
apps/
  server/            Axum 服务器入口（独立数据根 + SQLx + 内容/资料/AI/生成/任务服务 + worker）
  desktop/           Tauri 2 桌面入口（独立 app data + 同一 Application/worker + Commands）
  web/               React 前端（Phase 4 资料、AI、审核与任务页面）
crates/
  aqb-common/        跨层共享 DTO/错误码/CommandError/时间戳
  aqb-domain/        领域实体与规则（Settings/Jobs/Backups + content）
  aqb-application/   Application、Repository/StorageHealth 端口与 ContentService
  aqb-infrastructure/配置、DataPaths、SQLite/迁移、Repository、文件、密钥、备份、content codec/仓储
  aqb-api/           Axum 路由与 DTO（health/info/content/documents/jobs/ai/review）
  aqb-security/      绑定策略（当前仅回环校验）
  aqb-ai/            OpenAI-compatible 客户端、prompt 与能力探测
  aqb-document/      PDF/Office/图片解析与 OCR 适配器
  aqb-jobs/          持久化任务派发、worker、租约/心跳/取消/恢复
migrations/          新实例 SQL 迁移（Migration 1–5）
docs/                计划、阶段报告、引擎说明与验证截图
```

## 运行

### 服务器

```bash
cargo run -p aqb-server -- --port 8787
```

默认配置：

- `AQB_NEXT_HOST=127.0.0.1`
- `AQB_NEXT_PORT=8787`
- `AQB_NEXT_DATA_DIR` 默认是平台数据目录下的 `aqb-next/`（Linux：`$XDG_DATA_HOME/aqb-next` 或 `~/.local/share/aqb-next`）

第一次启动会应用 5 条迁移并建立数据目录结构：

```text
<data-root>/
├── config/
├── data/
│   ├── aqb.db
│   ├── uploads/
│   ├── documents/
│   ├── pages/
│   ├── exports/
│   ├── backups/
│   └── indexes/
├── logs/
└── secrets/
    └── master.key      # 首次使用 SecretStore 时生成
```

服务器只允许回环绑定；显式指定非回环地址会被拒绝。LAN 模式与 Token/配对在 Phase 6 实现。

Phase 3 可验证接口（示例）：

```bash
curl -sS http://127.0.0.1:8787/api/v1/health
curl -sS http://127.0.0.1:8787/api/v1/info

# 题库/分类/知识点/标签/题目
curl -sS http://127.0.0.1:8787/api/v1/question-banks
curl -sS http://127.0.0.1:8787/api/v1/categories
curl -sS http://127.0.0.1:8787/api/v1/knowledge-points
curl -sS http://127.0.0.1:8787/api/v1/tags
curl -sS http://127.0.0.1:8787/api/v1/questions

# 题目导入/导出（JSON/XLSX，同步，Base64 文件内容）
curl -sS -X POST http://127.0.0.1:8787/api/v1/questions/export \
  -H 'Content-Type: application/json' \
  -d '{"format":"json","filter":{}}'
```

Phase 4 可验证接口（示例）：

```bash
curl -sS http://127.0.0.1:8787/api/v1/documents/capabilities
curl -sS http://127.0.0.1:8787/api/v1/documents
curl -sS http://127.0.0.1:8787/api/v1/jobs
curl -sS http://127.0.0.1:8787/api/v1/ai/providers
curl -sS http://127.0.0.1:8787/api/v1/ai/models
curl -sS http://127.0.0.1:8787/api/v1/ai/bindings
curl -sS http://127.0.0.1:8787/api/v1/ai/usage
curl -sS http://127.0.0.1:8787/api/v1/ai/generations
```

文档解析引擎默认调用 `PATH` 中的 `pdfinfo`/`pdftotext`/`pdftoppm`/`tesseract`，可通过 `AQB_NEXT_POPPLER_DIR`、`AQB_NEXT_TESSERACT_CMD`、`AQB_NEXT_OCR_LANGUAGES` 配置；版本、许可证与离线安装见 [docs/DOCUMENT_ENGINES.md](docs/DOCUMENT_ENGINES.md)。AI Provider 使用 OpenAI-compatible `GET /models` 与 `POST /chat/completions`，自动化验证使用本地假服务。

写接口使用 `expected_revision` 做乐观并发控制；默认题目列表只返回 `approved + active + deleted_at IS NULL`，`review_status=all`/`status=all` 为显式逃生口。

### Web

```bash
pnpm install --frozen-lockfile
pnpm --dir apps/web dev
```

浏览器访问 `http://127.0.0.1:5173`。Vite 将 `/api` 代理到 `http://127.0.0.1:8787`。

已接入页面：`/banks`、`/questions`、`/questions/new`、`/questions/:id`、`/questions/:id/edit`、`/categories`、`/knowledge-points`、`/documents`、`/documents/:id`、`/generate`、`/generations`、`/generations/:id`、`/ai/providers`、`/jobs`、`/settings`。练习、阅卷、错题、复习、考试、统计与备份等未实现模块在导航中明确标记“未实现”。

### 桌面

```bash
pnpm --dir apps/desktop dev
```

生产构建：

```bash
pnpm --dir apps/desktop build
# 或仅验证不打包：
pnpm --dir apps/desktop tauri build --debug --no-bundle
```

桌面通过 Tauri Commands 调用共享 `Application`/各 Application 服务，不启动 localhost HTTP；桌面与服务器使用同一 bootstrap、worker 与业务规则。`custom-protocol` feature 让构建产物加载内嵌前端资源。

### 新实例数据隔离

- 新实例只读取 `AQB_NEXT_*` 配置，不读取旧项目的 `AQB_*`、旧 `.env` 或旧 `data/`。
- 服务器默认数据根：`<平台数据目录>/aqb-next/`。
- 桌面数据根：Tauri `app.path().app_data_dir()`，即 `<平台数据目录>/com.aqb.next/`。
- 两者各自拥有独立的 `data/aqb.db`；Phase 3 验证中同一 `XDG_DATA_HOME` 下分别存在 `aqb-next/data/aqb.db` 与 `com.aqb.next/data/aqb.db`。
- 不迁移旧数据库；旧数据目录不会被新实例打开。

### 导入导出

- 当前为同步 JSON/XLSX 导入导出，无后台任务/进度/下载端点；异步导入导出 job 仍留在 Phase 6。
- JSON 导出包含 `format=aqb-questions`、`format_version=2`、题目内容、分类/知识点路径、标签、来源与格式版本；XLSX 导出 v2 共 28 列。
- 兼容旧版 JSON 导出的 `分类`、`knowledge_points`（含 `name(id)`）与 `tags` 字段；只把可解析的路径/名称导入。
- 导入需指定目标题库；忽略输入 ID/版本/审核状态，强制 `approved`、`created_via=import`、`change_type=import`；逐行独立事务并返回 `imported/failed/errors[{row,message}]`。
- 单次解码上限 10 MiB、导入/导出最多 5000 行；空行/未知难度/题型/格式版本等按行报错。
- XLSX 单元格受 Excel 32767 字符限制；超长文本导出返回校验错误（422）并提示改用 JSON，不会生成截断/损坏文件。

## 验证

```bash
pnpm install --frozen-lockfile
pnpm --dir apps/web lint
pnpm --dir apps/web typecheck
pnpm --dir apps/web test
pnpm --dir apps/web build

cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

当前验证结果见 [docs/PHASE_4_REPORT.md](docs/PHASE_4_REPORT.md)：Rust 全量测试、Web 149/149（24 文件）、真实 Poppler/Tesseract 解析/OCR、HTTP 全流程（假 OpenAI 服务）、取消/重启恢复与 Tauri 桌面截图证据。Phase 3 的验证记录保留在 [docs/PHASE_3_REPORT.md](docs/PHASE_3_REPORT.md)。

Phase 4 桌面截图见 [docs/PHASE_4_REPORT.md](docs/PHASE_4_REPORT.md) 第 6 节。

## 安全边界

- 服务器默认监听回环，非回环被拒绝；没有用户账号，Phase 6 前没有 LAN 访问令牌/配对。
- 桌面通过 Commands 访问 Rust，不依赖本机 HTTP；Tauri 导出文件只写下载目录且不覆盖已有文件。
- `secrets/master.key` 不在 API/桌面命令中返回；`secrets/` 目录 Unix 权限为 0700，密钥文件为 0600。
- 已有主密钥损坏/截断时 fail-closed；密钥文件缺失会被视为首次运行并生成新密钥，既有密文随之不可解密；没有密钥轮换流程。
- 备份默认不含主密钥；备份归档尚未加密。
- 新前端不引入 CDN；字体、图标、Base Nova 组件与 CSS 均随构建产物本地打包。
- 服务器日志只记录数据目录/数据库路径，不记录密钥值；导入导出行错误不泄露文件系统路径。
- AI 题目必须从 `pending_review` 开始，无法通过 SQL 直接写入 approved AI 题；默认列表/导出隐藏 pending。
- AI API Key 只在服务端内存中解密使用；HTTP/Tauri/Web 只返回 `has_api_key` 与末 4 位提示，日志/usage/job 结果不包含 Key、Authorization、原始 prompt 或完整输入；文档存储路径不进入 API。
- Poppler/Tesseract 是外部系统依赖；缺失时能力接口明确返回不可用，PDF/图片解析给出可操作错误并保留旧页，核心题库与资料管理仍可用。

## 后续阶段

Phase 5：练习、图片作答、阅卷、错题、复习、考试与统计。

Phase 6：OpenAPI/SSE、异步导入导出 job、Settings 完整配置/审计、双入口运行打包、LAN Token/配对、备份恢复与统一客户端。

Phase 7：三平台打包、离线资源、安装/升级与备份恢复验证。
