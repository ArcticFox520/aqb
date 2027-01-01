# AQB Phase 0：重构迁移计划

- 基线：旧系统提交 `6cb5ec9`，应用版本 `0.1.0`；目标 1.0
- 依据：`AGENT_EXECUTION.md` 第 1–20 节；[CURRENT_PROJECT_AUDIT.md](CURRENT_PROJECT_AUDIT.md)；[FEATURE_MATRIX.md](FEATURE_MATRIX.md)；[DOMAIN_SPECIFICATION.md](DOMAIN_SPECIFICATION.md)
- 当前状态：**Phase 0 审计完成，等待用户确认；Phase 1 尚未开始**
- 核心路线：Rust Modular Monolith + Tauri 2 Desktop + Axum Server + Shared React Frontend
- 关键边界：**不迁移旧数据库，不兼容旧 API，不兼容旧前端页面；但保留全部业务能力和关键规则，旧代码在新系统可构建/可测试/通过验收前不删除**

---

## 1. 目标、非目标与硬约束

### 1.1 目标

1. 用 Rust 重建全部后端业务核心，Domain/Application 与 HTTP/Desktop 解耦。
2. 用 Axum 提供 Web/局域网服务器；用 Tauri 2 提供跨平台桌面。
3. 两种入口共用同一 Rust Application Service；桌面使用 Tauri Commands Direct，不启动 localhost HTTP。
4. 用 React 19 + TypeScript + Vite + Tailwind CSS 4 + shadcn/ui Base Nova 重建统一前端。
5. SQLite + SQLx 新建 Schema，从空库可完整迁移。
6. 持久化后台任务、离线资源、备份恢复、LAN 安全、OpenAPI/SSE、自动化测试与三平台打包全部进入 1.0。
7. 保留旧系统全部核心业务能力；任何无法保留的功能必须有原因、替代方案、Issue，不得静默删除。

### 1.2 非目标（`AGENT_EXECUTION.md:65-78`）

- 旧 Python 数据库迁移。
- 旧 API 兼容层。
- 旧前端页面兼容。
- 微服务。
- 桌面与服务器双向同步。
- 原生 Android/iOS App。
- 强制本地大模型推理。
- 用户账号体系/复杂多租户权限。
- 把旧 Python/FastAPI/PySide6 代码继续作为 1.0 运行时。

### 1.3 不可变的技术决策

Rust、Tauri 2、Axum、Tokio、SQLite、SQLx、React 19、TypeScript、Vite、shadcn/ui Base Nova、Tailwind CSS 4、Inset、Responsive、Lucide、React Router、TanStack Query、TanStack Table、React Hook Form + Zod、Recharts、OpenAPI、Single Process 服务器、Tauri Commands Direct、Local First、无旧数据迁移、无旧 API 兼容、无微服务、无双向同步。

不得在未记录验证结果、影响评估和用户确认的情况下更换这些决策。

---

## 2. 目标架构与职责

```text
apps/desktop (Tauri 2)
  └─ Tauri Commands（薄适配） ─┐
                               ├─▶ Application Services ─▶ Domain
apps/server (Axum + Tokio)     │         │
  └─ API Handlers（薄适配） ────┘         ├─▶ Repository 接口
                                           └─▶ Infrastructure
                                                ├─ SQLite (SQLx)
                                                ├─ File Storage
                                                ├─ Persistent Jobs
                                                ├─ OCR / Document / AI
                                                └─ Secrets / Backups

apps/web (React 19 + TypeScript)
  └─ HttpAqbClient / TauriAqbClient 同一业务接口
```

### 2.1 Crate 责任

