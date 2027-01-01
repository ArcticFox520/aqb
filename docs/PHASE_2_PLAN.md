# AQB Phase 2 实施计划：数据库和基础设施

> Inline execution plan. 目标：建立全新 SQLite/SQLx Schema、Migration、Repository、数据目录、文件存储、密钥存储、配置和备份基础；不迁移旧数据库，不实现业务页面。

## Global Constraints

- 旧 `backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/` 不修改、不删除。
- 新代码放在既有的 `crates/` 与 `apps/`；数据库、迁移、数据目录、文件、密钥和备份属于 `aqb-infrastructure`，Repository 接口属于内层。
- Domain/Application 不依赖 SQLx、Axum、Tauri。
- 新数据库与旧项目数据目录完全隔离；只读 `AQB_NEXT_*` 配置。
- 不读取旧 SQLite、旧 `.env`、旧 `AQB_*`、旧主密钥，不实现旧数据迁移。
- 默认服务器只绑定回环；不引入 LAN 访问能力（Phase 6）。
- schema 设计采用 Phase 0 建议：练习作答拆分 `submission_status`/`grading_status`；复习使用 `review_schedules` + 不可变 `review_events`；错题/复习记录关联最后题目版本；保留 `document_analysis` 作为未启用扩展类型但不提供 Phase 2 行为。
- 所有新增行为先写失败测试，再实现；每阶段结束命令必须真实执行。
- 提交目标：在 `phase-2-data` 分支进行；不直接提交到 `main`。

## Task 1: Database foundation, DataPaths and schema

- 将 workspace `rust-version` 提升到 SQLx 0.9 所需的 Rust 1.94（当前工具链 1.101）；声明 SQLx、tempfile 等依赖。
- 实现 `DataPaths`：独立根目录下的 `config/`、`data/aqb.db`、`data/uploads`、`data/documents`、`data/pages`、`data/exports`、`data/backups`、`data/indexes`、`logs/`、`secrets/master.key`；`ensure()` 可重复。
- 实现 `Database`：SQLx SQLite 连接、WAL、foreign_keys、busy_timeout、synchronous=NORMAL、`migrate()`、`ping()`；使用 `sqlx::migrate!` 嵌入迁移。
- 创建初始 Migration：完整 1.0 Schema（题库/版本/审核、资料/页/块、AI Provider/Model/Generation/Usage、练习/作答/评分/错题/收藏/复习事件、考试、任务、设置、备份、软删除/JSON/CHECK/索引/部分唯一索引）。不复制旧 SQLite 数据。
- 先写失败测试：
  - 空库执行 Migration 后存在全部期望表与 `_sqlx_migrations`。
  - 关键约束可拒绝非法状态/FK，允许预期状态。
  - `DataPaths::ensure()` 创建完整目录结构且可重复。
  - 同一路径重新打开数据库后数据仍在。
- 运行 `cargo test -p aqb-infrastructure`、`cargo fmt --check`、clippy 后提交。

## Task 2: SQLite repositories

- 在 `aqb-domain` 定义最小实体/值对象：`AppSetting`、`Job`、`JobKind`、`JobStatus`、`BackupRecord`、`BackupType`、`BackupStatus`（不含 SQLx）。
- 在 `aqb-application` 定义 Repository 接口（`SettingsRepository`、`JobRepository`、`BackupRepository`）与 `RepositoryError`。
- 在 `aqb-infrastructure` 实现对应 SQLx Repository：
  - Settings：get/list/upsert（version 递增）/delete；JSON 值合法性由 schema/服务共同保证。
  - Jobs：enqueue/get/list_recent/claim_next/complete/fail/cancel；claim 使用单条条件 UPDATE 防双领；写入校验 attempt/worker/status。
  - Backups：create/get/list/update_status/mark_deleted。
- 先写失败测试：
  - Settings CRUD/重开库持久化。
  - Job 入队、优先级、并发 claim 不双领、完成/失败/取消状态。
  - Backup 记录 CRUD/状态更新/软删除。
