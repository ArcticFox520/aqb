# Phase 6 桌面/服务器完整集成与 Phase 7 Windows/Linux 便携版设计

状态：**已批准并实现完成**（Phase 6/7 均已完成；见 [PHASE_6_REPORT.md](PHASE_6_REPORT.md) 与 [PHASE_7_REPORT.md](PHASE_7_REPORT.md)）
日期：2027-01-01
范围：Phase 5 收尾 + Phase 6 全量 + Phase 7 Windows/Linux 便携版

## 1. 背景与现状

- 当前分支 `phase-5-learning`；Phase 5 的 Tasks 1–17 已实现，Task 18（真实环境验证、独立审查、`PHASE_5_REPORT.md`）尚未完成；尚未 push/merge。
- Phase 6 尚未实现的主要缺口：
  - OpenAPI 仍为旧接口文档，无生成/校验链路；缺 SSE 任务实时推送。
  - LAN 安全缺失：默认仅回环、无 Token、Origin/CORS、CIDR、限流、安全日志。
  - 备份只有创建能力：无列表/下载/删除/恢复、无恢复状态机/维护锁/启动对账/保留策略；备份范围未覆盖 `config/`、`pages/`、`answers/`。
  - 设置只有 AI 绑定与 Phase 5 四项学习设置，无统一白名单/校验/审计/版本。
  - 异步导入导出仍为同步请求。
  - Worker/sweeper 已有，但缺统一优雅关闭与恢复期间的停写约束。
- Phase 7 环境约束：
  - 当前为 Linux x86_64（Debian 12 / WSL2），webkit2gtk、Tauri CLI、Poppler、Tesseract 可用。
  - Windows 便携包只能由 Windows CI runner 生成；本机无法运行真实 Windows 验收。
  - 用户已确认：**不制作安装器；Windows 与 Linux 都只交付便携版**；macOS 不纳入本轮；不自动归档旧代码。

## 2. 目标、非目标与反目标

### 目标

1. 完成 Phase 5 Task 18，提交独立的 Phase 5 报告。
2. Phase 6：完成 OpenAPI、SSE、LAN 安全、备份恢复、统一设置与审计、异步导入导出、服务器单进程 Worker、优雅关闭、统一 HTTP/Tauri/Web 客户端以及桌面/Web 功能验证。
3. Phase 7：交付 Windows 与 Linux 便携版构建脚本/CI/文档；Linux 便携版在本机真实构建、启动、验证；Windows 便携版提供可直接在 Windows runner 生成的 CI/脚本并明确标注本机未实测。

### 非目标

- 不做 Windows/Linux 安装器、升级器、卸载器；不做 macOS、签名、公证、自动更新。
- 不提供公网访问、多用户/RBAC、双向同步、旧数据迁移。
- 不修改旧 `backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/`、旧 README/旧 docs；旧代码归档需用户另行确认。
- 不实现备份加密；`secrets/master.key` 不进入备份包。

### 反目标

- 无 Token 就暴露 LAN；把 Token/密钥/路径/图片 data URL 写入日志、错误、任务结果或备份。
- 在 SQLite 连接仍打开时原地替换数据库；恢复失败后留下半恢复数据。
- 恢复/上传/解压无大小/条目限制；接受旧格式或未来版本备份而不校验。
- 让 SSE 成为唯一事实来源；让轮询/客户端缓存覆盖正式数据库状态。
- 以假数据或跳过的测试冒充 Windows 真机或真实恢复验收。

## 3. 方案与取舍

| 主题 | 采用方案 | 备选与取舍 |
|---|---|---|
| SSE | 新增 append-only `job_events` 表，由 job 仓储在同一事务写入；SSE 支持 Last-Event-ID 重放与快照兜底 | 仅内存 broadcast：重启/多进程丢事件、无法可靠重放；纯轮询 SSE：不需要新表但难保证事件顺序与重放。选持久事件表。 |
| 备份恢复 | 校验 → 跨进程维护锁 → `pre_restore` → 暂存区校验/迁移 → journal → 返回 `restart_required` → 下次启动前完成替换/失败回滚 | 进程内热替换：跨平台句柄/连接失效风险高；直接覆盖：崩溃无法回滚。选重启式恢复。 |
| LAN 安全 | 每实例 Bearer Token（`secrets/lan.token`，0600）+ 显式 LAN 开关 + Origin/CORS + CIDR + 限流 + 安全日志；回环免 Token 但仍校验 Origin/限流 | 完整配对码：体验更好但新增设备管理/二维码/短期码状态；静态 Token 满足“Token 或配对”要求，先做简单可靠版本。 |
| OpenAPI | `utoipa` 注解生成 OpenAPI；`openapi-typescript` 生成类型并做 diff 校验 | 手写 JSON：易漂移；不选。 |
| 导入导出 | 复用 `question_import`/`question_export` job，输入/输出文件写入受控目录并记录元数据 | 继续同步：大文件阻塞请求；把 Base64 存 job payload：数据库膨胀。选文件+job。 |
| 便携发布 | Tauri/Server `--no-bundle` 产物打包为 zip/tar.gz，无安装器；Windows 由 CI 生成，Linux 本机生成并实测 | 安装器/AppImage/deb：用户明确不要；不做。 |