| Crate | 责任 | 禁止 |
|---|---|---|
| `aqb-domain` | 实体、值对象、状态机、业务规则、领域事件、不变量 | 依赖 Axum/Tauri/SQLx/具体存储 |
| `aqb-application` | 用例、事务编排、权限/幂等/补偿、DTO/命令接口 | 依赖具体 HTTP/桌面框架 |
| `aqb-infrastructure` | SQLx Repository、Migration、文件/数据目录、配置持久化、密钥存储、外部服务适配 | 把业务规则放入 SQL 或文件适配器 |
| `aqb-api` | Axum Router、HTTP Handler、DTO、校验、错误映射、OpenAPI、SSE | 在 Handler 中写复杂业务 |
| `aqb-ai` | OpenAI-compatible 客户端、Provider 适配、Prompt、结构化解析、能力探测、用量 | 持有主密钥或向普通前端返回 API Key |
| `aqb-document` | PDF/DOCX/PPTX/XLSX/图片解析、OCR、文本清洗、分块/索引 | 把原生依赖细节泄漏到 Domain/UI |
| `aqb-jobs` | 持久化任务、领取、租约、心跳、取消、重试、恢复、日志、事件 | 只用 Tokio 内存队列作为唯一存储；CPU 任务阻塞 Tokio 核心 |
| `aqb-security` | 访问令牌/配对、Origin/CORS、CIDR、限流、上传限制、密钥、安全日志 | 把认证逻辑散落到 Handler |
| `aqb-common` | 通用 ID/时间/错误/结果/幂等/分页/配置类型 | 承载业务规则 |
| `apps/server` | 服务器进程入口、bootstrap、配置、Worker（同进程但独立执行模型）、优雅关闭 | 与桌面重复实现业务 |
| `apps/desktop` + `src-tauri` | Tauri 入口、commands、窗口/文件/下载、单实例、数据目录、生命周期 | 启动 localhost HTTP；在 command 中重写业务 |
| `apps/web` | React 页面、组件、路由、统一客户端、表单/缓存/图表 | 页面直接 `fetch`/Tauri API；成为业务规则唯一执行位置 |

### 2.2 目录调整与旧代码共存

`AGENT_EXECUTION.md:204-265` 的目录允许按实际调整。为了满足“第一阶段不删除旧代码、保留旧代码作为参考”，Phase 1 采用：

```text
aqb/
├── Cargo.toml / Cargo.lock / rust-toolchain.toml
├── pnpm-workspace.yaml / package.json / pnpm-lock.yaml
├── apps/
│   ├── desktop/                    # 新 Tauri 2（旧 desktop/ 保留）
│   ├── server/                     # 新 Axum
│   └── web/                        # 新 React（旧 frontend/ 保留）
├── crates/
│   ├── aqb-domain/
│   ├── aqb-application/
│   ├── aqb-infrastructure/
│   ├── aqb-api/
│   ├── aqb-ai/
│   ├── aqb-document/
│   ├── aqb-jobs/
│   ├── aqb-security/
│   └── aqb-common/
├── migrations/
├── tests/
├── docs/
└── .github/workflows/
```

- 旧 `backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/` 暂时原地保留，继续作为行为参考与旧应用备份；新代码不混入旧目录。
- 目标规范的 `frontend/` 与旧目录冲突，因此新 React 暂定 `apps/web/`；这是对建议目录的显式调整，不改变职责边界。待旧系统正式退役后再决定是否收敛目录。
- 旧项目文件只在 Phase 7 或用户明确确认后归档/移出交付；**不自动删除**。旧代码不进入新 1.0 安装包。
- 根 `Cargo.toml` 不会与旧 Python 代码冲突；不要为“看起来像重构”而在 Phase 1 创建大量空业务文件。

---

## 3. 旧到新的映射

### 3.1 领域映射

见 `DOMAIN_SPECIFICATION.md` 第 8 节。关键变化：

