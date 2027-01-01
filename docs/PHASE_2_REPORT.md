# AQB Phase 2 阶段报告

- 阶段名称：Phase 2 — 数据库和基础设施
- 执行日期：2027-01-01
- 分支：`phase-2-data`（基于 Phase 1 最终提交 `f70305e`）
- 阶段起点：`f70305e`（`phase-1-scaffold`）
- 依据：`AGENT_EXECUTION.md` 第 13/14 节 Phase 2 与第 18 节；[PHASE_2_PLAN.md](PHASE_2_PLAN.md)；[MIGRATION_PLAN.md](MIGRATION_PLAN.md)
- 当前状态：**Phase 2 实现与本地验证完成，等待用户确认；未合并到 `main`；Phase 3 尚未开始**
- 任务提交：Task 1 `639261c`、Task 2 `81ce7c1`、Task 3 `53bee18`、Task 4 `2e98837`、Task 5 备份 `d5cd573`，以及本阶段文档/验收收尾提交

---

## 1. 本阶段目标

按 `AGENT_EXECUTION.md:987-1007` 和批准的 [PHASE_2_PLAN.md](PHASE_2_PLAN.md) 建立全新数据基础，不迁移旧库、不实现业务页面：

1. 设计全新 SQLite Schema 与 SQLx Migration。
2. 实现新实例数据目录 `DataPaths`、SQLite 连接与 Migration 执行。
3. 实现 Settings / Jobs / Backups 的 Repository（Domain 实体、Application 端口、SQLx 实现）。
4. 实现文件存储（UUID 落盘、SHA-256、路径安全）与密钥存储（主密钥、认证加密）。
5. 实现服务器与 Tauri 桌面的存储启动，保证两个入口的数据目录隔离。
6. 实现备份基础：一致性快照、manifest、文件校验、可选用户文件。
7. 验证空库迁移、约束、Repository CRUD、并发 claim、重启持久化、备份归档和双入口运行。
8. 保持旧 `backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/` 与旧数据不被修改/读取。

本阶段不实现题库、资料解析、AI、练习、阅卷、考试、任务 worker、备份恢复或业务页面。

---

## 2. 已完成任务

### 2.1 数据库基础与 Migration

- `DataPaths`：数据根下 `config/`、`data/{aqb.db,uploads,documents,pages,exports,backups,indexes}`、`logs/`、`secrets/master.key`；`ensure()` 幂等创建。
- `Database`：SQLx SQLite 连接，`create_if_missing`、WAL、外键、5 秒 `busy_timeout`、`synchronous=NORMAL`、最多 5 个连接；`migrate()` 使用嵌入迁移，`ping()` 检查可用性。
- 初始 Migration `20270101000001_initial_schema.sql`：33 张业务表（题库/分类/知识点/标签、题目/版本、资料/页/chunk、AI provider/model/generation/items/usage、练习/作答/附件、评分/改分、错题/收藏、复习计划与事件、考试、任务/日志、设置、备份、每日统计），带 CHECK、外键、唯一约束、索引和软删除列。
- 采用 Phase 0 建议的 schema 结构：练习作答拆分 `submission_status`/`grading_status`；复习使用 `review_schedules` + 不可变 `review_events`；错题/复习关联 `question_version_id`；`document_analysis` 保留为未启用 job kind。
- 第二个 Migration `20270101000002_backup_includes_documents.sql`：为 `backup_records` 增加 `includes_documents`，使备份记录与归档包含范围一致。
- 测试覆盖：空库迁移后全部期望表存在、关键状态/FK 约束可拒绝非法数据、路径结构完整且可重复、同一路径重新打开后数据仍在。

### 2.2 Domain 与 Repository

- Domain 新增 `AppSetting`、`JobKind`/`JobStatus`/`NewJob`/`Job`、`BackupType`/`BackupStatus`/`NewBackupRecord`/`BackupRecord`；不含 SQLx 依赖。
- Application 新增加 `RepositoryError` 与 `SettingsRepository`、`JobRepository`、`BackupRepository` 端口。
- Infrastructure 的 SQLx 实现：
  - Settings：get/list/upsert（version 递增）/delete，JSON 值持久化。
  - Jobs：enqueue/get/list_recent/claim_next/complete/fail/cancel；领取使用单条条件 `UPDATE ... WHERE id=(SELECT ...) RETURNING *`，并发测试确认不会双领。
  - Backups：create/get/list/update_status/mark_deleted；支持 `includes_uploads` 和 `includes_documents`。
