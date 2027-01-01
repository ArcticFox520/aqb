# Phase 6 集成与 Phase 7 Windows/Linux 便携版实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use subagent-driven-development or executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 完成 Phase 5 收尾、Phase 6 桌面/服务器完整集成，并交付 Windows/Linux 便携版发布能力与文档。

**Architecture:** 保持 Rust Modular Monolith + Axum + Tauri 2 + React 共享 Application。Phase 6 在既有 SQLite/Job/Application 上增加 append-only job events、统一设置审计、可恢复备份、LAN 安全中间件、OpenAPI 生成与异步导入导出；Phase 7 仅打包便携版，不在用户机器上安装或写系统目录除用户数据目录外内容。

**Tech Stack:** Rust 1.101 / SQLx SQLite / Axum 0.8 / Tauri 2.13 / React 19 / TypeScript / Vite / TanStack Query / Recharts / utoipa / openapi-typescript / Tokio / GitHub Actions。便携包使用 Tauri `--no-bundle` 与 `tar.gz`/`zip`。

**Spec:** [docs/PHASE_6_7_DESIGN.md](PHASE_6_7_DESIGN.md)

## Global Constraints

- 旧 `backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/`、旧 README/旧 docs 不修改、不删除；`AGENT_EXECUTION.md` 保持未跟踪且不修改。
- 不自动 push/merge；`main` 合并等待用户明确确认。
- Migration 只增不改；Phase 6 新增 Migration 7，不重建既有表。
- 默认只监听回环；LAN 必须显式开启并带 Bearer Token；Token/密钥/路径/prompt/图片 data URL 不进入日志、错误、任务结果、备份。
- 备份恢复跨重启执行；恢复前必须 pre_restore；失败可回滚；不能在有写任务时替换 DB。
- 正式业务规则仍在 Domain/Application；API/Tauri 只做薄适配；页面不直接调用 fetch/invoke。
- Windows/Linux 只交付便携版（zip/tar.gz），不制作安装器；macOS 不在范围；Windows 真实构建由 CI，本环境不伪造实测。
- 旧代码归档不执行；新脚本/文档只放新路径（`release/`、新 `docs/` 文件）。
- 测试使用隔离 `/tmp` 数据根；所有时间/统计/备份/测试不得污染用户真实数据目录。

## Review Focus

1. **恢复失败/回滚**：恢复在任意阶段崩溃、取消或文件缺失时，旧数据必须完整保留并可再次启动，不能半恢复。
2. **备份一致性**：备份期间写请求/OCR/AI 任务不得产生 DB 引用缺失文件或文件与 DB 不对应的归档。
3. **SSE 重连与重复**：Last-Event-ID 重放不丢事件、不重复产生副作用、终态后关闭；DB 仍是权威。
4. **LAN fail-closed**：默认回环不被破坏；非回环无 Token/Origin 不匹配/CIDR 拒绝/限流必须拒绝，Token 不出现在任何响应日志或错误中。
5. **便携数据隔离**：桌面/服务器各自数据根、单实例锁；删除便携目录不误删默认用户数据；Windows 未实测必须明确标注。

---

### Task 1: Phase 5 Task 18 收尾与报告

**Files:**
- Create: `docs/PHASE_5_REPORT.md`
- Create: `docs/screenshots/phase5-*.png`
- Modify: `docs/PHASE_5_PLAN.md` (状态/完成记录，按既有项目文档约定)

**Interfaces:**
- Consumes: Phase 5 已实现服务与页面、`aqb-infrastructure/tests/phase5_*`、`docs/PHASE_5_DESIGN.md`
- Produces: Phase 5 完成证据与十节报告；后续 Phase 6 基线

- [ ] **Step 1: 跑完整 Phase 5 门禁**

Run: `CARGO_NET_OFFLINE=true cargo test --workspace --offline`、`pnpm --dir apps/web test`、`pnpm --dir apps/web build`、`cargo fmt --all -- --check`
Expected: 全部通过，记录结果到 `docs/PHASE_5_REPORT.md`。

