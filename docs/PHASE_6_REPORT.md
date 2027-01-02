# AQB Phase 6 阶段报告

- 阶段名称：Phase 6 — 系统集成（统一设置/审计、备份恢复、SSE/OpenAPI、异步导入导出、LAN 安全与优雅关闭）
- 执行日期：2027-01-02
- 分支：`phase-5-learning`（基于 `main` `46db820`）
- 阶段起点：`91c6214`（Phase 5 报告收尾）；Phase 6 设计与计划提交 `cb53561`；Phase 6 Task 2 起 `0a99a03`
- 依据：`AGENT_EXECUTION.md`；[PHASE_6_7_DESIGN.md](PHASE_6_7_DESIGN.md)；[PHASE_6_7_PLAN.md](PHASE_6_7_PLAN.md)；[PHASE_5_REPORT.md](PHASE_5_REPORT.md)
- 当前状态：**Task 2–12 全部完成；全量门禁、真实 HTTP/桌面/数据库验证、独立整分支审查与修复均已完成；Phase 7 尚未开始；未 push/merge**
- 历史说明：**本文档保留 Phase 6 完成时状态快照**；后续 Phase 7 已完成（Linux 便携包、版本 1.0.0、UI 阶段标签与截图更新），见 [PHASE_7_REPORT.md](PHASE_7_REPORT.md)。本报告中的版本号/截图属于 Phase 6 历史证据。
- 任务提交：Task 2 `0a99a03`、Task 3 `8562de1`、Task 4 `f504b3c`、Task 5 `8584be9`、Task 6 `d2292b2`、Task 7 `cd651fe`、Task 8 `c054589`、Task 9 `f6c4715`、Task 10 `468dbd9`、Task 11 `ec431cf`、Task 12 验证与审查修复 `deda2ea`、本次文档收尾提交

---

## 1. 本阶段目标

按批准的设计与计划，在 Phase 5 学习业务之上完成 Phase 6 集成能力：

1. Migration 7 与运行时门控：`settings_audit`、`job_events`、`export_files`；数据根单实例锁、维护锁与操作 gate。
2. 统一设置与审计：白名单与校验、`expected_version` 乐观并发、批量事务、只读运行/SM-2/统计/schema 状态；学习设置兼容路由。
3. 备份管理与恢复：一致快照（含区域 manifest）、列表/下载/删除/恢复、重启式状态机、journal/staging/失败回滚、启动对账与保留策略。
4. 任务事件与 SSE：持久事件表、Last-Event-ID 重放、快照兜底、终态关闭与心跳；Web 订阅与轮询回退。
5. OpenAPI 与类型同步：`utoipa` 生成、`docs/openapi-next.json`、`openapi.d.ts` 与一致性门禁。
6. 异步导入导出：后台 job、受控输入/输出目录、进度/部分成功/失败/取消与导出下载。
7. LAN 安全与静态服务：默认回环、显式 LAN、Bearer Token、CIDR/Origin/CORS、限流、安全日志与 Web SPA 托管。
8. 服务器/桌面收口：信号与退出优雅关闭、维护模式、Tauri 写门控、备份/恢复命令与 Web 设置/备份/任务 UI。
9. Task 12：全量门禁、真实 HTTP 与桌面流程、Xvfb 截图、独立审查、修复与报告。

非目标（不修改）：旧 `backend/`/`frontend/`/`desktop/`/`packaging/`/`scripts/`、旧 README/旧文档；不制作安装器；不实现备份加密；不实现 Windows/macOS 便携发布（属于 Phase 7）。

---

## 2. 已完成任务

### 2.1 Migration 7 与运行时门控（Task 2）

- Migration `20270101000007_phase6_integration.sql`：新增 `job_events`、`settings_audit`、`export_files` 及索引；事件/审计追加不可变触发器。
- `OperationGate`（进程内 async RW gate）、`DataRootLock`（`data/.instance.lock`）与 `MaintenanceLock`（`data/.maintenance.lock`）；所有写路径与 worker/备份共享 gate。
- `AppRuntime` 统一拥有 application/worker/sweeper/backup scheduler、gate 与数据根锁。