- 测试覆盖：Settings CRUD/版本递增/重开库；Jobs 优先级/领取/完成/失败/取消/并发；Backups CRUD/状态/软删除。

### 2.3 文件与密钥存储

- `FileStorage`：
  - 按 `Uploads`/`Documents`/`Pages`/`Exports` 分桶。
  - 落盘名为 UUID + 清理后的 ASCII 扩展名；原文件名只保留 basename 作为展示元数据。
  - SHA-256（`sha2`）与大小记录。
  - 拒绝绝对路径、`..`、`.`, 反斜杠/盘符、空路径；读取/删除前 canonicalize 并验证仍在存储目录内，符号链接逃逸被拒绝。
  - 文件创建使用 `create_new` 且 Unix 权限 0600；不存在时删除返回 `false`。
- `SecretStore`：
  - 首次自动生成 32 字节主密钥到 `secrets/master.key`，Unix 0600，`create_new` 防创建竞态；不返回/记录密钥值。
  - ChaCha20-Poly1305，12 字节随机 nonce，令牌格式 `v1:<base64(nonce || ciphertext)>`。
  - 相同明文两次加密产生不同令牌；重启读取同一密钥仍可解密。
  - 篡改密文、错误主密钥、非法 base64、缺少 `v1:` 前缀均失败。

### 2.4 启动与双入口数据隔离

- Application 新增 `StorageHealth` async 端口；`Application::new()` 无存储，`Application::with_storage()` 注入存储；`health()` 改为 async，存储检查失败返回 `HealthStatus::Degraded`。
- `Database` 实现 `StorageHealth`（执行 `ping()`）。
- Axum `/api/v1/health` 等待 Application 健康检查；成功 envelope 仍为 `code=0`，存储失败时 `data.status=degraded`。
- 服务器启动流程：`ServerConfig`（`AQB_NEXT_*`）→ `DataPaths` → `Database::connect` → `migrate` → `Application::with_storage` → 启动 API。日志记录数据目录与数据库路径，不记录密钥。
- 桌面启动流程：Tauri `setup` 使用 `app.path().app_data_dir()` → 独立 `DataPaths` → 连接/迁移数据库 → 共享 `Application`；继续使用 Tauri Commands Direct，不启动 localhost HTTP。
- Tauri `health` 改为 async Command；因 Tauri 对带 `State<'_>` 的异步 Command 要求返回 `Result`，返回类型为 `Result<HealthReport, String>`，成功 payload 契约不变。
- 测试验证服务器默认数据根与 Tauri app data 根不同，且各自数据库路径不同。
- 前端 Dashboard 根据 `health.status` 区分“运行正常/运行降级/不可用”；Settings 在查询失败时显示“不可用”和错误文案，不再永久停留在“加载中”；界面阶段文案更新到 Phase 2。
- 运行验证：同一 `XDG_DATA_HOME` 下，服务器创建 `aqb-next/data/aqb.db`，Tauri 创建 `com.aqb.next/data/aqb.db`，两个库均含 34 张表（33 业务表 + `_sqlx_migrations`）和两条成功迁移。

### 2.5 备份基础

- 新增 `BackupService`（`aqb-infrastructure`）：
  - 使用 SQLite `VACUUM INTO` 生成一致性数据库快照。
  - 归档为 zip：`database.sqlite`、`manifest.json`，可选 `uploads/`、`documents/`。
  - manifest 字段：`format=aqb-backup`、`format_version=1`、`app_version`、`schema_version`（已应用 migration 最大值）、`created_at`、数据库文件名/大小/SHA-256、是否包含 uploads/documents、文件条目（area/relative_path/size_bytes/sha256）。
  - 归档文件名 `aqb-backup-<created_at_ms>-<uuid>.zip`；归档大小与 SHA-256 写入 `backup_records`。
  - 使用临时文件 + `persist_noclobber` 发布归档，重复创建不会覆盖已有归档。
  - 只收集普通文件，跳过符号链接；不收集 `secrets/master.key`、`config/`、`logs/`、`indexes/`。
  - 创建记录后写入归档，成功更新为 `succeeded`，失败尝试更新为 `failed` 并保留错误信息。
