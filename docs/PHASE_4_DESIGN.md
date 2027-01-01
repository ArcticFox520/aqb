# AQB Next Phase 4 设计：资料与 AI

- 状态：**已完成**（2027-01-01；实现、门禁、真实 HTTP/Tauri 运行取证与独立审查见 [PHASE_4_REPORT.md](PHASE_4_REPORT.md)）
- 日期：2027-01-01
- 分支：`phase-4-documents-ai`（基于 `main` `9e16791`）
- 依据：`AGENT_EXECUTION.md` 第 5/8/10/11/12/13/14/18 节；`docs/MIGRATION_PLAN.md` Phase 4；`docs/DOMAIN_SPECIFICATION.md` 2.2/2.3/3.3/3.4/5.8/5.9/5.13；`docs/FEATURE_MATRIX.md` B/C 类；`docs/PHASE_3_REPORT.md` 延期项
- 已选路线：**混合外部引擎**（PDF 使用 Poppler CLI，OCR 使用 Tesseract CLI；Office/XLSX 使用 Rust 解析；XLSX 沿用 calamine）

## 1. 意图与为什么

Phase 4 让题库核心从“人工维护题目”前进到“有资料、可解析、可用 AI 生成、必须人工审核”的完整内容生产链路，同时保持本地优先：没有 AI Provider 或网络时，资料上传与本地解析/OCR 仍可用；AI 只负责可选的知识点提取与题目生成，生成的题目必须处于 `pending_review`，不得自动进入正式题库。

Phase 3 留下了三项与本阶段直接相关的未完事项：AI 审核 API/Tauri/Web、题目创建页的来源资料选择器、异步任务基础设施。Phase 4 完成审核闭环和来源选择器，并交付可用的持久化任务 worker；异步导入导出和 OpenAPI 生成按既定顺序留在 Phase 6。

## 2. 目标、非目标和反目标

### 2.1 目标

- 资料上传：扩展名 + 魔数校验、大小/数量限制、UUID 落盘、SHA-256、软删除、原始路径不进入 API。
- 解析：PDF（文本 + 页图 + 扫描页 OCR）、DOCX、PPTX、XLSX、PNG/JPG/JPEG/WEBP/BMP/TIFF（必须 OCR）。
- 页/块：页状态与错误隔离、页图、文本提取方式、OCR 置信度、持久化 `document_chunks` 索引。
- 任务：持久化队列 worker、领取/租约/心跳/进度/日志/取消/重试/超时/重启恢复；文档解析/OCR 与 AI 生成/提取都通过 worker 执行。
- AI 配置：Provider/Model CRUD、API Key 加密、用途绑定、OpenAI-compatible 客户端、连接/结构化输出/视觉能力探测、用量记录。
- AI 内容：知识点提取、题目生成、严格 JSON/业务校验、`pending_review`、部分/失败语义、来源页码追踪、幂等创建。
- 人工审核：单题审核与生成批次批量审核、审核事件、Web 审核界面；审核会同步生成项状态。
- 前端：`/documents`、`/documents/:id`、`/generate`、`/generations`、`/generations/:id`、`/ai/providers`、`/jobs`，以及设置页的引擎诊断和题目编辑页来源选择器。
- 服务器与桌面：同一 Application/Service/worker，分别启动。
- 文档：设计、计划、实现报告、引擎依赖/许可证/离线说明、运行时与桌面截图证据。

### 2.2 非目标

- Office 内嵌图片 OCR、公式渲染/编辑、表格结构还原为数据库结构。
- `document_analysis` 用途/任务（见第 14 节决策）。
- 资料页子集解析、单页重解析/OCR、资料全文搜索/FTS/向量索引。
- SSE/Last-Event-ID、OpenAPI 生成、异步导入/导出 job、备份恢复/设置完整 API。
- 真实外部 AI 凭据的联网验收（自动化使用本地假 OpenAI-compatible 服务）。
- Phase 5 的评分/图片识别/练习等业务。

### 2.3 反目标

- 把 AI 返回内容直接写入 approved 题目或正式题库查询。
- 用占位题、空题或伪造的 usage/能力状态伪装成功。
- 用内存队列替代持久化任务，或让 CPU/外部命令阻塞 Tokio 核心线程。
- 将 API Key、主密钥、资料本地路径、页图路径暴露给前端、日志或任务结果。
- 为了测试删除安全检查、跳过校验或修改旧 `backend/`/`frontend/` 等 legacy 路径。

## 3. 约束

- Domain 不依赖 SQLx/Axum/Tauri；Application 不依赖 HTTP/Tauri 实现；API/Tauri 只调用 Application。
- 桌面和服务器共用一套业务逻辑、仓储、worker 和错误契约；不各自实现解析/AI 规则。
- 所有 ID 为 UUID；时间为 UTC 毫秒；成功/错误 envelope 继续沿用 Phase 3。
- 新迁移只增不改；当前迁移 4 条，Phase 4 新增 Migration 5。
- 旧 `backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/` 只读参考，不修改。
- 新增错误码仅在 `aqb-common::ErrorCode` 扩展，不改变已有数值。
- 断网时核心题库/资料管理与本地解析/OCR 可用；AI 断网不得阻塞启动或其他业务。
- 外部引擎通过进程调用；引擎缺失/语言包缺失给出明确诊断和错误，不伪装可用。
- 所有测试使用假引擎/假 AI 的确定性路径；真实 Poppler/Tesseract 集成测试可选、受环境门控。