## 4. Phase 6 详细设计

### 4.1 Migration 7

只增不改；新增表/索引，不改既有表：

- `job_events`
  - `id INTEGER PRIMARY KEY AUTOINCREMENT`
  - `job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE`
  - `event_type TEXT NOT NULL`（`created|started|progress|log|retried|succeeded|partial|failed|cancelled|reclaimed`）
  - `payload_json TEXT NOT NULL CHECK(json_valid(payload_json))`（仅安全元数据，不含路径/密钥/prompt/图片 data URL）
  - `created_at INTEGER NOT NULL`
  - 索引 `(job_id, id)`；append-only 触发器禁止 UPDATE/DELETE。
- `settings_audit`
  - `id TEXT PRIMARY KEY`、`setting_key TEXT NOT NULL`、`old_value_json TEXT`、`new_value_json TEXT NOT NULL`、`actor TEXT NOT NULL`、`version INTEGER NOT NULL`、`created_at INTEGER NOT NULL`
  - 索引 `(setting_key, created_at)`；append-only 触发器。
- `export_files`
  - `id TEXT PRIMARY KEY`、`job_id TEXT REFERENCES jobs(id) ON DELETE SET NULL`、`filename TEXT NOT NULL`、`relative_path TEXT NOT NULL`、`mime_type TEXT NOT NULL`、`size_bytes INTEGER NOT NULL CHECK(size_bytes>=0)`、`sha256 TEXT NOT NULL`、`created_at INTEGER NOT NULL`、`deleted_at INTEGER`
  - 索引 `(job_id)`、`(deleted_at)`。

不新增 job kind；不重建任何既有表。

### 4.2 统一设置与审计

- 新增应用层 `SettingsService`（`aqb-application/src/settings.rs`），依赖 `SettingsRepository` 与审计端口；基础设施实现白名单存储和审计。
- 白名单键与校验：
  - `review.include_exams: bool`、`exam.auto_submit_on_timeout: bool`
  - `stats.timezone: string`（必须通过 TZif 校验）、`stats.subjective_correct_ratio: 0..=1`
  - `backup.auto_interval_hours: 0..=168`（0 关闭）、`backup.retention_count: 1..=100`
  - `generation.default_count: 1..=50`、`generation.default_types: string[]`（合法题型、非空）、`generation.default_difficulty: string`（合法难度）
  - `document.ocr_languages: string`（trim 非空、长度上限）
  - `ai.purpose_bindings` 继续由 AI 服务校验/清理；写入仍走统一审计仓储。
- 只读项通过 `GET /api/v1/settings` 返回：SM-2 参数、caliber version、统计状态、schema/migration 版本、入口模式、安全模式摘要。SM-2 参数本轮仍不可编辑。
- 并发/版本：`app_settings.version` 单调递增；写入时带 `expected_version`，不匹配返回 409；审计记录旧值/新值/actor/version。
- 接口：
  - `GET /api/v1/settings`（分组设置 + 只读项）
  - `PUT /api/v1/settings/{key}`（`{value, expected_version}`）
  - `PUT /api/v1/settings`（批量 `{changes:[{key,value,expected_version}]}`，单事务全有或全无）
  - `GET /api/v1/settings/audit?key=&page=&page_size=`
  - 兼容保留 `GET/PUT /api/v1/settings/learning`，内部委托统一设置服务与审计。
  - Tauri 命令对应 `settings_get/update/audit` 与原有 learning 命令兼容。