- 测试覆盖：快照可用 `Database` 打开并读到原库数据、manifest 字段/数据库哈希正确、uploads/documents 文件及其哈希进入归档、可排除用户文件、连续创建不覆盖且归档哈希不同。
- 恢复、结构校验辅助函数、备份 API/UI、任务队列集成、配置/日志备份、备份加密与保留策略不在 Phase 2 范围。

### 2.6 CI 与文档

- 新增 [PHASE_2_PLAN.md](PHASE_2_PLAN.md) 与 [PHASE_2_REPORT.md](PHASE_2_REPORT.md)。
- 更新 [NEXT_README.md](../NEXT_README.md)：Phase 2 状态、目录、运行方式、数据根、备份归档结构和验证命令。
- 新增验证截图 [phase2-desktop.png](screenshots/phase2-desktop.png)。
- CI 无需修改：新增依赖均为 Rust/crate 依赖，不需要新的系统包；现有 CI 已包含 Web Ubuntu/Windows 矩阵、Rust fmt/clippy/test、前端构建与 Tauri 无 bundle 构建。
- 旧 README、旧桌面 workflow、旧项目源码与旧文档未修改。

---

## 3. 新增文件

- 文档/证据：`docs/PHASE_2_PLAN.md`、`docs/PHASE_2_REPORT.md`、`docs/screenshots/phase2-desktop.png`
- 迁移：`migrations/20270101000001_initial_schema.sql`、`migrations/20270101000002_backup_includes_documents.sql`
- Domain：`crates/aqb-domain/src/settings.rs`、`jobs.rs`、`backups.rs`
- Application：`crates/aqb-application/src/repositories.rs`
- Infrastructure 源码：`crates/aqb-infrastructure/src/paths.rs`、`database.rs`、`files.rs`、`secrets.rs`、`backup.rs`、`repositories/{mod,settings,jobs,backups}.rs`
- Infrastructure 测试：`crates/aqb-infrastructure/tests/database_foundation.rs`、`repositories.rs`、`file_and_secret.rs`、`backups.rs`
- Web 测试：`apps/web/src/features/settings/settings-page.test.tsx`

---

## 4. 修改文件

- 依赖/工作区：`Cargo.toml`（`rust-version=1.94`、SQLx、async-trait、base64、chacha20poly1305、hex、sha2、tempfile、zip、aqb-domain workspace 依赖）、`Cargo.lock`；相关 crate 的 `Cargo.toml`。
- Rust 源码：
  - `aqb-common` 增加 `now_ms()`；
  - `aqb-domain` 导出新实体；
  - `aqb-application` 增加 StorageHealth、async health、Repository 模块依赖；
  - `aqb-api` health 改为 async，增加降级测试；
  - `aqb-infrastructure` 导出新模块、Database 实现 StorageHealth、Backup 实例化列表字段；
  - `apps/server` 启动时初始化数据目录/数据库/迁移，增加启动测试与测试依赖；
  - `apps/desktop` setup 初始化独立 app data 数据库，health Command 改为 async Result，增加 mock app 数据隔离/启动测试与 `tauri` test feature 开发依赖。
- Web：Dashboard（降级状态与 Phase 2 文案/范围）、Settings（错误态/降级文案）、NotFound、AppShell 阶段标识及对应测试。
- 文档：`NEXT_README.md`、`docs/PHASE_2_REPORT.md`、`docs/screenshots/phase2-desktop.png`。
- 未修改旧 `backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/`、旧 README、旧 `docs/architecture.md`、旧桌面 workflow；未删除/移动旧文件。
- `AGENT_EXECUTION.md` 保持原本的未跟踪状态，未修改。