- [ ] **Step 2: 真实 Poppler/Tesseract + 假 AI HTTP 端到端**

Run: 使用隔离 `/tmp` 数据根启动 `aqb-server`；用本地假 OpenAI-compatible 服务验证文本评分、视觉识别、图片评分、usage、失败/取消；用真实 `pdftoppm`/`tesseract` 验证答案图片上传/OCR/识别确认；记录测试脚本与输出摘要（不把临时日志/密钥/path 写入报告）。

- [ ] **Step 3: Tauri Xvfb 截图**

Run: 在 Linux Xvfb + openbox + D-Bus 下使用隔离数据启动 Tauri，截取 Phase 5 页面（练习/会话/阅卷/错题/收藏/复习/考试/统计/设置）到 `docs/screenshots/phase5-*.png`；检查真实数据渲染与导航 ready。

- [ ] **Step 4: 独立审查与报告**

Dispatch fresh reviewer subagent 审查 `phase-5-learning` 整分支；修复阻断问题；写 `docs/PHASE_5_REPORT.md`（按 AGENT §18 十节：目标、实施、测试、验收、偏差/简化、遗留、风险、迁移/兼容、文件清单、结论）。

- [ ] **Step 5: Commit**

```bash
git add docs/PHASE_5_REPORT.md docs/screenshots/phase5-*.png docs/PHASE_5_PLAN.md
git commit -m "docs: complete phase 5 verification report"
```

---

### Task 2: Migration 7、数据根实例锁与 OperationGate

**Files:**
- Create: `migrations/20270101000007_phase6_integration.sql`
- Create: `crates/aqb-application/src/ops.rs`
- Create: `crates/aqb-infrastructure/src/runtime_lock.rs`
- Modify: `crates/aqb-infrastructure/src/lib.rs`、`crates/aqb-infrastructure/src/bootstrap.rs`、`crates/aqb-application/src/lib.rs`
- Modify: `crates/aqb-application/Cargo.toml`（tokio `sync` feature）
- Test: `crates/aqb-infrastructure/tests/phase6_core.rs`

**Interfaces:**
- Produces:
  - `OperationGate::try_shared() -> Option<OwnedRwLockReadGuard<()>>`、`acquire_shared(self) -> impl Future<Output=OwnedRwLockReadGuard<()>>`、`acquire_exclusive(self) -> impl Future<Output=OwnedRwLockWriteGuard<()>>`
  - `DataRootLock::acquire(&DataPaths) -> Result<DataRootLock, StorageError>`（内部 `std::fs::File::try_lock`，Drop 释放；错误码/消息稳定）
  - `Application::gate() -> &OperationGate`
  - Migration 7 三表：`job_events`、`settings_audit`、`export_files`（append-only 触发器）
  - `AppRuntime` 持有 `DataRootLock` 与 `OperationGate`

- [ ] **Step 1: Write failing migration/lock tests**

`phase6_core.rs` 断言：迁移后三表存在、`job_events` UPDATE/DELETE 触发器拒绝、同数据根第二次 `DataRootLock::acquire` 失败、不同数据根可同时锁、OperationGate 共享/排他互斥且 drop 后释放。

- [ ] **Step 2: Run migration/lock tests fail**

Run: `CARGO_NET_OFFLINE=true cargo test -p aqb-infrastructure --test phase6_core --offline`
Expected: 编译/测试失败（缺少迁移/类型）。

- [ ] **Step 3: 实现 Migration 7 与锁/门控**

Migration SQL 按设计 4.1；`Ops` 类型放 application，文件锁放 infrastructure；`build_application` 打开 DB 前获取 `DataRootLock`，并在 runtime 中保持。HTTP/Tauri 写请求接入 shared permit 留到 Task 10/11 的入口适配，但本任务先提供类型与测试。

- [ ] **Step 4: Run pass 并提交**

Run: `cargo test -p aqb-infrastructure --test phase6_core`、`cargo test --workspace`
Expected: PASS。