- 动态生效：
  - 统计时区/阈值变化：写入后立即重建统计缓存（保留 Phase 5 行为）。
  - `generation.default_*`：AI 生成请求省略字段时实时读取设置。
  - `document.ocr_languages`：文档解析/OCR 请求未显式提供语言时实时读取；Tesseract 可执行路径/引擎目录仍为部署配置（环境/启动参数），不在 UI 暴露可写路径，避免任意命令/路径注入。
  - 备份设置由备份调度器读取；无需重启。
- 审计与安全：审计不记录 AI API Key（Key 不存于 `app_settings`）；审计值只保存白名单 JSON 值。恢复时的审计策略：设置审计是运维安全历史，恢复前提取当前审计行，恢复后合并保留（按 id 去重），并追加 `restore` 审计事件；因此恢复不会悄悄丢弃恢复后的设置变更记录。

### 4.3 备份管理、恢复与对账

#### 写入门控与一致性

- 引入共享 `OperationGate`（进程内 async RW 锁 + 数据根单实例文件锁）：
  - 每个进程（桌面或服务器）打开数据根前获取 `data/.instance.lock` 独占锁，失败即启动失败（不打开同一 SQLite）。
  - 所有会写数据库/文件的应用写操作（HTTP/Tauri 写请求、job handler 执行）持有 shared permit；读请求不持有。
  - 备份（手动、自动、pre_restore）获取 exclusive permit：等待当前写操作结束后，在停写状态下完成 SQLite 一致快照 + 全部纳入文件区域复制；期间新写请求返回 503 `backup_in_progress`、worker/scheduler 停止领取新任务，读请求仍可进行；完成后释放。
  - 恢复获取 exclusive permit 并进入维护模式：停止领取，取消运行中的任务并等待其结束（最多 30 秒）；如果仍有写操作/任务未结束，则放弃恢复（不改变任何数据，返回 409），不创建 pre_restore。只有完全静默后才创建 pre_restore。
- 后台备份调度与手动备份使用同一 gate；备份不要求重启。

#### 备份内容与格式

- 继续使用 `aqb-backup` ZIP 格式，`format_version=1` 向前兼容；manifest 增加可选字段（`backup_id`、`backup_type`、`included_areas`、`excluded_areas`），旧归档缺省仍可读。`backup_id` 用于使备份身份在恢复后的数据库对账中保持稳定。
- 纳入：SQLite 一致快照、`uploads/`、`documents/`、`pages/`、`answers/`、`config/`。
- 排除：`backups/`、`logs/`、`indexes/`、`exports/`、`imports/`、`secrets/`（尤其 `master.key`）。
- 创建前校验/限制：不允许绝对路径/`..`/符号链接逃逸；归档总解压大小、条目数、单文件大小有上限；写入临时文件后原子发布并记录大小/SHA-256。
- 区域恢复语义：
  - 新备份必须写入 `included_areas`（即使某区域为空也记录）和 `excluded_areas`；默认手工/自动备份包含全部五个区域（uploads/documents/pages/answers/config）。
  - 恢复时：归档中 `included_areas` 的区域整体替换为归档内容（空即清空）；未包含的区域保持现有文件不动（不删除）。创建时显式排除的区域按未包含处理。
  - 旧 `format_version=1` 归档没有 `included_areas`：只按既有 `includes_uploads`/`includes_documents` 视为包含 uploads/documents；pages/answers/config 视为未包含并保留当前文件，不猜测空区域。
  - 默认新备份覆盖全部区域，提供精确回滚；只包含部分区域的备份是部分恢复，UI/文档明确提示。
- 保留策略：设置 `backup.retention_count`；成功创建 auto/manual 备份后删除最旧的超额 auto/manual 归档（记录标记 deleted 并移除文件）；`pre_restore` 至少保留最近 3 个。删除备份先校验归属与状态，不允许删除 `running` 记录。

#### API 与 Tauri/Web

- `GET /api/v1/backups`（分页、过滤 backup_type/status）
- `POST /api/v1/backups`（`{include_uploads?, include_documents?, note?}`，创建 manual；返回不含本地路径的 `BackupView`）
- `GET /api/v1/backups/{id}`、`DELETE /api/v1/backups/{id}`
- `GET /api/v1/backups/{id}/download`（受鉴权；`Content-Disposition`；不返回路径）
- `POST /api/v1/backups/{id}/restore`（返回 `{backup_id, pre_restore_backup_id, restart_required:true}`；客户端提示重启）
- `GET /api/v1/backups/restore/status`（journal 阶段、错误摘要、是否需要重启）
- Tauri 命令 `list_backups/create_backup/get_backup/delete_backup/restore_backup/backup_restore_status`；桌面端下载使用保存对话框命令，不暴露路径。
- Web 新增 `/backups` 页面：列表、创建、下载、删除、恢复、恢复状态与重启提示；导航 `backups` 改为 ready。