### 2.2 统一设置与审计（Task 3）

- `SettingsService`：10 个白名单键（学习、统计、备份、生成、OCR）、范围/格式/题型/难度/时区校验；`expected_version` 冲突返回 409；批量写入单事务；审计记录旧值/新值/actor/version。
- `GET/PUT /api/v1/settings`、`PUT /api/v1/settings/{key}`、`GET /api/v1/settings/audit` 与兼容 `/settings/learning`；只读项包含 SM-2、统计状态、schema、入口与安全模式。
- 学习设置、生成默认值、OCR 语言与备份间隔实时读取新值；恢复时提取并合并 `settings_audit` 并追加 `restore` 审计事件。

### 2.3 备份与恢复（Tasks 4–5）

- 备份格式继续使用 `aqb-backup` ZIP v1 manifest，增加 `backup_id`/`backup_type`/`included_areas`/`excluded_areas` 与主密钥指纹（仅 SHA-256 摘要，不含密钥）。
- 纳入 `data/aqb.db`、`uploads/documents/pages/answers/config`；排除 `secrets/backups/logs/indexes/exports/imports`；限制条目数/单文件/总解压大小并拒绝路径穿越、符号链接、未知/受保护区域与未来 schema。
- 恢复为重启式：校验归档 → 维护锁 → 进入维护模式/请求取消运行中任务 → 在可配置上限（默认 30 秒）内等待写操作与任务静默 → 失败返回 409 且不创建 `pre_restore` → exclusive gate → 创建 pre_restore → 暂存解压/数据库完整性/外键/迁移校验 → 写 journal（phase `ready`）→ 返回 `restart_required`。
- 启动时在获取数据根实例锁之后、打开 SQLite 之前完成 pending restore 或失败回滚；替换包含区域并清理 WAL/SHM；合并审计并更新恢复计数/历史；启动对账修复备份记录/孤儿归档、导出文件与导入输入。
- 跨安装恢复比较 master.key 指纹：相同密钥不告警；不同/缺失/旧归档无指纹且包含 AI 密文时返回 `ai_keys_require_reentry`。
- HTTP/Tauri/Web：备份列表/详情/创建/下载/删除/恢复/恢复状态；恢复二次确认、pre_restore/回滚提示与重启提示；`BackupFilter` 支持部分字段反序列化。

### 2.4 任务事件与 SSE（Tasks 6–7）

- Job 状态迁移/进度/日志/重试/取消/reclaim 在同一事务写 `job_events`，payload 仅安全元数据；append-only 触发器禁止更新/删除。
- `GET /api/v1/jobs/{id}/events`：SSE 快照（含 job 与最近日志）、`Last-Event-ID` 重放、无效参数 400、终态关闭与心跳；恢复后旧游标大于当前最大事件 id 时回退到新快照。
- Web `job-stream.ts` 增量解析（chunk/CRLF/多行事件/终态/中止）与 `useJobSubscription`：持久游标、退避重连、失败回退轮询，任务页/生成详情/文档详情统一接入。
- 关闭信号注入 SSE 流，活跃 SSE 连接不会阻塞 server 优雅关闭。

### 2.5 OpenAPI 与类型同步（Task 8）

- `utoipa` 注解与服务合并生成完整 OpenAPI 3.1 文档（当前 112 条路径、233 个 schema）；`GET /api/v1/openapi.json` 提供原始文档。
- `export_openapi` 生成 `docs/openapi-next.json`；`openapi-typescript` 生成 `apps/web/src/lib/generated/openapi.d.ts`；测试校验路由操作、operationId/tag/responses、关键 DTO、提交产物与 TS 契约。

### 2.6 异步导入导出（Task 9）

- `POST /questions/import-jobs`、`POST /questions/export-jobs`、`GET /exports`、`GET/DELETE /exports/{id}` 与导出下载；输入写入 `data/imports/`，输出写入 `data/exports/` 并记录 SHA-256/大小。
- worker 处理 `question_import`/`question_export`：部分成功、行级错误、幂等/重试、取消、失败重试与输入清理；API 不返回相对/绝对路径；启动对账清理孤儿/缺失文件。
- 保留原有同步 JSON/XLSX 导入导出；Web 题目页提供异步导入/导出面板、进度轮询、取消/重试与下载/删除。