```bash
git add migrations/20270101000007_phase6_integration.sql crates/aqb-application/src/ops.rs crates/aqb-infrastructure/src/runtime_lock.rs crates/aqb-infrastructure/src/lib.rs crates/aqb-infrastructure/src/bootstrap.rs crates/aqb-application/src/lib.rs crates/aqb-application/Cargo.toml crates/aqb-infrastructure/tests/phase6_core.rs Cargo.lock
git commit -m "feat: add phase 6 migration and runtime gate"
```

---

### Task 3: 统一设置服务、白名单与审计

**Files:**
- Create: `crates/aqb-application/src/settings.rs`（或 `settings/{mod,dto,service}.rs`）
- Create: `crates/aqb-infrastructure/src/settings.rs`（或扩展 `repositories/settings.rs` + 审计实现）
- Modify: `crates/aqb-application/src/lib.rs`、`crates/aqb-application/src/repositories.rs`、`crates/aqb-infrastructure/src/bootstrap.rs`、`crates/aqb-api/src/lib.rs`、`crates/aqb-api/src/ai.rs`、`crates/aqb-application/src/generation/service.rs`、`crates/aqb-application/src/document/service.rs`
- Test: `crates/aqb-infrastructure/tests/phase6_settings.rs`、`crates/aqb-api/tests/phase6_settings_api.rs`

**Interfaces:**
- Produces:
  - `SettingsService::{list, update_one, update_batch, audit_list, learning_settings_view}`
  - `SettingEntry { key, value, category, description, version, updated_at }`
  - `UpdateSettingRequest { value: Value, expected_version: i64 }`
  - `SettingsAuditEntry { id, setting_key, old_value, new_value, actor, version, created_at }`
  - API：`GET /api/v1/settings`、`PUT /api/v1/settings/{key}`、`PUT /api/v1/settings`、`GET /api/v1/settings/audit`；保留 `/settings/learning` 兼容
  - `SettingsRepository::upsert_audited(... actor)`（AiService/统一设置服务使用）

- [ ] **Step 1: Write failing tests**

断言白名单校验：未知键 422、只读 SM-2 拒绝、阈值边界、时区非法拒绝、版本冲突 409；审计记录 old/new/actor/version；`stats.timezone`/`stats.subjective_correct_ratio` 变更触发 `learning_stats_state` 更新；`generation.default_*` 被生成默认值读取、`document.ocr_languages` 被解析默认值读取；AI 绑定变更生成审计记录。

- [ ] **Step 2: Run fail**

Run: `CARGO_NET_OFFLINE=true cargo test -p aqb-infrastructure --test phase6_settings --offline`

- [ ] **Step 3: Implement SettingsService / audit / generation & OCR readers / routes**

按设计 4.2 白名单与校验；事务内递增 version、写审计、触发统计重建；`GET /settings` 返回设置 + 只读 SM-2/统计状态/migration 版本；Tauri 命令 `settings_get/settings_update/settings_audit` 及原 learning 设置命令保留兼容。Access actor：HTTP `"http"`、Tauri `"desktop"`、内部 `"ai-service"` 等安全字符串。

- [ ] **Step 4: Run pass + web/types?**

Run: 定向测试通过，`cargo test --workspace` 通过。

- [ ] **Step 5: Commit**

```bash
git add crates/aqb-application/src/settings* crates/aqb-infrastructure/src/settings* crates/aqb-application/src/repositories.rs crates/aqb-application/src/generation/service.rs crates/aqb-application/src/document/service.rs crates/aqb-api/src crates/aqb-infrastructure/src/bootstrap.rs crates/aqb-infrastructure/tests/phase6_settings.rs crates/aqb-api/tests/phase6_settings_api.rs Cargo.lock
git commit -m "feat: add unified settings and audit"
```

---

### Task 4: 备份扩展、恢复状态机、对账与调度

