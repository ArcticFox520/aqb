# AQB Phase 4 阶段报告

- 阶段名称：Phase 4 — 资料与 AI（Documents & AI）
- 执行日期：2027-01-01
- 分支：`phase-4-documents-ai`（基于 `main` `9e16791`）
- 阶段起点：`9e16791`（`main`）
- 依据：`AGENT_EXECUTION.md` 第 5/8/10/11/12/13/14/18 节；[PHASE_4_DESIGN.md](PHASE_4_DESIGN.md)；[PHASE_4_PLAN.md](PHASE_4_PLAN.md)；[MIGRATION_PLAN.md](MIGRATION_PLAN.md)；[DOMAIN_SPECIFICATION.md](DOMAIN_SPECIFICATION.md)
- 当前状态：**Phase 4 实现、文档、真实 HTTP/Tauri 运行取证、全量门禁与独立整分支审查已完成；审查发现 1 项 Critical 与 4 项 Important，全部修复并加入回归测试；等待用户确认后合并（未 push/merge）**
- 任务提交：Task 1 `ed1d62b`、Task 2 `c471086`、Task 3 `5815458`、Task 4 `0125c48`、Task 5 `66533ab`、Task 6 `1562081`、Task 7 `dafdabf`、Task 8 `47b7d35`、Task 9 `529721c`、Task 10 `0788cca`、Task 11 `ecb77f3`、Task 12 `50c90b9`、Task 13 `ada37dc`、Task 14 `bfb4838`、Task 15 `4fb033d`、Task 16 `8a10d1d`、Task 17 `0879cce`、Task 18 `f61ae11`、Task 19 `84983c9`、Task 20 `13278a6`、独立审查修复 `5ec515a`，以及本次文档收尾提交

---

## 1. 本阶段目标

按批准的设计与计划，在 Phase 1–3 的 Rust 业务核心、SQLite/SQLx 基础、Axum/Tauri 双入口与题库核心之上交付：

1. 本地优先的资料上传/解析/OCR：PDF（Poppler 文本与页图、扫描页 OCR）、图片（Tesseract OCR）、DOCX/PPTX/XLSX（Rust 解析）以及页/分块持久化。
2. 持久化任务队列与 worker：领取、租约、心跳、进度、日志、协作取消、重试、超时、重启恢复；文档与 AI 任务使用同一 worker，服务器和桌面共用 bootstrap。
3. AI 配置：Provider/Model CRUD、主密钥加密的 API Key、用途绑定、OpenAI-compatible 客户端、能力探测、用量记录。
4. 知识点提取、题目生成与人工审核：严格 JSON/领域校验、生成幂等、来源页码/摘录、`pending_review`、单题与批次审核、审核事件和生成项同步；默认列表/导出隐藏未通过题。
5. 题目创建页来源选择器、资料页/生成页/AI 服务商页/任务页、设置页引擎诊断。
6. 真实 Poppler/Tesseract 验证、隔离数据根 HTTP 全流程取证、Tauri Xvfb 页面截图、全量门禁、独立审查和文档更新。

本阶段不实现：Office 内嵌图片 OCR/公式渲染、页子集解析/单页重解析、全文搜索/FTS、SSE、异步导入导出 job、OpenAPI 生成、真实外部 AI 凭据联网验收、Settings 完整配置/审计、文档物理删除与 Phase 5 学习业务。

---

## 2. 已完成任务

### 2.1 Domain、错误码与 Migration 5（Task 1）

- `aqb-domain` 新增 `document`、`ai`、`generation` 领域类型与状态机；扩展 Job 类型/状态与审核/来源规则。
- 错误码新增 `FileTooLarge=41301`（413）、`UnsupportedMedia=41501`（415）、`ModelCapability=40905`（409）。
- Migration `20270101000005_phase4_documents_ai.sql`：为 `ai_generation_jobs` 增加 `idempotency_key` 与部分唯一索引；增加 `idx_jobs_kind_status_created`。
- 文档/页/块、AI Provider/Model/Usage、生成/生成项、审核事件等表在既有 schema 上增量启用，未改动旧迁移。