### 2.7 LAN 安全与 Web 静态服务（Task 10）

- `ServerConfig` 支持 `AQB_NEXT_HOST/PORT/DATA_DIR/LAN_ENABLED/LAN_TOKEN/ALLOWED_ORIGINS/LAN_CIDRS/RATE_LIMIT_PER_MINUTE/WEB_DIR` 与 CLI 参数；Token 字段在 Debug 中脱敏。
- 每实例 256 位 Token：文件管理时生成/加载 `secrets/lan.token`（文件 0600、目录 0700）；环境/CLI 显式 Token 固定且不可轮换；文件 Token 支持轮换并使旧值立即失效。
- 安全中间件：请求 ID、默认非回环拒绝、LAN 开关/CIDR/Token/本地管理接口检查、Origin/CORS allowlist（含 OPTIONS）、每客户端固定窗口限流（上传更严格）、64 MiB/200 MiB body 限制、安全日志（无 Token/Authorization/敏感内容）与回环 Host 防 DNS-rebinding 校验；静态资源可从 LAN 公开加载以引导 SPA，API/下载/管理接口仍强制 Token。
- 静态 Web：SPA fallback、安全响应头/CSP、敏感路径 404；`GET /api/v1/security/lan/status|token` 与 `POST /token/rotate` 仅本机管理。
- Web `HttpAqbClient` 附带浏览器保存的 Bearer Token；设置页提供 LAN 状态、Token 查看/轮换与客户端 Token 保存/清除。

### 2.8 优雅关闭、维护模式与门控（Tasks 11–12）

- `AppRuntime` 持有 watch 关闭通道、共享 maintenance 标志与 Database；worker/sweeper/backup scheduler 均支持 `run_with_shutdown`，停止领取并等待当前任务完成。
- server 在 SIGINT/SIGTERM 或恢复准备成功后优雅关闭：停止接收请求、关闭 SSE、等待后台任务、关闭 SQLite；Tauri 在窗口退出时停止后台任务并关闭 SQLite。
- 维护模式下 HTTP 写请求（除恢复准备）返回 503 `maintenance`，Tauri 写命令返回 `maintenance`；BackupService 创建/删除与 worker/scheduler/sweeper 停止写/领取；统计与导出下载等可能隐式写库的 GET 同样受 gate 保护。
- Tauri 所有 mutation helper 使用共享 write guard（获取后复查 maintenance），备份命令只做维护检查并把 exclusive 留给 BackupService；读命令不加门控。
- Web 设置页提供只读运行状态、统一设置编辑/保存/审计与 LAN 控制；备份/任务页将 503 维护错误映射为清晰提示。

### 2.9 Task 12：验证、独立审查与收尾

- 全量门禁通过：Rust 359、Web 194（32 文件）、fmt/clippy/lint/typecheck/build/OpenAPI diff。
- 真实 HTTP smoke 13 项（见 §6.4）。桌面 Xvfb 下完成备份创建、窗口关闭退出与 6 张 Phase 6 截图。
- 独立 fresh reviewer 审查整分支，发现 3 Critical + 6 Important + 4 Minor；Critical/Important 全部修复并补回归测试，详见 §6.7。
- 本报告、README 状态与截图收尾。

---

## 3. 新增文件

- 数据库：`migrations/20270101000007_phase6_integration.sql`。
- Application：`crates/aqb-application/src/{backup,settings,transfers,ops}.rs`。
- Infrastructure：`crates/aqb-infrastructure/src/{restore,runtime_lock,repositories/export_files,content/transfer_jobs,content/transfers}.rs` 及仓储/路径扩展。
- Security：`crates/aqb-security/src/{cidr,origin,rate_limit,token}.rs` 与测试。
- API：`crates/aqb-api/src/{backups,settings,transfers,security,sse,web}.rs`、`examples/export_openapi.rs` 与 Phase 6 测试。
- Tauri：`commands_backups.rs`、`commands_settings.rs`、`commands_transfers.rs` 与 `tests/phase6_commands.rs`、`tests/phase6_transfers.rs`。
- Web：`contracts/{backups,security,transfers,settings}.ts`、`job-stream.ts`、`auth-token.ts`、`use-job-subscription.ts`、`backups-page.tsx`、`unified-settings-card.tsx`、`lan-security-card.tsx`、`question-transfer-panel.tsx`、`generated/openapi.d.ts` 及相关测试。
- 文档与证据：`docs/openapi-next.json`、`docs/screenshots/phase6-*.png`（6 张）、本报告。