**Files:**
- Create/modify: `crates/aqb-application/src/backup.rs`（DTO/端口/服务）
- Create: `crates/aqb-infrastructure/src/backup.rs`（扩展 archive/manifest/restore/reconcile/scheduler）
- Create: `crates/aqb-infrastructure/src/restore.rs`（或独立 restore coordinator）
- Modify: `crates/aqb-infrastructure/src/paths.rs`（imports_dir 等）、`crates/aqb-infrastructure/src/repositories/backups.rs`、`crates/aqb-infrastructure/src/bootstrap.rs`
- Test: `crates/aqb-infrastructure/tests/phase6_backup.rs`

**Interfaces:**
- Produces:
  - `BackupService::{list, get, create, delete, restore_prepare, restore_status, complete_pending_restore}`
  - `BackupView`（不含路径）、`RestoreStatus { phase, backup_id, pre_restore_backup_id, restart_required, warnings, error }`
  - manifest optional `backup_id/backup_type/included_areas/excluded_areas`
  - `BackupScheduler::run_with_shutdown`
  - `DATAPaths` 新增 `imports_dir`（如迁移需要）
  - `OperationGate` 在备份/恢复服务内使用 exclusive

- [ ] **Step 1: Write failing tests**

`phase6_backup.rs` 覆盖：包含 config/answers/pages 的归档与 manifest；排除 secrets/backups/logs/exports；解压上限与路径穿越/符号链接拒绝；备份写入门控阻塞写请求（另一个任务尝试写返回 503 或等待）；创建 pre_restore；恢复各阶段失败回滚；旧 v1 归档区域保留语义；重启前 `restore_prepare` 返回 restart_required、重启 `complete_pending_restore` 替换并验证；启动对账修复 pending/running、孤儿归档、缺失 export/import 文件；retention/自动调度；审计跨恢复合并；master.key 保留与 AI key 重录 warning。

- [ ] **Step 2: Run fail**

Run: `CARGO_NET_OFFLINE=true cargo test -p aqb-infrastructure --test phase6_backup --offline`

- [ ] **Step 3: Implement archive/manifest/restore/reconcile/scheduler**

按设计 4.3：`std::fs::File::try_lock` 使用 `.instance.lock`/`.maintenance.lock`；journal JSON 与 `logs/restore.jsonl`；pre_restore 用 BackupService；staging 校验/迁移；恢复前捕获/恢复后合并 settings_audit；文件替换仅 contained areas；清 WAL/SHM；启动前钩子在 bootstrap 打开 DB 前调用 `complete_pending_restore`；`portable.flag`/`AQB_NEXT_DATA_DIR` 数据根逻辑在 desktop/server 入口（Task 13 也需对齐）。

- [ ] **Step 4: Run pass + regression**

Run: `cargo test -p aqb-infrastructure --test phase6_backup`、`cargo test --workspace`。

- [ ] **Step 5: Commit**

```bash
git add crates/aqb-application/src/backup.rs crates/aqb-infrastructure/src/backup.rs crates/aqb-infrastructure/src/restore.rs crates/aqb-infrastructure/src/paths.rs crates/aqb-infrastructure/src/repositories/backups.rs crates/aqb-infrastructure/src/bootstrap.rs crates/aqb-infrastructure/tests/phase6_backup.rs Cargo.lock
git commit -m "feat: add backup restore and reconciliation"
```

---

### Task 5: 备份 API、Tauri 命令与 Web 页面

**Files:**
- Create: `crates/aqb-api/src/backups.rs`
- Create: `apps/desktop/src-tauri/src/commands_backups.rs`
- Create: `apps/web/src/lib/contracts/backups.ts`
- Create: `apps/web/src/features/backups/backups-page.tsx`
- Modify: `crates/aqb-api/src/lib.rs`、`apps/desktop/src-tauri/src/lib.rs`、`apps/web/src/lib/api-contract.ts`、`apps/web/src/lib/http-client.ts`、`apps/web/src/lib/tauri-client.ts`、`apps/web/src/test/mock-client.ts`、`apps/web/src/app/App.tsx`、`apps/web/src/components/layout/nav-config.ts`
- Test: `crates/aqb-api/tests/phase6_backup_api.rs`、`apps/desktop/src-tauri/tests/phase6_commands.rs`、`apps/web/src/features/backups/backups-page.test.tsx`