- `Question`/`QuestionVersion` 保留；版本快照语义要显式化。
- `Generation` 从 `AiTask(question_generation)` 与 `Question.ai_task_id` 中拆出，避免执行任务/审核批次/题目归属混用。
- `PracticeSession` 与 `ExamAttempt` 可拆分；但必须共享不可变题目快照/分值语义。
- `AnswerRecord` 拆分为答题尝试与评分状态，禁止继续使用“AI pending 即 graded”的混合语义。
- `WrongQuestion` → `Mistake`，`ReviewRecord` → `ReviewSchedule` + `ReviewEvent`。
- `BackgroundTask` → `Job`；`BackupRecord` 保留。
- `document_chunks` 是否进入 1.0 在 Phase 2/4 决策；旧系统没有持久化 chunk。

### 3.2 API 映射

新 API 不兼容旧 API。建议目标资源前缀：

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

旧路由不再保留；前端只使用新客户端接口。旧系统的 `/banks`、`/grades`、`/wrong-questions`、`/review`、`/tasks` 等路径不作为兼容层。

### 3.3 页面映射

见 `FEATURE_MATRIX.md` 第 7 节。必须至少覆盖 18 个目标页面，并补上旧系统已有后端但缺少 UI 的能力：

- 题库/分类/知识点/标签管理；
- 全局任务中心（Jobs）；
- AI Provider 独立管理；
- 知识点提取入口；
- 异步导出/下载；
- 试卷编辑的明确范围；
- 备份详情；
- 目标规范要求的独立 `Questions`、`Categories`、`Knowledge Points` 页面。

### 3.4 桌面与数据映射

- 旧桌面：PySide6/Qt WebEngine + 本机 HTTP；新桌面：Tauri 2 + Direct Commands。
- **不打开旧数据库**：新桌面/服务器使用独立应用标识、独立数据目录、独立配置命名空间；禁止自动读取旧 `data/`、旧 `%LOCALAPPDATA%\AQB`、旧 `.env` 或旧环境变量作为默认实例。
- 具体新应用标识/数据目录名在 Phase 1 确认，但必须满足：
  - 桌面和服务器默认数据目录隔离；
  - 新实例绝不自动打开/写入旧 SQLite；
  - 同一台机器可同时保留旧应用数据与新应用数据；
  - 旧主密钥/旧 AI Key 不自动导入；用户在新实例重新配置。
- 旧备份格式（manifest format 1 / old SQLite）不作为新版本恢复格式；新版本备份格式独立设计。
- 旧 API/旧客户端不通过适配层连接新服务。

---

## 4. 分阶段实施路线

每个阶段结束必须满足 `AGENT_EXECUTION.md:1235-1265`：可编译、测试可执行、主要功能可实际运行、不留下无法解释的编译错误、不伪装未完成功能、检查 Git diff/TODO/未使用依赖/错误处理、更新文档并提交阶段总结。

### Phase 1：工程骨架

**目标**：建立可构建、可启动、可测试的双入口和统一前端壳，不写大规模业务。

任务：

- 创建 Cargo Workspace、rust-toolchain（目标稳定版本，Phase 1 锁定实际可用版本）。
- 创建所有基础 Crate（仅真实骨架，不批量造空业务函数）。
- 初始化 React 19 + TypeScript + Vite（`apps/web`）。
- 初始化 shadcn/ui Base Nova + Tailwind CSS 4。
- 建立 Inset Layout、主题系统、响应式布局。
- 创建 `apps/desktop/src-tauri`（Tauri 2）与 `apps/server`（Axum）。
- 实现统一 `AppState`/Application 抽象；两种入口都只调用 Application（可以先用一个真实但有限的用例验证）。
- 日志、配置、统一错误结构、健康/就绪接口。
- 默认监听 `127.0.0.1`；LAN 模式必须显式开启（骨架阶段先定义配置边界，完整 Token/配对在 Phase 6 完成，不能以“未完成”为由暴露 LAN）。
- 以独立数据目录启动，不触碰旧数据。
- 基线补跑：在 Python 3.14 环境执行旧测试（见第 8 节），记录实际结果；这是进入业务开发前的回归参考。