## 4. 修改文件

- `crates/aqb-application/src/lib.rs`：Application 注入 gate/maintenance/shutdown 信号、备份/设置/传输服务。
- `crates/aqb-infrastructure/src/{bootstrap,lib,backup,restore,repositories/jobs,repositories/settings,repositories/backups,content/...}`：runtime 组装、Migration 7 适配、备份/恢复状态机、SSE 事件/导出仓储与设置审计。
- `crates/aqb-api/src/{lib,security,backups,settings,transfers,jobs,learning,documents,...}`：安全中间件、设置/备份/传输/SSE 路由、OpenAPI 合并、API state 关闭通道。
- `crates/aqb-jobs/src/worker.rs`：gate/maintenance/shutdown、reclaim 门控与任务结束等待。
- `crates/aqb-security/src/{lib,origin}`：Host/Origin 校验与导出。
- `apps/server/src/main.rs`：实例锁先于恢复与 Token 初始化、security/static web 接线、优雅关闭与恢复后自动关闭、参数/测试。
- `apps/desktop/src-tauri/src/{lib,commands*.rs}`：DesktopBackground 生命周期、写门控、设置/备份/传输命令注册与运行模式。
- Web：设置页、备份页、任务列表/详情、题目导入导出面板、HTTP/Tauri/Mock 客户端与 OpenAPI 契约。
- `NEXT_README.md`：Phase 6 状态、接口、安全边界与已知限制。

## 5. 核心架构变化

- **恢复安全边界**：数据根实例锁先于 pending restore 与 Token 初始化；恢复先进入维护模式、请求取消运行中任务并在上限内等待静默，超时返回 409 且无副作用；只有静默后才创建 pre_restore 与 staging。
- **一致快照与启动对账**：备份在 exclusive gate 下完成 DB/文件快照并校验大小/SHA；恢复使用 journal/staging/外部历史，启动完成或回滚；主密钥只记录指纹，不进入归档。
- **共享门控**：HTTP/Tauri 写操作、worker、备份、sweeper 与可能隐式写库的 GET 共用 `OperationGate`/maintenance；恢复准备后 server 自动优雅关闭，SSE 随关闭通道结束。
- **事件与契约**：持久 job 事件是 SSE 权威来源；客户端支持 Last-Event-ID、快照与恢复后游标重置；OpenAPI 由代码生成并由测试防止漂移。
- **LAN fail-closed**：默认回环；LAN 需显式开关 + Token + CIDR + Origin；回环 Host 防 DNS rebinding；静态资源公开但 API/管理接口保护；Token 不进日志/错误。
- **异步传输**：导入/导出使用持久 job 与受控文件区域，结果不含路径；部分成功与失败原因对 Web 可见。

## 6. 执行的测试与验证

### 6.1 Rust 门禁

```bash
cargo fmt --all -- --check
CARGO_NET_OFFLINE=true cargo clippy --workspace --all-targets --offline -- -D warnings
CARGO_NET_OFFLINE=true cargo test --workspace --offline
```

结果：全部通过，**359 passed / 0 failed / 0 ignored**（79 个测试结果块）。

### 6.2 Web 门禁

```bash
pnpm --dir apps/web lint
pnpm --dir apps/web typecheck
pnpm --dir apps/web test
pnpm --dir apps/web run openapi:check
pnpm --dir apps/web build
```

结果：lint/typecheck 通过；**194 passed / 32 files**；OpenAPI TypeScript diff 通过；build 成功。

### 6.3 OpenAPI 与契约