**Interfaces:**
- Consumes: Task 4 `BackupService`, Task 3 settings
- Produces: 设计 4.3 的备份/恢复 API/Tauri/Web 页面；`AqbClient.backups`；导航 `backups` ready。

- [ ] **Step 1: Write failing API/client/page tests**

覆盖备份列表/创建/下载/删除/恢复、`restart_required` 提示、错误 data、无路径/密钥泄露、幂等创建（可选 note）、Tauri 命令参数、页面加载/创建/删除/恢复确认。

- [ ] **Step 2: Run fail + implement (thin adapters)** 按既有 API/Tauri/Web 模式接线；恢复按钮二次确认并展示重启提示。
- [ ] **Step 3: Run pass**：Rust API/Tauri 测试、web 定向测试、`cargo test --workspace`、`pnpm --dir apps/web test`、`pnpm --dir apps/web build`。
- [ ] **Step 4: Commit** `feat: expose backup management and restore`.

---

### Task 6: job_events 与 SSE 端点

**Files:**
- Create: `crates/aqb-api/src/sse.rs`（或 jobs.rs 内实现）
- Modify: `crates/aqb-application/src/repositories.rs`、`crates/aqb-infrastructure/src/repositories/jobs.rs`、`crates/aqb-application/src/jobs.rs`、`crates/aqb-api/src/jobs.rs`、`crates/aqb-api/src/lib.rs`
- Test: `crates/aqb-infrastructure/tests/phase6_job_events.rs`、`crates/aqb-api/tests/phase6_sse.rs`

**Interfaces:**
- Produces:
  - `JobEvent { id: i64, job_id, event_type, payload: Value, created_at }`
  - `JobRepository::list_job_events(job_id, after_id, limit)`
  - SSE `GET /api/v1/jobs/{id}/events`，支持 `Last-Event-ID`/`last_event_id`、`snapshot`、心跳、终态关闭
  - 所有 job 状态/进度/log 事务写入事件

- [ ] **Step 1: Write failing tests**

断言 claim/progress/log/complete/fail/cancel/reclaim 均原子写事件；事件顺序单调；SSE 快照、Last-Event-ID 重放、非法 id 400/未知 job 404、终态关闭与心跳；事件 payload 不含路径/密钥。

- [ ] **Step 2: Implement 事务事件写入与 SSE handler**

按设计 4.4；流读取查事件表并轮询，不依赖内存广播；在终态发送事件后结束；鉴权中间件会覆盖新路由。

- [ ] **Step 3: Run pass + commit** `feat: add durable job events and SSE stream`.

---

### Task 7: SSE 客户端订阅与 Web 接入

**Files:**
- Create: `apps/web/src/lib/job-stream.ts`、`apps/web/src/features/jobs/use-job-subscription.ts`
- Modify: `apps/web/src/lib/api-contract.ts`、`apps/web/src/lib/http-client.ts`、`apps/web/src/lib/tauri-client.ts`、`apps/web/src/features/jobs/jobs-page.tsx`、`apps/web/src/features/ai/generation-detail-page.tsx`、`apps/web/src/features/documents/document-detail-page.tsx`
- Test: `apps/web/src/lib/job-stream.test.ts`、`apps/web/src/features/jobs/job-subscription.test.tsx`

**Interfaces:**
- Produces `AqbClient.jobs.subscribe(id, {lastEventId?, onEvent, signal?})`；HTTP SSE 解析；Tauri 轮询实现。

- [ ] **Step 1: Write failing client/hook tests**（SSE 分块解析、Last-Event-ID、重连、终态停止、401/错误、Tauri 轮询）。
- [ ] **Step 2: Implement** HTTP fetch 流式解析与 Tauri 轮询；页面优先订阅、失败回退轮询，离开页面 abort。
- [ ] **Step 3: Run pass + commit** `feat: subscribe web jobs through SSE`.

---

### Task 8: OpenAPI 生成与 TypeScript 类型校验