### 2.2 任务队列与 worker（Task 2/3）

- Job repository/service 扩展：协作取消（pending 立即终态、running 只置 `cancel_requested`）、重试、领取/心跳/租约、日志、进度、过滤/分页。
- `aqb-jobs` 新增 `JobDispatcher`、`JobWorker` 与处理器协议；worker 支持轮询、租约回收、心跳、取消 watcher、重试与终态栅栏。
- 文档解析/OCR、知识点提取、题目生成注册为持久化 handler；服务器和桌面通过 `aqb-infrastructure::bootstrap` 共用 Application/worker 装配。

### 2.3 文档解析器（Task 4/5/6/7）

- `aqb-document`：
  - PDF：Poppler `pdfinfo`/`pdftotext`/`pdftoppm`，逐页文本提取、页图渲染、低文本页 OCR；支持强制 OCR/加密/页数限制。
  - 图片：格式/尺寸校验、缩放规范化与 Tesseract OCR。
  - DOCX/PPTX/XLSX：Rust OOXML 解析（段落/表格/分页、幻灯片顺序、工作表与公式文本）。
  - 能力诊断：Poppler/Tesseract 版本、语言列表、limits；错误消息脱敏。
- 文档仓储/服务：Base64 上传（扩展名+魔数、大小/页数限制、UUID 落盘、SHA-256）、列表面包屑过滤、软删除、页/分块、页图 Base64 返回、解析/OCR 触发、删除取消 active 任务。
- 解析/OCR handler：临时 workspace 解析、页图保存/孤儿清理、旧页保留、页/chunks 原子提交、`(job_id, worker_id, attempt)` 栅栏、失败/取消状态收尾、旧任务不能覆盖新页。

### 2.4 AI 配置与客户端（Task 8/9）

- Provider/Model CRUD：名称/Base URL 校验、Key 主密钥加密、末 4 位提示、`has_api_key`；启用/超时/重试/自定义 Header；Model 参数与能力 manual/default/probe 来源。
- 用途绑定（`knowledge_extraction`、`question_generation`）与 enabled 模型校验；删除 Provider/Model 在绑定时返回冲突，支持 `force` 清理绑定。
- `aqb-ai`：OpenAI-compatible `GET /models` 与 `POST /chat/completions`，rustls HTTP、超时/重试/错误分类、usage 记录、连接/结构化输出/视觉探测、严格 JSON 提取与 prompt 构建。
- 每次 HTTP 尝试写 `ai_usage_logs`（Provider/模型快照、延迟、tokens、错误、关联实体），不写 Key/完整 prompt。

### 2.5 生成与审核（Task 10/11/12）

- 生成仓储：`create_generation_with_job` 原子创建 generation+job，幂等键唯一与参数冲突处理；生成/生成项/审核 counts；worker fence 终态事务。
- 知识点提取：资料页范围/chunks 校验、模型绑定解析、逐块 AI 调用、知识点根节点 upsert、`created/existing/errors` 结果、失败/部分语义。
- 题目生成：来源（资料/知识点）、数量/题型/难度默认值、自动提取知识点回退、候选逐项校验/去重/跳过原因、题目+生成项+generation 原子提交；0 有效题失败且不留下待审核假题；幂等重试不重复写题；AI 题强制 `pending_review`。
- 审核闭环：单题 `review_question`、历史 `list_review_events`、批次确认/驳回；确认前重新校验；驳回原因必填；同步 questions、`ai_generation_items`、`question_review_events`；默认查询/导出隐藏 pending/rejected。

### 2.6 Application/bootstrap、HTTP、Tauri（Task 13/14/15）