- `cargo run -p aqb-api --example export_openapi -- docs/openapi-next.json` 与 `pnpm --dir apps/web run openapi:generate` 生成物已提交并与测试比对一致。
- 当前文档 112 条路径、233 个 component schema；路由扫描测试确认每个 `.route(...)` 有 `#[utoipa::path]` 注解。

### 6.4 真实 HTTP smoke（隔离数据根）

脚本 `/tmp/phase6_http_smoke.py`（临时目录，不修改仓库）对真实 `aqb-server` 进程执行，13 项全部通过：

1. health/info envelope。
2. 统一设置读取、版本更新、审计记录与 409 乐观并发冲突。
3. SSE 快照、终态关闭与 `Last-Event-ID` 重放。
4. 异步导入 job 部分成功（1 成功/1 行失败）与题目写入。
5. 异步导出 job、下载/列表/删除与路径脱敏。
6. 备份创建/列表/详情/下载/删除与路径脱敏。
7. 恢复准备触发 server 自动优雅关闭。
8. SIGTERM 优雅关闭后 SQLite `integrity_check=ok`、`foreign_key_check` 为空。
9. 重启完成恢复并还原备份时刻的设置、题库与题目（备份后的写入被丢弃）。
10. 回环伪造 Host/Origin 被 403 拒绝且不泄露 LAN Token。
11. LAN 真实地址访问：无 Token 401、Token 200、非法 Origin 403、本地管理接口仅本机、静态 SPA 可加载。
12. 文件 Token 轮换后旧 Token 立即失效、新 Token 生效、文件仍为 0600。
13. 安全日志记录拒绝原因且服务日志/安全日志不含任何 Token。

补充说明：`restore_prepare` 响应后 server 自动关闭，因此真实进程流程不再在关闭前继续压测 503；维护模式 503 由 API/Tauri/路由集成测试覆盖。

### 6.5 桌面端构建与 Xvfb 验证

- `CARGO_NET_OFFLINE=true pnpm --dir apps/desktop exec tauri build --debug --no-bundle` 成功，内嵌当前 Web 构建产物。
- Xvfb + openbox + D-Bus 隔离 `XDG_DATA_HOME` 启动桌面端，使用真实数据根（含题库、导入/导出 job 与备份），完成：
  - 任务页、备份页、备份恢复二次确认、设置页只读状态/统一设置/审计/LAN 卡片截图；
  - 通过 UI 创建备份（`desktop-ui-smoke`），Tauri backup 命令与 `BackupFilter` 部分字段反序列化验证；
  - 通过窗口关闭触发 `RunEvent::Exit`，后台任务停止、SQLite 关闭，进程正常退出；
  - SQLite `integrity_check=ok`、`foreign_key_check` 为空。
- 最终截图 6 张见 [docs/screenshots/phase6-backups.png](screenshots/phase6-backups.png)、[phase6-backups-restore-confirm.png](screenshots/phase6-backups-restore-confirm.png)、[phase6-jobs.png](screenshots/phase6-jobs.png)、[phase6-settings.png](screenshots/phase6-settings.png)、[phase6-settings-unified.png](screenshots/phase6-settings-unified.png)、[phase6-settings-lan.png](screenshots/phase6-settings-lan.png)。

### 6.6 离线与边界

- 所有 Rust 构建/测试使用 `CARGO_NET_OFFLINE=true`；Web 构建使用本地依赖；真实 HTTP smoke 只访问回环与本机私网地址，无外部网络依赖。
- 桌面端不运行本地 HTTP；LAN Token 管理在桌面端明确显示不可用；LAN 实机行为由 HTTP 安全测试与真实 server 验证。
- Windows/macOS 本机未实测；便携打包属于 Phase 7。

### 6.7 独立审查与修复

fresh reviewer 审查整分支（含未提交验证修复）发现：

- **Critical C1**：pending restore 在数据根实例锁之前执行，第二进程可在首进程持锁时替换数据库。
  - 修复：`bootstrap_runtime_with_runtime_info` 先获取 `DataRootLock`，再执行 `complete_pending_restore`；server 将 LAN Token 初始化移到 runtime 锁之后。新增锁持有期间 restore 不执行的测试与真实重启验证。