## 4. 方案选择

### 方案 A：混合外部引擎（已选）

PDF 文本/页图用 Poppler CLI（`pdfinfo`、`pdftotext`、`pdftoppm`），图片 OCR 用 Tesseract CLI；DOCX/PPTX 用 Rust `zip` + XML，XLSX 用现有 `calamine`；XLSX 公式优先取公式文本。外部引擎封装在统一的 `DocumentParser` 端口后，测试注入 fake `CommandRunner`，真实二进制在开发/运行环境安装并在 `docs/DOCUMENT_ENGINES.md` 记录版本、许可证、离线安装与平台注意事项。

优点：成熟、可解释、与规范允许“封装原生/外部引擎”一致；本环境可通过 apt 安装 Poppler/Tesseract 做真实验证。代价：运行环境需系统依赖；Phase 7 需要打包/离线资源与许可证核对。

### 方案 B：纯 Rust（未选）

PDF 文本和渲染、OCR 全用 Rust crate。单二进制、离线分发简单，但 PDF 渲染覆盖和纯 Rust OCR 模型/精度/体积/许可证存在不确定性；本环境尚未验证，可能先消耗一个 spike 仍要退回混合方案。按用户选择不采用。

### 方案 C：只做接口与假 provider（未选）

先把流程、UI、任务和 AI 假实现做完，真实解析/OCR 留空。最快但不能满足“本地 PDF/Office/OCR 可用”，与 Phase 4 验收冲突，因此排除。

## 5. 架构与依赖边界

```text
API / Tauri Commands
        │
        ▼
Application services
  ContentService (已有)
  DocumentService  GenerationService  AiService  JobService
        │                 │                 │
        ├── ports: DocumentRepository / DocumentParser / DocumentFileStore
        ├── ports: AiRepository / AiClient / SettingsRepository
        └── ports: JobRepository / JobHandler
        ▼
Infrastructure (SQLite repositories, file storage, SecretStore, shared bootstrap)
        │
        ├── aqb-document  (Poppler/Tesseract/OOXML/image 实现)
        ├── aqb-ai        (OpenAI-compatible HTTP、prompt、JSON 解析/探测)
        └── aqb-jobs      (worker loop、租约/心跳、取消/重试、处理器注册)
```

- `aqb-domain` 增加资料、页、块、AI Provider/Model/生成、任务扩展的领域类型与校验。
- `aqb-application` 增加端口、DTO、错误与 `DocumentService`、`AiService`、`GenerationService`、任务/审核相关用例；解析/AI/HTTP 细节通过端口注入。
- `aqb-infrastructure` 实现 SQLite 仓储、文件/密钥适配、共享启动装配（`AppServices`）；不实现另一套业务规则。
- `aqb-document` 实现 `DocumentParser`/`DocumentCapabilities` 的外部进程与 OOXML/图片解析；依赖 `aqb-application` 的端口类型。
- `aqb-ai` 实现 `AiClient` 的 OpenAI-compatible 请求、重试、usage 事件、prompt 与严格 JSON 提取；依赖 `aqb-application` 的端口类型。
- `aqb-jobs` 实现持久化 worker、处理器注册与租约/心跳；依赖 `aqb-application` 的 `JobRepository`/`JobHandler`。
- 共享启动装配放在 `aqb-infrastructure::bootstrap`，由 server/desktop 调用，避免两处复制 Provider/Model/Key/解析器/worker 的接线。桌面用 `tauri::async_runtime::spawn`，服务器用 `tokio::spawn` 启动同一个 worker。
- 外部引擎配置通过环境/常量：`AQB_NEXT_POPPLER_DIR`（可选，默认 PATH）、`AQB_NEXT_TESSERACT_CMD`（默认 `tesseract`）、`AQB_NEXT_OCR_LANGUAGES`（默认 `chi_sim+eng`）、`AQB_NEXT_CHUNK_MAX_CHARS`（默认 12000）。这些值在后续设置阶段接入 Settings；Phase 4 通过环境/默认值即可运行，能力诊断端点展示实际生效值和版本，不返回完整本地路径。

新增依赖（实现计划中锁定版本）：`reqwest`（rustls + JSON）、`quick-xml`、`image`（PNG/JPEG/WebP/BMP/TIFF）、`tokio` 的 process/time/sync 特性；其余沿用 workspace 已有 `zip`、`calamine`、`rust_xlsxwriter`、`base64`、`sha2`、`tempfile`、`serde_json`。

## 6. 数据模型与 Migration 5

复用 Phase 2 已存在的表：`documents`、`document_pages`、`document_chunks`、`ai_providers`、`ai_models`、`ai_generation_jobs`、`ai_generation_items`、`ai_usage_logs`、`jobs`、`job_logs`、`app_settings`。不改旧迁移。

Migration 5（`20270101000005_phase4_documents_ai.sql`）只增加：

- `ai_generation_jobs.idempotency_key TEXT`，非空时唯一索引（用于生成/知识点提取请求幂等）。
- `jobs(kind, status, created_at)` 组合索引，支持任务列表筛选。