验收：

- React 可独立运行。
- Tauri 可启动。
- Axum 可启动。
- 两种入口都能创建 Application。
- `cargo fmt --check`、`cargo clippy`、`cargo test`、前端 typecheck/lint/build 通过。
- 不删除旧代码；不启动旧式 localhost 桌面。

### Phase 2：数据库和基础设施

任务：

- 依据 `DOMAIN_SPECIFICATION.md` 设计全新 Schema；不从旧表机械复制。
- SQLx Migration；从空库完整初始化；测试升级。
- SQLite 连接池、WAL、foreign keys、busy_timeout、短事务；写事务与并发控制。
- Repository 实现 + Domain/基础设施转换函数。
- 数据目录、配置文件、文件存储、安全密钥存储（`secrets/master.key` 或安全平台存储方案需评估并记录）。
- 设置管理（白名单/校验/审计/版本）。
- 备份基础能力；恢复状态机/维护锁的设计。
- 幂等键/outbox/任务基础设施的 Schema 设计（与 Phase 4/5 用例对接）。
- 明确 `document_chunks` 是否加入及索引策略。

验收：

- 空库迁移、Migration 升级、Repository CRUD、持久保存。
- 桌面/服务器数据目录隔离；绝不打开旧库。
- 项目可构建、测试可执行。
- 关键不变量在 Domain + DB 双重边界有测试（至少对当前得分/错题/复习/考试）。

### Phase 3：题库核心

任务：

- 题库、分类、知识点、标签真实 CRUD；知识点合并；分类树防环。
- 题目 CRUD、7 题型校验、题目版本、历史/恢复、搜索/过滤/分页。
- 导入/导出（明确 JSON/XLSX 兼容策略；旧 XLSX 问题需决定）。
- 批量操作（若 1.0 范围需要）。
- 来源追踪与快照。
- AI 审核门禁的领域/应用层先实现（生成 Phase 4 接入）。
- React 题库、题目、分类、知识点页面，真实调用新后端。

验收：

- 题库/分类/知识点/题目 CRUD 完整。
- 题型、答案结构、版本、审核门禁测试通过。
- 前端可真实操作后端数据。
- 旧系统导入导出/版本/审核能力有对应验收，无功能缩水。

### Phase 4：资料和 AI

任务：

- `aqb-document` 接口与原生/外部引擎选型：PDF、DOCX、PPTX、XLSX、图片、OCR。
- 上传校验、页/块、失败重试、任务生命周期、离线资源。
- AI Provider/Model/用途绑定、OpenAI-compatible 客户端、能力探测、用量。
- AI 知识点提取、题目生成、结构化校验、pending 审核、部分/失败语义。
- 人工审核闭环。
- 持久化任务队列（含重启恢复、租约/心跳/取消/重试/日志）；SSE 协议可在本阶段设计、Phase 6 接入前端。
- `document_analysis` 去留决策；Office 内嵌图片 OCR/公式渲染范围决策。

验收：

- 断网本地资料管理/本地解析可用。
- 联网时可调用 AI Provider；真实凭据需在目标环境复核。
- AI 生成题不自动入正式题库。
- 后台任务可恢复；取消/重试/错误可观测。
- OCR/文档原生依赖的平台/许可证/离线方案有记录。

### Phase 5：学习业务

任务：

- 8 种练习模式、预览、会话生命周期、草稿、提交、客观规则判分。
- 图片作答处理、OCR/视觉识别、人工确认。
- 主观题 AI 评分、人工确认/改分/驳回/重判/批量、调整审计。
- 错题、收藏、SM-2、ReviewEvent、考试组卷/尝试/快照/超时/正式分。
- 统计/仪表盘；冻结统计口径；缓存/重建策略。
- 领域规则/事件/事务：改分重算、提交原子性、幂等、并发冲突。
- React 学习页面。

验收：

