# AQB Next

AQB Next 的 Rust + React 重构实现。旧项目（`backend/`、`frontend/`、`desktop/`、`packaging/`）原样保留，继续作为 Phase 0 审计和业务参考；本文件只描述新实现。

- Phase 0：项目审计与迁移计划
- Phase 1：可运行工程骨架
- Phase 2：数据库与基础设施（本文件当前阶段）
- Phase 3–7：尚未开始

要求：Rust 1.94+（SQLx 0.9.1 的最低版本要求；本地以 Rust 1.101 验证）、Node 24、pnpm 12.23.0。

## Phase 2 已完成

- **数据库基础**：SQLite + SQLx 连接（WAL、外键、5 秒 busy_timeout、`synchronous=NORMAL`）、嵌入迁移、`DataPaths` 隔离目录。
- **Schema**：初始 Migration 建立 33 张业务表及索引/约束，并建立 `submission_status`/`grading_status` 拆分、不可变 `review_events`、错题/复习的 `question_version_id`、保留的 `document_analysis` job kind；第二个 Migration 增加 `backup_records.includes_documents`；第三个 Migration 用触发器强制评分/考试的交叉字段不变量。Migration 目录变化会触发 `aqb-infrastructure` 重新嵌入迁移。
- **Repository**：Domain 实体（`AppSetting`、`Job`、`BackupRecord` 等）、Application 端口（`SettingsRepository`、`JobRepository`、`BackupRepository`）和 SQLx 实现。
  - Settings：get/list/upsert（version 递增）/delete。
  - Jobs：入队、优先级、单条条件 UPDATE 原子领取、完成/失败/取消；运行中取消立即进入终态并隔离晚到结果；支持心跳与过期租约回收（重试递增 attempt，耗尽后失败）。
  - Backups：创建、查询、状态更新、软删除；已删除记录不可再更新。
- **文件存储**：`FileStorage` 按 uploads/documents/pages/exports 分桶，UUID 落盘名、原文件名仅作展示、SHA-256、路径穿越与符号链接逃逸拒绝；写入使用临时文件同步后原子发布。
- **密钥存储**：`SecretStore` 首次生成 `secrets/master.key`（数据根初始化即确保 `secrets/` 目录 Unix 0700、密钥文件 0600；先写临时文件并同步，再原子发布且不覆盖已有密钥；并发首启共用同一完整密钥，已有损坏/截断密钥 fail-closed）；`v1:<base64(nonce+ciphertext)>` 版本化 ChaCha20-Poly1305 令牌，篡改/错误密钥/畸形令牌均失败。
- **启动与隔离**：
  - 服务器启动时创建独立数据根、连接并迁移数据库，`Application` 通过 `StorageHealth` 检查存储；失败时健康返回 `degraded`。
  - Tauri 桌面在 `setup` 中用自己的 app data 目录初始化另一份数据库；桌面仍通过 Commands Direct 调用，不启动 localhost HTTP。
  - HTTP 与 Tauri 的健康契约均为异步，Dashboard 区分正常/降级/错误；Settings 不再在查询失败时永久显示“加载中”。
- **备份基础**：`BackupService` 先使用 SQLite `VACUUM INTO` 生成一致性快照，再写入 `pending → running → succeeded/failed` 记录与 zip 归档；归档含 manifest，可选包含 uploads/documents（保留嵌套目录）并记录每个文件的大小与 SHA-256；`BackupRecord` 记录状态、归档大小、归档哈希与包含范围。重复创建不会覆盖已有归档，记录创建前的失败也会写入 `failed` 记录，不安全归档路径会被拒绝并记录失败。
- **CI/文档**：CI 继续覆盖 Ubuntu/Windows Web 检查、Rust fmt/clippy/test 与 Tauri 无 bundle 构建；新增/更新的文档见 `docs/PHASE_2_REPORT.md`。

Dashboard 与 Settings 仍是仅有的可访问业务页面；其余模块在导航中标记为“未实现”。没有 OCR/AI、练习/阅卷/考试等业务实现。

`MIGRATION_PLAN.md` 中配置文件、设置白名单/审计、恢复状态机/维护锁、通用 outbox、平台 keychain 等路线项在 Phase 2 明确延期，原因与目标阶段见 [docs/PHASE_2_REPORT.md](docs/PHASE_2_REPORT.md) 第 8 节；这些延期需要用户确认。

## 目录