领域状态：

- Document：`uploaded → queued → parsing → parsed | partially_parsed | failed | cancelled`。`status` 表示最近一次解析任务的结果；旧页可在失败时保留供查看（见 7.3）。
- DocumentPage：`pending → succeeded | failed | skipped`；`extraction_method = text | ocr`。
- Job：沿用 `pending → running → succeeded | partial | failed | cancelled`；Phase 4 增加 running 的协作取消（见 8.2）。
- Generation：`pending → running → succeeded | partial | failed | cancelled`；`succeeded` 要求达到请求数量，`partial` 为有有效结果但不足量，零有效题为 `failed`。

关键字段规则：

- 文档原文存 Documents 区，页图存 Pages 区；数据库只存 UUID 落盘名/相对路径，DTO 不暴露 `stored_filename`/`relative_path`。
- `document_chunks` 按页持久化：每个 chunk 属于一个页，`page_numbers_json` 为该页编号数组，`char_start/char_end` 为该页 `content_text` 的字符区间，`content_hash` 为 chunk 文本 SHA-256；按页面顺序全局编号 `chunk_index`。生成时的页码校验直接使用 chunk 的页集合。
- 解析成功/部分成功后重建该文档的全部 chunks；解析完全失败且保留旧页时保留旧 chunks。`ai_generation_jobs.result_json` 只存安全摘要，不存原始 prompt/密钥/路径。

## 7. 资料域

### 7.1 上传与文件生命周期

- `POST /api/v1/documents` 接收 JSON：`{filename, content_base64, title?, bank_id?, auto_parse?}`。不使用 multipart，以保持 HTTP/Tauri 同一 Base64 契约（与 Phase 3 导入/导出一致）；HTTP 请求体上限 200 MiB，单文件解码后上限 100 MiB（图片 20 MiB），超过分别返回 413/41301（请求体上限可在解析层转 413）。
- 扩展名白名单：`pdf`、`docx`、`pptx`、`xlsx`、`png`、`jpg`、`jpeg`、`webp`、`bmp`、`tiff`。扩展名 + 魔数校验；OOXML 还校验 zip 内存在 `word/document.xml`、`ppt/slides/`、`xl/workbook.xml` 之一，避免伪装。文件类型不支持返回 415/41501。
- 文件名只作为展示：去除路径、控制字符，保留 basename；标题默认取去扩展名后的文件名，长度/非空校验。`bank_id` 若提供必须存在且未删除。
- 原文由现有 `FileStorage`（UUID + SHA-256 + 原子发布）写入 Documents 区；上传失败不留下 DB 记录/孤儿文件。
- 文档删除为软删除：取消 active 解析/OCR 任务、阻止旧任务再写，保留磁盘原文/页图（Phase 4 不做物理清理；备份/清理策略后续阶段定义）。列表默认不显示已删除，详情/解析/OCR/生成对已删除资料返回 404。

### 7.2 解析引擎与格式规则

- PDF：`pdfinfo` 获取页数/加密状态；拒绝加密/损坏文件（永久失败）；上限 2000 页。`pdftotext` 提取页文本；页文本非空白字符数 < `text_threshold`（默认 20）或 `force_ocr=true` 的页触发 OCR。`pdftoppm` 以 150 DPI 渲染页图，最长边限制 4000 px；页图存入 Pages 区。OCR 用 `tesseract`，`tessdata` 语言串由配置决定；OCR 文本的置信度取 TSV 识别词平均置信度。低文本页 OCR 失败但文本可用时保留文本并记录 warning；无可用文本且 OCR 失败的页为 failed。`force_ocr` 页 OCR 失败时允许回退文本并记录 warning。
- 图片：用 `image` 解码、校验尺寸、必要时缩放到最长边 4000 px；一图一页，必须 OCR。原图（或缩放后的规范图）作为页图保存；OCR 失败为 failed 页。
- DOCX：`zip` + `quick-xml` 读取正文段落/表格；按分页符（显式/渲染分页标记）近似逻辑页；无分页符时整篇为 1 页；表格按行、单元格以 tab 分隔；忽略页眉页脚与内嵌图片；不生成页图/不做 OCR。
- PPTX：按 presentation 顺序每张幻灯片一页；提取形状文本与表格文本，忽略图片/备注；不生成页图/不做 OCR。
- XLSX：`calamine` 每个工作表一页；优先读取公式文本，否则展示值；非空行按 tab 分隔并带工作表名；忽略图片/图表；不生成页图/不做 OCR。页数上限 2000；页文本上限 2,000,000 字符，超限该页 failed。
- OOXML/zip 防炸弹：限制单 entry 与解压总大小（100 MiB/entry、200 MiB 总预算，沿用上传上限的外部约束）；畸形 zip/XML 为永久失败；单页/单表错误只影响该页。
- 外部命令统一超时（默认 120 秒/命令，可由解析配置覆盖到合理范围），取消时终止子进程；失败错误区分可重试（超时、临时 I/O）与永久（格式不支持、加密、损坏、语言缺失）。引擎路径、版本、错误文本经诊断端点暴露，但去掉本地绝对路径。

### 7.3 页更新、状态与失败语义

