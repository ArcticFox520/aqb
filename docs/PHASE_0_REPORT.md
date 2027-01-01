# AQB Phase 0 阶段报告

- 阶段名称：Phase 0 — 现有项目审计
- 执行日期：2027-01-01
- 仓库基线：`main` / `6cb5ec9 Add Windows desktop packaging scaffold (#1)`
- 审计对象：旧 AQB 全仓库（文档、后端、API、数据库、前端、任务、AI、解析、桌面、打包、CI、测试）
- 当前结论：**Phase 0 审计已完成；未开始 Phase 1；等待用户确认**
- 说明：本阶段只新增文档，未修改/删除/移动任何旧代码，未启动新架构实现

---

## 1. 本阶段目标

按 `AGENT_EXECUTION.md` 第 14 节 Phase 0 与第 20 节第一条执行指令，完成：

1. 检查当前仓库和 Git 状态。
2. 阅读完整项目文档。
3. 审查现有后端、数据库、API、前端、任务队列、AI 和文档解析实现。
4. 生成 `CURRENT_PROJECT_AUDIT.md`。
5. 生成 `FEATURE_MATRIX.md`。
6. 生成 `DOMAIN_SPECIFICATION.md`。
7. 生成 `MIGRATION_PLAN.md`。
8. 检查本次重构的技术风险。
9. 输出 Phase 0 验收报告。
10. 在用户确认前不进入 Phase 1。

本阶段不重写代码、不删除旧项目、不迁移旧数据库、不开始 Phase 1 工程骨架。

---

## 2. 已完成任务

### 2.1 文档与仓库基线

- 通读 `AGENT_EXECUTION.md`（1,381 行）以及 `README.md`、`docs/architecture.md`、`docs/guide.md`、`docs/api.md`、桌面 README 和打包说明。
- 确认 Git 基线为 `main@6cb5ec9`；审计前工作区只有未跟踪的 `AGENT_EXECUTION.md`。
- 确认仓库没有 Cargo Workspace、`Cargo.toml`、Tauri 配置、React/TS 源码、根 `package.json` 或 `pnpm-workspace.yaml`。
- 确认旧系统应用版本为 `0.1.0`，Windows 安装器脚本为 `1.0.0`。

### 2.2 后端、API 与数据层

- 梳理 FastAPI 应用启动、配置、日志、中间件、统一错误封装和响应封装。
- 梳理 17 个 API router：**99 个 path、128 个 operation**；核对 `docs/openapi.json` 与源码装饰器集合一致。
- 梳理 12 种后台任务类型、11 个已注册 handler、租约/心跳/取消/重试/恢复和任务重试语义。
- 梳理 31 张业务表 + `alembic_version` 的表、主键、外键、唯一/部分唯一索引、CHECK、软删除、JSON、时间与默认值。
- 梳理 Provider/Model API Key 加密、用途绑定、能力探测、OpenAI-compatible 客户端、生成、知识提取、文本/图片判分、用量日志。
- 梳理 PDF/DOCX/PPTX/XLSX/图片解析、OCR 后端选择、页状态、错误保留、任务状态。
- 梳理备份创建/自动调度/保留、恢复校验/维护锁/pre_restore/回滚。
- 梳理练习、作答、图片附件、规则评分、AI 评分、人工确认/改分/驳回/重判、错题、收藏、SM-2、考试、统计、仪表盘。

### 2.3 前端、桌面、打包与 CI

- 梳理 24 个前端页面/路由、15 个顶层导航、原生 ES Modules 路由/API 客户端、CSS/主题/本地资源。
- 确认存在多个既有后端能力但无完整 UI 入口（题库/分类/标签/知识点管理、Jobs、AI 知识点提取、异步导出等）。
- 梳理 PySide6/Qt WebEngine 桌面启动链、数据目录、单实例锁、PyInstaller onedir、Inno Setup、Windows CI。
- 识别桌面仅 Windows、无 Tauri、默认 LAN 绑定、无 Token/配对等目标差距。

### 2.4 四份交付文档

已创建：

- `docs/CURRENT_PROJECT_AUDIT.md`：现状审计、核心模块、API、数据层、前端、桌面/CI、测试/安全、差距与风险、文档漂移、完整路由清单。
- `docs/FEATURE_MATRIX.md`：逐项旧能力→目标 crate/API/页面/阶段/验收映射，包含目标 18 页面覆盖、不得缩水清单、开放决策。
- `docs/DOMAIN_SPECIFICATION.md`：实体目录、状态机、11 组核心不变量、题型/评分/复习/考试/统计公式、幂等/并发/时间要求、目标表映射、验收矩阵、待确认决策。
- `docs/MIGRATION_PLAN.md`：目标架构、crate 职责、目录共存方案、旧→新映射、Phase 1–7 任务/验收、风险缓解、测试策略、数据不迁移策略、Phase 1 准入清单。