- **Critical C2**：回环请求用不可信 `Host` 与 `Origin` 相等绕过同源校验，可读取本机 LAN Token。
  - 修复：新增 Host 解析/回环/允许来源 host 校验；回环请求严格校验 Host，本地管理路径额外要求回环 Host；Origin 不再单独信任 Host。新增伪造 Host/Origin 测试与真实 HTTP 验证。
- **Critical C3**：活跃 SSE 连接使 SIGTERM 优雅关闭永不完成。
  - 修复：ApiState 持有关闭通道，SSE 流监听关闭信号；server 测试启动真实 TCP + 活跃 SSE 并触发关闭，断言约 3 秒内退出；新增恢复准备后自动关闭验证。
- **Important I1**：环境/CLI 显式 Token 轮换后重启被旧环境变量覆盖。
  - 修复：显式 Token 不绑定文件且 `token_rotatable=false`，旋转返回不可用；新增 server/API 测试。
- **Important I2**：LAN 浏览器无法加载受 Token 保护的 SPA，且状态接口被本机限制时 Token 输入框不可见。
  - 修复：静态非 `/api` GET/HEAD 免 Token 以引导 SPA，API/下载/管理仍保护；Web Token 输入区始终渲染并保存后刷新查询；新增 API 与 UI 测试。
- **Important I3**：恢复等待写操作无上限、未请求取消任务。
  - 修复：维护模式下请求取消运行中 job；exclusive gate 等待增加可配置超时（默认 30 秒），超时返回 409 且不创建 pre_restore/清理维护标志；新增超时与取消请求测试。
- **Important I4**：跨安装 AI Key 重录警告在目标已有 master.key 时几乎不触发。
  - 修复：manifest 记录源 master.key SHA-256 指纹；恢复比较指纹，不同/缺失/旧归档无指纹且含密文时告警；新增同密钥/不同密钥/旧归档测试。
- **Important I5**：sweeper、worker reclaim、统计 GET 缓存、导出下载缺失清理等路径绕过 gate/maintenance。
  - 修复：sweeper 与 worker reclaim 使用 `try_shared` 并复查 maintenance；统计 GET 与导出下载在中间件中按 gated read 使用共享 gate/维护检查；新增 worker reclaim 与 API gated read 测试。
- **Important I6**：恢复旧库后旧客户端 `Last-Event-ID` 大于新库最大事件 id，SSE 永久收不到终态。
  - 修复：大于当前最大事件 id 的游标强制走新快照并重置游标；新增 SSE 测试。
- **Minor**：
  - M1（恢复准备后 server 不自动关闭）：已修复（server 响应后自动优雅关闭并验证）。
  - M2（导入输入在重试耗尽/取消时清理）：已补充重试耗尽时清理；pending 取消仍依赖启动对账，列为已知限制。
  - M3（README 过度声明）：以本报告与修复后 README 为准。
  - M4（生成 TS `BackupFilter` 字段仍显示必填）：保留为生成类型与手写可选客户端契约的已知差异；运行时与手写契约均接受部分字段。

此外 Task 12 验证过程中发现并修复：Tauri 备份列表因 `BackupFilter` 缺少默认值在部分筛选下反序列化失败；桌面运行模式此前显示通用 `application`，现为 `desktop`。

## 7. 测试结果

| 范围 | 命令 | 结果 |
| --- | --- | --- |
| Rust 格式 | `cargo fmt --all -- --check` | 通过 |
| Rust lint | `cargo clippy --workspace --all-targets --offline -- -D warnings` | 通过 |
| Rust 全量测试 | `cargo test --workspace --offline` | **359 passed / 0 failed** |
| Web lint/typecheck | `pnpm --dir apps/web lint && typecheck` | 通过 |
| Web 测试 | `pnpm --dir apps/web test` | **194 passed / 32 files** |
| OpenAPI/TS 校验 | `pnpm --dir apps/web run openapi:check` | 通过 |
| Web 构建 | `pnpm --dir apps/web build` | 通过 |
| Tauri debug no-bundle | `pnpm --dir apps/desktop exec tauri build --debug --no-bundle` | 通过 |
| 真实 HTTP smoke | `/tmp/phase6_http_smoke.py` | **13/13 checks passed** |
| 桌面 Xvfb 流程 | Xvfb + openbox + D-Bus 隔离启动/备份创建/窗口关闭 | 通过，SQLite 完整性/外键检查通过 |
| 独立审查 | fresh reviewer 整分支审查 | 3 Critical + 6 Important + 4 Minor；Critical/Important 已修复并回归 |