- 全量解析/重解析总是处理全部页；不支持页子集（Phase 4 明确延期）。`POST /documents/{id}/parse` 创建 `document_parse` 任务；`POST /documents/{id}/ocr` 创建 `ocr` 任务，只对已有页图重跑 OCR（Office 无页图时返回 409/40901 可操作错误）。
- 文档有 active 的 `document_parse`/`ocr` 任务时，新的触发请求返回 409；`force=true` 取消旧任务后创建新任务。`latest_job_id` 是写栅栏：旧任务在页/块/状态写入前校验 `latest_job_id == job.id` 和作业所有权/取消状态，失败则停止且不覆盖。
- 页更新规则：成功页 upsert 为新结果；新结果失败的页若已有成功页则保留旧页内容/状态并记录 warning，否则写 failed 页；全量解析后超出新页数的旧页删除；OCR 任务只更新现有页的 OCR 文本/置信度/提取方式，失败保留旧内容。
- 文档最终状态：全部页成功 → `parsed`；部分页失败或 job partial → `partially_parsed`；没有任何成功页 → `failed`；取消 → `cancelled`。若重解析整体失败但旧页存在，保留旧页/chunks，文档状态为 `failed` 并在错误信息中说明“保留上次成功页面”；不把旧页面伪装成本次成功。
- 全量解析/OCR 完成后按成功页重建 chunks；页图先写入临时工作区，校验栅栏后才保存到 Pages 区；保存/DB 写失败时清理本次已写文件，避免孤儿。
- 进度：按页数/阶段更新 0–100；job 结果保存 `{pages_total, succeeded, failed, ocr_pages, warnings}` 等安全摘要。

### 7.4 API、Tauri 与页面

HTTP（`/api/v1`）：

- `POST /documents`（201）、`GET /documents`（分页/status/bank/q/include_deleted）、`GET /documents/{id}`、`DELETE /documents/{id}`。
- `POST /documents/{id}/parse`（202，`{force?, force_ocr?, ocr_languages?}`）、`POST /documents/{id}/ocr`（202，`{force?, ocr_languages?}`）。
- `GET /documents/{id}/pages`（分页，页摘要，不含正文/图片）、`GET /documents/{id}/pages/{page_no}`（正文 + 可选 `image_base64`/`image_mime_type`）、`GET /documents/capabilities`（Poppler/Tesseract/语言/限制诊断）。
- 所有文档/页 DTO 不返回存储路径；页图以 Base64 返回（与 Tauri 统一客户端契约）。

Tauri：与上述同名的精简命令（`list_documents`、`get_document`、`create_document`、`delete_document`、`parse_document`、`ocr_document`、`list_document_pages`、`get_document_page`、`document_capabilities`），错误映射 `CommandError`；命令测试覆盖参数/错误/无路径泄露。

Web：`/documents`（筛选、列表、上传对话框、引擎不可用提示）、`/documents/:id`（元数据、状态、最新任务进度、页分页、页文本/页图预览、重新解析/强制 OCR/OCR/删除/提取知识点/生成题目入口）。设置页增加只读“文档解析引擎”诊断卡片。

## 8. 任务队列与 Worker

### 8.1 队列扩展

在现有 `JobRepository` 上增加：

- 列表分页与过滤（kind/status/related_entity）、任务日志分页、追加日志、进度更新。
- 失败处理：可重试错误按 attempt/max_attempts 重新入队，永久错误或次数耗尽标记 failed；写入错误码/信息并保留日志。
- 协作取消：pending 直接 cancelled；running 只写 `cancel_requested=1`，由 handler/runner 最终置 cancelled。**这是对 Phase 2 “running 取消立即终态”行为的明确调整**，与 `DOMAIN_SPECIFICATION` 3.4 对齐；同步更新 Phase 2 任务测试与说明。
- 任务列表 API 返回任务摘要/进度/错误/关联实体（不返回内部 payload 原文），日志 API 返回脱敏消息。

所有最终状态写入必须带 `(job_id, worker_id, attempt)` 栅栏；旧 worker 的晚到结果不得覆盖。文档 `latest_job_id` 和生成记录状态作为第二层栅栏。

### 8.2 Worker 执行

- 一个进程内 worker（server 与 desktop 启动时各启动一个），可重复/多 worker 安全；领取使用现有条件 UPDATE，租约默认 30 秒，心跳约 10 秒，轮询间隔约 500 ms；启动/周期回收过期租约。
- `JobHandler` 按 `JobKind` 注册；Phase 4 注册 `DocumentParse`、`Ocr`、`KnowledgeExtraction`、`QuestionGeneration`。`JobContext` 提供进度、日志、取消检查、worker/attempt 信息；长 CPU/外部进程工作使用 `spawn_blocking`/异步子进程，不阻塞 Tokio 核心。
- 处理顺序：claim → heartbeat 守护 → handler → 栅栏检查 → complete/fail/requeue/cancel。取消/超时在页/chunk 边界检查，外部进程超时/取消时 kill。重启后过期 running 任务按既有 reclaim 规则重排或失败。
- 每次 handler 尝试都写 job 日志；任务失败后可在文档详情重新触发解析/OCR，或重新创建生成任务（Phase 4 不提供通用 `/jobs/{id}/retry`；保留自动重试与领域重触发）。
- 服务器/桌面的 worker 都以可重入的未来运行；Phase 4 的进程退出优雅关闭由 Phase 6 完整接入，当前依赖租约回收保证重启恢复。