#### 恢复状态机（重启式）

1. 读取并校验 ZIP：格式/版本、manifest、路径安全、解压上限、文件大小/SHA-256、拒绝 `secrets/` 与未知区域。
2. 获取 `data/.instance.lock` 的进程锁以及 `data/.maintenance.lock` 的维护锁；失败返回 409。
3. 获取 `OperationGate` exclusive permit：API 写请求/worker/调度停止，取消运行中任务并等待最多 30 秒；未静默则释放并返回 409（不创建 pre_restore）。
4. 创建 `pre_restore` 备份（包含当前全部区域，manifest 带稳定 `backup_id`）。
5. 提取当前 `settings_audit` 行（用于恢复后合并，保留审计连续性）。
6. 解压并校验到 `data/.restore-staging/<uuid>`；对暂存库做 SQLite 完整性、外键、迁移检查：允许旧 schema 在暂存库上执行待执行迁移到当前版本；schema 高于当前版本拒绝。
7. 写 `data/.restore-journal.json`（阶段 `ready`、目标 backup id、pre_restore backup id/文件名、staging 路径、时间、当前 master.key 存在性/指纹摘要）；释放内存态写入；返回 `restart_required:true`。
8. 服务器响应后优雅关闭；桌面端提示用户重启退出。
9. 下次启动**打开数据库前**执行 `complete_pending_restore`：重新校验并替换 `data/aqb.db`（含 `-wal/-shm` 清理）及包含区域文件，写入 `swapping/completed`；从归档/manifest 合并审计记录并追加 `restore` 审计事件；更新恢复计数与最后恢复时间（如目标记录仍在库中），清理 staging/journal；写入外部 `logs/restore.jsonl`（追加式恢复历史：目标 id、pre_restore id、时间、结果、app/schema 版本、master key 匹配摘要，不含密钥）。
10. 任一阶段失败：用 `pre_restore` 归档恢复原状态并写 `rollback`/`failed` journal；回滚也失败时保持 maintenance，不自动启动业务，在 stderr/日志与桌面原生错误对话框给出明确恢复码与 pre_restore 路径；文档给出人工恢复步骤。启动时若发现 failed journal，先重试回滚（pre_restore），再次失败才阻断启动并提示恢复码。
11. 启动对账（无恢复 journal 或恢复完成后）：
    - 遗留 `pending/running` 备份记录改为 `failed(startup_interrupted)`；清理 `.aqb-backup-*` 临时文件；扫描备份目录中的有效孤儿归档，按 manifest `backup_id` 登记/补回 succeeded 记录（包括 pre_restore 与目标归档），校验失败的文件不删除并写安全日志。
    - `export_files` 中文件缺失的记录标记 deleted；`exports/` 中无记录的孤儿文件写安全日志后可删除（派生文件，无用户原始数据）。
    - `question_import` 的 pending/running job 若输入文件缺失，标记 failed（`import_file_missing`）并写 job event；其他 pending 任务留给 worker 在恢复后的数据上执行。
    - 恢复历史以 `logs/restore.jsonl` 和 journal/归档文件为外部权威，避免旧 DB 覆盖后的记录丢失；API 的 restore status 读取外部历史与当前 DB 对账结果。

#### 跨安装恢复与 master.key

- 备份不包含 `secrets/master.key`，恢复也永不覆盖/替换当前 `master.key`。
- 同安装/同 master.key 的恢复是正式支持路径；数据库内 AI Provider 密文继续可用。
- 到全新安装或不同 master.key 的恢复：DB 与文件可恢复，但既有 AI Provider 密文无法解密，属于已知限制。恢复前校验当前 `master.key` 是否存在并记录指纹摘要；若目标数据根没有原密钥，恢复结果/状态携带 `warnings: ["ai_keys_require_reentry"]`，文档明确必须在 UI 重新录入 AI API Key；不自动复制旧主密钥。备份恢复测试覆盖同密钥恢复和“新数据根恢复后 AI Key 需重录”的提示。

#### 备份调度

- `BackupScheduler` 与现有 sweeper 同级的后台循环（可停）：每 60 秒检查维护锁与 `backup.auto_interval_hours`；达到间隔且最近成功备份早于间隔时创建 `BackupType::Auto`。默认关闭（0）。