- 练习流程完整。
- 评分规则正确；重复提交不重复成绩。
- 历史考试不受题目后续编辑影响。
- 复习计划可追溯（ReviewEvent）。
- 统计只采用确认规则，口径统一。
- 改分/错题/复习/统计/考试最终一致。

### Phase 6：桌面和服务器完整集成

任务：

- 完成 Tauri Commands 薄适配；完成 Axum API、DTO、错误、OpenAPI。
- OpenAPI 生成 TypeScript 类型/契约测试。
- SSE 任务进度（重连/快照/Last-Event-ID）。
- 服务器单进程 Worker；与 API 共用 Application；优雅关闭。
- LAN 安全：默认回环、显式 LAN、访问 Token/配对、Origin/CORS、CIDR、限流、上传限制、敏感路径保护、安全日志。
- 统一 `HttpAqbClient`/`TauriAqbClient`；React 页面全面使用。
- 桌面/Web 功能验证；备份恢复；设置；Jobs；权限边界。

验收：

- 桌面直接调用 Application。
- 服务器通过 HTTP 调用同一 Application。
- 两种模式业务行为一致。
- Worker 与 API 共存，优雅关闭。
- LAN 未授权访问被拒绝；默认不暴露 LAN。
- SSE/OpenAPI/幂等通过契约/集成测试。

### Phase 7：平台发布

任务：

- Windows/macOS/Linux 构建；原生依赖处理；安装包；离线资源打包。
- 安装/升级/卸载/数据保留测试；备份恢复测试。
- 真实 AI、第二台 LAN 设备、防火墙、OCR 资源、断网验证。
- 部署/用户/备份恢复/安全/离线文档。
- 发布签名/校验/许可证清单（如适用）。
- 旧系统退役方案与数据保留说明；仅在用户确认后归档旧代码。

验收：

- 三平台实际运行测试。
- 核心功能/E2E 通过。
- 安装卸载符合预期，卸载不删除用户数据。
- 离线能力符合目标。
- 备份恢复/升级保留数据通过。

---

## 5. 关键设计落地顺序

建议严格按依赖顺序，不按“页面先做”驱动：

1. Domain 不变量 + 新 Schema（Phase 1/2）。
2. Job/幂等/事务/outbox 基础（Phase 2）。
3. 内容/版本/审核（Phase 3）。
4. 文档/OCR/AI（Phase 4）。
5. 学习/评分/派生一致性（Phase 5）。
6. HTTP/Tauri/SSE/安全/统一客户端（Phase 6）。
7. 平台打包/离线资源（Phase 7）。

禁止：

- 先批量生成所有业务模块空文件再宣称架构完成。
- 在 Handler/Command 中复制业务规则。
- 用桌面/服务器两套实现。
- 用前端作为审核/判分/复习规则的唯一实现。
- 在没有 Domain 测试的情况下先做 UI。
- 为通过测试删除/跳过安全检查。
- 把旧数据库“顺便”接成新库。

---

## 6. 风险登记与缓解