### 8.3 API 与页面

- `GET /jobs`（kind/status/related_entity/分页）、`GET /jobs/{id}`、`GET /jobs/{id}/logs`、`POST /jobs/{id}/cancel`。
- Tauri 同名命令；任务列表/详情/日志只暴露安全摘要。
- Web `/jobs`：状态/类型筛选、进度、关联实体、取消、日志详情；运行中任务轮询刷新（不引入 SSE），终态停止轮询。

## 9. AI 域

### 9.1 Provider、Model、密钥与能力

- Provider 字段：名称（未删除唯一）、Base URL（`http`/`https`，拒绝 userinfo，去掉尾斜杠）、API Key 密文/末 4 位提示/has_key、超时（>0）、最大重试（>=0）、自定义 Header（字符串对象；禁止 `authorization`/`cookie`/`proxy-authorization`，避免与密钥冲突/泄露）、启用、最后测试时间/状态/消息、软删除。
- API Key 仅在创建/更新请求中以明文接收，经现有 `SecretStore` 加密；响应只返回 `has_api_key`、`api_key_hint` 和 `key_version`。编辑时省略 Key 表示保留，显式清除需单独字段。解密失败返回 503/50301，不得当作无 Key。
- Provider 删除：允许软删除并级联软删除其未删除模型；若仍被用途绑定，返回 409/40905，`force=true` 时清除相关绑定后删除。Model 删除同样在被绑定时返回 409/40905，`force=true` 时清除绑定后软删除。
- Model 字段：Provider、模型名（同 Provider 未删除唯一）、显示名、上下文窗口、最大输出、默认温度（0–2）、能力 JSON、启用、最后探测、软删除。能力结构 `{structured_output|json_mode|vision: {supported: bool|null, source: "probe"|"manual"|"default", checked_at, note}}`；API 支持手工写入（source=manual），探测覆盖为 source=probe。
- 用途：Phase 4 只暴露实际存在的 `knowledge_extraction` 与 `question_generation`；评分/图片识别/图片判分随 Phase 5 功能加入，`document_analysis` 明确移除（第 14 节）。绑定存 `app_settings` key `ai.purpose_bindings`（purpose→model_id|null），只允许 enabled 的 Model/Provider；显式 `model_id` 可覆盖绑定。缺失/禁用/删除绑定返回 409/40905 和可操作消息。
- Provider 探测：`POST /api/v1/ai/providers/{id}/test` 请求 `{model_id?, checks?}`；`checks` 省略/空数组默认 `["connectivity"]`，可选 `connectivity`/`structured_output`/`vision`。无 `model_id` 时只允许 connectivity（通过 `GET /models` 探测）；`structured_output`/`vision` 或任何模型级检查缺少 `model_id` 返回 422/42200；`model_id` 必须属于该 Provider（否则 422/42200）。有 `model_id` 时 connectivity 用 chat 探测；同步返回每项 `{ok, supported, error}`，只更新该显式模型的能力（`source=probe`）和 `last_probe_*`（connectivity 失败→failed；存在 unknown 能力→partial；否则 ok），Provider 的 `last_test_*` 仅在检查了 connectivity 时按 connectivity 结果更新。每次尝试写 usage（provider/model 快照，关联实体为 provider），Provider/Model 不存在或已删除返回 404，主密钥/密钥解密失败返回 503/50301，上游失败以每项结果返回 200，不伪装成功。
- 用量：每次 HTTP 尝试（含探测/重试）写 `ai_usage_logs`（提供者、模型、request_type、状态、延迟、HTTP 状态、tokens、错误、上游 request id、关联 generation）；不记录 API Key/完整 prompt。usage 列表 API 支持过滤/分页。

### 9.2 OpenAI-compatible 客户端

- `AiClient` 端口接收已解析的 Provider/Model + 解密后的 Key（由 Application 注入，不在 aqb-ai 读密钥）+ 消息/参数，返回文本、usage 与错误分类；`aqb-ai` 负责 URL、Header、超时、重试、JSON 提取、prompt 构建和探测。
- 端点：`GET {base}/models` 与 `POST {base}/chat/completions`；Base URL 规范化后拼接。`json_mode` 支持时发送 `response_format={"type":"json_object"}`，否则仅靠 prompt + 严格解析；`temperature` 使用 Model 默认或调用指定。
- 重试：429/5xx/网络/超时按 Provider max_retries 重试（有上限的短暂退避），4xx 鉴权/请求错误不重试；每次尝试生成一条 usage 事件。错误消息脱敏/截断，不回显 Key、Authorization 或输入全文。
- 严格 JSON 提取：去 BOM/代码围栏，优先直接解析，再从首个 `{` 到匹配的 `}` 提取对象；拒绝数组/非对象/尾随垃圾。无效 JSON 作为永久内容错误。

### 9.3 知识点提取