### 4.4 SSE 与任务事件

- `JobRepository` 新增（并在现有事务中维护）：
  - `append_job_event(conn/tx, job_id, event_type, payload, now)`
  - `list_job_events(job_id, after_id, limit) -> Vec<JobEvent>`
  - 状态变更方法在**同一事务**写 job + event；`append_log` 同时写 log 与 `log` event；`update_progress` 写进度 event；claim/complete/fail/retry/cancel/reclaim 均写对应事件。
- 事件 payload 只含安全元数据（状态、进度、错误码/摘要、日志消息、结果摘要），禁止路径、密钥、prompt、图片 data URL。
- `GET /api/v1/jobs/{id}/events`：
  - 标准 `text/event-stream`；支持 `Last-Event-ID` 请求头或 `?last_event_id=`；事件 `id` 为 `job_events.id`。
  - 无 Last-Event-ID：先发 `event: snapshot`（当前 Job + 最近日志，id=最新事件 id），再跟随新事件；有 Last-Event-ID：只补发 id 大于该值的事件。
  - 每 500ms 轮询事件表；每 15s 心跳注释；job 进入终态并发送终态事件后关闭；客户端断开即停止查询。
  - 非法 id/不存在的 job 返回 400/404；鉴权/限流走统一中间件。
- 客户端：
  - `AqbClient.jobs.subscribe(id, {lastEventId, onEvent, signal})`。
  - `HttpAqbClient` 使用 `fetch` 流式解析 SSE（支持 Bearer Token，不能用无法带头的原生 EventSource 限制）；断线由 hook 重连并带上最后事件 id。
  - `TauriAqbClient` 使用定时调用 `jobs.get` + `jobs.logs` 的实现模拟订阅（桌面无 HTTP SSE），接口语义一致。
  - Web 新增 `useJobSubscription`，Jobs 页以及 Generation/文档详情等长任务页优先订阅，失败/断开时回退现有轮询；终态或离开页面停止。
- 测试：事件事务原子性、顺序、终态关闭、Last-Event-ID 重放、快照兜底、心跳/断开、鉴权、客户端解析与重连。

### 4.5 OpenAPI 与前端类型

- 增加 `utoipa` 依赖（必要时 `utoipa-axum`）；应用层 API DTO 派生 `ToSchema`；每个 `/api/v1` handler 标注 `#[utoipa::path]`，统一错误 envelope/错误码/分页/幂等 header 写入文档。
- `aqb_api::openapi()` 生成完整文档；`GET /api/v1/openapi.json` 提供文档（受统一鉴权中间件，LAN 下需 Token）。
- 生成产物：
  - 新文件 `docs/openapi-next.json`（**不覆盖旧 `docs/openapi.json`**，遵循旧 docs 不修改约束）。
  - `apps/web/src/lib/generated/openapi.d.ts` 由 `openapi-typescript` 生成。
  - Web 脚本/CI 校验：重新生成后与提交产物 diff，不一致失败。
- 契约测试：HTTP 端点路径/方法与 OpenAPI paths 一致；关键 DTO（题库、练习、评分、考试、设置、备份、异步导入导出）与生成 TS 类型兼容性断言。

### 4.6 异步导入导出

- 新增 `DataPaths.imports_dir`（`data/imports`）；`export_files` 记录导出文件。
- 保留现有同步 `/questions/import`、`/questions/export` 兼容旧测试/客户端；新增异步：
  - `POST /api/v1/questions/import-jobs`：body 同 `ImportQuestions`（bank_id/filename/content_base64）；校验 Base64/大小/扩展名后写入 import 文件，创建 `question_import` job（payload 仅 `{bank_id, filename, relative_path}`），返回 job。
  - `POST /api/v1/questions/export-jobs`：body 同 `ExportQuestions`；创建 `question_export` job（payload format/filter），返回 job。
  - `GET /api/v1/exports`、`GET /api/v1/exports/{id}`、`GET /api/v1/exports/{id}/download`、`DELETE /api/v1/exports/{id}`。
- 基础设施注册 `QuestionImportHandler`/`QuestionExportHandler`：
  - import：读取文件、调用 `ContentService.import_questions`，job result 存 `ImportReport` 摘要；终态/失败后删除输入文件（保留 job 日志，不保留文件路径）。
  - export：调用 `ContentService.export_questions`，写 `data/exports`，插入 `export_files` 记录，job result 仅含 export id/文件名/大小/哈希；导出文件保留至删除或过期清理（本轮只做显式删除）。