---

## 3. 新增文件

- `docs/CURRENT_PROJECT_AUDIT.md`
- `docs/FEATURE_MATRIX.md`
- `docs/DOMAIN_SPECIFICATION.md`
- `docs/MIGRATION_PLAN.md`
- `docs/PHASE_0_REPORT.md`（本文件）

以上文件均为 Phase 0 新增文档；不包含源码或配置改动。

---

## 4. 修改文件

**无。**

- 未修改旧后端、前端、桌面、打包、CI、依赖、脚本或 `AGENT_EXECUTION.md`。
- 未删除/移动旧项目文件。
- 未创建旧项目以外的 Phase 1 工程文件。

---

## 5. 核心架构变化

**无实现层面的架构变化。**

本阶段只形成以下设计决议（待用户确认）：

- 新后端采用 Rust Modular Monolith + Tauri 2 + Axum + Shared React；Phase 1 才落地。
- 旧代码保留原地作为行为参考；新 React 暂定 `apps/web`，新 Tauri 在 `apps/desktop/src-tauri`，新 Axum 在 `apps/server`，避免与旧 `frontend/`、`desktop/` 冲突。
- 旧数据库不迁移；新实例使用独立数据目录/应用标识，禁止误开旧 SQLite。
- `Generation`、`ExamAttempt`、`ReviewEvent`、`Job` 等目标聚合边界建议已写入领域规格/迁移计划，等待 Phase 1/2 确认。
- 旧系统的统计/改分/复习/任务一致性缺陷已被列为“待决策/必须修复”，不默认照搬。

---

## 6. 执行的测试

### 6.1 已执行的静态检查

1. Python 语法检查：逐文件 `compile()` 检查 161 个 Python 文件（后端源码、测试、迁移），无语法错误。
2. 前端 JS 语法检查：`node --input-type=module --check` 检查 37 个 JS 文件，无语法错误。
3. OpenAPI JSON 合法性检查：`docs/openapi.json` 可解析，`openapi=3.1.0`、99 path、128 operation。
4. 源码路由装饰器与 OpenAPI 操作集合比对：128 个操作，无差异。
5. 安全/仓库静态核查：无跟踪的 `.env`/数据库/上传/备份/密钥文件；未发现真实密钥模式（仅测试虚构 Key）。

### 6.2 未执行的检查

- **pytest 未执行**：当前主机只有 Python `3.11.2`；项目要求 Python `3.14`。FastAPI、SQLAlchemy、Alembic、pytest、tesserocr、PyMuPDF、PySide6 等依赖均未安装，且无 `.venv`。
- 未启动 API/Worker、未执行真实数据库迁移、未执行浏览器冒烟、未执行桌面/打包、未执行任何真实外部 AI/OCR/局域网测试。
- 因此“305 个旧测试当前是否全部通过”仍未知；不能报告旧系统测试已通过。

### 6.3 环境限制的影响

- 无法提供旧系统动态基线；只能提供静态审计和用例清单。
- 已在 Phase 1 准入清单中加入“在 Python 3.14 环境补跑旧测试并记录结果”。
- 本轮没有因为无法运行测试而改动源码或绕过依赖。

---

## 7. 测试结果

| 检查 | 结果 |
|---|---|
| Python 文件语法（161 个） | 通过 |
| 前端 JS 文件语法（37 个） | 通过 |
| OpenAPI JSON 解析 | 通过 |
| OpenAPI 与路由装饰器操作集合一致 | 通过（128/128） |
| 旧 pytest（305 用例） | 未执行（环境依赖缺失） |
| API/Worker/浏览器/桌面/打包 | 未执行 |
| Git 工作区旧文件改动 | 无 |

---

## 8. 未完成任务

- Phase 1–7 全部未开始（按用户要求等待确认）。
- 旧测试动态基线补跑未完成。
- 第 10 节开放决策未确认。
- 目标架构骨架、数据库、API、前端、桌面、OCR/AI、学习业务、SSE/OpenAPI/安全、打包、CI 均尚未实现。
- 旧代码归档/退役方案尚未执行（本阶段明确不删除旧文件）。

---

## 9. 已知问题（审计发现，非本阶段修复项）

### 9.1 与目标直接冲突的结构性问题