- 创建：`POST /api/v1/ai/knowledge-extractions`（202）`{bank_id, document_id, page_from?, page_to?, model_id?, instructions?, idempotency_key?}`。校验资料已成功解析、页范围合法、存在该范围内的文本 chunks；解析 question_generation? 这里使用 `knowledge_extraction` 绑定（或显式 model_id）。创建 generation（task_type=knowledge_extraction）与 job（kind=knowledge_extraction）原子写入。
- Worker：按 chunk 顺序调用 AI（同一 chunk 页码在 prompt 中标注），每条返回 `{knowledge_points:[{name,description,page_numbers,source_excerpt}]}`；页码必须是该 chunk 页集合的子集，名称非空且长度合法；无效 chunk 记录错误并继续。所有 chunk 处理后：
  - 若无可用 chunk 文本 → failed；若全部 chunk 失败 → failed；部分 chunk 失败但有成功处理 → partial；全部 chunk 处理且无提取结果 → succeeded（空结果合法）。
  - 在最终提交阶段将成功提取的知识点按名称 upsert 为同题库 active 根知识点，`origin=ai`、`source_ai_job_id=generation_id`、`source_document_id`、来源页码/摘录；同名已有 active 根节点不覆盖人工名称，只在描述/来源为空时补全，记录 created/existing；不创建子知识点。写 generation result（chunk 统计、created/existing、errors）。
  - 分块/知识点/生成状态写入受 job 栅栏保护；重试/重复执行由根节点唯一名保证不重复。
- result 只含安全摘要与知识点 ID/名称；原始 AI 响应不进入 API。

### 9.4 题目生成

- 创建：`POST /api/v1/ai/generations`（202）`{bank_id, document_id?, knowledge_point_ids?, category_id?, count?, question_types?, difficulty?, model_id?, instructions?, auto_extract_knowledge=true, idempotency_key?}`。
- 前置校验与缺省值：题库存在；至少提供 document_id 或 knowledge_point_ids；资料至少有成功解析页；知识点同题库 active；分类同题库；用途 `question_generation` 绑定或显式模型可用（409/40905）。`count` 省略默认 10、范围 1..50；`question_types` 省略默认 `[single_choice, multiple_choice, true_false, short_answer]`，显式空数组拒绝，非空时必须全为合法题型；`difficulty` 省略默认 `medium`；这些默认值在 Phase 4 使用常量（与 legacy `generation.defaults` 一致），从 Settings 读取/修改留 Phase 6。
- 有效知识点集合与来源：显式 `knowledge_point_ids` 非空时有效集合=显式集合，不做自动提取；否则若 `auto_extract_knowledge=true` 且提供 document_id，worker 用同一生成模型按资料 chunks 自动提取知识点并幂等 upsert，有效集合=自动提取的知识点 ID（这些 ID 允许被候选题目引用，与 legacy 一致）；自动提取失败或零结果时有效集合为空并回退资料页文本。有效集合非空时，来源文本只由知识点名称/描述/来源页码/来源摘录组成（不读取资料 chunks），allowed pages=知识点来源页并集，allowed KP IDs=有效集合；生成题目的 `source_document_id` 仅当有效集合的全部知识点共享恰好一个未删除来源资料时取该资料，否则为 null（显式 document_id 不覆盖该归属）。有效集合为空时，来源文本由资料成功页/分块带页标记组成，allowed pages=资料成功页集合，allowed KP IDs=空，`source_document_id`=请求 document_id。
- 来源文本/上下文：按 `AQB_NEXT_CHUNK_MAX_CHARS`（默认 12000）限制，超限截断并标记 `truncated`；prompt 要求只返回 `{"questions":[...]}`，字段为 `type, stem, options, answer_json, reference_answer, explanation, difficulty, default_score, scoring_rubric, knowledge_point_ids, page_numbers/source_page_numbers, source_excerpt`。使用题目生成 prompt 与请求中的数量/题型/难度/补充要求/allowed pages/allowed KP IDs（无有效知识点时明确要求 `knowledge_point_ids` 为空数组）。
- 输出校验（逐候选）：题型必须在请求集合；题干非空且批内去空白/casefold 去重；`knowledge_point_ids` 必须是有效集合子集，有效集合为空时必须为空数组；页码必须是整数数组且属于 allowed pages；完整题目按现有 Domain/ContentService 规则校验（选项/答案/分值/评分标准）；超过请求数量的候选忽略，不创建占位题。校验失败的候选记录在 result `skipped[{index, reason}]`，不生成 Question/GenerationItem。
- 落库：每个有效候选创建 Question（`created_via=ai`、`ai_generated=true`、`ai_generation_job_id=generation_id`、`review_status=pending_review`、按上文规则计算的来源资料/候选页码/摘录、`change_type=ai_generate`）和对应 `ai_generation_items`（item_index、question 快照、pending_review）；同一生成的所有题目+items+generation 最终状态在一个事务中提交，并在事务前做 job 所有权/取消栅栏检查，避免重试/旧 worker 重复写入。若重试发现 generation 已终态，直接返回既有结果不重复调用 AI。
- 状态：有效题数 >= 请求数 → succeeded；0 < 有效题数 < 请求数 → partial；0 有效题/无有效 JSON/上游最终失败 → failed。`generation.result_json` 保存 `{requested, generated, skipped, auto_extracted, truncated_source, counts}`；`result_count` 为有效题数。任何情况下都不自动审核通过。
- 幂等：请求可带 `idempotency_key`（非空、≤200）；同 key 且规范化参数相同返回既有 generation/job，不重复创建/调用；同 key 不同参数返回 409；无 key 每次新建。数据库唯一索引保证并发安全。