Phase 6 新增专项测试文件包括：`crates/aqb-api/tests/phase6_{security,settings_api,backup_api,sse,transfer_api,openapi}.rs`、`crates/aqb-infrastructure/tests/phase6_{core,settings,backup,job_events,transfers}.rs`、`crates/aqb-security/tests/phase6_security.rs`、`apps/desktop/src-tauri/tests/phase6_{commands,transfers}.rs` 与 Web 的 `phase6`/job-stream/设置/备份/客户端测试。

## 8. 未完成任务

Phase 6 范围内无未完成任务。后续阶段（未开始）：

- **Task 13**：便携运行配置、Linux 实际构建与实测（`release/` 脚本、`portable.flag`/数据根/引擎路径、1.0.0 版本、Linux tar.gz 与 SHA256SUMS、离线/部署/用户/安全/备份文档、Xvfb 截图）。
- **Task 14**：Windows 便携构建脚本与 CI（明确本机未实测）、许可证清单与发布文档。
- **Task 15**：Phase 7 报告、README/计划/设计状态更新与最终 fresh reviewer 审查。

不包含：Windows/Linux 安装器、macOS、自动更新、公网/多用户/RBAC、旧数据迁移、真实外部 AI 凭据验收。

## 9. 已知问题

1. **平台覆盖**：Linux 已真实构建/运行/验证；Windows/macOS 未实测，Windows 便携包需后续 CI（Task 14）。
2. **备份加密**：备份归档未加密；`secrets/master.key` 不进入归档，manifest 仅含指纹；不同主密钥恢复会提示重新录入 AI Key。
3. **LAN Token 模型**：每实例静态 Bearer Token，无配对码/设备管理 UI；环境/CLI 显式 Token 固定不可轮换；文件 Token 可轮换。静态 Web 资源公开以便 LAN 浏览器引导，API/下载/管理接口仍受 Token 保护。
4. **恢复流程**：server 在恢复准备响应后自动优雅关闭，桌面端需重启应用完成替换；运行中任务取消为协作式，超过等待上限返回 409；pending 导入任务取消后的输入文件清理依赖下次启动对账（重试耗尽已即时清理）。
5. **设置/统计隐式写**：统计 GET 在缓存过期时会修缓存、导出下载在文件缺失时会标记删除，因此两者在备份 exclusive/maintenance 期间返回 503；其余纯读接口保持可用。
6. **生成类型**：OpenAPI 生成的 TypeScript `BackupFilter` 仍将字段标为必填（运行时与 Web 手写 `contracts/backups.ts` 可选契约接受部分字段）；若未来直接用生成类型作为请求体需单独处理。
7. **UI 文案遗留**：页面框架/仪表盘仍有 Phase 4/5 的阶段标签（导航与功能已完整），属非功能性文案债务，后续阶段可统一清理。
8. **Windows/macOS 与打包**：尚无便携包、许可证清单与跨平台构建产物；不在 Phase 6 验收范围。

## 10. 下一阶段计划

按 [PHASE_6_7_PLAN.md](PHASE_6_7_PLAN.md) 进入 Phase 7：

1. Task 13：实现便携数据根与 `AQB_NEXT_DATA_DIR`/`portable.flag`/引擎路径优先级；提升版本到 `1.0.0`；编写并执行 Linux 便携构建/验证脚本；生成 tar.gz、SHA256SUMS 与离线/部署/用户/安全/备份文档；完成 Linux 便携 E2E 与截图。
2. Task 14：编写 Windows PowerShell 构建脚本与 CI workflow；生成许可证清单与发布说明，明确本机未实测 Windows。
3. Task 15：全量门禁、Phase 7 报告、README/计划/设计状态更新与最终 fresh reviewer 审查。
4. 最终由用户确认后合并；本阶段不自动 push/merge。