- `Application` 增加 documents/ai/generations/jobs 服务注入与 accessor；server/desktop 共享 bootstrap、worker 与解析器/AI 客户端/密钥/仓储装配。
- HTTP API：`/api/v1/documents`（上传/列表/详情/删除/parse/ocr/pages/capabilities）、`/jobs`（列表/详情/日志/cancel）、`/ai/providers`（CRUD/test）、`/ai/models`（CRUD）、`/ai/bindings`、`/ai/usage`、`/ai/knowledge-extractions`、`/ai/generations`（创建/列表/详情/confirm/reject）、`/questions/{id}/review` 与 `/reviews`；保留统一 envelope、错误码和请求 ID。
- Tauri：新增 documents/jobs/AI/generation/review 命令，统一 `CommandError` 映射；HTTP/Tauri 共用 DTO（JobView/JobLogView/GenerationDetailResponse 等），测试覆盖命令注册、参数、错误和 Key/路径脱敏。

### 2.7 Web 客户端与页面（Task 16/17/18/19/20）

- `AqbClient` 扩展 documents/jobs/ai/questions.review/reviews 资源；HTTP/Tauri 双实现；query keys、hooks、轮询与 invalidation、mock client/builders 完整扩展。
- `/documents`：上传对话框（FileReader→Base64、标题/题库/自动解析、扩展名校验、错误/进度）、状态/题库/搜索/包含已删除筛选、服务端分页、状态/页数/最新任务、空/错误态。
- `/documents/:id`：元数据/状态/错误、最新任务进度轮询、解析/强制 OCR/重新 OCR/删除确认、提取知识点/生成题目入口、解析引擎能力提示、页列表与页详情（正文/Base64 图/无图提示）；任务终态后刷新资料与页面。
- 设置页：只读“文档解析引擎”卡片（Poppler/Tesseract/OCR 语言/limits），失败降级与重试。
- `/ai/providers`：Provider/Model 列表、创建/编辑/密钥一次性提交/清除、绑定冲突与 force 删除、探测结果、能力序列化、用途绑定、用量筛选/分页；Key 不回显、不进入 DOM/存储。
- `/generate`：题目生成表单（题库、资料/知识点至少一种、分类、数量 1–50、题型默认 4 项、难度、模型覆盖、说明、自动提取知识点）与知识点提取表单（页范围/模型/说明）；查询参数预选资料；校验/提交/导航详情/错误。
- `/generations`/`/generations/:id`：筛选/分页/最新任务进度；结果/跳过项/参数/日志；批次确认（选中/全部）、驳回原因必填、skipped/counts、提取 created/existing/errors；轮询终态停止。
- `/jobs`：kind/status/关联实体筛选、分页、进度/尝试/错误/最新任务、取消（取消中状态）、详情对话框安全结果摘要与脱敏日志分页；轮询终态停止。
- 题目详情：pending AI 题确认/驳回（原因必填）、审核记录、驳回原因；审核后刷新详情/列表/生成项。
- 题目编辑器：创建模式来源资料/页码/摘录选择与页码格式/范围校验；编辑模式来源只读且不提交来源；现有题型/版本/冲突测试保持。
- 路由/导航：Phase 4 页面全部注册并标记 ready；未实现的学习/备份模块继续明确标记“未实现”；总览/外壳文案更新为 Phase 4。

### 2.8 文档、运行取证与审查（Task 21）

- 安装并记录 Poppler/Tesseract 与语言包；真实 fixture 执行 PDF/OCR/图片/DOCX/PPTX/XLSX 解析；详见 [DOCUMENT_ENGINES.md](DOCUMENT_ENGINES.md)。
- 隔离数据根 server + 本地假 OpenAI-compatible 服务完成 Provider/绑定/资料解析/OCR/知识点提取/题目生成/审核/取消/重启恢复/同步题目 API 全流程；核对数据库与日志脱敏。
- Tauri debug no-bundle 构建，在 Xvfb + openbox + D-Bus（`GDK_BACKEND=x11`，不使用 Wayland）下启动隔离 app-data 并截图。
- 独立整分支审查（fresh subagent）发现 1 Critical + 4 Important，全部修复并加入回归测试（`5ec515a`）；重跑全量门禁和真实 HTTP 取证。
- 新增本报告与引擎说明、10 张 Phase 4 桌面截图，更新 README/计划/设计状态。

---

## 3. 新增文件

### 文档与证据