### 9.5 AI API/Tauri/Web

- Provider：`GET/POST /ai/providers`、`GET/PUT/DELETE /ai/providers/{id}`（delete 支持 `force`）、`POST /ai/providers/{id}/test`。
- Model：`GET/POST /ai/models`（provider_id 过滤）、`GET/PUT/DELETE /ai/models/{id}`（force 处理绑定）。
- Bindings：`GET/PUT /ai/bindings`（返回可用模型列表与当前绑定；PUT 局部更新，null 解绑）。
- Usage：`GET /ai/usage`（过滤/分页）。
- Generation/Extraction：`POST /ai/knowledge-extractions`、`POST /ai/generations`、`GET /ai/generations`（task_type/status/bank/document 过滤/分页）、`GET /ai/generations/{id}`（含 items/result/job 摘要）；审核使用 `POST /ai/generations/{id}/confirm` / `reject`（question_ids 或 all，reject 必填原因），并新增单题 `POST /questions/{id}/review` 与 `GET /questions/{id}/reviews`。所有写审核同步 questions、review_events、ai_generation_items.review_status/reviewed_at/rejected_reason；确认前再次校验题目当前内容/引用，批量跳过非法/非 pending 项并返回 skipped。
- Tauri：上述资源对应的命令（Provider/Model/Bindings/Test/Usage/Generations/Review/Document 关联命令）；错误映射 CommandError；命令测试覆盖 Key 不返回/错误映射/无路径泄露。
- Web `/ai/providers`：Provider 列表/创建/编辑/删除、Model 列表/创建/编辑/删除、能力编辑、绑定、探测、用量表。
- Web `/generate`、`/generations`、`/generations/:id`：生成/提取表单与历史、任务进度/日志、结果与审核（单个/批量确认/驳回原因）、失败/部分结果可读。题目详情页为 pending AI 题提供审核按钮与审核记录。

## 10. 来源选择题与审核闭环（Phase 3 延期项）

- 题目编辑页（创建模式）增加来源资料选择：资料下拉 + 页码输入（正整数、逗号/空格分隔、必须在所选资料页数内）+ 来源摘录；不选资料时保持 null。后端 `prepare_question` 增补页码范围校验（资料存在且未删除、页码 1..page_count、去重排序）。编辑模式来源仍只读，不提供选择器（Phase 3 决定）。
- AI 生成题目的来源由 worker 写入并显示在详情；详情页可跳转到来源资料（如存在）。
- 题目详情页显示审核状态/驳回原因/审核记录；pending AI 题可确认/驳回，写 review event；已审核记录不可修改。生成批次详情可批量确认/驳回，结果保留 skipped 原因与 counts。
- 审核不生成题目版本（沿用 Phase 3），但同步 `ai_generation_items` 与 `question_review_events`；正式查询、练习等仍只接受 approved/active/未删除。

## 11. 错误码、DTO 与安全

- `ErrorCode` 增加：`FileTooLarge=41301`（HTTP 413）、`UnsupportedMedia=41501`（HTTP 415）、`ModelCapability=40905`（HTTP 409）。其余沿用既有：Validation 42200、Conflict 40901、Unavailable 50301、Internal 50001、NotFound 40401、BadRequest 40001。
- API/Tauri 的 JSON/Query/Path/Base64/校验/repository 错误映射沿用 Phase 3 的统一 envelope；文档请求体截断/过大和文件类型错误分别使用 413/415；AI 上游失败在异步任务中记录 failure，在探测接口中以每项结果返回 200，不伪造成功。
- DTO 不返回：主密钥、API Key 密文、完整 Key、PostgreSQL/SQLite 路径、文件系统路径、原始 prompt、内部 job payload。日志/错误消息截断并脱敏，不包含 Authorization/Key/文档全文。
- AI Key 只在服务端解密到内存中用于请求；不写入日志、任务结果、前端状态或 localStorage。前端 Provider 表单的 Key 输入为一次性密码字段。
- 上传/解析/OCR 不依赖 AI；AI 断网或 Provider 不可用时，启动、资料管理和本地解析不受影响。
- 文档/页图访问只经业务 API/命令，数据目录不作为静态资源公开；页图 Base64 仅返回请求的页，列表不批量返回正文/图片。

## 12. 测试与验证计划