- 运行相关测试 + clippy 后提交。

## Task 3: File storage and secret store

- 实现 `FileStorage`：基于 `DataPaths` 的文档/上传/页图/导出子目录，UUID 落盘、原文件名展示用、路径穿越拒绝、SHA-256、读写/删除。
- 实现 `SecretStore`：`secrets/master.key` 自动生成（0600，尽量原子创建）、ChaCha20-Poly1305 加密/解密、base64 版本化格式、篡改检测；不返回/记录明文密钥。
- 先写失败测试：
  - 文件保存/读取/删除、SHA-256、路径穿越拒绝。
  - 密钥文件创建、加密/解密 roundtrip、篡改/错误主密钥失败、重启读取同一密钥。
- 运行测试 + clippy 后提交。

## Task 4: Application bootstrap and entrypoint data isolation

- 在 `aqb-application` 增加 `StorageHealth` 端口；`Application` 支持 `new()`（测试/无存储）与 `with_storage()`；`health()` 变为 async，存储失败返回 `degraded`。
- 服务器启动：解析配置 → `DataPaths` → `Database` 连接/迁移 → 创建 `Application::with_storage` → 启动 API；日志记录数据目录但不记录密钥。
- 桌面启动：Tauri `setup` 使用 `app.path().app_data_dir()` 初始化独立 `DataPaths`/Database/迁移 → 创建同一 `Application`；保持 Commands Direct、不启动 HTTP。
- 前端 Dashboard 根据 `health.status` 显示正常/降级，补充对应测试。
- 先写失败测试：
  - 服务器/应用健康在存储失败时 degraded。
  - API/Tauri 命令 async 健康契约。
  - 服务器默认根目录与 Tauri app data 目录不同（以路径组合/运行时实际文件验证）。
- 运行 Rust/Web 全量检查；实际启动服务器和 Tauri，确认两个数据库文件在不同目录且可用性正常。
- 提交。

## Task 5: Backup foundation, CI/docs and Phase 2 verification

- 实现备份基础：SQLite `VACUUM INTO` 一致性快照、manifest（format、app version、schema version、时间、sha256）、可选包含 uploads/documents、文件哈希；使用现有 `BackupRecord` 记录。
- 增加备份基础测试：快照可打开、manifest/哈希正确、包含上传文件、重复创建不覆盖已有归档。
- 更新 CI（如果依赖/构建步骤变化）、更新 `NEXT_README.md`，写 `docs/PHASE_2_REPORT.md`（AGENT 第 18 节 10 项）。
- 执行完整验证：
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
  - `pnpm install --frozen-lockfile` + `pnpm lint` + `pnpm typecheck` + `pnpm test` + `pnpm build`
  - 服务器实际启动、请求健康、确认新数据库和迁移。
  - Tauri 实际启动/渲染，确认使用独立 app data 数据库。
- 检查 Git diff/TODO/未使用依赖/错误处理，提交并输出 Phase 2 验收报告。

## Scope record（独立审查后，2027-01-01）

独立审查后追加并确认了以下边界，避免把未实现路线项误认为本阶段遗漏：

- 本计划已扩展/加固：Job 运行中取消终态、心跳与过期租约回收；主密钥原子发布；备份嵌套路径保留、先快照后记录、状态 `pending → running → succeeded/failed`；Migration 3 触发器补充 grading/exam 交叉字段不变量；升级迁移测试。
- `MIGRATION_PLAN.md` Phase 2 中未纳入本计划的路线项——配置文件格式/加载器、设置白名单/校验/审计、恢复状态机/维护锁、通用幂等键/outbox、平台 keychain——按 [PHASE_2_REPORT.md](PHASE_2_REPORT.md) 第 8 节明确延期到 Phase 5/6/7，并已获用户确认（2027-01-01，随合并并进入 Phase 3 的指令）。
- 本阶段继续不迁移旧数据库、不读取旧 `AQB_*` 配置、不删除旧项目文件。