- `docs/PHASE_4_DESIGN.md`、`docs/PHASE_4_PLAN.md`、`docs/PHASE_4_REPORT.md`、`docs/DOCUMENT_ENGINES.md`
- `docs/screenshots/phase4-{dashboard,documents,document-detail,generate,generations,generation-detail,generation-review,ai-providers,jobs,settings}.png`

### Rust

- Migration：`migrations/20270101000005_phase4_documents_ai.sql`
- Domain：`crates/aqb-domain/src/{document,ai,generation}.rs`、`crates/aqb-domain/tests/phase4_rules.rs`
- Application：`crates/aqb-application/src/document/*`、`ai/*`、`generation/*`、`jobs.rs` 扩展，以及仓储/错误/DTO/prompt 端口
- Infrastructure：`crates/aqb-infrastructure/src/document/*`、`ai/*`、`generation/*`、`bootstrap.rs`、各仓储/服务测试
- 适配器：`crates/aqb-document/src/*`、`crates/aqb-ai/src/*`、`crates/aqb-jobs/src/*` 及其测试
- API/Tauri：`crates/aqb-api/src/{documents,jobs}.rs`、`crates/aqb-api/src/ai/*`、`crates/aqb-api/tests/phase4_api.rs`；`apps/desktop/src-tauri/src/commands_{documents,jobs,ai}.rs`、`tests/phase4_commands.rs`
- 共享：`crates/aqb-common/src/redaction.rs`（绝对路径脱敏）

### Web

- 客户端：`apps/web/src/lib/contracts/{documents,jobs,ai}.ts`、HTTP/Tauri 客户端扩展、query keys、mock client/builders
- Hooks/labels：`features/{documents,jobs,ai}/content-hooks.ts`、`features/ai/labels.ts`、`features/{documents,jobs}/labels.ts`
- 页面/组件：`features/documents/*`、`features/ai/{generate-page,generations-page,generation-detail-page,generation-review,ai-providers-page,bindings-section,usage-section,provider-form-dialog,model-form-dialog}.tsx`、`features/jobs/{jobs-page,job-detail-dialog}.tsx`
- 测试：`documents.test.tsx`、`document-detail.test.tsx`、`ai-providers.test.tsx`、`generation.test.tsx`、`jobs.test.tsx`、phase4 hooks/query-keys/mock tests、路由/题目/设置回归

---

## 4. 修改文件

- 根/构建：`Cargo.toml`、`Cargo.lock`、`NEXT_README.md`。
- 共享/领域：`crates/aqb-common/src/lib.rs`；`crates/aqb-domain/src/{lib,jobs}.rs`；`crates/aqb-application/src/{lib,jobs,repositories}.rs`、content DTO/仓储/服务（来源页码校验、审核事件、AI 题门禁扩展）。
- 基础设施：数据库/迁移测试、content/questions/taxonomy、repositories/jobs、files/secret 等既有模块。
- 入口：`apps/server/src/main.rs`、`apps/desktop/src-tauri/{Cargo.toml,src/lib.rs,src/commands.rs}`。
- Web：`App.tsx`、`nav-config.ts`、`app-shell.tsx`、dashboard、settings、question-detail/form/schema/editor、content hooks、API 客户端/contracts/query keys/mock、路由与回归测试。
- 计划/设计：`docs/PHASE_4_PLAN.md`（状态/Task 21）、`docs/PHASE_4_DESIGN.md`（状态）。

旧 `backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/` 与旧 README/旧 docs 无修改；`AGENT_EXECUTION.md` 保持未跟踪且未修改。

---

## 5. 核心架构变化