```text
apps/
  server/            Axum 服务器入口（独立数据根 + SQLx 初始化）
  desktop/           Tauri 2 桌面入口（独立 app data + SQLx 初始化）
  web/               React 前端
crates/
  aqb-common/        跨层共享 DTO/错误码/时间戳
  aqb-domain/        领域实体（Settings / Jobs / Backups）
  aqb-application/   Application 与 Repository / StorageHealth 端口
  aqb-infrastructure/配置、DataPaths、SQLite/迁移、Repository、文件、密钥、备份
  aqb-api/           Axum 路由与 DTO
  aqb-security/      绑定策略（当前仅回环校验）
  aqb-ai/            AI 适配（Phase 4 骨架）
  aqb-document/      文档解析（Phase 4 骨架）
  aqb-jobs/          持久化任务（当前仅 schema/repository 与租约契约，无 worker）
migrations/          新实例 SQL 迁移（当前 3 条）
docs/                计划、阶段报告与验证截图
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

第一次启动会在数据根下建立以下结构并应用迁移：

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

可验证：

```bash
curl -sS http://127.0.0.1:8787/api/v1/health
curl -sS http://127.0.0.1:8787/api/v1/info
```

### Web

```bash
pnpm install --frozen-lockfile
pnpm --dir apps/web dev
```

浏览器访问 `http://127.0.0.1:5173`。Vite 将 `/api` 代理到 `http://127.0.0.1:8787`。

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

桌面通过 Tauri Commands 调用 Rust 共享 `Application`，不启动 localhost HTTP。`custom-protocol` feature 让构建产物加载内嵌前端资源。

### 新实例数据隔离

- 新实例只读取 `AQB_NEXT_*` 配置，不读取旧项目的 `AQB_*`、旧 `.env` 或旧 `data/`。
- 服务器默认数据根：`<平台数据目录>/aqb-next/`。
- 桌面数据根：Tauri `app.path().app_data_dir()`，即 `<平台数据目录>/com.aqb.next/`。
- 两者各自拥有独立的 `data/aqb.db`。在实际验证中，同一 `XDG_DATA_HOME` 下分别创建了 `aqb-next/data/aqb.db` 与 `com.aqb.next/data/aqb.db`。
- 不迁移旧数据库；旧数据目录不会被新实例打开。

### 备份基础

备份当前是基础设施服务（`aqb_infrastructure::BackupService`），尚未暴露 HTTP API、Tauri Command、任务队列 worker 或页面。归档位于 `<data-root>/data/backups/`：

```text
aqb-backup-<created_at_ms>-<uuid>.zip
├── database.sqlite      # VACUUM INTO 一致性快照
├── manifest.json
├── uploads/...          # 可选
└── documents/...        # 可选
```

`manifest.json` 包含格式标识与版本、应用版本、数据库 migration 版本、创建时间、数据库大小/SHA-256、是否包含 uploads/documents，以及每个包含文件相对路径、大小与 SHA-256。归档本身的大小与 SHA-256 写入 `backup_records`。`secrets/master.key` 不会进入普通备份包；符号链接被跳过。恢复、配置/日志备份、加密备份、保留策略与备份页面尚未实现。

## 验证

```bash
pnpm install --frozen-lockfile
pnpm lint
pnpm typecheck
pnpm test
pnpm build

cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

当前验证结果见 [docs/PHASE_2_REPORT.md](docs/PHASE_2_REPORT.md)。

## 安全边界

- 服务器默认监听回环，非回环被拒绝；没有用户账号，Phase 6 前没有 LAN 访问令牌/配对。
- 桌面通过 Commands 访问 Rust，不依赖本机 HTTP。
- `secrets/master.key` 不在 API/桌面命令中返回；`secrets/` 目录 Unix 权限为 0700，密钥文件为 0600。
- 已有主密钥损坏/截断时 fail-closed；密钥文件缺失会被视为首次运行并生成新密钥，既有密文随之不可解密；没有密钥轮换流程。
- 备份默认不含主密钥；备份归档尚未加密。
- 新前端不引入 CDN；字体、图标、Base Nova 组件与 CSS 均随构建产物本地打包。
- 服务器日志只记录数据目录/数据库路径，不记录密钥值。

## 后续阶段

Phase 3：题库、分类、知识点、题目、版本与审核（含真实 CRUD、导入导出策略）。

Phase 4：文档解析/OCR、AI Provider、知识提取与题目生成。

Phase 5：练习、图片作答、阅卷、错题、复习、考试与统计。

Phase 6：双入口完整集成、OpenAPI/SSE、LAN Token/配对、备份恢复与统一客户端。

Phase 7：三平台打包、离线资源、安装/升级与备份恢复验证。