1. 默认 `AQB_HOST=auto` 绑定局域网 IP，目标要求默认 `127.0.0.1`。
2. 无账号/Token/配对，仅 CIDR + Origin + 限流；设置/恢复/AI 配置无认证保护。
3. 桌面是 PySide6/Qt WebEngine + 本机 HTTP，不是 Tauri Direct Commands。
4. 前端是原生 JS，不是 React/TS；无统一双客户端抽象。
5. OpenAPI 的 128 个成功响应 schema 都是 `{}`，不能自动生成 TS 类型。
6. 无 SSE、无请求级幂等键、无 LAN 安全日志。
7. CI 只有 Windows 桌面包，不运行任何测试。
8. 安装器版本 `1.0.0` 与代码 `0.1.0` 不一致。

### 9.2 旧系统业务/一致性问题（必须在目标规格中处理）

1. 统计包含同一会话的非最新作答尝试，但会话摘要/考试只取最新尝试。
2. 人工改分不重算错题/复习（按 grading ID 去重），但统计/考试会重算。
3. AI 判分在 pending 阶段就把 `AnswerRecord.status` 置为 `graded`，驳回不回退。
4. 多题提交循环中 `create_ai_task` 内部 commit，破坏事务原子性。
5. 考试自动交卷绕过“客观图片缺结构化答案”手动门禁。
6. 考试结果在正式确认前就显示答案/解析/AI 原始分。
7. 复习没有独立历史表；`review.strategy.include_exams` 是无效重复字段。
8. `document_analysis` 是声明但无 handler 的死路径；`validation_warnings` 恒为空数组。
9. 服务端默认主题 `app.theme_default` 对新客户端不生效；题目详情导航高亮缺陷。
10. 删除文档/附件不清理文件；导入/导出/页图存在孤儿文件可能。
11. 导入 XLSX 的知识点导出格式无法直接回灌；标签可能在失败行解析阶段被创建。
12. 旧版本快照不是自包含的，标签硬删除/知识点合并可能使历史引用悬空。

### 9.3 环境/基线问题

- 当前环境无法运行旧测试/API/桌面；未知旧系统动态基线。
- 真实 AI、跨平台 OCR、第二台 LAN 设备、断网、安装器/升级保留数据未验证。
- 桌面 PySide6 范围版本未锁，存在 WebEngine 持久化/下载行为不确定性。
- 无签名/校验和/自动更新/仓库根 LICENSE/NOTICE。

---

## 10. 下一阶段计划

按 `AGENT_EXECUTION.md`，下一阶段为 Phase 1：工程骨架。**在用户确认 Phase 0 前不开始。**

确认后计划的顺序：

1. 确认开放决策（至少统计/改分/作答状态 D-01/D-02/D-03；其余可排期）。
2. 在 Python 3.14 环境补跑旧测试，记录真实基线。
3. 建立 Cargo Workspace + React 19/Vite + shadcn/ui Base Nova + Tauri 2 + Axum 骨架。
4. 实现统一 AppState/Application 抽象，使桌面和服务器都可创建 Application。
5. 实现日志/配置/统一错误/健康检查/默认回环监听。
6. 添加 Rust/前端/类型检查/构建 CI 基础门禁。
7. 不写大规模业务，不删除旧代码，不打开旧数据库。

Phase 1 验收（`AGENT_EXECUTION.md:961-985`）：

- React 可独立运行；
- Tauri 可启动；
- Axum 可启动；
- 两种入口都可创建 Application；
- 基础构建和测试通过。

---

## Phase 0 验收对照

| 验收项 | 结论 |
|---|---|
| 所有核心业务模块都有记录 | 通过：题库/资料/AI/学习/任务/备份/安全、31 表、24 路由均已覆盖 |
| 每项旧功能有明确的新版本对应方案 | 通过：`FEATURE_MATRIX.md` 逐项映射目标 crate/API/页面/阶段/验收；缺项明确标记 |
| 重要业务规则已经记录 | 通过：`DOMAIN_SPECIFICATION.md` 记录状态机、不变量、题型/评分/SM-2/考试/统计/备份规则 |
| 已识别原生依赖和跨平台风险 | 通过：审计报告与迁移计划覆盖 OCR/PDF/Office/Qt/WebEngine/字体/公式/CI/打包风险 |
| 未跳过审计直接重写 | 通过：本阶段无实现代码 |
| 未删除旧项目文件 | 通过：旧文件无修改/删除/移动 |
| 未进入 Phase 1 | 通过：等待用户确认 |

**等待用户确认后，才进入 Phase 1。**