---

## 5. 核心架构变化

- 内层（Domain/Application）不依赖 SQLx/Axum/Tauri；SQLite、文件、密钥、备份实现都在 `aqb-infrastructure`，通过端口注入 Application。
- 数据目录从 Phase 1 的配置概念变成真实 `DataPaths`；服务器和桌面各有独立数据根，首次启动自动建库、建目录、执行迁移。
- 健康检查从固定 `ok` 变成可注入的存储健康端口；UI、HTTP 与 Tauri 命令共享同一 async 契约，存储失败可真实降级。
- 文件存储采用 UUID 落盘 + 展示名分离 + canonicalize 路径校验；主密钥独立于数据库，令牌带版本前缀与 AEAD 认证。
- 备份采用“SQLite 一致性快照 + zip + 自描述 manifest + 外部 BackupRecord 哈希”的组合；归档名唯一、发布不覆盖，秘密文件默认排除。
- 备份记录扩展采用新 Migration 而不是修改已提交的初始 Migration，保持迁移不可变。
- 任务、备份等外部可见能力仍保持基础层：没有伪装成已完成业务，也没有把内部服务暴露为未完成的 API/UI。

关键决策（成本如判断错误，已记录于执行 ledger）：

- 将 workspace `rust-version` 提到 1.94，因为 SQLx 0.9.1 要求 1.94；实际验证工具链为 1.101。
- 服务器数据根默认 `<平台数据目录>/aqb-next`；桌面使用 Tauri `app_data_dir()`（本机验证为 `<平台数据目录>/com.aqb.next`）。
- 备份归档格式定为 zip、`format=aqb-backup`、`format_version=1`；`backup_records.relative_path` 相对于数据根（如 `data/backups/<filename>`）。
- `backup_records.includes_documents` 通过第二个 Migration 增加，而不是修改初始 Migration。
- Tauri async health Command 返回 `Result<HealthReport, String>`，以绕开 Tauri 对引用参数异步 Command 的返回类型限制；成功 payload 不变。

---

## 6. 执行的测试与验证

### 6.1 Web

```bash
pnpm install --frozen-lockfile
pnpm lint
pnpm typecheck
pnpm test
pnpm build
```

- 6 个测试文件、15 个测试全部通过。
- 新增覆盖：Dashboard 降级状态与正常状态区分；Settings 查询失败显示“不可用”且不显示“加载中”。
- Vite 实际启动验证：`GET http://127.0.0.1:5173/api/v1/health` 经代理返回 `{"status":"ok","version":"0.1.0"}`，首页 HTML 正常返回。

### 6.2 Rust

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

- 44 个测试通过：
  - `aqb-common` 3：错误码、AppInfo、错误展示。
  - `aqb-application` 3：无存储、健康存储、失败存储降级。
  - `aqb-api` 6：健康/info/404/405/请求 ID/存储失败降级。
  - `aqb-security` 4：回环 IPv4/IPv6、LAN 拒绝、非法 host。
  - `aqb-infrastructure` 21：数据库基础 4、Repository 4、文件/密钥 5、备份 4、服务器配置 4。
  - `aqb-desktop` 4：命令 payload、降级、桌面启动建库、数据目录隔离。
  - `aqb-server` 3：CLI 默认值、端口 0 拒绝、启动建库。
- 测试覆盖空库迁移、表/约束/FK、重开库持久化、并发 claim、文件路径与符号链接逃逸、密钥权限/篡改、备份快照/manifest/文件哈希/不覆盖、双入口隔离。

### 6.3 运行时验证

服务器（实际启动 `target/debug/aqb-server`，使用隔离 `XDG_DATA_HOME`）：

- 默认数据根：`/tmp/aqb-phase2-final-xdg/aqb-next`。
- 实际创建 `/tmp/aqb-phase2-final-xdg/aqb-next/data/aqb.db`。
- `GET /api/v1/health` 返回 `code=0`、`data.status=ok`、`data.version=0.1.0`。
- 数据库 34 张表（33 业务表 + `_sqlx_migrations`）；两条迁移 `20270101000001`、`20270101000002` 均 `success=1`；`backup_records.includes_documents` 列存在。
- Vite 代理运行验证通过。