**Files:**
- Modify: `crates/aqb-api/Cargo.toml`、`crates/aqb-application/Cargo.toml`、`crates/aqb-api/src/lib.rs`、`crates/aqb-api/src/*`（DTO/handler 注解）
- Create: `crates/aqb-api/examples/export_openapi.rs`
- Create: `docs/openapi-next.json`
- Create: `apps/web/src/lib/generated/openapi.d.ts`
- Modify: `apps/web/package.json`（openapi-typescript 脚本）
- Test: `crates/aqb-api/tests/phase6_openapi.rs`、`apps/web/src/lib/openapi-contract.test.ts`

**Interfaces:**
- Produces: `aqb_api::openapi() -> utoipa::openapi::OpenApi`；`GET /api/v1/openapi.json`；生成 docs/openapi-next.json 与 TS 声明；不修改旧 `docs/openapi.json`。

- [ ] **Step 1: Add schemas/path annotations for all `/api/v1` routes**（含新 settings/backups/sse/exports/security）。
- [ ] **Step 2: Add export example + web generate/check scripts**；生成并提交产物。
- [ ] **Step 3: Tests**：HTTP 路由集合与 OpenAPI paths 匹配、生成 TS 重新生成 diff 为空、关键 DTO 兼容性断言。
- [ ] **Step 4: Run pass + commit** `feat: generate OpenAPI and TypeScript contracts`.

---

### Task 9: 异步导入导出 job、文件存储与页面

**Files:**
- Create: `crates/aqb-application/src/transfers.rs`（DTO/服务/端口）或扩展 content module
- Create: `crates/aqb-infrastructure/src/content/transfer_jobs.rs`
- Modify: `crates/aqb-infrastructure/src/paths.rs`（imports）、`crates/aqb-infrastructure/src/bootstrap.rs`、`crates/aqb-api/src/content/*`、`crates/aqb-api/src/lib.rs`、`apps/desktop/src-tauri/src/commands_learning.rs` 或新 `commands_transfers.rs`、Web contracts/http/tauri/mock/pages
- Test: `crates/aqb-infrastructure/tests/phase6_transfers.rs`、API/Tauri/Web tests

**Interfaces:**
- Produces: `question_import`/`question_export` handlers；`imports_dir`、`export_files` 仓储；`POST /questions/import-jobs`、`POST /questions/export-jobs`、`GET/DELETE /exports*`、下载端点；Tauri 命令；Web 异步导入导出控件。

- [ ] **Step 1: Failing job tests**（成功/部分失败报告、取消、重试、输入文件校验、导出文件记录/SHA256、下载/删除、缺失输入对账；job result 不含路径）。
- [ ] **Step 2: Implement handlers/endpoints/adapters**；保留同步端点兼容。
- [ ] **Step 3: Web UI + tests**（任务进度/轮询或 SSE、下载、错误）。
- [ ] **Step 4: Run pass + commit** `feat: add async question import and export`.

---

### Task 10: LAN 安全、服务器静态 Web 与限流

**Files:**
- Modify: `crates/aqb-infrastructure/src/lib.rs`（ServerConfig）、`crates/aqb-infrastructure/src/bootstrap.rs`
- Create/modify: `crates/aqb-security/src/lib.rs`（token/CIDR/origin/rate limit helpers）
- Create: `crates/aqb-api/src/security.rs` 或 middleware
- Modify: `crates/aqb-api/src/lib.rs`、`apps/server/src/main.rs`（listener ConnectInfo/static web/resolve token）
- Test: `crates/aqb-security/tests/phase6_security.rs`、`crates/aqb-api/tests/phase6_security.rs`

**Interfaces:**
- Produces: `ServerConfig` 新字段；`LanSecurity` middleware（token/CIDR/Origin/rate limit）；`GET/POST /security/lan*`；`AQB_NEXT_WEB_DIR` 静态服务；安全日志 `logs/security.jsonl`；`OperationGate` 在 HTTP middleware（写请求 shared；备份/恢复路由豁免并自取 exclusive）。