- **分层边界**：Domain 规则（文档状态/页码/候选题目/AI 模型能力/审核）、Application 用例（Document/Ai/Generation/Job）、Infrastructure 仓储/密钥/文件/bootstrap、适配器（Poppler/Tesseract、OpenAI-compatible、worker）和薄 HTTP/Tauri 入口保持分离；旧内容核心继续复用。
- **共享装配**：`aqb-infrastructure::bootstrap::build_application` 构造 Content/Document/Ai/Generation/Job 服务、密钥存储、解析器、AI 客户端、JobDispatcher 与 worker；server/desktop 只负责数据根、连接/迁移、runtime 与命令/路由。
- **任务栅栏与状态一致性**：文档页/chunks 提交和生成题目+items+generation 终态使用 `(job_id, worker_id, attempt)` 事务栅栏；旧任务/取消后晚到结果被拒绝；孤立页图回滚删除。终态任务转换（取消/重试耗尽/租约回收/处理器缺失）在 job 事务内同步关联 document/generation 状态，避免 UI 永久轮询坏状态。
- **AI 安全边界**：Key 仅在服务端内存解密；HTTP/Tauri/Web 只暴露 `has_api_key`/末 4 位；usage/job/日志不写 Key、Authorization、完整 prompt、存储路径；通用绝对路径脱敏覆盖引擎 stderr 与资料错误/日志。
- **幂等与审核**：幂等键在实际创建前优先查询已有记录并比较请求签名；可变来源/绑定变化不影响同请求重放，不同参数返回 409；审核只允许 pending，确认重新校验，驳回原因必填，状态同步生成项与事件。
- **Web 契约**：统一 `AqbClient` 的 HTTP/Tauri 方法与 DTO；TanStack Query 键按资源分层；仅非终态任务轮询；探测/生成/任务/审核后按资源失效缓存；Key 表单纯密码字段，不在状态/存储/DOM 回显。

---

## 6. 执行的测试与验证

### 6.1 引擎安装与真实 fixture

在 Debian 12（bookworm）安装：

| 软件包 | 版本 | 许可证 |
| --- | --- | --- |
| `poppler-utils` / `libpoppler126` | `22.12.0-2+deb12u3` | GPL-2.0 或 GPL-3.0 |
| `tesseract-ocr` / `libtesseract5` | `5.3.0-2` | Apache-2.0 |
| `tesseract-ocr-eng` | `1:4.1.0-2` | Apache-2.0 |
| `tesseract-ocr-chi-sim` | `1:4.1.0-2` | Apache-2.0 |
| `tesseract-ocr-osd` | `1:4.1.0-2` | Apache-2.0 |

离线安装、依赖与平台说明见 [DOCUMENT_ENGINES.md](DOCUMENT_ENGINES.md)。真实 fixture 生成工具：ReportLab 3.6.12、PIL 9.4.0、python-docx 0.8.11、openpyxl 3.0.9、Noto CJK 字体；临时 fixture 与日志只保存在 `/tmp`，未提交。

真实解析结果（隔离数据根 HTTP 取证）：

- PDF `lecture.pdf`：2 页；初始解析第 1 页 `text`（238+ 字符）、第 2 页 `ocr`；显式重新 OCR 任务 `succeeded`（2/2 页，`ocr_pages=2`）。
- PNG `scanned.png`：1 页 `ocr`，文本包含 `Linear Algebra 42`（中文行存在 OCR 识别近似误差）。
- DOCX `notes.docx`：2 页 `text`（分页符）；PPTX `deck.pptx`：2 页 `text`（幻灯片顺序）；XLSX `book.xlsx`：2 页 `text`（两个工作表，含公式文本）。
- 全部 5 份资料最终 `parsed`，共 9 页、9 个 chunks；PDF/图片 OCR 页均有有效页图。

### 6.2 Rust 门禁

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

- 全部通过；**199 个测试通过，0 失败，0 忽略**（56 个测试结果块；空文档测试目标不计入）。
- 审查修复新增回归覆盖：pending 任务取消同步、重试耗尽/handler_missing/租约回收终态同步、引擎 stderr 绝对路径脱敏、软删除题库上传/提取/生成拒绝、提取与题目生成幂等重放/冲突、文档详情任务终态刷新。
- 日志：`/tmp/phase4-clippy-final.log`、`/tmp/phase4-rust-test-final.log`。

### 6.3 Web 门禁

```bash
pnpm install --frozen-lockfile
pnpm --dir apps/web lint
pnpm --dir apps/web typecheck
pnpm --dir apps/web test
pnpm --dir apps/web build
```