- Tauri 命令 `create_import_job/create_export_job/list_exports/get_export/delete_export`，下载命令返回 `ExportFile`（Base64）或保存到用户选择位置，不返回本地路径。
- Web 题目页/传输面板：异步导入提交、任务订阅/进度、导出下载与删除；错误/取消/重试态。

### 4.7 服务器集成、LAN 安全与优雅关闭

#### 服务器配置扩展

`ServerConfig` 增加（env + CLI，显式配置优先）：

- `lan_enabled: bool`（`AQB_NEXT_LAN_ENABLED`/`--lan`，默认 false）
- `lan_token: Option<String>`（`AQB_NEXT_LAN_TOKEN`，优先于文件）
- `allowed_origins: Vec<String>`（`AQB_NEXT_ALLOWED_ORIGINS`）
- `lan_cidrs: Vec<String>`（`AQB_NEXT_LAN_CIDRS`，默认 loopback + RFC1918/ULA）
- `rate_limit_per_minute: u32`（默认 300）
- `web_dir: Option<PathBuf>`（`AQB_NEXT_WEB_DIR`，可选静态 Web 根）

规则：

- 默认只允许回环；非回环绑定必须 `lan_enabled=true` 且存在满足长度/熵要求的 Token，否则启动失败（fail-closed）。
- Token 生成：LAN 开启且未配置环境 Token 时，生成/读取 `secrets/lan.token`（0600，目录 0700）；长度至少 32 字符随机值。Token 不写入日志/DB/备份。比较使用常量时间。
- Token 管理（仅回环可调用）：`GET /api/v1/security/lan/status`（不返回 Token 的 LAN 侧）、`GET /api/v1/security/lan/token`（仅回环返回当前 Token 供本机复制）、`POST /api/v1/security/lan/token/rotate`（仅回环，生成新 Token 并刷新内存态）。
- 鉴权/访问控制中间件：
  - 非回环 peer：校验 CIDR 白名单 → Bearer Token → Origin（若存在）→ 限流；失败返回 401/403/429 + 安全日志，不泄露 Token/TTL 细节。
  - 回环 peer：视为本地信任，免 Token；仍执行 Origin（若存在）/限流/上传限制。
  - 静态 Web 与 API 共用中间件；不放行数据目录/备份/密钥文件静态访问。
- Origin/CORS：允许同源 + `allowed_origins`；预检按 allowlist 响应；拒绝 `*`；对带 Origin 的跨源写请求返回 403。
- CIDR：支持 IPv4/IPv6 CIDR 解析；默认仅回环 + 私网/ULA；配置无效启动失败。
- 限流：内存按 peer IP 的固定窗口/令牌桶，默认 300 req/min，上传路由单独更低配额；429 带 `Retry-After`。
- 上传限制：全局请求体上限 64 MiB（附件路由），其他 JSON 上限保持较小；解压/图片/导入导出继续使用各自上限。
- 静态 Web：仅当 `web_dir` 配置时提供 `/` 静态文件与 SPA fallback，设置安全响应头（CSP 与桌面一致或更严格），不列目录；`/api` 优先；敏感路径 404。便携服务器包内置 `web/` 并设置该配置。
- 安全日志：结构化 JSON 行写入 `logs/security.jsonl`（或 tracing 安全目标），包含时间、事件（lan_started/token_failed/cidr_denied/origin_denied/rate_limited/token_rotated/restore_started 等）、peer、method/path、request_id、原因码；严禁 Token、Cookie、Authorization 头、密钥、路径。
- 优雅关闭：`AppRuntime` 增加 shutdown token；`JobWorker::run_with_shutdown`、`ExamExpirySweeper`、`BackupScheduler` 支持停止；服务器收到 SIGINT/SIGTERM 后停止接收新连接、通知 worker 停止领取并等待当前任务结束、关闭数据库池、刷新日志后退出。桌面退出时同法停止后台任务。
- 维护模式：恢复期间 API 写请求返回 503/`maintenance`，worker/scheduler 不领取新工作；恢复完成重启后解除。

### 4.8 桌面端与 Web 集成