- [ ] **Step 1: Failing tests**：默认非回环拒绝；LAN 无 Token 启动拒绝；错误/缺失 Token 401、CIDR 拒绝 403、Origin 拒绝 403、限流 429、回环继续可用、Token 不出现在日志/错误；静态 Web 不泄露数据目录；写请求在 backup/restore gate 下 503/排他；上传限制。
- [ ] **Step 2: Implement config/token/middleware/static/security log**；Token 文件生成/读取/轮换；常量时间比较；本机 Token 端点限制；结构化脱敏日志。
- [ ] **Step 3: Run pass + commit** `feat: add LAN security and server static web`.

---

### Task 11: 优雅关闭、维护模式与 Tauri/Web 门控收口

**Files:**
- Modify: `crates/aqb-jobs/src/worker.rs`（run_with_shutdown + OperationGate）、`crates/aqb-infrastructure/src/bootstrap.rs`（AppRuntime shutdown、scheduler/sweeper stop、maintenance）、`apps/server/src/main.rs`（优雅关闭）、`apps/desktop/src-tauri/src/lib.rs`（退出停后台任务）、`apps/desktop/src-tauri/src/commands*.rs`（写命令 shared gate；备份/恢复命令 exclusive）、Web jobs/备份/设置 UI 状态
- Test: `apps/server/tests/phase6_shutdown.rs` 或 server 单测、`apps/desktop/src-tauri/tests/phase6_commands.rs`

**Interfaces:**
- Consumes: Tasks 2/4/6/10
- Produces: 服务器信号优雅关闭；worker/sweeper/backup scheduler 可停；恢复维护模式与写门控；Tauri 命令门控；新 Tauri commands 注册。

- [ ] **Step 1: Failing tests**（关闭时停止 claim/等待当前任务/释放 DB；备份/恢复期间写请求 503；Tauri 写命令/备份命令行为一致）。
- [ ] **Step 2: Implement shutdown token/门控接线/命令适配/页面状态**。
- [ ] **Step 3: Run pass + commit** `feat: wire graceful shutdown and maintenance gates`.

---

### Task 12: Phase 6 验证、独立审查与报告

**Files:**
- Create: `docs/PHASE_6_REPORT.md`
- Create: `docs/screenshots/phase6-*.png`
- Modify: `NEXT_README.md`（当前状态与已知限制，按既有约定）

- [ ] **Step 1: 全量门禁**：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`pnpm lint/typecheck/test/build`、OpenAPI/TS diff、安全/备份/SSE 集成测试。
- [ ] **Step 2: 真实 HTTP + Web + Tauri 验证**：隔离数据根启动 server，跑完整备份/恢复（含重启）、设置、LAN token、异步导入导出、SSE 断线重连、优雅关闭；Xvfb 截图 Phase 6 页面；无网络核心离线流程。
- [ ] **Step 3: 独立审查整分支**，修复阻断项；写 `docs/PHASE_6_REPORT.md`（十节，明确 Windows/macOS 等未实测边界）。
- [ ] **Step 4: Commit** `docs: complete phase 6 verification report`.

---

### Task 13: 便携运行配置、Linux 构建脚本与实测

**Files:**
- Create: `release/build-linux-portable.sh`、`release/verify-portable.sh`
- Create: `docs/OFFLINE.md`、`docs/DEPLOYMENT.md`、`docs/USER_GUIDE.md`、`docs/SECURITY.md`、`docs/BACKUP_RESTORE.md`
- Modify: `crates/aqb-infrastructure/src/bootstrap.rs` / `apps/desktop/src-tauri/src/lib.rs`（engine 路径与 portable data root）、`Cargo.toml`、`apps/web/package.json`、`apps/desktop/src-tauri/tauri.conf.json`（发布版本提升到 1.0.0）
- Test: `crates/aqb-infrastructure/tests/phase7_portable.rs`、Linux 脚本实跑

**Interfaces:**
- Produces: `AQB_NEXT_TESSERACT_CMD`/`AQB_NEXT_POPPLER_DIR` 解析、`portable.flag` 下 desktop/server 独立数据根、Linux `dist/aqb-next-linux-x86_64.tar.gz`、SHA256SUMS、启动脚本、文档、许可证清单。