- Domain/Application 单元与契约测试：文档状态/页码/来源校验、AI Provider/Model/绑定/能力/生成候选校验、幂等参数比较、审核事件同步。
- Job 测试：使用真实 SQLite 与 fake handler，覆盖 claim/heartbeat/lease 过期 reclaim、协作取消、自动重试/耗尽、日志/进度、worker/attempt 栅栏、旧 worker 晚到结果、事务/状态一致性。
- Document 测试：fake `CommandRunner` 覆盖 Poppler/Tesseract 成功/超时/缺失/语言缺失/失败页；生成的最小 PDF/DOCX/PPTX/XLSX/图片 fixture 验证格式与页码；页更新/保留旧页/失败/部分成功/chunks 重建；可选真实 Poppler/Tesseract 集成测试（环境门控）在本机安装后运行。
- AI 测试：本地 Axum 假 OpenAI-compatible 服务覆盖 chat/models、429/5xx/超时重试、JSON/结构化输出/vision 探测、usage；fake `AiClient` 覆盖生成/提取的校验、部分/失败、自动提取、幂等、pending 审核、批量审核和事务回滚；密钥永不出现在响应/日志。
- API/Tauri 契约测试：文档上传/解析/页/能力、Provider/Model/Key 脱敏/绑定/探测/用量、生成/提取/审核、Jobs、错误码 413/415/40905、无路径/密钥泄露。
- Web 测试：Documents/Generation/Providers/Jobs/Review/来源选择器组件与路由；用 mock client 覆盖加载/空/错误/409/上传/探测/审核/轮询停止。
- 运行验证：隔离数据根启动 server + worker；本机安装 Poppler/Tesseract 后对真实 fixture 执行解析/OCR、生成/审核、任务取消/重启恢复；使用本地假 OpenAI 服务完成生成闭环；Tauri Xvfb 截取新页面截图；记录引擎版本/许可证/离线安装。
- 门禁：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`pnpm install --frozen-lockfile`、Web lint/typecheck/test/build、Tauri debug no-bundle。真实引擎集成测试在缺少工具的环境中跳过但必须在本机验证并记录。

## 13. 文档与交付

- 本设计、`docs/PHASE_4_PLAN.md`、`docs/PHASE_4_REPORT.md`、`docs/DOCUMENT_ENGINES.md`；更新 `NEXT_README.md` 的 Phase 4 状态、入口、运行/验证命令、依赖与延期项。
- 报告保留 Phase 3 的 10 节格式，记录实际引擎版本/许可证/离线安装、测试精确数量、HTTP/Tauri 运行证据、截图、独立审查结果、已知问题与延期项。
- 新增 `/api/v1` 文档/AI/Jobs 端点与 Tauri 命令的说明；OpenAPI/统一生成仍留 Phase 6。

## 14. 明确决策与延期

1. `document_analysis`：明确不做；从 Phase 4 的公开 `AiPurpose`/任务入口移除，不创建 handler；旧数据库 CHECK 值保留仅为兼容，不在 API/UI/新代码中暴露。Phase 4 报告记录该决策及后续清理建议。
2. Office 内嵌图片 OCR、公式渲染：非目标；只提取文本/表格/逻辑页/工作表；UI/文档明确说明。
3. 页子集解析/单页 OCR/资料全文搜索：Phase 4 不做；全量解析、OCR 重跑、chunks 索引可用，后续阶段扩展。
4. 异步导入/导出 job、OpenAPI/SSE：Phase 6；Phase 4 现有同步导入导出不变，任务页用轮询。
5. AI 用途：Phase 4 只暴露 `knowledge_extraction`、`question_generation`；评分/图片识别/图片判分绑定和 UI 随 Phase 5 加入。
6. 真实外部 AI：Phase 4 自动化只用本地假服务；真实凭据和网络环境在目标环境复核（R-19）。
7. Provider 自定义 Header 不允许 `authorization`/`cookie`/`proxy-authorization`；其他 Header 返回可见，文档提示不得放秘密。
8. 外部引擎依赖通过环境/常量配置，Settings UI 的完整 AI/OCR 配置与审计留 Phase 6；Phase 4 提供只读诊断。
9. 文档物理删除/孤儿清理与备份范围留后续阶段；Phase 4 软删除 + 保留文件。

## 15. 建议的实施计划边界

计划将按依赖顺序拆为：领域与 Migration 5、任务队列/worker 扩展、`aqb-document` 解析器与 fake 测试、文档仓储/服务/job handler、文档 API/Tauri/Web、AI 仓储/密钥/Provider/Model/绑定、`aqb-ai` 客户端/探测/prompt、提取与生成服务/审核/幂等、AI API/Tauri、Providers/Generation/Review/Jobs Web、来源选择器/设置诊断、共享 bootstrap 与 worker 启动、文档/运行取证/全量门禁与独立审查。每个任务先写失败测试并跑红，再实现、跑绿、提交；最后在本分支独立整分支审查并修复 Critical/Important。

## 16. Builder-check 决议

独立 builder-check 提出的 4 个契约问题已按上述内容固定：

1. 自动提取的知识点 ID 是“有效知识点集合”的一部分，可作为生成候选的 `knowledge_point_ids`；只有显式/自动提取都为空时，候选的知识点数组才必须为空。
2. `count`/`question_types`/`difficulty` 省略时使用与 legacy `generation.defaults` 一致的常量默认值（10；单选/多选/判断/简答；medium）；显式非法值或空题型数组仍拒绝。
3. 仅知识点生成时来源文本取知识点名称/描述/来源页码/摘录，不读资料 chunks；题目 `source_document_id` 仅在有效知识点共享单一未删除来源资料时归属，否则为 null；资料页生成时才归属请求 document_id。
4. Provider 探测的 `model_id` 可选；无 model_id 只允许 connectivity（`GET /models`），模型级检查必须显式指定 model_id；能力/`last_probe` 只写该显式模型，Provider `last_test` 仅在检查 connectivity 时更新。