| 编号 | 风险 | 严重度 | 阶段 | 缓解/触发条件 |
|---|---|---|---|---|
| R-01 | 功能缩水/遗漏旧能力 | P0 | 全阶段 | `FEATURE_MATRIX.md` 每行有验收；旧 305 测试仅作行为参考；Phase 6 逐项 parity review；缺项需 Issue/用户确认 |
| R-02 | 默认暴露 LAN/无认证，数据被未授权访问 | P0 | Phase 1/6 | 默认回环；LAN 显式开启；Token/配对；fail-closed；安全测试；未完成前不发布 LAN 模式 |
| R-03 | 统计/评分/复习派生口径不一致 | P0 | Phase 2/5 | 冻结 D-01/D-02/D-03；领域事件/outbox；组合验收测试（改分→错题/复习/统计/考试） |
| R-04 | 多题提交/任务创建部分提交 | P0 | Phase 2/5 | 禁止 handler 内部隐式 commit；Application 单事务或 outbox；故障注入测试 |
| R-05 | 任务并发、超时扫描、租约恢复错误 | P0 | Phase 2/4/5 | 条件 UPDATE claim；attempt 栅栏；幂等；重启/重复 worker/超时并发测试 |
| R-06 | 旧测试基线未知（当前无法运行） | P1 | Phase 0→1 | 在 Python 3.14 环境运行 305 测试并记录；未通过项分诊；Phase 1 门禁 |
| R-07 | 原生 PDF/Office/OCR 跨平台失败或体积/许可证问题 | P0 | Phase 4/7 | 早做技术 spike；`aqb-document` provider 接口；记录版本/许可证/离线资源/打包；各平台样本测试 |
| R-08 | Tauri 2 + 直接命令模式与前端/API 契约冲突 | P1 | Phase 1/6 | 先定义统一客户端接口；桌面不启 HTTP；通过 contract tests 同步两种实现 |
| R-09 | 桌面 WebView 差异、下载/外链/文件选择/剪贴板问题 | P1 | Phase 6/7 | Tauri 文件/下载/外链处理；三平台 WebView 测试；不做“只换壳”方案 |
| R-10 | OpenAPI 类型/错误缺失, 前后端漂移 | P1 | Phase 1/6 | 统一 DTO/错误；生成 TS 类型；CI 校验 OpenAPI diff/契约测试 |
| R-11 | SSE 断线/重连/重复/漏事件 | P2 | Phase 6 | 持久化任务状态为权威；SSE 仅通知；Last-Event-ID；快照兜底 |
| R-12 | SQLite 并发/备份恢复时间/磁盘占用 | P1 | Phase 2/6 | 单写者/连接池策略；短事务；维护锁；恢复状态机；解压限额；压力测试 |
| R-13 | 备份恢复崩溃/回滚失败/密钥管理 | P0 | Phase 2/6/7 | pre_restore；journal/状态机；失败回滚；主密钥独立；三平台密钥/权限测试 |
| R-14 | 旧数据误入新实例/用户误以为自动迁移 | P1 | Phase 1/7 | 独立应用标识/数据目录；不读取旧 `.env`/`data`；文档明确不迁移；升级说明 |
| R-15 | 前端跨平台响应式/中文/公式/离线资源退化 | P1 | Phase 1/7 | 本地资产清单；CJK/公式决策；Drawer/移动表格；Playwright 多视口；断网测试 |
| R-16 | CI 覆盖面/多平台构建成本 | P1 | Phase 1–7 | 分层 CI：Rust/TS/契约/迁移/浏览器/Tauri 打包；先 Windows/Linux，再 macOS；缓存与并行 |
| R-17 | 旧系统大量不一致被“照搬” | P1 | Phase 2/5 | DOMAIN D-01..D-12 显式决策；旧缺陷列为反例测试，不默认继承 |
| R-18 | 密钥/隐私在 AI/日志/任务 DTO 中泄露 | P0 | Phase 1/4/6 | 后端持有 Key；脱敏 DTO；日志过滤；任务详情不返回路径；安全审计 |
| R-19 | 无真实 AI/第二设备/OCR 环境验证 | P1 | Phase 4/7 | 目标环境验收清单；假服务仅用于自动化；正式发布前真实凭据/局域网复核 |
| R-20 | 旧代码长期共存导致误用/路径冲突 | P2 | Phase 1–7 | 新代码独立 `apps/`、`crates/`；旧目录只读参考；发布包只包含新应用；最终归档需确认 |

### 触发暂停/请求确认的条件

按 `AGENT_EXECUTION.md:1267-1276`，出现以下情况先记录、最小复现、评估替代方案，不得硬编码掩盖：