- 安装通过（`@tanstack/react-table skills` 待审批为非阻塞提示，与 Phase 3 相同）。
- lint：0 error / 0 warning；typecheck 通过。
- test：**149 个测试通过，24 个测试文件**；build 通过（主 chunk 831 kB、gzip 约 244 kB，>500 kB 警告为已知打包优化项）。
- 日志：`/tmp/phase4-web-install-final.log`、`/tmp/phase4-web-lint-final.log`、`/tmp/phase4-web-typecheck-final.log`、`/tmp/phase4-web-test-final.log`、`/tmp/phase4-web-build-final.log`。

### 6.4 真实 HTTP 与数据库核对

使用最终构建 `target/debug/aqb-server`，隔离数据根 `/tmp/aqb-phase4-http-final`，端口 `18788`，本地假 OpenAI-compatible 服务 `18999`（脚本 `/tmp/phase4_http_smoke.py`、`/tmp/phase4_fake_openai.py`，摘要 `/tmp/aqb-phase4-http-final/smoke-summary.json`）：

- 流程：health/info → capabilities（Poppler/Tesseract/语言）→ Provider（Key 提交，响应仅 `has_api_key/末 4 位`）→ 3 个 Model → 绑定 → 连接/结构化输出/视觉探测（假服务返回 42）→ 5 份资料上传/解析（含显式 OCR）→ 知识点提取 → 3 题题目生成（全部 pending）→ 批次确认 1 题、批次驳回 1 题（原因必填）、单题确认 1 题 → 审核状态/事件/计数一致 → 同步题目创建、更新、JSON 导出、目标题库导入（导入 3/失败 0）→ Usage → 运行中任务取消 → 杀进程等待租约过期后重启恢复 → Jobs/Documents 查询。
- 假 AI 服务记录到的请求类型包含 `probe_connectivity`、`probe_structured_output`、`probe_vision`、`knowledge_extraction`、`question_generation`；探测结果三项均成功。
- 知识点提取：`succeeded`，`result_count=2`，created/existing/points 结构可读；题目生成批次 3 题全部初始 `pending_review`，默认题目列表隐藏 pending；审核后 counts 为 total=3、approved=2、rejected=1、pending=0，驳回原因“需要补充解析”写入题目/生成项/审核事件。
- 运行中任务取消：慢模型任务取消后 Job 变 `cancelled`、Generation 变 `cancelled`（error `job cancelled`）。
- 重启恢复：运行中任务在 server 被杀后等待租赁过期重启，任务 attempt=2 重新执行并 `succeeded`，生成批次产生 1 个待审核题。
- 数据库核对：**35 张表、5 条成功迁移、0 外键违规**；`documents=5`、`document_pages=9`、`document_chunks=9`、`jobs=10`（parse 5/ocr 1/extraction 1/generation 3，含 1 cancelled）、`job_logs=21`、`ai_providers=1`、`ai_models=3`、`ai_generation_jobs=4`、`ai_generation_items=4`、`questions=8`、`question_review_events=3`、`ai_usage_logs=9`、`knowledge_points=4`。
- 脱敏扫描：全部表文本列无测试 Key；server 日志、job logs、job results、usage、API 响应无测试 Key、无 prompt 标记；API 响应无数据根绝对路径；Provider 密文以 > Key 长度存储且未回显明文。
- 日志：`/tmp/phase4-http-smoke-final.log`、`/tmp/aqb-phase4-http-final/server.log`。

### 6.5 Tauri 构建与 Xvfb 截图

