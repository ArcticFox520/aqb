# AQB Next

AQB Next 的 Rust + React 重构实现。旧项目（`backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/` 及旧 README/旧文档）原样保留，继续作为 Phase 0 审计和业务参考；本文件只描述新实现。

- Phase 0：项目审计与迁移计划
- Phase 1：可运行工程骨架
- Phase 2：数据库与基础设施
- Phase 3：题库核心（已完成）
- Phase 4：资料解析与 AI 生成（已完成）
- Phase 5：学习业务（已完成）
- Phase 6：系统集成（设置审计、备份恢复、SSE/OpenAPI、异步导入导出、LAN 安全与优雅关闭）（已完成）
- Phase 7：Windows/Linux 便携版（Linux 已构建实测；Windows CI/脚本，本机未实测）（已完成）

要求：Rust 1.94+（SQLx 0.9.1 的最低版本要求；本地以 Rust 1.101 验证）、Node 24、pnpm 12.23.0。

## Phase 7 已完成

- **便携数据根**：新增 `aqb-infrastructure::portable`（显式 > `AQB_NEXT_DATA_DIR` > `portable.flag` 下 `<exe_dir>/aqb-data/{desktop,server}` > 平台默认），桌面与服务器始终使用各自独立数据根；桌面 `setup` 与 `ServerConfig` 默认接入解析；`data/.instance.lock` 保护单实例。
- **原生引擎解析**：`aqb-infrastructure::engines` 解析 `AQB_NEXT_TESSERACT_CMD`/`AQB_NEXT_POPPLER_DIR`/`AQB_NEXT_OCR_LANGUAGES` → 可执行文件同目录 `engines/` → 系统 `PATH`/默认命令，bootstrap 使用解析结果；能力接口如实报告缺失。
- **版本 1.0.0**：workspace、desktop、web、`tauri.conf.json`、AppInfo/health/info、OpenAPI 与前端 mock/测试断言统一升级为 `1.0.0`。
- **Linux 便携包**：`release/build-linux-portable.sh` 构建 Web + release server + Tauri release no-bundle，生成 `dist/aqb-next-linux-x86_64.tar.gz`（约 29 MB）与 `dist/SHA256SUMS`；包内含桌面/服务器/`web/`/启动脚本/`portable.flag`/`docs/`/`licenses/`/`README.txt`。`release/verify-portable.sh` 实际解包验证：便携服务器核心流程（题库→导入→练习/提交/评分→错题/复习/统计→备份→恢复自动退出→重启恢复）、默认数据根隔离、桌面 Xvfb 启动/截图/优雅退出、SQLite 完整性与外键。
- **Windows 便携构建/CI**：`release/build-windows-portable.ps1` 在 Windows 生成 `dist/aqb-next-windows-x64.zip`/`SHA256SUMS`，支持可选 `-EnginesDir`/`AQB_WINDOWS_ENGINES_DIR`；`.github/workflows/release-portable.yml` 提供 Linux 构建+验证与 Windows 构建/zip 校验并上传 artifact。**Windows 产物未在 Linux 本机实测**；`pwsh` 本机不可用（仅静态检查），CI 使用 `windows-latest`。
- **文档与许可证**：新增 `docs/OFFLINE.md`、`DEPLOYMENT.md`、`USER_GUIDE.md`、`SECURITY.md`、`BACKUP_RESTORE.md`、`RELEASE.md`；`release/licenses/` 收录项目许可证状态说明与 Apache-2.0/GPL-2/GPL-3/Tesseract/Poppler 版权/许可文本。仓库无顶层独立 LICENSE 的事实已记录。
- **截图与实测**：`docs/screenshots/phase7-desktop-portable.png`、`phase7-desktop-settings.png`；最终 Linux 包 SHA-256 见 `dist/SHA256SUMS`；Phase 7 报告见 [docs/PHASE_7_REPORT.md](docs/PHASE_7_REPORT.md)（含完整门禁、审查与未实测边界）。

Phase 7 明确边界：不制作安装器、不签名、不自动更新；macOS 不纳入；Windows 仅 CI/脚本构建并明确未实机验证；备份归档未加密；旧项目目录未归档/未修改。

## Phase 6 已完成