- [ ] **Step 1: Failing tests**：`portable.flag` 下 desktop/server 数据根分离；`AQB_NEXT_DATA_DIR` 覆盖；引擎路径解析优先级（env > bundled engines > 默认）；便携数据根不写入系统目录。
- [ ] **Step 2: Implement runtime/engine resolution**；不改旧脚本目录。
- [ ] **Step 3: Build Linux portable**：`release/build-linux-portable.sh`（web build + server release + tauri build --no-bundle；tar.gz + SHA256SUMS）；实际执行并验证包内容/大小、可启动。
- [ ] **Step 4: 发布版本与元数据**：将 workspace/desktop/web 版本提升到 `1.0.0`，更新依赖版本断言/mock，记录升级说明；验证 `cargo test --workspace` 与 Web 测试通过。
- [ ] **Step 5: Run Linux portable E2E**：解包到临时目录，隔离数据根，Xvfb 启动桌面与 server；核心流程、备份创建/恢复/重启、删除便携目录后默认数据保留、便携数据模式保留；截图 `docs/screenshots/phase7-*.png`。
- [ ] **Step 6: Commit** `feat: add linux portable release`.

---

### Task 14: Windows 便携构建配置与 CI（未本机实测说明）

**Files:**
- Create: `release/build-windows-portable.ps1`
- Create: `.github/workflows/release-portable.yml`
- Create: `docs/RELEASE.md`（Windows/Linux 便携包布局、WebView2/VC++/引擎依赖、SHA256、CI、未实测声明）
- Create: `release/licenses/README.md`、许可证文本（按仓库现有 LICENSE 与 Poppler/Tesseract 核对）
- Test: 脚本/CI 语法检查、Linux CI workflow 本地对应脚本检查；不得伪造 Windows 运行结果

**Interfaces:**
- Produces: Windows `aqb-next-windows-x64.zip` CI 工作流（windows-latest）、Linux tar.gz CI；Tauri `--no-bundle`；不生成安装器；Tesseract/Poppler Windows engines 可选/固定下载校验脚本（失败时文档标明外部依赖）。

- [ ] **Step 1: Write Linux/Windows portable CI workflow**：Windows job 构建 web/server/desktop 并 zip；Linux job 运行 build/verify；上传 artifacts + SHA256；workflow_dispatch 支持。
- [ ] **Step 2: 本地验证 Linux job 对应命令**；Windows 脚本做静态检查（`pwsh` 可用时解析/语法）并在报告标注未在 Windows 实机执行。
- [ ] **Step 3: Docs/licenses**。
- [ ] **Step 4: Commit** `build: add portable release workflow`.

---

### Task 15: Phase 7 完成验证、最终审查与报告

**Files:**
- Create: `docs/PHASE_7_REPORT.md`
- Modify: `docs/PHASE_5_DESIGN.md` / `PHASE_6_7_DESIGN.md` 状态为已实现（仅新设计/计划文档；不改旧 docs）
- Modify: `NEXT_README.md` 最终状态
- Final screenshots if needed

**Interfaces:**
- Consumes: Tasks 1–14
- Produces: 最终 gate 结果、Phase 7 报告、Windows 未实测透明记录、最终分支状态。

- [ ] **Step 1: 全量最终门禁**：`cargo fmt --check`、`clippy`、`cargo test --workspace`、web lint/typecheck/test/build、OpenAPI diff、Linux portable build+verify。
- [ ] **Step 2: 独立最终审查整分支**（fresh subagent），修复阻断问题。
- [ ] **Step 3: 写 `docs/PHASE_7_REPORT.md`**（十节，含产物路径/校验和/命令、Linux 实测证据、Windows CI 未实测限制、离线引擎/许可证状态、旧代码未归档说明、风险/遗留）。
- [ ] **Step 4: Commit** `docs: complete phase 7 portable release report`；不自动 push/merge。