1. 目标技术栈（Rust/Tauri/Axum/SQLite/SQLx/React）出现无法满足业务的核心障碍。
2. OCR/PDF/Office 原生依赖在目标平台无法以可接受方式离线打包/授权。
3. Tauri 直接命令模式无法满足已有文件下载/预览/剪贴板/多窗口需求，需要改变桌面数据通道。
4. 关键业务口径（D-01/D-02/D-03/D-04/D-05/D-07/D-09）未确认会导致数据语义错误。
5. 旧系统测试基线显示关键不变量已失败，且无法判断是旧缺陷还是迁移约束。
6. 任何架构决策变更/降低安全边界/删除旧能力。

---

## 7. 测试与质量策略

### 7.1 分层

- **Domain 单元测试**：所有状态机、公式、不变量、边界条件；不依赖数据库/HTTP/桌面。
- **Application 用例测试**：事务、幂等、事件/outbox、并发冲突、权限。
- **Repository 集成测试**：真实 SQLite、Migration、约束、CRUD、查询过滤、软删除。
- **API 集成测试**：Axum Router、DTO 校验、错误码、OpenAPI、SSE、认证。
- **前端测试**：Vitest + React Testing Library（组件/表单/客户端接口）；Playwright（关键业务流程/响应式/SSE/上传）。
- **Tauri 桌面测试**：commands、窗口/下载/文件选择/单实例/数据目录；平台 WebView 验证。
- **端到端**：覆盖 `AGENT_EXECUTION.md:1149-1166` 的 14 条流程（创建题库→题目版本→AI 待审→审核→练习→提交→评分确认→错题→复习→考试→统计→备份恢复）。
- **故障注入**：任务取消/租约过期/重启、数据库锁、备份恢复失败回滚、AI/OCR 超时、SSE 断线。
- **安全测试**：默认回环、LAN Token/配对、CIDR/Origin/CORS、限流、上传大小/类型、路径穿越、密钥/日志脱敏。
- **跨平台测试**：Windows/macOS/Linux 启动、安装/卸载、数据保留、OCR 资源、字体/公式、离线。

### 7.2 旧测试的价值

- 现有 305 个 pytest 用例是**行为参考**，不是必须逐行翻译的对象；Rust 端应为每个关键不变量建立等价或更强的测试。
- 前端静态测试只断言字符串，不能作为目标 UI 验收；必须改为真实组件/浏览器测试。
- 旧测试的缺口（统计口径/改分/并发/真实 AI/跨平台）必须在目标测试中补齐，而不是继承。

### 7.3 CI 门禁

建议工作流：