- **统一设置与审计**：`GET/PUT /api/v1/settings`、`PUT /api/v1/settings/{key}`、`GET /api/v1/settings/audit` 与兼容的 `/settings/learning`；10 个白名单键、`expected_version` 乐观并发、批量事务、只读运行/SM-2/统计/schema 状态；学习、生成、OCR 与备份调度实时读取新值；设置审计 append-only 且恢复时合并保留。Web 设置页提供只读状态、统一编辑、保存与审计列表。
- **备份与恢复**：一致快照包含 SQLite 与 `uploads/documents/pages/answers/config`，排除 `secrets/backups/logs/exports/imports/indexes`；归档 manifest 固定身份与区域；手动/自动/pre_restore 保留策略；列表/详情/下载/删除/恢复 API、Tauri 命令与 Web 备份页（二次确认、重启提示、pre_restore 与回滚状态）。恢复采用重启式状态机、maintenance lock、journal、staging 校验/迁移、失败回滚与启动对账；恢复准备后写请求返回 503 `maintenance`（恢复准备路由除外）。
- **任务事件与 SSE**：Migration 7 增加 append-only `job_events`；所有 job 状态迁移/日志/重试/取消在同一事务写事件；`GET /api/v1/jobs/{id}/events` 支持快照、Last-Event-ID 重放、终态关闭与心跳；Web `useJobSubscription` 持久游标重连并在失败时回退轮询，任务页/生成/文档详情使用统一订阅。
- **OpenAPI 与前端类型**：`utoipa` 生成完整 3.1 文档与 `/api/v1/openapi.json`，`docs/openapi-next.json` 与 `apps/web/src/lib/generated/openapi.d.ts` 可重复生成并由测试校验路径/operationId/响应与提交产物一致（当前 112 条路径、233 个 schema）。
- **异步导入导出**：`POST /questions/import-jobs`、`POST /questions/export-jobs`、`GET /exports`、`GET/DELETE /exports/{id}`、下载导出文件；输入/输出文件位于受控目录，结果不含路径；worker 支持部分成功、失败、取消与重启对账；Web 题目页提供异步导入/导出面板、进度轮询与取消/重试。
- **LAN 安全与 Web 静态服务**：默认回环；显式 `--lan`/`AQB_NEXT_LAN_ENABLED` 后支持每实例 256 位 Bearer Token（文件管理时生成 `secrets/lan.token`，0600、目录 0700）、CIDR 白名单、严格 Origin/CORS 白名单、每客户端固定窗口限流、上传 body 限制与安全日志；文件管理的 Token 可轮换并立即使旧值失效，环境/CLI 显式 Token 固定且不可轮换；回环请求校验 Host，拒绝伪造 Host/Origin 的 DNS-rebinding 访问；Token 管理接口仅本机可访问；服务器可直接托管构建后的 Web SPA（静态资源可公开加载以支持 LAN 浏览器引导，`/api`、下载与管理接口仍要求 Token；CSP/nosniff/敏感路径 404）。
- **优雅关闭与维护模式**：server 收到 SIGINT/SIGTERM 或恢复准备成功后停止接受请求、关闭 SSE 流、通知 worker/sweeper/backup scheduler 停止领取并等待当前任务结束、最后关闭 SQLite；Tauri 在窗口退出时执行同样流程。恢复准备先进入维护模式、请求取消运行中任务并在可配置上限（默认 30 秒）内等待写操作/任务静默，超时返回 409 且不创建 pre_restore；HTTP 写请求 503、Tauri 写命令返回 `maintenance`、BackupService/worker/scheduler 停止写入/领取；统计/导出下载等可能写库的 GET 同样受门控；Tauri 所有写命令使用共享 gate，备份创建/删除额外检查维护状态；纯读请求保持可用。
- **验证与证据**：Rust 359/359、Web 194/194（32 文件）、fmt/clippy/lint/typecheck/build/OpenAPI diff 全部通过；真实 HTTP smoke 13 项覆盖设置审计、SSE 重放、异步导入导出、备份恢复与自动重启、LAN Token/CIDR/Origin/Host 校验/轮换与日志脱敏；Xvfb 下桌面端备份创建、退出关闭与 6 张 Phase 6 截图；完整记录见 [docs/PHASE_6_REPORT.md](docs/PHASE_6_REPORT.md)。
- **明确边界**：Windows/macOS 与便携打包属于 Phase 7；备份归档未加密（`secrets/master.key` 不进入备份，manifest 仅记录主密钥指纹）；跨安装/不同主密钥恢复会提示 `ai_keys_require_reentry`；LAN Token 为每实例静态 Token（当前无配对码/设备管理 UI）；恢复是重启式流程，server 在恢复准备响应后自动优雅关闭，桌面端需重启应用完成替换。