Tauri（无 Vite/API 服务运行，使用同一 `XDG_DATA_HOME`）：

- 构建命令 `pnpm --dir apps/desktop tauri build --debug --no-bundle` 通过。
- 实际创建 `/tmp/aqb-phase2-final-xdg/com.aqb.next/data/aqb.db`，与服务器数据库路径不同。
- 桌面数据库 34 张表，两条迁移均 `success=1`。
- 在 Xvfb + openbox + D-Bus 下窗口标题为 `AQB Next`；WebView 渲染 Phase 2 Dashboard，显示“数据基础已就绪”“运行正常”和 Phase 2 完成范围；截图保存为 [phase2-desktop.png](screenshots/phase2-desktop.png)。
- 验证使用 `WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1` 等 root/headless 环境变量，不是产品默认配置。

### 6.4 未执行/环境限制

- 旧 Python 3.14 的 305 个 pytest 用例仍未在当前环境运行。
- 未在 Windows/macOS 实机运行 Tauri；AI 相关业务未实现，不涉及。
- 未做人工多轮 GUI 交互、键盘操作或多分辨率 Tauri 验证。
- 未做浏览器端到端测试（仅组件测试 + Vite 实际启动/代理验证）。
- 备份恢复、配置/日志备份、备份加密、保留策略未在 Phase 2 实现，因此未做恢复演练。

---

## 7. 测试结果汇总

| 检查 | 结果 |
|---|---|
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 通过 |
| `cargo test --workspace` | 通过：44/44 |
| `pnpm install --frozen-lockfile` | 通过 |
| Web lint | 通过 |
| Web typecheck | 通过 |
| Web tests | 通过：15/15（6 文件） |
| Web build | 通过 |
| Axum 实际启动/健康 | 通过：健康 `ok`，DB 与两条迁移已创建 |
| Vite 实际启动/代理 | 通过 |
| Tauri debug no-bundle 构建 | 通过 |
| Tauri headless 实际窗口渲染 | 通过：独立 app data DB；截图证据 |
| 两个入口数据库目录不同 | 通过：`aqb-next` vs `com.aqb.next` |
| 旧项目文件删除/改动 | 无 |
| 旧数据库/旧配置读取 | 无；新实例使用 `AQB_NEXT_*` 与独立数据根 |

---

## Phase 2 验收对照

| 验收项 | 结果 |
|---|---|
| 全新数据库可以初始化 | 通过：服务器与 Tauri 启动都实际创建 DB |
| Migration 可从空库执行 | 通过：空库执行两条迁移；数据库基础测试覆盖 |
| Repository CRUD 测试通过 | 通过：Settings/Jobs/Backups 共 4 个 Repository 测试，含并发 claim |
| 数据可以持久保存 | 通过：重开库测试、备份快照读回原库数据 |
| 桌面和服务器数据目录隔离 | 通过：运行时实际文件 + 桌面 mock app 路径断言 |
| 文件存储与密钥存储 | 通过：5 个测试覆盖路径安全、哈希、0600、加解密、篡改 |
| 备份基础能力 | 通过：4 个测试覆盖快照、manifest、文件哈希、不覆盖 |
| 配置管理 | Phase 1 的 `AQB_NEXT_*` 配置继续生效；Phase 2 提供 Settings Repository；配置文件生成/编辑 UI 尚未实现 |
| 不迁移旧数据、不读取旧主密钥 | 通过：代码只使用新数据根；未实现旧库打开逻辑 |
| 默认回环、不暴露 LAN | 通过：服务器默认 `127.0.0.1`，非回环拒绝 |
| 不伪装未完成业务 | 通过：Dashboard/Settings 仅真实数据；导航标注未实现；备份未冒充已暴露 API |

---

## 8. 未完成任务