- `pnpm --dir apps/desktop tauri build --debug --no-bundle` 通过（日志 `/tmp/phase4-tauri-build-final.log`），构建产物加载内嵌 Web 资源。
- 使用隔离 `XDG_DATA_HOME=/tmp/aqb-phase4-desktop-xdg`，将 HTTP 取证数据根复制到桌面 `com.aqb.next`（包括数据库、文档/页图与密钥）；桌面库独立于服务器库，未修改桌面实现。
- 在 Xvfb `1600x1000` + openbox + `dbus-run-session` 下启动 `target/debug/aqb-desktop`，显式 `GDK_BACKEND=x11` 并移除 `WAYLAND_DISPLAY`，窗口内容区 `1440x920`；合成 XTest 点击导航并截图，共 10 张：
  - [总览](screenshots/phase4-dashboard.png)、[资料列表](screenshots/phase4-documents.png)、[资料详情](screenshots/phase4-document-detail.png)、[AI 生成](screenshots/phase4-generate.png)
  - [生成记录](screenshots/phase4-generations.png)、[生成详情](screenshots/phase4-generation-detail.png)、[生成审核](screenshots/phase4-generation-review.png)
  - [AI 服务商](screenshots/phase4-ai-providers.png)、[任务](screenshots/phase4-jobs.png)、[设置/引擎诊断](screenshots/phase4-settings.png)
- 说明：桌面取证为真实 Tauri 渲染与导航/截图级验证；页面写操作由 Web（mock 客户端）测试与 Tauri 命令测试覆盖，未做桌面 UI 人工多轮 CRUD 冒烟。截图数据来自同一轮真实 HTTP 取证数据库的复制。

### 6.6 独立审查与修复

独立 fresh subagent 审查 `main..phase-4-documents-ai`，结论：**1 Critical + 4 Important，全部修复并加入回归测试（提交 `5ec515a`）**：

1. **Critical — 终态任务未同步 document/generation**：pending 取消、重试耗尽、handler_missing、租约回收等不经过成功 handler 的终态只更新 jobs，导致资料停留 queued、生成停留 pending/running 并永久轮询。修复：Job repository 的终态转换事务内同步关联行（资料仅 `latest_job_id` 匹配且非删除；生成仅 `ai_generation_jobs.job_id` 匹配且非终态），覆盖 cancel/retry_or_fail/fail/finish_cancelled/reclaim_expired；新增仓库级回归测试。
2. **Important — 资料详情任务结束后不刷新**：进度到终态后 document/pages 仍是旧快照。修复：任务终态时 Web 失效 `documents` 查询前缀，刷新资料、页列表/页详情；新增组件测试。
3. **Important — 引擎 stderr 可能泄露本地绝对路径**：Tesseract/Poppler stderr 可能包含其他系统路径。修复：`aqb-common::redact_absolute_paths` 通用脱敏 Unix/Windows/UNC/引号路径，接入 OCR/PDF 错误与 Application 文档错误/页错误/warnings 保存/日志；新增 fake-runner 与 service 级回归测试。
4. **Important — `bank_exists` 未排除软删除题库**：可向已删除题库上传资料/创建生成。修复：查询增加 `deleted_at IS NULL`；新增上传、提取、生成拒绝测试。
5. **Important — 幂等检查晚于可变校验/绑定解析**：文档删除/模型解绑后同请求重放失败，或同 key 不同非法参数未返回 409。修复：在可变校验与连接解析前按幂等键查询；提取参数增加 `requested_page_from/to` 以区分默认值来源，题目生成按请求字段签名比较；重放返回既有 generation/job，参数不同返回 409；新增提取/题目生成重放测试。

修复后 `cargo fmt --check`、全量 Clippy、全量 Rust 测试、Web lint/typecheck/test/build、真实 HTTP 取证与 Tauri 最终构建均重新通过。

### 6.7 仓库卫生

- legacy 路径无 diff；`git diff --check` 通过。
- 源代码（排除 node_modules/dist/target/build 产物）无 TODO/FIXME；`AGENT_EXECUTION.md` 未修改。
- 临时 fixture、假 AI 服务与取证脚本仅在 `/tmp`，未提交；桌面截图作为阶段证据提交。

---

## 7. 测试结果