## Phase 5 已完成

- **练习与作答**：八种练习模式（顺序/随机/知识点/难度/题型/错题/收藏/自定义）、预览/创建一致与随机种子复用、固定题目版本/分值/顺序、草稿/提交/暂停/恢复/结束/自动提交；Web 创建页提供完整筛选输入，会话 runner 支持答案草稿、图片作答、识别确认与按操作生成的幂等键。
- **评分与图片**：客观题规则判分；主观题与图片 AI 评分只产生待确认建议；确认/改分（审计+不可变调整记录）/驳回/重判/批量确认；同 job 唯一、当前评分唯一、晚到 job 栅栏；答案图片上传校验、旋转/裁剪/压缩、内容读取、排序、真实 Tesseract OCR 与视觉识别兜底；AI 失败/超时/取消落 failed 记录。
- **错题、收藏与复习**：确认评分/改分/驳回/考试纳入设置同步重算；错题掌握不因答对消失、复发重置；收藏可见性/重复冲突；SM-2 公式、ReviewEvent 追加不可变、暂停恢复、人工掌握/重新学习、到期与手动会话。
- **考试与统计**：手工/随机组卷、快照冻结、多 attempt、交卷幂等、超时 sweeper、迟到交卷 timeout 路径；确认前裁剪答案/解析/分数（attempt、会话详情、会话列表、提交响应），确认后揭晓；统计只取 current+confirmed、趋势/题型/知识点/错题分布、缓存重建在单事务内完成、跨平台内嵌 IANA 时区（DST）。
- **设置与契约**：`GET/PUT /settings/learning`（四项学习设置、SM-2 策略、统计口径状态，阈值 `(0,1]`、有效 IANA 时区）；完整 Phase 5 HTTP 路由；58 个 Tauri 学习命令（snake_case 参数契约）；Web 契约/HTTP/Tauri/Mock、查询键、全部 Phase 5 页面与导航。
- **测试与证据**：Rust 全量 281/281、Web 164/164（28 文件）、Clippy/格式/Lint/Typecheck/Build/Tauri no-bundle 全部通过；真实 Tesseract + 本地假 OpenAI-compatible 服务 HTTP 全流程与数据库/脱敏核对；14 张 Tauri Xvfb 截图见 [docs/PHASE_5_REPORT.md](docs/PHASE_5_REPORT.md)。

Phase 5 明确延期的 SSE/OpenAPI、异步导入导出、备份恢复/设置审计、LAN 安全与单进程后台任务已在 Phase 6 完成；跨平台便携打包与真实外部 AI 验收进入 Phase 7，见 [docs/PHASE_6_7_DESIGN.md](docs/PHASE_6_7_DESIGN.md)。详见 [docs/PHASE_5_REPORT.md](docs/PHASE_5_REPORT.md) 与 [docs/PHASE_6_REPORT.md](docs/PHASE_6_REPORT.md)。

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
  web/               React 前端（含 Phase 5 学习页面与 Phase 6 设置/备份/任务订阅/异步导入导出）
crates/
  aqb-common/        跨层共享 DTO/错误码/CommandError/时间戳
  aqb-domain/        领域实体与规则（Settings/Jobs/Backups + content）
  aqb-application/   Application、Repository/StorageHealth 端口与 ContentService
  aqb-infrastructure/配置、DataPaths、SQLite/迁移、Repository、文件、密钥、备份、content codec/仓储
  aqb-api/           Axum 路由与 DTO（health/info/content/documents/jobs/ai/review/settings/backups/transfers/security/SSE/OpenAPI/静态 Web）
  aqb-security/      绑定策略、LAN Token、CIDR、Origin/CORS 与限流
  aqb-ai/            OpenAI-compatible 客户端、prompt 与能力探测
  aqb-document/      PDF/Office/图片解析与 OCR 适配器
  aqb-jobs/          持久化任务派发、worker、租约/心跳/取消/恢复
migrations/          新实例 SQL 迁移（Migration 1–7）
docs/                计划、阶段报告、运维/安全/备份/离线/发布说明与验证截图（含 phase5-*、phase6-*、phase7-*.png）
release/             Linux/Windows 便携构建、验证脚本、启动脚本与许可证清单（产物 dist/ 不入库）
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