- Phase 2 计划内任务已全部完成；没有遗留的 Phase 2 Task。
- 明确不在本阶段、待后续实现：
  - 备份恢复（验证结构/完整性/版本、维护状态、pre_restore、失败回滚）。
  - 备份 API/UI/任务队列 worker、保留与自动备份策略、备份加密、配置/日志/indexes 备份。
  - 持久化 Job worker（Phase 2 只有 schema + Repository，`aqb-jobs` 仍为骨架）。
  - 真实业务模块：题库核心（Phase 3）、资料与 AI（Phase 4）、学习业务（Phase 5）、完整集成与安全（Phase 6）、打包发布（Phase 7）。
- 旧系统 Python 测试基线未补跑。
- 产品开放决策（统计口径、改分后的错题/复习重算、以及最终的作答/评分状态语义）仍需要产品确认；本阶段 schema 采用 Phase 0 建议与已批准计划，后续若改变需要新 Migration/领域调整。

---

## 9. 已知问题

1. **备份服务尚未接入产品入口**：只有 `aqb-infrastructure` 服务，没有 HTTP/Tauri API、任务队列或页面；归档命名为 zip 是有意的基础设计，不是完整恢复协议。
2. **恢复未实现**：没有 backup 结构校验、数据库版本检查、维护模式、`pre_restore` 或失败回滚；这些是后续阶段的验收项。
3. **备份范围有限**：不包含 `config/`、`logs/`、`indexes/`、`secrets/`；签名/加密、保留策略与孤儿清理未实现。创建过程中进程崩溃可能留下 `pending` 记录；归档发布后更新记录失败可能留下孤立归档。
4. **健康检查是轻量 ping**：`StorageHealth` 只执行 `SELECT 1`，不会检查 schema 完整性或迁移状态；它用于运行期可用性降级，不是完整诊断。
5. **Tauri async Command 的返回类型**：`health` 为了满足 Tauri 约束返回 `Result<HealthReport, String>`；成功 payload 未变化，但未来需要错误分支时需保持该契约一致。
6. **旧系统基线未验证**：305 个旧 pytest 用例尚未在当前环境运行；“旧代码未改动”不等同于旧行为已动态验证。
7. **Tauri 验证范围**：仅在 Linux Xvfb + openbox + D-Bus 下验证真实窗口渲染与截图；未在 Windows/macOS 实机、人工多轮交互、键盘操作或多分辨率下验证。
8. **Web 验证范围**：只有 Vitest 组件/客户端测试与 Vite 启动代理验证，没有浏览器 E2E；移动端 Drawer/响应式布局仍缺少自动化浏览器覆盖。
9. **`AGENT_EXECUTION.md` 未入库**：保持未跟踪，本阶段未修改或删除。
10. **Phase 1 遗留 minor**：NotFound 页 `Button render={<Link />}` 未显式传 Base UI 的 `nativeButton={false}`；`ErrorCode` 的 serde derive 尚未改成数值契约；客户端测试仍未覆盖 HTTP 200 但业务码非 0、网络失败分支、运行时客户端选择及真实 Tauri Command 注册集成测试。这些未在 Phase 2 改动。
11. **配置管理只完成基础**：`AQB_NEXT_*` + `ServerConfig` 与 Settings Repository 已存在，但没有配置文件持久化格式/生成、配置导入导出或可编辑设置 UI。

---

## 10. 下一阶段计划

Phase 2 收尾后等待用户确认，再进入 Phase 3；Phase 3 依据 `MIGRATION_PLAN.md`：

1. 题库、分类、知识点、标签真实 CRUD；分类树防环、知识点合并。
2. 题目 CRUD、7 种题型校验、题目版本/历史/恢复、搜索/过滤/分页。
3. 导入/导出兼容策略与批量操作范围确认。
4. 来源追踪与快照。
5. AI 审核门禁的领域/应用层（生成 Phase 4 接入）。
6. React 题库、题目、分类、知识点页面接入真实后端。
7. 继续保留旧代码，不迁移旧数据库；规划备份恢复、Job worker 与备份入口到相应后续阶段。

进入 Phase 3 前建议明确 D-01（统计 latest/all）、D-02（改分后错题/复习重算）、D-03（作答/评分状态最终语义）以及旧导入格式兼容策略，避免在新的业务层扩散不确定口径。