- Tauri 新增命令：`settings_*`、`backups_*`、`exports_*`、`create_import_job/create_export_job`；桌面无 LAN 安全中间件需求，但共享同一 Application 与业务行为。
- Web `AqbClient` 新增 `settings`（统一/审计）、`backups`、`exports`、`questions.importAsync/exportAsync`、`jobs.subscribe`；HTTP 客户端增加 Token 存储/Authorization 头、401 处理、SSE 解析、下载；Tauri 客户端对应命令与轮询订阅。
- 页面：
  - `/backups` 备份管理；`/settings` 扩展统一设置、只读 SM-2/系统状态、LAN Token 状态与轮换（仅回环/桌面可见 Token）、生成默认值、OCR 语言、备份自动/保留；AI 绑定继续记录审计。
  - Jobs/生成/文档详情接入任务订阅/重连；题目导入导出改为异步入口并保留下载。
  - 路由/导航：`backups` 改为 ready；新增页面/接口的 Vitest/RTL 测试与 Playwright 冒烟（如环境可用）。
- 桌面与 HTTP 共享 `Application`，两入口业务规则、错误码、DTO 一致；不在页面直接 fetch/Tauri API。

### 4.9 Phase 5 Task 18 收尾

- 在进入 Phase 6 实现前，按 Phase 5 计划完成 Task 18：
  - 真实 Poppler/Tesseract 答案图片 OCR 流程与本地假 OpenAI-compatible 服务（文本评分/视觉识别/图片评分/usage）。
  - Tauri Xvfb + openbox + D-Bus 启动与 Phase 5 页面截图（含练习/阅卷/错题/收藏/复习/考试/统计/设置/备份入口状态）。
  - 独立子代理整分支审查 + `docs/PHASE_5_REPORT.md`。
- 之后创建新分支（如 `phase-6-7-platform`）继续；不自动 push/merge。

## 5. Phase 7 便携版发布设计

### 5.1 交付物

- **Linux 便携包** `dist/aqb-next-linux-x86_64.tar.gz`：
  - 桌面可执行文件（Tauri `--no-bundle`，前端资源内嵌）
  - 服务器可执行文件 `aqb-server` + `web/` 静态资源 + `config`/`data`/`logs`/`secrets` 示例与启动脚本
  - `README.txt`、`LICENSES/`、离线/部署说明
- **Windows 便携包** `dist/aqb-next-windows-x64.zip`（由 Windows CI 生成）：
  - 桌面 `AQB Next.exe`（Tauri 前端内嵌）、服务器 `aqb-server.exe`、`web/`、文档与许可证
  - 说明 WebView2 Runtime/VC++ 运行时要求；不制作 MSI/NSIS/Inno。
- 无 macOS、无安装器、无签名安装器/自动更新；发布产物附 `SHA256SUMS`。

### 5.2 便携模式与数据保留

- 默认仍使用系统用户数据目录（Windows `%APPDATA%/com.aqb.next`、Linux XDG data），避免便携文件夹被删除时丢数据。
- 显式便携数据模式：可执行文件同目录存在 `portable.flag` 时，桌面使用 `<exe_dir>/aqb-data/desktop`，服务器使用 `<exe_dir>/aqb-data/server`，**两个入口永远使用各自独立的数据库与数据目录**（遵循 MIGRATION_PLAN §8.3）。也可通过 `AQB_NEXT_DATA_DIR`/`--data-dir` 指定；一个数据根只能由一个进程实例打开，`data/.instance.lock` 阻止桌面与服务器同时打开同一 DB。
- 便携版升级 = 替换可执行文件/`web/`；数据目录保持。删除便携文件夹不删除系统默认数据；便携模式下各入口数据在各自 `aqb-data/{desktop,server}`，由用户自行保留/备份。测试覆盖两种模式与数据根实例锁。

### 5.3 原生引擎与离线资源