第一次启动会应用 7 条迁移并建立数据目录结构：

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
    ├── master.key      # 首次使用 SecretStore 时生成
    └── lan.token       # 显式启用 LAN 时生成/加载（0600）
```

服务器默认只允许回环绑定；显式启用 LAN（`--lan` 或 `AQB_NEXT_LAN_ENABLED=true`）并绑定非回环地址时必须提供 Bearer Token（可由 `AQB_NEXT_LAN_TOKEN`/`--lan-token` 提供，否则启动时生成 `secrets/lan.token`）。可选 `--allowed-origin`、`--lan-cidr`、`--rate-limit` 与 `--web-dir`；LAN 管理接口仅本机可访问。

Phase 5 可验证接口（示例）：

```bash
curl -sS http://127.0.0.1:8787/api/v1/practice/preview -X POST -H 'Content-Type: application/json' -d '{"mode":"sequential","count":5}'
curl -sS http://127.0.0.1:8787/api/v1/practice/sessions
curl -sS http://127.0.0.1:8787/api/v1/grading
curl -sS http://127.0.0.1:8787/api/v1/mistakes
curl -sS http://127.0.0.1:8787/api/v1/favorites
curl -sS http://127.0.0.1:8787/api/v1/reviews/summary
curl -sS http://127.0.0.1:8787/api/v1/exams
curl -sS http://127.0.0.1:8787/api/v1/statistics/overview
curl -sS http://127.0.0.1:8787/api/v1/settings/learning
```

Phase 6 可验证接口（示例）：

```bash
curl -sS http://127.0.0.1:8787/api/v1/settings
curl -sS http://127.0.0.1:8787/api/v1/settings/audit
curl -sS http://127.0.0.1:8787/api/v1/backups
curl -sS http://127.0.0.1:8787/api/v1/backups/restore/status
curl -sS http://127.0.0.1:8787/api/v1/security/lan/status
curl -sS http://127.0.0.1:8787/api/v1/exports
curl -sS http://127.0.0.1:8787/api/v1/openapi.json
# 异步导入/导出 job 与 SSE（见 docs/PHASE_6_REPORT.md 与 openapi-next.json）
```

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

已接入页面：`/banks`、`/questions`、`/questions/new`、`/questions/:id`、`/questions/:id/edit`、`/categories`、`/knowledge-points`、`/documents`、`/documents/:id`、`/generate`、`/generations`、`/generations/:id`、`/ai/providers`、`/jobs`、`/settings`、`/backups`、`/practice`、`/practice/sessions/:id`、`/grading`、`/grading/:id`、`/mistakes`、`/favorites`、`/reviews`、`/exams`、`/exams/:id`、`/exams/attempts/:id`、`/statistics`。全部导航模块均为 ready；设置页包含统一设置/审计与 LAN 访问控制，备份页支持创建、下载、删除与二次确认恢复。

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

桌面通过 Tauri Commands 调用共享 `Application`/各 Application 服务，不启动 localhost HTTP；桌面与服务器使用同一 bootstrap、worker 与业务规则。`custom-protocol` feature 让构建产物加载内嵌前端资源；桌面在窗口关闭时停止 worker/sweeper/backup scheduler 并关闭 SQLite，写命令在恢复维护模式下返回 maintenance。

### 新实例数据隔离

- 新实例只读取 `AQB_NEXT_*` 配置，不读取旧项目的 `AQB_*`、旧 `.env` 或旧 `data/`。
- 服务器默认数据根：`<平台数据目录>/aqb-next/`。
- 桌面数据根：Tauri `app.path().app_data_dir()`，即 `<平台数据目录>/com.aqb.next/`。
- 两者各自拥有独立的 `data/aqb.db`；Phase 3 验证中同一 `XDG_DATA_HOME` 下分别存在 `aqb-next/data/aqb.db` 与 `com.aqb.next/data/aqb.db`。
- 不迁移旧数据库；旧数据目录不会被新实例打开。

### 导入导出

- Phase 6 提供异步任务：`POST /api/v1/questions/import-jobs`、`POST /api/v1/questions/export-jobs`、`GET /api/v1/exports`、`GET/DELETE /api/v1/exports/{id}` 与导出下载；输入文件在 `data/imports/`、结果在 `data/exports/`，API 不返回相对/绝对路径，worker 处理部分成功/失败/取消并在启动时对账。
- 原有同步 JSON/XLSX 导入导出仍保留；JSON 导出包含 `format=aqb-questions`、`format_version=2`、题目内容、分类/知识点路径、标签、来源与格式版本；XLSX 导出 v2 共 28 列。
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

当前验证结果见 [docs/PHASE_7_REPORT.md](docs/PHASE_7_REPORT.md)：Rust 362/362、Web 194/194（32 文件）、fmt/clippy/lint/typecheck/build/OpenAPI diff 全部通过；Linux 便携包实际构建并 `verify-portable.sh` 通过（核心流程/备份恢复/默认数据根隔离/桌面截图/优雅退出）；Windows 脚本与 CI 未在 Windows 本机实测。Phase 6/5/4/3 的验证记录分别保留在 [docs/PHASE_6_REPORT.md](docs/PHASE_6_REPORT.md)、[docs/PHASE_5_REPORT.md](docs/PHASE_5_REPORT.md)、[docs/PHASE_4_REPORT.md](docs/PHASE_4_REPORT.md) 与 [docs/PHASE_3_REPORT.md](docs/PHASE_3_REPORT.md)。

## 安全边界

- 服务器默认监听回环；LAN 必须显式启用并配置每实例 Bearer Token，叠加 CIDR、Origin/CORS、每客户端限流与上传大小限制；Token 仅在本机管理接口返回，不写入响应/日志/安全日志；文件管理的 Token 轮换立即使旧 Token 失效，环境/CLI 显式 Token 固定不可轮换；回环请求严格校验 Host 以防 DNS rebinding；静态 Web 资源可公开加载，API/下载/管理接口仍需 Token；没有用户账号/RBAC。
- 恢复准备后进入维护模式：除恢复准备外的写请求返回 503 `maintenance`，Tauri 写命令返回 maintenance；统计/导出下载等隐式写 GET 同样受门控；纯读请求保持可用；server 在恢复准备响应后优雅关闭并终止 SSE，桌面端在退出时先停后台任务再关闭 SQLite。
- 桌面通过 Commands 访问 Rust，不依赖本机 HTTP；Tauri 导出/备份下载只写下载目录且不覆盖已有文件。
- `secrets/master.key` 不在 API/桌面命令中返回；`secrets/` 目录 Unix 权限为 0700，密钥文件为 0600。
- 已有主密钥损坏/截断时 fail-closed；密钥文件缺失会被视为首次运行并生成新密钥，既有密文随之不可解密；没有密钥轮换流程。
- 备份默认不含主密钥；备份归档尚未加密；备份/恢复采用重启式流程，恢复前自动生成 pre_restore 备份并保留设置审计。
- 新前端不引入 CDN；字体、图标、Base Nova 组件与 CSS 均随构建产物本地打包。
- 服务器日志只记录绑定地址、运行状态与脱敏后的错误信息，不记录数据目录/数据库路径或密钥值；导入导出行错误不泄露文件系统路径。
- AI 题目必须从 `pending_review` 开始，无法通过 SQL 直接写入 approved AI 题；默认列表/导出隐藏 pending。
- AI API Key 只在服务端内存中解密使用；HTTP/Tauri/Web 只返回 `has_api_key` 与末 4 位提示，日志/usage/job 结果不包含 Key、Authorization、原始 prompt 或完整输入；文档存储路径不进入 API。
- Poppler/Tesseract 是外部系统依赖；缺失时能力接口明确返回不可用，PDF/图片解析给出可操作错误并保留旧页，核心题库与资料管理仍可用。

## 发布与维护

Phase 6 已完成（见 [docs/PHASE_6_REPORT.md](docs/PHASE_6_REPORT.md)）；Phase 7 已完成（见 [docs/PHASE_7_REPORT.md](docs/PHASE_7_REPORT.md)）。当前版本 `1.0.0` 已具备 Linux 便携发布与本机验证、Windows 构建脚本/CI（未实机验证）及完整运维/安全/离线/发布文档。

发布流程见 [docs/RELEASE.md](docs/RELEASE.md) 与 [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md)；后续维护需重新执行全量门禁、`release/verify-portable.sh` 与 CI（含 Windows）并保留未实测边界声明。分支不自动 push/merge。