1. Rust：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`。
2. 前端：`pnpm install --frozen-lockfile`、`pnpm lint`、`pnpm typecheck`、`pnpm build`。
3. Migration：空库升级 + 升级脚本测试。
4. API/契约：OpenAPI 生成与 diff、客户端生成类型检查、API 集成测试。
5. E2E：浏览器/WebView 关键流程、SSE、上传/下载。
6. 平台：Windows/Linux（macOS 在具备 runner 后）构建/打包；签名/许可证检查。

不得通过忽略错误或关闭检查掩盖问题。

---

## 8. 数据、备份与兼容策略

### 8.1 旧数据

- **不迁移旧数据库**（已定决策）。不编写旧 SQLite→新 Schema 的迁移器。
- 旧系统数据目录原地保留；新系统使用独立数据目录/应用标识。
- 不自动读取旧 `.env`/旧环境变量作为新实例数据位置；不自动复制/导入旧上传文件、旧备份、旧主密钥、旧 AI Key。
- 若未来用户要求迁移，作为独立项目/独立授权范围评估，不混入 1.0 Phase 1–7。

### 8.2 新备份

- 新版本建立自己的备份格式/manifest/版本策略；不承诺兼容旧备份 zip。
- 备份必须包含一致的 SQLite 快照、新 Schema 版本、文件清单/哈希、版本/时间；主密钥不入普通备份。
- 恢复只接受新格式；拒绝旧/未知格式，明确提示。
- 旧备份可继续由旧应用使用；新应用不读取。

### 8.3 桌面/服务器隔离

- 桌面与服务器默认独立数据目录与数据库；禁止桌面直接打开服务器数据库、多个远程客户端共享一个 SQLite。
- 服务器默认 `127.0.0.1`；LAN 显式开启并加 Token/配对。
- 新桌面使用 Tauri 标准应用数据目录 + 独立应用标识；不写旧 `%LOCALAPPDATA%\AQB`。
- 备份恢复时维护锁跨进程有效；不可在恢复中并发写/任务领取。

### 8.4 旧代码退役

- Phase 1–6 旧代码保留，供行为对照；旧应用可继续运行但不作为 1.0 交付。
- Phase 7 完成 parity 验收后，制定旧代码归档/移除计划，**必须经用户确认**；卸载新应用不得删除旧数据或用户数据。
- 不自动删除旧 `backend/`、`frontend/`、`desktop/`、旧 `data/`。

---

## 9. 文档与变更控制

Phase 0 后持续维护：

- `docs/CURRENT_PROJECT_AUDIT.md`（基线，不再改写成“已完成”状态）
- `docs/FEATURE_MATRIX.md`（每项状态/验收随阶段更新）
- `docs/DOMAIN_SPECIFICATION.md`（决策冻结/变更记录）
- `docs/MIGRATION_PLAN.md`（本文件）
- Phase 1 起按 `AGENT_EXECUTION.md:1205-1231` 增加/维护：ARCHITECTURE、DATABASE_SCHEMA、API_SPECIFICATION、FRONTEND_DESIGN、OFFLINE_CAPABILITIES、SECURITY、DEPLOYMENT、BACKUP_RESTORE、TESTING、RELEASE、CHANGELOG。

规则：

- 文档必须与实际实现一致；不得写虚假完成状态。
- 架构/业务口径变更必须记录：原因、验证、替代方案、影响、决策人/确认。
- 每阶段完成：检查 git diff、删除无用代码、检查 TODO/未使用依赖/错误处理、执行测试、更新文档、提交阶段总结（含 10 项阶段报告）。

---

## 10. Phase 0 → Phase 1 准入清单

Phase 1 开始前（用户确认后）逐项检查：

- [ ] 用户确认 Phase 0 审计与四份交付文档。
- [ ] 用户确认第 10 节开放决策（至少 D-01/D-02/D-03；其余可排期但不得阻塞骨架）。
- [ ] 在 Python 3.14 环境补跑旧测试，记录 pass/fail/skip；对失败分诊（不能默认归因环境）。
- [ ] 确认新前端目录采用 `apps/web`（或用户指定其他目录），旧 `frontend/` 保留。
- [ ] 确认新数据目录/应用标识命名，禁止打开旧库。
- [ ] 确认 Phase 1 不实现业务、只做可运行骨架和最小真实 Application 用例。
- [ ] 确认技术风险 spike 计划（OCR/PDF/Office/Tauri 直接命令/桌面下载）。
- [ ] 建立阶段分支/基线；不提交旧数据、密钥、构建产物。

确认后进入 Phase 1；在 Phase 1 结束前不得进入业务模块大规模实现。

---

## 11. 结论

本迁移计划的关键不是“尽快写 Rust”，而是：

1. 先保留旧系统作为行为参考，建立新架构骨架与可测试边界；
2. 在 Phase 2 用新 Schema/Domain 冻结数据语义，显式解决旧系统的统计/评分/复习/任务一致性缺陷；
3. 在 Phase 3–5 按模块实现真实端到端闭环，不批量造空文件；
4. 在 Phase 6 完成双入口共用 Application、SSE/OpenAPI/安全/统一客户端；
5. 在 Phase 7 完成三平台、离线资源、备份恢复与安装验收；
6. 全程不删除旧代码，不迁移旧数据库，不静默缩水功能。