| 检查项 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 通过 |
| `cargo test --workspace` | 通过：**199 passed / 0 failed / 0 ignored** |
| `pnpm install --frozen-lockfile` | 通过（非阻塞 skills approval 提示） |
| Web lint / typecheck | 通过 |
| Web tests | 通过：**149/149（24 文件）** |
| Web build | 通过（chunk >500 kB 警告约 831 kB） |
| Tauri debug no-bundle | 通过 |
| 真实 Poppler/Tesseract 解析/OCR | 通过：PDF/PNG/DOCX/PPTX/XLSX 共 5 份、9 页、9 chunks |
| 真实 HTTP 全流程（假 OpenAI 服务） | 通过：Provider/绑定/探测/解析/OCR/提取/生成/审核/取消/重启恢复/同步导入导出 |
| 数据库核对 | 35 表、5 迁移、0 外键违规；Key/路径/prompt 脱敏检查通过 |
| Tauri Xvfb 页面截图 | 通过：10 张 Phase 4 页面截图 |
| 独立整分支审查 | 1 Critical + 4 Important 全部修复并回归（`5ec515a`） |
| Legacy 路径 / TODO / `git diff --check` | 无改动 / 无 TODO / 通过 |

---

## 8. 未完成任务

按设计与计划明确延期的项目（不属于 Phase 4 验收）：

1. Office 内嵌图片 OCR、公式渲染/编辑与复杂表格结构还原。
2. 资料页子集解析、单页重解析/OCR、资料全文搜索/FTS/向量索引。
3. SSE/Last-Event-ID；当前运行中任务使用轮询，任务页/详情页在终态停止。
4. 异步导入导出 job；当前 JSON/XLSX 导入导出保持同步。
5. OpenAPI 生成/同步；HTTP 端点说明以设计/报告/代码为准。
6. 真实外部 AI 凭据与网络环境验收（自动化使用本地假 OpenAI-compatible 服务）。
7. Settings 完整 AI/OCR 配置、审计与密钥轮换；当前设置页仅只读诊断。
8. 文档物理删除、孤儿文件清理策略纳入备份/回收；当前为软删除且保留文件。
9. 旧 `.doc`/`.ppt`/`.xls` 等二进制 Office 格式。
10. Phase 5 的练习、阅卷、错题、复习、考试与统计。

---

## 9. 已知问题

1. **引擎为外部系统依赖**：Poppler/Tesseract 不随应用打包；目标环境需安装并核对许可证（Poppler GPL-2/3、Tesseract Apache-2）。Phase 7 需要离线资源/安装包与许可证核对。
2. **OCR 精度受限**：真实 fixture 中英文/数字识别正确，中文行存在近似误识；精度取决于语言模型、图像质量与字体。
3. **Tauri 验证边界**：仅在 Linux headless Xvfb + openbox + D-Bus 下验证渲染/导航/截图；未做 Windows/macOS 实机与人工多轮 UI CRUD；桌面写入路径由命令测试覆盖。
4. **导入语义**：跨题库导入带知识点引用的题目时，目标题库需已有对应知识点名称，否则该行报“知识点不存在”（沿用既有导入解析语义）。
5. **打包体积**：Vite 主 chunk 超过 500 kB 警告（gzip 约 244 kB），后续可用动态路由拆包。
6. **资料/任务轮询**：使用 2 秒轮询而非 SSE；高频任务场景的请求量高于推送模式。
7. **超时/取消的异步外部命令**：取消 watcher 和超时由 worker 管理；正在执行的 Tesseract/Poppler 进程在超时/取消时按 runner 语义终止/丢弃，极端环境下可能等待子系统清理。
8. **桌面截图数据来源**：使用真实 HTTP 取证数据库复制到隔离桌面 app-data；不是两台真实客户端同步场景。

---

## 10. 下一阶段计划

Phase 5：练习、图片作答、阅卷、错题、复习、考试与统计。

- 在复用题目/审核/任务/来源/版本核心的前提下，增加练习会话与作答、图片识别/判分用途（`image_recognition`/`image_grading`）与评分记录、错题/收藏、SM-2 复习、考试快照与统计。
- 继续复用统一 Application/worker/HTTP/Tauri/Web 客户端；补齐 Phase 5 的用途绑定、任务类型与页面。
- Phase 6 再处理 OpenAPI/SSE、异步导入导出、Settings 完整配置/审计、LAN Token/配对、备份恢复与双入口整合。
- Phase 7 完成三平台打包、离线引擎资源与许可证、安装/升级/备份恢复验证。

合并前等待用户确认；本阶段未自动 push/merge。