- Linux：便携包不复制系统库；声明并验证依赖 `poppler-utils`（`pdftoppm`）、`tesseract-ocr`、`tesseract-ocr-chi-sim`、`tesseract-ocr-eng`；提供离线 apt 包获取/安装说明与校验命令。核心离线能力（题库/练习/阅卷/错题/复习/考试/统计/备份恢复）不依赖网络。
- Windows：便携包支持 `engines/tesseract.exe`、`engines/poppler/` 资源约定，bootstrap 解析 `AQB_NEXT_TESSERACT_CMD`/`AQB_NEXT_POPPLER_DIR`（默认相对可执行目录 `engines/`）；CI 提供可选/固定版本引擎下载与校验脚本（网络/许可证允许时），在 Windows runner 验证 `tesseract --version` 与一次本地 OCR；无法获取时文档明确标记外部依赖，不伪装离线 OCR。
- 许可证：`LICENSES/` 收录项目许可证（核对仓库现有 LICENSE）与 Poppler/Tesseract 许可证文本及来源；不修改旧 `packaging/scripts`。
- 构建脚本放在新目录 `release/`（不改旧 `scripts/`/`packaging/`）：
  - `release/build-linux-portable.sh`：构建 Web、server、Tauri no-bundle，生成 tar.gz 与 SHA256SUMS；本机执行。
  - `release/build-windows-portable.ps1` + `.github/workflows/release-portable.yml`：Windows runner 构建 zip；Linux runner 构建 tar.gz；上传 artifacts；不生成安装器。
  - `release/verify-portable.sh`：Linux 解包、隔离数据根启动（Xvfb + openbox + D-Bus）、核心 HTTP 冒烟、备份创建/恢复、截图。
- 发布元数据/版本：Phase 7 将 workspace/desktop/web 版本提升为 `1.0.0`，更新测试/API mock 中的版本断言；文档记录发布说明。

### 5.4 验证与文档

- Linux 实际验证：便携 tar.gz 解压运行；桌面 Xvfb 窗口加载与截图；服务器便携版 HTTP 流程（题库→练习→提交/确认→错题/复习/考试/统计→备份→恢复重启→数据验证）；删除便携目录后数据保留（默认目录）；便携数据模式保留。
- Windows：CI 配置与脚本必须可执行；本机无法运行真实 Windows，报告明确标注“未在本环境实测”，不宣称通过；CI 若运行则记录结果。签名/公证不在范围。
- 文档（新文件，不改旧 README/guide）：
  - `docs/PHASE_6_REPORT.md`（或与 Phase 7 合并报告；最终按既有十节报告规范）
  - `docs/PHASE_7_REPORT.md`
  - `docs/DEPLOYMENT.md`、`docs/USER_GUIDE.md`、`docs/BACKUP_RESTORE.md`、`docs/SECURITY.md`、`docs/OFFLINE.md`、`docs/RELEASE.md`
  - `NEXT_README.md` 更新当前状态（允许？它已存在且非旧 README？需确认；设计先从新文档与报告开始）。
- 截图存 `docs/screenshots/phase6-*.png`、`phase7-*.png`；最终独立子代理审查整分支，不自动 merge/push。

## 6. 接口与数据兼容性要点

- 既有 `/settings/learning`、同步导入导出、轮询 API 保持兼容；新能力为新增端点/命令。
- 旧备份 `format_version=1` 可恢复（缺省新 manifest 字段），未知/未来版本拒绝；旧 `docs/openapi.json` 不覆盖。
- 旧数据目录（legacy）不读取/不复制/不删除；新备份不含旧数据。
- 所有新增写操作带幂等键或自然幂等保护；所有公开错误继续使用统一 `AppError`/`data`/错误码；不泄露路径/密钥。

## 7. 主要风险与约束

- 环境无法真实生成 Windows 产物或运行 Windows WebView/引擎；Windows 只交付脚本/CI 与文档，明确未实测。
- 恢复是跨重启状态机，测试必须覆盖每个失败阶段与回滚；不能只测成功路径。
- SSE 事件写入必须严格与 job 状态事务原子，避免客户端看到状态与事件不一致。
- LAN Token/Origin/限流必须 fail-closed，默认回环不回归；安全日志必须脱敏。
- 便携版离线引擎分发受许可证/网络/平台二进制影响；Linux 采用系统依赖说明，Windows 采用可校验的 engines 约定并在 CI 条件允许时打包。
- 旧代码/旧文档不修改；所有新脚本放 `release/` 等新目录。

## 8. 实施顺序（概要；详细计划由 writing-plans 生成）

1. Phase 5 Task 18 收尾与报告。
2. Migration 7 + 设置服务/审计 + 备份管理恢复/对账/调度。
3. job_events + SSE + 客户端订阅/页面接入。
4. LAN 安全/服务器静态 Web/优雅关闭/维护模式。
5. OpenAPI 生成 + TS 生成校验 + 异步导入导出。
6. Tauri/Web 新页面与回归/安全/恢复/并发测试；Phase 6 报告。
7. 便携版构建脚本/CI/Linux 实测/文档；Windows 配置与未实测说明；Phase 7 报告与最终审查。
