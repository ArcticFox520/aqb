# AQB Next Phase 4 实施计划：资料和 AI

> 状态：**已完成**（2027-01-01）。实现、全量门禁、真实 HTTP/Tauri 运行取证与独立整分支审查见 [PHASE_4_REPORT.md](PHASE_4_REPORT.md)。

> **For agentic workers:** REQUIRED SUB-SKILL: Use `executing-plans` to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. 本计划采用会话内 native 执行 + 结束前独立整分支审查。

**Goal:** 交付本地优先的资料解析/OCR、持久化任务 worker、AI Provider/Model/绑定/探测/用量、知识点提取、题目生成、人工审核、来源选择，以及对应的 HTTP/Tauri/Web 页面。

**Architecture:** 业务规则和 use case 在 `aqb-domain`/`aqb-application`；SQLite/文件/密钥/启动装配在 `aqb-infrastructure`；`aqb-document`、`aqb-ai`、`aqb-jobs` 是可注入的适配器；Axum 与 Tauri 只做薄适配；Web 通过统一 `AqbClient`。文档/生成任务的最终业务写入带 `(job_id, worker_id, attempt)` 栅栏，生成题目初始 `pending_review`，AI Key 不出后端。

**Tech Stack:** Rust 1.94+ / SQLx SQLite / Axum 0.8 / Tauri 2 / React 19 / TypeScript / Vite 8 / Base Nova / TanStack Query / TanStack Table / React Hook Form / Zod / Sonner / Poppler CLI / Tesseract CLI / reqwest (rustls) / quick-xml / image / calamine / zip。

**Spec:** [PHASE_4_DESIGN.md](PHASE_4_DESIGN.md)（已批准）；`AGENT_EXECUTION.md` 第 5/8/10/11/12/13/14/18 节；`docs/MIGRATION_PLAN.md` Phase 4；`docs/DOMAIN_SPECIFICATION.md` 2.2/2.3/3.3/3.4/5.8/5.9/5.13。

## Global Constraints

- 旧 `backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/` 不修改、不删除；旧 README/旧 docs 不改；`AGENT_EXECUTION.md` 保持未跟踪不修改。
- Domain 不依赖 SQLx/Axum/Tauri；Application 不依赖 HTTP/Tauri 实现；API/Tauri 只调 Application；桌面和服务器共用业务逻辑。
- 迁移只增不改；Phase 4 新增 `migrations/20270101000005_phase4_documents_ai.sql`；已有迁移 1–4 不修改。
- 成功 envelope 与错误码沿用 Phase 3；Phase 4 增加 `FileTooLarge=41301`、`UnsupportedMedia=41501`、`ModelCapability=40905`；不改变已有数值。
- 文档上传为 Base64 JSON：单文件解码后 100 MiB、图片 20 MiB、请求体 200 MiB；不允许路径/密钥/原始 payload 进入 API。
- 外部引擎缺失或语言缺失必须明确报错；测试使用 fake；真实 Poppler/Tesseract 集成测试在工具存在时运行并在运行验证阶段执行。
- 所有 AI 生成题必须 `pending_review`；生成失败/部分成功不得伪造题目；无有效题失败；任何情况下不自动审核通过。
- 测试先行：每个任务先写失败测试并跑红，再实现并跑绿；每个任务结束提交。
- 不使用 SSE；Web 运行中任务用轮询；异步导入导出/OpenAPI/备份恢复等按设计延期。

## Review Focus

1. 文档解析/OCR 的旧任务在 force/取消/重新解析后写入旧页、旧 chunks 或覆盖新文档状态；旧任务必须被 `latest_job_id` + job fence 拒绝且不留下孤儿页图。
2. AI 生成重试/重复请求/部分成功时重复创建题目或重复审核生成项；同 `idempotency_key` 同参数只产生一次结果，0 有效题失败且不留下可审核的假题目。
3. API Key、Authorization、主密钥、文档本地路径、原始 prompt 出现在 HTTP/Tauri 响应、错误、日志、usage 或 job payload 中；Provider 响应只能有 `has_api_key`/末 4 位。
4. 审核状态与生成项/review_events 不同步，或非法审核状态可以确认/驳回；只有 pending 题可审核，确认需重新校验，拒绝需原因，默认列表仍隐藏未审核/拒绝题。
5. 外部引擎缺失、OCR 语言缺失、损坏/加密/超限文件被伪装成成功；必须给出可操作错误/诊断，页失败语义正确，且核心资料管理不依赖 AI。

---

### Task 1: Domain 类型、错误码与 Migration 5

**Files:**
- Create: `crates/aqb-domain/src/document.rs`, `crates/aqb-domain/src/ai.rs`, `crates/aqb-domain/src/generation.rs`
- Modify: `crates/aqb-domain/src/jobs.rs`, `crates/aqb-domain/src/lib.rs`, `crates/aqb-common/src/lib.rs`
- Create: `migrations/20270101000005_phase4_documents_ai.sql`
- Test: `crates/aqb-domain/tests/phase4_rules.rs`；Modify: `crates/aqb-infrastructure/tests/database_foundation.rs`

**Interfaces:**
- Produces: `DocumentStatus`、`Document`、`DocumentPageStatus`、`ExtractionMethod`、`DocumentPage`、`DocumentChunk`（字段与 `documents`/`document_pages`/`document_chunks` 对齐，`Document.chunk_count` 为查询附加字段）；`AiPurpose { KnowledgeExtraction, QuestionGeneration }`；`AiProvider`、`AiModel`、`AiCapabilityKind`、`AiCapability`、`AiCapabilitySource`、`AiUsageStatus`、`AiUsageRecord`、`AiUsageLog`；`GenerationTaskType`、`GenerationStatus`、`Generation`、`GenerationItem`；`JobLogLevel`、`JobLog`。
- Produces: `UploadFormat` + `validate_upload_format(filename, bytes) -> Result<UploadFormat, ValidationError>`（扩展名与魔数匹配）；`validate_original_filename`；`normalize_name/description` 复用内容模块。
- Produces: `JobKind` 移除 `DocumentAnalysis` 并增加 `Hash`；`JobKind::parse("document_analysis") == None`。
- Produces: `ErrorCode::{FileTooLarge=41301, UnsupportedMedia=41501, ModelCapability=40905}`。
- Migration 5：`ALTER TABLE ai_generation_jobs ADD COLUMN idempotency_key TEXT;`、`CREATE UNIQUE INDEX uq_ai_generation_jobs_idempotency ON ai_generation_jobs(idempotency_key) WHERE idempotency_key IS NOT NULL;`、`CREATE INDEX idx_jobs_kind_status_created ON jobs(kind, status, created_at);`。

- [ ] **Step 1: 写失败测试**：`phase4_rules.rs` 断言以下行为：
  - `job_kind_no_longer_exposes_document_analysis`：`JobKind::parse("document_analysis").is_none()`，`JobKind::parse("document_parse") == Some(JobKind::DocumentParse)`。
  - `upload_format_requires_matching_magic`：`.pdf` + `%PDF-` 通过；`.pdf` + PNG 魔数失败；`.docx` + 普通 zip 但没有 `word/document.xml` 失败；`.png` + PNG 通过；超长/空文件名失败。
  - `document_and_generation_status_roundtrip`：各状态 `as_str/parse` 往返；未知值返回 `None`。
  - `ai_purpose_only_exposes_phase4_purposes`：仅 `knowledge_extraction`/`question_generation` 可解析；`document_analysis` 返回 `None`。
  - `ai_capability_serde_shape`：序列化 `json_mode`/`vision` 为 snake_case 对象且 `supported` 可为 null。
  - `new_error_codes_have_stable_values`：41301/41501/40905。
  - `database_foundation` 扩展：显示旧库应用 1–4 后运行迁移 5，已有 `ai_generation_jobs` 行保留且 `idempotency_key` 为空；唯一索引拒绝重复非空 key。

```rust
assert_eq!(JobKind::parse("document_analysis"), None);
assert_eq!(ErrorCode::ModelCapability.as_i32(), 40905);
assert!(validate_upload_format("x.pdf", b"%PDF-1.7").is_ok());
assert!(validate_upload_format("x.pdf", b"\x89PNG\r\n\x1a\n").is_err());
```

- [ ] **Step 2: 跑红**：`cargo test -p aqb-domain --test phase4_rules; cargo test -p aqb-infrastructure --test database_foundation`，确认类型/迁移缺失失败。
- [ ] **Step 3: 实现**：新增 domain 模块并导出；补充 `validate_upload_format`（PDF/PNG/JPEG/WebP/BMP/TIFF/OOXML zip 校验）；补充错误码；写 Migration 5；移除 `DocumentAnalysis`。
- [ ] **Step 4: 跑绿并检查**：上述两条命令通过；`cargo fmt --all -- --check`。
- [ ] **Step 5: 提交**：`git add crates/aqb-domain crates/aqb-common migrations/20270101000005_phase4_documents_ai.sql crates/aqb-infrastructure/tests/database_foundation.rs`；`git commit -m "feat: add phase 4 domain model and migration"`。

---

### Task 2: Job repository/service 扩展（协作取消、重试、日志、进度、列表）

**Files:**
- Create: `crates/aqb-application/src/jobs.rs`（`JobFilter`、`JobFailureOutcome`、`JobService`、`JobError`、`JobView` 所需基础类型）
- Modify: `crates/aqb-application/src/repositories.rs`（`JobRepository` 新方法）、`crates/aqb-application/src/lib.rs`、`crates/aqb-infrastructure/src/repositories/jobs.rs`
- Test: `crates/aqb-infrastructure/tests/repositories.rs`、`crates/aqb-infrastructure/tests/jobs_service.rs`

**Interfaces:**
- `JobRepository` 新增：`list(&JobFilter) -> Page<Job>`、`list_logs(job_id, page, page_size) -> Page<JobLog>`、`append_log(job_id, JobLogLevel, message, details, now) -> JobLog`、`update_progress(id, worker_id, attempt, progress, now) -> bool`、`retry_or_fail(id, worker_id, attempt, retryable, error_code, error_message, now) -> Option<JobFailureOutcome>`、`finish_cancelled(id, worker_id, attempt, now) -> bool`。
- `JobFilter { kind: Option<JobKind>, status: Option<JobStatus>, related_entity_type: Option<String>, related_entity_id: Option<String>, page: i64, page_size: i64 }`；`JobFailureOutcome { Retried, Failed }`。
- `JobService::new(Arc<dyn JobRepository>)`；`list(filter) -> Result<Page<Job>, JobError>`、`get(id)`、`logs(id, page, page_size)`、`cancel(id)`。
- `cancel` 语义：`pending → cancelled` 立即终态；`running → cancel_requested=1`、状态仍 `running`；终态返回当前 job。`complete` 对已成功/部分完成的 running job 允许 worker/attempt 栅栏内完成（不因 late cancel_requested 拒绝）；`finish_cancelled` 要求 running + worker/attempt + cancel_requested=1；`retry_or_fail` 仅在 running + worker/attempt + cancel_requested=0 时生效，重试时清空 worker/lease/error/finished_at、attempt+1、status pending。

- [ ] **Step 1: 写失败测试**：
  - 更新 `jobs_enqueue_claim_complete_fail_and_cancel`：pending cancel 仍立即 cancelled。
  - 将 “running cancel terminal” 测试改为 `running_cancel_is_cooperative`：claim 后 cancel 返回 `Running` 且 `cancel_requested=true`；`finish_cancelled` 后为 `Cancelled`；旧 worker/attempt 的 complete/finish 返回 false。
  - `retry_or_fail_requeues_until_max_attempts`：第一次 retryable → `Retried`、pending、attempt 2；耗尽或 `retryable=false` → `Failed` 并写 error/finished_at。
  - `job_logs_progress_and_list_filters`：append 两条日志可倒序/分页查询；progress 受 worker/attempt 栅栏；list 按 kind/status/related entity 过滤并按创建时间倒序。
  - `job_service_maps_missing_and_cancels`：不存在 get/logs/cancel 返回 NotFound；cancel pending/running 行为正确。
- [ ] **Step 2: 跑红**：`cargo test -p aqb-infrastructure --test repositories --test jobs_service`。
- [ ] **Step 3: 实现**：扩展 trait 与 SQLite 实现；新增 JobService/JobError 映射；保持既有 enqueue/claim/heartbeat/reclaim 行为，只调整取消语义和新增方法。
- [ ] **Step 4: 跑绿**：上述测试 + `cargo test -p aqb-infrastructure --test repositories --test jobs_service`。
- [ ] **Step 5: 提交**：`git add crates/aqb-application/src/jobs.rs crates/aqb-application/src/repositories.rs crates/aqb-application/src/lib.rs crates/aqb-infrastructure/src/repositories/jobs.rs crates/aqb-infrastructure/tests/repositories.rs crates/aqb-infrastructure/tests/jobs_service.rs`；`git commit -m "feat: extend job queue lifecycle and service"`。

---

### Task 3: Worker 运行时与处理器协议

**Files:**
- Create: `crates/aqb-application/src/jobs.rs` 追加 `JobFence`、`JobHandler`、`JobContext`、`JobOutcome`、`JobOutcomeStatus`、`JobFailure`
- Modify: `crates/aqb-jobs/Cargo.toml`、`crates/aqb-jobs/src/lib.rs`
- Create: `crates/aqb-jobs/src/dispatcher.rs`、`crates/aqb-jobs/src/worker.rs`
- Test: `crates/aqb-jobs/tests/worker.rs`

**Interfaces:**
- Produces: `JobFence { job_id, worker_id, attempt }`；`#[async_trait] JobHandler::handle(&self, job: &Job, ctx: &JobContext) -> Result<JobOutcome, JobFailure>`；`JobOutcome { status: Succeeded|Partial|Cancelled, result: Option<Value> }`；`JobFailure { retryable: bool, code: String, message: String }` 及构造器。
- `JobContext` 提供 `fence()`、`job_id()`、`worker_id()`、`attempt()`、`is_cancelled()`、`cancellation_flag() -> Arc<AtomicBool>`、`progress(percent)`、`log(level, message, details)`；构造由 worker 提供，context 持 `Arc<dyn JobRepository>`。
- `JobDispatcher { register(kind, Arc<dyn JobHandler>), handler(kind) }`；`JobWorker::new(Arc<dyn JobRepository>, Arc<JobDispatcher>, WorkerConfig)`；`WorkerConfig` 默认租约 30s、心跳 10s、取消轮询 500ms、轮询 500ms、回收 30s，测试可缩短；`run_once() -> Result<Option<Job>, WorkerError>`、`reclaim_expired()`、`run()`。
- `run_once`：claim → 启 heartbeat/cancel watcher → handler → 停止 watcher → 按结果调用 complete / finish_cancelled / retry_or_fail。无 handler 时永久失败，写入日志。

- [ ] **Step 1: 写失败测试**（`crates/aqb-jobs/tests/worker.rs` 使用内存 fake `JobRepository` 实现 trait，实现 worker 使用的方法，其余 `unimplemented!()`）：
  - `worker_runs_success_handler_and_completes`：handler 写入 progress/log 后返回 Succeeded，job 变 succeeded，result 保存，进度/日志存在。
  - `worker_retries_retryable_failure_then_succeeds`：handler 第一次返回 `retryable=true`，job 回 pending attempt 2；第二次成功。
  - `worker_marks_permanent_failure_and_handles_cancel`：永久失败→failed；另一 job 在 handler 中等待 cancel flag，cancel 请求后返回 Cancelled→cancelled。
  - `worker_fails_when_handler_missing`：未注册 kind 的 job 进入 failed 且错误为 handler_missing。
  - `worker_attempt_fence_rejects_stale_handler_writes`：旧 worker/attempt 的 complete/finish 调用不生效（fake 记录栅栏参数）。
- [ ] **Step 2: 跑红**：`cargo test -p aqb-jobs --test worker`。
- [ ] **Step 3: 实现**：JobContext/Handler 类型；dispatcher 使用 `HashMap<JobKind, Arc<dyn JobHandler>>`；worker watcher 并发心跳/取消轮询并在 handler 返回时 abort/await；结果处理按上文。测试用 `tokio::time::sleep` 或通知确保确定性。
- [ ] **Step 4: 跑绿**：`cargo test -p aqb-jobs --test worker`。
- [ ] **Step 5: 提交**：`git add crates/aqb-application/src/jobs.rs crates/aqb-jobs`；`git commit -m "feat: add persistent job worker runtime"`。

---

### Task 4: `aqb-document` 核心（命令执行、PDF、图片 OCR、引擎诊断）

**Files:**
- Create: `crates/aqb-application/src/document/{mod.rs, parser.rs, error.rs}`（`DocumentParser`、`ParseRequest`、`ParseConfig`、`ParsedDocument`、`ParsedPage`、`OcrRequest`、`OcrResult`、`DocumentCapabilities`、`DocumentLimits`、`EngineStatus`、`DocumentFileError`、`DocumentFileStore`）
- Modify: `crates/aqb-application/src/lib.rs`、`crates/aqb-document/Cargo.toml`
- Create: `crates/aqb-document/src/{lib.rs,runner.rs,pdf.rs,ocr.rs,image_input.rs}`
- Test: `crates/aqb-document/tests/document_parser.rs`

**Interfaces:**
- `DocumentLimits::default()`：文件 100MiB、图片 20MiB、请求体 200MiB、最大 2000 页、页文本 2,000,000 字符、chunk 12000、PDF 150 DPI、页图最长边 4000、文本阈值 20、默认 OCR 语言 `chi_sim+eng`；可通过 env/配置覆盖 OCR 语言、命令路径、chunk 长度（值由 bootstrap 读取）。
- `DocumentParser` trait：`async parse(ParseRequest) -> Result<ParsedDocument, ParseError>`、`async ocr(OcrRequest) -> Result<OcrResult, ParseError>`、`async capabilities() -> DocumentCapabilities`；`ParseError { message, retryable }`；`ParsedPage` 含 `page_no, status, extraction_method, text, ocr_confidence, image_file, width, height, char_count, error_message, warning`。
- `ExternalDocumentParser` 构造：`new(engine: DocumentEngineOptions, limits: DocumentLimits)`；内部 `CommandRunner` trait 支持 fake；`RealCommandRunner` 用 `tokio::process::Command`（timeout/kill on cancel）。`DocumentEngineOptions { poppler_dir: Option<PathBuf>, tesseract_cmd: String, default_ocr_languages: String }`。
- 支持 PDF：`pdfinfo` 页数/加密，`pdftotext -layout` 全量文本（按 form-feed 分页），`pdftoppm -png -r <dpi> -scale-to <side>` 批量生成 workspace 页图；文本空白字符少于阈值或 force_ocr 的页调用 Tesseract（TSV 解析文本/置信度）；页图失败只产生 warning；加密/损坏/超页数返回 `ParseError`。
- 图片：`image` 解码/尺寸/等比缩放，写规范 PNG 到 workspace 作为页图，调用 Tesseract；一图一页。
- 诊断：`pdfinfo -v`/`pdftotext -v` 与 `tesseract --version`/`--list-langs`；缺失/失败返回 `available=false` + 安全消息/版本；不返回完整命令路径。
- 生产代码不读取 API Key/数据库；cancellation flag 传到子进程并在每页/命令前检查。

- [ ] **Step 1: 写失败测试**（fake runner 按 program/args 返回脚本输出并可在 workspace 生成 PNG/文件）：
  - `pdf_text_and_scanned_pages_dispatch_text_and_ocr`：2 页 PDF，第 1 页文本足够、第 2 页低文本；fake pdftotext 输出两页文本；fake tesseract 返回 "OCR TEXT" 与置信度；断言第 1 页 text、第 2 页 ocr、页图文件、char_count、分页。
  - `ocr_failure_preserves_text_and_reports_warning`：低文本页 tesseract 失败但 pdftotext 有文本→页 succeeded/text + warning；无文本且 OCR 失败→failed。
  - `pdf_rejects_encrypted_corrupt_and_too_many_pages`：fake pdfinfo 返回加密/页数 2001/缺失错误，断言永久错误且无成功页。
  - `image_parser_resizes_and_requires_ocr`：测试用 `image` 创建 PNG，fake tesseract 成功/失败，断言一页、规范图、尺寸限制、错误语义。
  - `capabilities_report_missing_and_present_engines`：fake version/langs 正常与命令不存在两种情况。
  - `cancelled_parse_stops_before_work`：cancel=true 时返回 retryable/cancel 错误且不调用后续命令。
- [ ] **Step 2: 跑红**：`cargo test -p aqb-document --test document_parser`。
- [ ] **Step 3: 实现**：application 端口类型与错误；aqb-document 命令 runner、PDF/OCR/image 模块；解析 page 文本上限/页数限制；错误消息去掉 workspace 绝对路径。
- [ ] **Step 4: 跑绿**：上述测试；确认 `cargo check -p aqb-application`。
- [ ] **Step 5: 提交**：`git add crates/aqb-application/src/document crates/aqb-application/src/lib.rs crates/aqb-document`；`git commit -m "feat: add document parser core with pdf ocr and image support"`。

---

### Task 5: `aqb-document` Office/XLSX 解析

**Files:**
- Modify: `crates/aqb-document/Cargo.toml`（`zip`、`quick-xml`、`calamine`、`image`）
- Create: `crates/aqb-document/src/{docx.rs,pptx.rs,xlsx.rs,ooxml.rs}`
- Modify: `crates/aqb-document/src/lib.rs`（dispatch）
- Test: `crates/aqb-document/tests/office_parser.rs`

**Interfaces:**
- DOCX：正文 `w:body` 内段落/表格顺序提取；分页符（`w:br w:type="page"`/`w:lastRenderedPageBreak`）切逻辑页，无分页符整篇 1 页；表格行按 cell 文本以 tab 连接；忽略页眉页脚/内嵌图片。
- PPTX：按 `ppt/presentation.xml` 的 slide 顺序（经 `_rels` 解析）每 slide 一页，提取 `<a:t>`/表格文本；忽略图片/备注。
- XLSX：`calamine` 每个 worksheet 一页；优先 `worksheet_formula` 的非空公式文本，否则展示已转字符串的值；剔除全空行，列以 tab 连接并带 sheet 名；忽略图表/图片。
- OOXML 安全：存储名为 `word/document.xml`、`ppt/presentation.xml`、`xl/workbook.xml` 之一才识别；zip 单 entry/总解压限制 100MiB/200MiB；畸形/超限为永久错误；页数上限 2000；页文本上限沿用 limits。
- 所有 Office 页 `status=succeeded`、`extraction_method=text`、`image_file=None`；失败页可独立标记。

- [ ] **Step 1: 写失败测试**（测试内用 `zip`/XML 构造最小 DOCX/PPTX/XLSX 字节）：
  - `docx_extracts_paragraphs_tables_and_page_breaks`：构造两页文档含段落、表格和显式分页；断言 2 页、顺序、表格 tab、无图片。
  - `pptx_follows_presentation_slide_order`：构造 slide 顺序与文件名顺序不同的 presentation rels；断言按 presentation 顺序输出。
  - `xlsx_sheets_use_formulas_and_skip_empty_rows`：用 `rust_xlsxwriter`/calamine fixture 构造公式与空行工作表；断言每 sheet 一页、公式文本优先、空行跳过。
  - `ooxml_rejects_bad_zip_and_oversized_entries`：错误魔数/巨大解压 entry/缺少主 XML 返回永久错误。
- [ ] **Step 2: 跑红**：`cargo test -p aqb-document --test office_parser`。
- [ ] **Step 3: 实现**：OOXML 关系解析、XML 文本/表格抽取、XLSX formula/value 读取；dispatch 到扩展名对应的解析器；保留 page-level 错误。
- [ ] **Step 4: 跑绿**：`cargo test -p aqb-document --test office_parser`。
- [ ] **Step 5: 提交**：`git add crates/aqb-document`；`git commit -m "feat: add office and xlsx document parsing"`。

---

### Task 6: 文档仓储、上传、页/chunk 服务

**Files:**
- Create: `crates/aqb-application/src/document/{dto.rs, repository.rs, service.rs}`（分页/过滤 DTO、`DocumentRepository`、`DocumentService`）
- Modify: `crates/aqb-application/src/repositories.rs`（如需 `RepositoryError` 扩展）、`crates/aqb-application/src/lib.rs`
- Modify: `crates/aqb-infrastructure/src/files.rs`（增加 `resolve_path`）+ 测试 `file_and_secret.rs`
- Create: `crates/aqb-infrastructure/src/document/{mod.rs, repository.rs, files.rs}`；`crates/aqb-infrastructure/src/lib.rs`
- Test: `crates/aqb-infrastructure/tests/document_service.rs`

**Interfaces:**
- `DocumentRepository`：
  - `bank_exists(bank_id)`；`create_document(NewDocument, auto_parse_job: Option<NewJob>, now) -> Document`（事务：documents + 可选 jobs + latest_job_id/status queued；创建后 `chunk_count=0`）；`list_documents(DocumentFilter) -> Page<Document>`；`get_document(id, include_deleted)`；`delete_document(id, now)`；`list_pages(document_id, page, page_size) -> Page<DocumentPage>`；`get_page(document_id, page_no)`；`list_all_pages(document_id)`；`list_chunks(document_id)`；`start_document_job(document_id, job: NewJob, parse_config, force, now) -> DocumentJob`（active 检查、force 协作取消、插入 job、设置 latest_job_id/status queued/parse_config）；`mark_document_parsing(fence, doc_id, now) -> bool`；`mark_document_failed(fence, doc_id, error, now) -> bool`；`mark_document_cancelled(fence, doc_id, now) -> bool`；`commit_document_pages(fence, doc_id, pages, chunks, status, error, page_count/parsed/ocr, now) -> Option<Document>`。
  - `NewDocument` 字段：id（服务生成 UUID）、bank_id/title/original_filename/stored_filename/relative_path/file_ext/mime_type/size_bytes/sha256/parse_config。`Document` 查询附带 `chunk_count`。
- `DocumentFileStore` 实现：封装 `FileStorage` Documents/Pages 区；`resolve_path` 用新增 `FileStorage::resolve_path`；不向 DTO 暴露相对路径。
- `DocumentService`：
  - 构造：`new(repo, files, parser, jobs: Arc<dyn JobRepository>, limits: DocumentLimits)`。
  - `create_document(CreateDocument)`：Base64 解码（先估大小拒绝超限）→ 大小/扩展名/魔数校验 → 标题/原始文件名/银行校验 → 保存文件 → 事务创建 doc + 可选 parse job（`auto_parse`）→ 返回 `DocumentView`（无路径；含 chunk_count/latest_job_id）。
  - `list_documents`/`get_document`（默认过滤软删除；详情 404）/`delete_document`（取消 active 任务后软删除；文档状态置 cancelled）/`list_pages`/`get_page`（包含正文 + 可选 `image_base64`/`image_mime_type`）/`capabilities`。
  - `trigger_parse(DocumentParseRequest)`/`trigger_ocr(DocumentOcrRequest)`：校验资料存在/未删除，OCR 要求至少一页有页图（Office 返回 409/40901），校验资料页/语言配置；构造 `NewJob::new(JobKind::DocumentParse|Ocr, json!({"document_id": id}))` 并带超时/最大尝试；调用 `start_document_job`（active 冲突 409，force 协作取消旧任务）；返回 `DocumentJobView { job_id }`。
  - 页摘要不含正文/图片；页详情不含路径；`ParseConfig` 缺省 languages 用默认；chunk 构建函数 `build_page_chunks(pages: &[DocumentPage], max_chars) -> Vec<DocumentChunkWrite>`（每 chunk 单页、char_start/end 页内偏移、sha256、按页顺序编号）。
- `DocumentView`/`DocumentPageView`/`DocumentPageDetail`/`DocumentCapabilitiesView` 等 DTO 在 application，后续 API/Tauri/Web 共用。
- `Delete`: 取消 active pending/running 本资料的 parse/ocr 任务后删除。

- [ ] **Step 1: 写失败测试**（tempdir + 真实 SQLite + FileStorage + fake parser）：
  - `upload_decodes_validates_and_persists_bytes`：有效 PDF 字节 Base64 上传→文档 uploaded、文件 SHA/大小/相对路径落盘、DTO 不含路径；非法 Base64/超限/错误扩展名/错误魔数/未知 bank 明确失败且无孤儿文件。
  - `upload_with_auto_parse_creates_document_and_job_atomically`：auto_parse=true 创建 document_parse job、latest_job_id/status queued；`auto_parse=false` 无 job。
  - `list_and_get_hide_deleted_and_paths`：软删除后默认列表不含，详情 404；DTO 不含 stored_filename/relative_path。
  - `pages_and_chunks_persist_and_serialize_without_paths`：插入页/chunk 后分页/详情正确；`build_page_chunks` 长页拆分、偏移/hash/页码正确；列表摘要不含正文。
  - `triggers_validate_ocr_images_and_force_cancels_active_job`：active job 存在时普通 trigger 409；force 将旧 running 置 cancel_requested 并创建新 job/最新栅栏；Office 无页图 OCR 409/40901；页语言/配置错误拒绝。
  - `file_storage_resolve_path`：路径穿越/符号链接逃逸被拒绝，合法相对路径可用。
- [ ] **Step 2: 跑红**：`cargo test -p aqb-infrastructure --test document_service --test file_and_secret`。
- [ ] **Step 3: 实现**：FileStorage resolve_path；document DTO/ports/service 与 infrastructure 仓储/文件适配；SQLite 事务与 active job 查询；DTO 映射隐藏路径；chunk 构建。
- [ ] **Step 4: 跑绿**：上述测试 + `cargo test -p aqb-infrastructure --test document_service --test file_and_secret`。
- [ ] **Step 5: 提交**：`git add crates/aqb-application/src/document crates/aqb-application/src/lib.rs crates/aqb-infrastructure/src/files.rs crates/aqb-infrastructure/src/document crates/aqb-infrastructure/src/lib.rs crates/aqb-infrastructure/tests/document_service.rs crates/aqb-infrastructure/tests/file_and_secret.rs`；`git commit -m "feat: add document storage repository and service"`。

---

### Task 7: 解析/OCR 任务处理器与收尾

**Files:**
- Modify: `crates/aqb-application/src/document/service.rs`（handlers/finalization/chunk 写入）
- Create: `crates/aqb-application/src/document/jobs.rs`（`DocumentParseHandler`、`DocumentOcrHandler`）
- Modify: `crates/aqb-infrastructure/src/document/repository.rs`（`mark_*`/`commit_document_pages` SQL）
- Test: `crates/aqb-infrastructure/tests/document_jobs.rs`

**Interfaces:**
- `DocumentService::run_parse(job, ctx)` / `run_ocr(job, ctx)`：
  - 加载资料/parse_config；校验 `latest_job_id == job.id`/未删除；mark parsing（失败则停止）。
  - parse：在临时 workspace 调 parser.parse；成功后逐页保存页图（Pages 区），按旧页保留规则构建完整页集合；构建 chunks/文档状态；`commit_document_pages` 栅栏检查；失败/取消时调用 mark failed/cancelled；无成功新页时在提交后返回永久 `JobFailure("parse_failed")`（页面结果可查）。
  - OCR：对现有有页图的页调用 parser.ocr，成功更新 OCR 文本/置信度/提取方式，失败保留旧页并记录 warning；提交页/chunks/状态；按成功/部分失败返回 Succeeded/Partial/Failed；无页图/无资料 404/409。
  - 页更新：成功→新结果；新失败且旧页 succeeded→保留旧页并 warning；新失败且无旧成功→failed/skipped；全量解析移除超出新页数的旧页；chunks 只由最终 succeeded 页重建；页图先保存后提交，提交失败/栅栏失败删除本次新保存页图。
- `JobHandler` 实现：两个 handler 包装 `Arc<DocumentService>`，不重复业务规则。

- [ ] **Step 1: 写失败测试**（真实 SQLite + fake parser + fake command runner 可复用；worker 可用手动 `handle` 或真实 `JobWorker`）：
  - `parse_job_persists_pages_images_chunks_and_document_status`：成功页 + 页图 + 文本 + OCR 页；断言 job result、document parsed、page status/method/bounds、chunks 重建、页图存在。
  - `parse_job_preserves_old_pages_on_page_failure_and_rebuilds_chunks`：已有成功页，重解析部分页失败→旧内容保留、warning、document partial；全量失败保留旧页但 document failed；新页数减少删除多余页。
  - `force_reparse_old_job_cannot_write`：旧 job 的 fence 在 latest 改变后失败，页/状态不被旧任务覆盖，新 job 生效；新保存的孤儿页图被清理。
  - `ocr_job_preserves_old_on_failure_and_marks_partial`：有页图 OCR 成功/失败保留旧文本；所有 OCR 失败但旧页成功时不伪造成功，job 结果按 partial/failed 语义返回；无页图资料在 handler 中安全失败。
  - `parse_and_ocr_errors_mark_document_without_corrupting_pages`：加密/损坏/超页数 parser 错误→document failed 且保留旧页/chunks；取消→document cancelled；任务 handler 返回对应 retryable/permanent 结果。
- [ ] **Step 2: 跑红**：`cargo test -p aqb-infrastructure --test document_jobs`。
- [ ] **Step 3: 实现**：handler 流程、页图保存/清理、chunk 更新、fence SQL；注册 handler 的构造由 bootstrap 后续完成。
- [ ] **Step 4: 跑绿**：`cargo test -p aqb-infrastructure --test document_jobs`。
- [ ] **Step 5: 提交**：`git add crates/aqb-application/src/document crates/aqb-application/src/jobs.rs crates/aqb-infrastructure/src/document crates/aqb-infrastructure/tests/document_jobs.rs`；`git commit -m "feat: run document parse and ocr jobs with fencing"`。

---

### Task 8: AI 配置服务、仓储、密钥与绑定

**Files:**
- Create: `crates/aqb-application/src/ai/{mod.rs, error.rs, dto.rs, repository.rs, service.rs, client.rs, prompt.rs}`
- Modify: `crates/aqb-application/src/lib.rs`
- Create: `crates/aqb-infrastructure/src/ai/{mod.rs, repository.rs}`
- Modify: `crates/aqb-infrastructure/src/lib.rs`
- Test: `crates/aqb-infrastructure/tests/ai_config.rs`

**Interfaces:**
- `client.rs` 定义 `AiClient` 端口：`list_models(&AiConnection) -> Result<AiListModelsResult, AiClientError>`、`chat(&AiConnection, AiChatRequest) -> Result<AiChatResult, AiClientError>`、`probe(&AiConnection, &[AiProbeCheck]) -> AiProbeReport`；`AiConnection` 含 base_url/API Key 明文（仅内存，不实现 Debug/Serialize）、provider/model 快照、timeout/retries/custom headers/json_mode；`AiChatRequest`/`AiMessage`/`AiChatResult`/`AiClientError`；`AiProbeCheck`/`AiProbeCheckReport`/`AiProbeReport`（含能力更新与 usage）。
- `prompt.rs` 定义 `AiPromptBuilder` 端口与 `KnowledgeChunk`、`KnowledgeExtractionPrompt`、`GenerationPromptInput`；方法 `knowledge_extraction_messages`、`generation_messages`、`parse_json_object`（严格对象解析）。
- `ApiKeyStore` 端口（application）：`encrypt(&str) -> Result<String, String>`、`decrypt(&str) -> Result<String, String>`；infrastructure 用 `SecretStore` 实现；错误映射 Unavailable。
- `AiRepository`：provider/model CRUD、名称唯一/软删除、模型列表、usage insert/list、`provider_models` 查询；`AiRepository` 读写 `ai_providers`/`ai_models`/`ai_usage_logs`；绑定经 `SettingsRepository` key `ai.purpose_bindings`。
- `AiService::new(repo, settings, key_store, client: Arc<dyn AiClient>, now?)`（`AiClient` 由 Task 9 提供，测试用 fake）：
  - Provider/Model CRUD + `force` 删除/解绑；DTO 绝不返回 ciphertext；`has_api_key`/`api_key_hint`；Key 省略保留、clear 清除；custom header 校验/敏感头拒绝；Base URL/名称/数值校验。
  - `get_bindings`/`set_bindings`：只暴露/接受两个 Phase 4 purpose，preserve unknown future keys when merging；模型/Provider 必须 enabled；显式 `model_id` 覆盖绑定；缺失/禁用返回 409/40905。
  - `test_provider(provider_id, AiProbeRequest)`：构造 `AiConnection`（含解密 Key）、调用 `AiClient::probe`、持久化每条 usage、按结果更新 Provider/Model 能力/探测元数据；缺 model_id 的模型级检查 422；provider/model 不存在 404；解密失败 503/50301。
  - `usage(filter)` 分页查询；`resolve_connection(purpose, model_id?) -> AiConnection` 供生成服务使用（不暴露 Key）。
  - `AiError` 映射 AppError（含新错误码）。
- `AiProbeCheck`/`AiProbeResult`/`AiUsageView` 等 DTO；`AiConnection` 不做 Debug/Serialize 泄露 Key。

- [ ] **Step 1: 写失败测试**（真实 SQLite + SecretStore + fake AiClient）：
  - `provider_crud_encrypts_key_and_never_returns_it`：创建/更新 Provider；DB 保存密文和 hint；DTO 只有 has/hint；响应/错误/日志不含明文；解密失败返回 Unavailable。
  - `provider_model_validation_uniqueness_and_custom_headers`：非法 URL、超时/重试、重复名、保留 header 拒绝；软删除后可重建同名。
  - `bindings_validate_enabled_models_and_force_delete`：绑定/解绑、未知 purpose、禁用/跨 Provider 模型拒绝、40905；解绑前删除 Provider/Model 409，force 清除绑定并删除；未知未来 purpose 被保留。
  - `probe_persists_usage_and_updates_capabilities`：fake client 返回 connectivity/structured/vision 结果与 usage；Provider last_test、Model last_probe/capabilities 更新；缺 model_id 的 structured 检查 422；无变化不伪造能力。
  - `usage_filter_and_pagination`：按 provider/model/request_type/status 过滤，分页。
- [ ] **Step 2: 跑红**：`cargo test -p aqb-infrastructure --test ai_config`。
- [ ] **Step 3: 实现**：AI DTO/错误/port/service 与 SQLite repo；SecretStore adapter；fake-driven tests；Provider/Model 更新使用事务/条件语句。
- [ ] **Step 4: 跑绿**：`cargo test -p aqb-infrastructure --test ai_config`。
- [ ] **Step 5: 提交**：`git add crates/aqb-application/src/ai crates/aqb-application/src/lib.rs crates/aqb-infrastructure/src/ai crates/aqb-infrastructure/src/lib.rs crates/aqb-infrastructure/tests/ai_config.rs`；`git commit -m "feat: add ai provider model binding and secret service"`。

---

### Task 9: `aqb-ai` OpenAI-compatible 客户端、Prompts、探测

**Files:**
- Modify: `crates/aqb-ai/Cargo.toml`（应用/reqwest/base64/serde_json）
- Create: `crates/aqb-ai/src/{lib.rs,client.rs,prompt.rs,probe.rs}`
- Test: `crates/aqb-ai/tests/ai_client.rs`

**Interfaces:**
- `OpenAiCompatibleClient` 实现 `AiClient`：`list_models`（GET `/models`）、`chat`（POST `/chat/completions`）、`probe(checks)`；`AiConnection` 的 base_url/key/headers/timeout/max_retries/model_name/json_mode/temperature。
- 重试：429/5xx/网络/超时按 `max_retries`；4xx 不重试；每次尝试产出 `AiUsageRecord`（成功/错误/超时/取消）；错误消息脱敏/截断；不记录 Key/Authorization/完整 prompt。`reqwest` 使用 rustls（避免系统 OpenSSL 依赖）。
- `DefaultPromptBuilder` 实现 `AiPromptBuilder`：知识点提取消息、题目生成消息（含 allowed pages/KP IDs、数量/题型/难度/instructions/truncated）、严格 `parse_json_object`（BOM/代码围栏/首尾对象/拒绝数组或尾随垃圾）。
- Probe：connectivity（无 model 用 `/models`，有 model 用 chat）、structured_output（json_schema，失败降级 json_object）、vision（固定 42 测试图 data URL）；返回 `AiProbeReport` 和 usage；缺失/错误结果由 fake HTTP 服务测试。
- 测试用本地 Axum 假 OpenAI-compatible 服务捕获请求 headers/body，覆盖重试/错误/usage/探测/JSON 解析；探测图以 base64 fixture 保存（生成一次后提交），不在运行时下载。

- [ ] **Step 1: 写失败测试**：
  - `chat_sends_bearer_custom_headers_json_mode_and_returns_usage`：断言 URL、headers、response_format、messages、token usage 映射。
  - `chat_retries_transient_errors_and_records_each_attempt`：第一次 500/429、第二次成功；usage 两条（success/error）；4xx 不重试。
  - `chat_error_is_sanitized_and_error_includes_usage`：上游错误含秘密/长文本→输出不含 Key、截断安全。
  - `prompt_builder_enforces_allowed_sources_and_strict_json`：allowed pages/KP IDs 出现在消息；有效对象解析；数组/尾随/无效 JSON 拒绝。
  - `probe_reports_connectivity_structured_and_vision`：fake 服务按路径/response_format/图片 data URL 返回，断言结果与能力推断，缺 model 时只允许 connectivity。
  - `missing_server_is_retryable_network_error`：连接拒绝分类正确、usage 记录错误。
- [ ] **Step 2: 跑红**：`cargo test -p aqb-ai --test ai_client`。
- [ ] **Step 3: 实现**：client/prompt/probe；Axum test server；base64 probe image fixture；URL 规范化；重试/usage。
- [ ] **Step 4: 跑绿**：`cargo test -p aqb-ai --test ai_client`。
- [ ] **Step 5: 提交**：`git add crates/aqb-ai`；`git commit -m "feat: add openai compatible ai client prompts and probes"`。

---

### Task 10: Generation 仓储 + 知识点提取任务

**Files:**
- Create: `crates/aqb-application/src/generation/{mod.rs, error.rs, dto.rs, repository.rs, service.rs}` 或将 generation 类型放在 `ai` 模块；**统一选择：`crates/aqb-application/src/generation/`**
- Modify: `crates/aqb-application/src/ai/service.rs`（resolve connection/usage persist helpers 公开给 generation）
- Modify: `crates/aqb-application/src/lib.rs`
- Create: `crates/aqb-infrastructure/src/generation/{mod.rs, repository.rs}`
- Modify: `crates/aqb-infrastructure/src/content/taxonomy.rs`（导出/共享 AI 根知识点 upsert helper）
- Test: `crates/aqb-infrastructure/tests/generation_extraction.rs`

**Interfaces:**
- `GenerationConfig { default_count: i64, default_types: Vec<QuestionType>, default_difficulty: Difficulty, chunk_max_chars: usize }`，默认值 10 / `single_choice,multiple_choice,true_false,short_answer` / `medium` / 12000（bootstrap 可读 `AQB_NEXT_CHUNK_MAX_CHARS` 覆盖部分）；`GenerationService::new(..., config)`。
- `GenerationRepository`：`create_generation_with_job(NewGeneration, NewJob, idempotency_key?, canonical_params: &Value, now) -> CreateGenerationOutcome { Created(Generation, job_id), Existing(Generation, job_id), IdempotencyConflict }`；`get_generation(id)`；`list_generations(filter) -> Page<Generation>`；`list_items(generation_id)`；`finalize_knowledge_extraction(fence, generation_id, job_id, status, result, points: Vec<PreparedKnowledgePoint>, now) -> Option<Generation>`（事务校验 job fence + upsert root KPs + 更新 generation 状态/result）；`generation_counts(generation_id) -> GenerationCounts`。
- `GenerationService` 构造：`new(generation_repo, content_service, document_repo, ai_service, prompt_builder, ai_client, ai_repo/usage)`（或拆分只依赖所需 ports）。`create_knowledge_extraction(request)`：校验 bank/document/page range、资料 parsed_page_count>0、chunk 范围有文本、用途 knowledge_extraction 绑定/显式 model、idempotency、构造 job（`JobKind::KnowledgeExtraction`，payload `{generation_id}`），原子创建；返回 `{generation_id, job_id}`。
- `run_knowledge_extraction(job, ctx)`：加载 generation、解析 connection、读取 chunks、按 chunk 调 AI（`request_type=knowledge_extraction`，prompt builder + `max_chars`）；逐条校验 JSON `knowledge_points[]`、名称/页码在 chunk 范围、描述/摘录长度；收集成功/错误；最终事务 upsert 根 KPs（同名不覆盖人工名称，只补空描述/来源）并 finalize generation（succeeded/partial/failed/cancelled）；每个 AI 调用/重试的 usage 持久化；无文本/全部 chunk 失败/零成功→failed；部分成功→partial；全部处理且 0 提取→succeeded。
- `PreparedKnowledgePoint { name, description, page_numbers, source_excerpt }`；`idempotency_key` 非空 ≤200，同 key 同 canonical params 返回 Existing，不同参数 IdempotencyConflict(409)。
- 重试：同一 generation 已终态时 handler 直接返回既有结果，不重复调用 AI；KPs 唯一名保证幂等。

- [ ] **Step 1: 写失败测试**（真实 SQLite + fake Parser/AiClient/PromptBuilder/ContentService）：
  - `create_extraction_validates_source_and_idempotency`：未解析/无 chunk/页范围错/未绑定模型 40905；同 key 同参数返回 Existing 且只入队一次；同 key 不同参数 409；无 key 每次新建。
  - `concurrent_extraction_idempotency_creates_one_job`：两个并发同 key 同参数请求只产生一个 generation/job，结果一个 Created 一个 Existing。
  - `extraction_job_upserts_root_points_and_marks_partial`：两 chunk，一个成功一个无效/失败；成功 KP 落库（origin ai/source job/doc/pages）、generation partial、result errors；同名已有根节点不覆盖名称但补空描述/来源，不创建子知识点。
  - `extraction_zero_valid_points_fails`：全部 chunk 失败/无文本→failed，不创建假 KP；全 chunk 成功但返回空数组→succeeded。
  - `generation_job_fence_rejects_old_worker`：旧 job/attempt 的 finalize 不修改 generation/KP；取消时返回 cancelled 且不落库。
- [ ] **Step 2: 跑红**：`cargo test -p aqb-infrastructure --test generation_extraction`。
- [ ] **Step 3: 实现**：Generation 类型/DTO/repo/service；AI connection 使用；chunk 提取/提示/解析/校验；KPs upsert helper；idempotency 事务；job handler 实现。
- [ ] **Step 4: 跑绿**：`cargo test -p aqb-infrastructure --test generation_extraction`。
- [ ] **Step 5: 提交**：`git add crates/aqb-application/src/generation crates/aqb-application/src/ai crates/aqb-application/src/lib.rs crates/aqb-infrastructure/src/generation crates/aqb-infrastructure/src/content/taxonomy.rs crates/aqb-infrastructure/tests/generation_extraction.rs`；`git commit -m "feat: add ai knowledge extraction and generation storage"`。

---

### Task 11: 题目生成任务、候选校验与原子落库

**Files:**
- Modify: `crates/aqb-application/src/generation/service.rs`（create_generation/run_question_generation/review? review 在 Task 12）
- Modify: `crates/aqb-application/src/content/service.rs`（新增 `prepare_ai_question`；source 页码校验在 Task 12）
- Modify: `crates/aqb-infrastructure/src/content/questions.rs`（抽取事务内 insert question helper）
- Modify: `crates/aqb-infrastructure/src/generation/repository.rs`（`finalize_question_generation`）
- Test: `crates/aqb-infrastructure/tests/generation_questions.rs`

**Interfaces:**
- `GenerationService::create_generation(request)`：默认值（count 10、types 4 项、difficulty medium）、前置校验、auto_extract 条件、用途 question_generation 绑定/显式 model、idempotency、原子创建 job（`JobKind::QuestionGeneration`）。
- `run_question_generation(job, ctx)`：
  - 自动提取：若 auto_extract 且无显式 KP 且有 document_id，调用 Task 10 的提取 helper（同模型，结果写 KP，失败 warning 并回退资料页）；计算有效 KP 集合、来源文本/allowed pages/allowed KP IDs/source_document_id 归属（按设计 9.4 与 Builder-check 决议）。
  - Build prompt → AI chat（json_mode 按能力；usage 持久化）→ 严格 JSON → `questions` 数组；候选逐项校验（类型、题干/去重、KP 子集、页码、完整 QuestionContent）→ 超量忽略；有效候选通过 `ContentService::prepare_ai_question` 生成 `NewQuestionRecord`（pending_review、ai_generated、change_type ai_generate、来源/快照）。
  - 最终单事务 `finalize_question_generation(fence, ...)`：校验 job fence/cancel；检查 generation 非终态；插入 questions/versions/relations、ai_generation_items（item_index、snapshot、pending_review）、更新 generation status/result/result_count；fence 失败回滚；若重试发现已终态直接返回已有结果。无有效候选→failed 且不插入题目/items；不足→partial；达到→succeeded。
- 失败/跳过记录在 result `skipped[{index,reason}]`；result 包含 requested/generated/skipped/auto_extracted/truncated_source/counts。生成题绝不在默认列表可见。
- 与 `ContentService` 的批量准备共享 domain 校验/快照构造，不复制题型规则。

- [ ] **Step 1: 写失败测试**（真实 SQLite + fake AI/PromptBuilder/AiClient）：
  - `question_generation_validates_defaults_and_creates_clean_pending_questions`：缺省参数生成 10/4 types/medium；有效候选创建 pending_review/created_via ai/ai_generation_job_id、version 1、source 快照/KP 关系；items 对应且 reviewed 为 null。
  - `invalid_candidates_are_skipped_and_partial_or_failed`：题型/重复题干/越界页码/非法 KP 引用/空题干被 skipped；部分有效→partial；0 有效→failed 且无 Question/Item/不伪造结果；AI 返回无效 JSON→failed。
  - `auto_extract_knowledge_feeds_generation_and_falls_back`：自动提取 KP 可用于候选；提取失败/0 结果回退资料页；result auto_extracted 正确。
  - `generation_idempotency_and_retry_do_not_duplicate_questions`：同 key 同参数返回同一 generation/job；模拟 job 重试/已终态不重复调 AI/不插入重复题；旧 worker fence 无写入。
  - `source_document_attribution_rules`：显式题/资料页生成/KP shared document/多文档/null 分派正确；KP-only 来源文本使用 KP 元数据。
- [ ] **Step 2: 跑红**：`cargo test -p aqb-infrastructure --test generation_questions`。
- [ ] **Step 3: 实现**：content 事务 helper、AI question preparation、generation handler/最终事务；source 归属与 allowed KP/page 逻辑；错误/部分语义；usage 持久化。
- [ ] **Step 4: 跑绿**：`cargo test -p aqb-infrastructure --test generation_questions`。
- [ ] **Step 5: 提交**：`git add crates/aqb-application/src/generation crates/aqb-application/src/content crates/aqb-infrastructure/src/content/questions.rs crates/aqb-infrastructure/src/generation/repository.rs crates/aqb-infrastructure/tests/generation_questions.rs`；`git commit -m "feat: add ai question generation with atomic review items"`。

---

### Task 12: 审核闭环、来源页码校验与查询

**Files:**
- Modify: `crates/aqb-domain/src/content/question.rs`（source page validation if needed）或 `crates/aqb-application/src/content/service.rs`
- Modify: `crates/aqb-application/src/content/repository.rs`（`lookup_document_source` 返回 page_count；新增 `list_review_events`）
- Modify: `crates/aqb-application/src/content/dto.rs`（review generation DTO if needed）
- Modify: `crates/aqb-infrastructure/src/content/questions.rs`（review 事务同步 `ai_generation_items`、review events 查询、source page_count）
- Modify: `crates/aqb-application/src/generation/service.rs`（批量确认/驳回、items/counts；generation detail DTO）
- Modify: `crates/aqb-infrastructure/src/generation/repository.rs`（items/counts 查询）
- Test: `crates/aqb-infrastructure/tests/review_and_sources.rs`

**Interfaces:**
- `ContentService::list_review_events(question_id) -> Result<Vec<QuestionReviewEvent>, ContentError>`；`review_question` 事务同时更新 `ai_generation_items.review_status/reviewed_at/rejected_reason`（仅当存在关联 item）；仍只允许 pending；confirm 重新校验题目当前内容/引用；reject 必填原因；写 review event；不生成版本。
- `QuestionRepository::lookup_document_source` 返回 `Option<DocumentSourceInfo { snapshot, page_count }>`；`prepare_question` 校验 source_document_id 对应的 page_numbers 在 1..=page_count（空 pages 允许；资料不存在/已删除拒绝）。
- `GenerationService::review_generation(generation_id, action, question_ids: Option<Vec<String>>, all: bool, reason: Option<String>) -> Result<GenerationReviewResult, AiError>`：校验 generation 为 question_generation、目标非空/互斥、reject 原因必填；逐题调用 ContentService::review_question（使用当前 revision），非 pending/校验失败/不属于生成→skipped；返回 `{approved|rejected, skipped:[{question_id,reason}], counts}`；生成项状态由事务同步。
- `GenerationService::get_generation(id)` 返回详情 DTO（含 items/result/job_id/counts）与 `list_generations` 过滤/分页（供 Task 14/15）。
- 测试批量部分成功/重复审核/非 pending/confirm 校验失败/拒绝无原因/生成项与事件同步。

- [ ] **Step 1: 写失败测试**：
  - `review_syncs_question_items_events_and_rejects_non_pending`：确认/驳回 pending 后 question、ai_generation_items、review_events 一致；重复审核/非 pending 409/跳过；确认时题目被改坏→校验失败且不改状态；无 version 新增。
  - `source_pages_must_be_within_document_page_count`：资料 3 页时 page 4 拒绝、0/负数拒绝、1..3 通过、空 pages 通过；已删除/不存在资料拒绝；无资料页码仍按现有规则。
  - `review_history_is_newest_first`：list_review_events 返回 action/from/to/reason/time 且排序。
  - `batch_review_partial_and_counts`：多题中部分 pending/部分已审核/非法 id；返回 approved/rejected/skipped 与 counts；all 与 ids 互斥；reject 无原因 422。
  - `generation_detail_lists_items_without_secrets`：items 的快照/question_id/review_status 正确，不含 AI 原始响应/Key/path。
- [ ] **Step 2: 跑红**：`cargo test -p aqb-infrastructure --test review_and_sources`。
- [ ] **Step 3: 实现**：review 事务同步/事件查询/source page_count 校验；generation 批量审核/详情/counts；错误映射。
- [ ] **Step 4: 跑绿**：`cargo test -p aqb-infrastructure --test review_and_sources`。
- [ ] **Step 5: 提交**：`git add crates/aqb-domain/src/content/question.rs crates/aqb-application/src/content crates/aqb-application/src/generation crates/aqb-infrastructure/src/content/questions.rs crates/aqb-infrastructure/src/generation crates/aqb-infrastructure/tests/review_and_sources.rs`；`git commit -m "feat: add ai review closure and source validation"`。

---

### Task 13: 共享 bootstrap、Application 装配与 worker 启动

**Files:**
- Modify: `crates/aqb-application/src/lib.rs`（Application 增加 documents/ai/generations/jobs 字段与 accessor）
- Create: `crates/aqb-infrastructure/src/bootstrap.rs`
- Modify: `crates/aqb-infrastructure/src/lib.rs`
- Modify: `crates/aqb-infrastructure/src/files.rs`（DocumentFileStore adapter? 可在 bootstrap 或 document/files.rs）
- Modify: `apps/server/src/main.rs`
- Modify: `apps/desktop/src-tauri/src/lib.rs`（初始化返回 AppRuntime、启动 worker），`commands.rs`（如 state 构造变化）
- Modify: `apps/server/Cargo.toml`/`apps/desktop/src-tauri/Cargo.toml`（如依赖需要）
- Test: `crates/aqb-infrastructure/tests/bootstrap.rs`；Modify: `apps/desktop/src-tauri/tests/commands_contract.rs`（如需）

**Interfaces:**
- `aqb_infrastructure::bootstrap::build_application(paths, database) -> Result<AppRuntime, StorageError>`：构造 FileStorage、ContentService、SqliteContentRepository、DocumentParser/FileStore、AiKeyStore/AiClient/PromptBuilder、DocumentService、AiService、GenerationService、JobRepository/JobService、Document/Generation JobHandlers、JobDispatcher、JobWorker、secret store；返回 `AppRuntime { application: Arc<Application>, worker: Arc<JobWorker> }`。
- `Application` 增加 `with_documents/with_ai/with_generations/with_jobs` builder 和 `documents()/ai()/generations()/jobs() -> Result<&... , AppError>`；`Debug`/构造保持兼容测试。
- `apps/server/src/main.rs` 用 shared bootstrap 替换直接构造 ContentService；`tokio::spawn(runtime.worker.run())`；保留 port/host/数据根配置。
- `apps/desktop/src-tauri/src/lib.rs` 用 shared bootstrap；在 Tauri async runtime spawn worker；`DesktopState` 保存 Application；命令行为不变。
- Worker 启动失败/DB 迁移失败时启动失败；desktop/server 测试验证 Application 有全部服务、worker 能领取并完成一个 fake job（可选通过测试 handler）或至少共享 bootstrap 成功。
- 不修改 API/Tauri 的 Phase 3 行为；既有 server/desktop/content 测试保持通过。

- [ ] **Step 1: 写失败测试**：`bootstrap_builds_all_services_and_worker`（tempdir、真实 DB 迁移、env 指向 fake/不存在引擎也可成功构建；Application accessors 均可用；JobService 可用；worker 配置）；server/desktop 启动测试更新（现有测试可能构造 Application）。
- [ ] **Step 2: 跑红**：`cargo test -p aqb-infrastructure --test bootstrap; cargo test -p aqb-desktop --test commands_contract; cargo test -p aqb-server --bins`。
- [ ] **Step 3: 实现**：共享 bootstrap、Application accessors、server/desktop 接线、worker spawn；环境配置读取。
- [ ] **Step 4: 跑绿**：上述测试及 `cargo test -p aqb-infrastructure -p aqb-application -p aqb-desktop -p aqb-server`。
- [ ] **Step 5: 提交**：`git add crates/aqb-application/src/lib.rs crates/aqb-infrastructure/src/bootstrap.rs crates/aqb-infrastructure/src/lib.rs apps/server apps/desktop`；`git commit -m "feat: wire phase 4 services and worker into server and desktop"`。

---

### Task 14: HTTP API 适配器（documents/jobs/AI/review）

**Files:**
- Create: `crates/aqb-api/src/documents.rs`、`crates/aqb-api/src/jobs.rs`、`crates/aqb-api/src/ai/{mod.rs, providers.rs, generations.rs, review.rs?}` 或按资源拆
- Modify: `crates/aqb-api/src/lib.rs`（挂载 router、错误 status 映射、RequestId/JSON/Query/Path/body limit helpers）
- Modify: `crates/aqb-api/src/content/questions.rs`（单题 review/reviews 路由）
- Test: `crates/aqb-api/tests/phase4_api.rs`

**Interfaces:**
- 路由：
  - `/api/v1/documents` GET/POST、`/documents/{id}` GET/DELETE、`/documents/{id}/parse` POST、`/documents/{id}/ocr` POST、`/documents/{id}/pages` GET、`/documents/{id}/pages/{page_no}` GET、`/documents/capabilities` GET；POST documents body limit 200MiB。
  - `/api/v1/jobs` GET、`/jobs/{id}` GET、`/jobs/{id}/logs` GET、`/jobs/{id}/cancel` POST。
  - `/api/v1/ai/providers` GET/POST、`/providers/{id}` GET/PUT/DELETE(`force` query)、`/providers/{id}/test` POST；`/ai/models` GET/POST、`/models/{id}` GET/PUT/DELETE；`/ai/bindings` GET/PUT；`/ai/usage` GET；`/ai/knowledge-extractions` POST；`/ai/generations` GET/POST、`/ai/generations/{id}` GET、`/generations/{id}/confirm` POST、`/reject` POST；`/questions/{id}/review` POST、`/questions/{id}/reviews` GET。
- 响应 DTO 隐藏文档路径/Key/payload；Job DTO 不含内部 payload；错误映射 413/415/40905/422/409/404/503/500；JSON/Query/Path rejection 400/40001；上传体过大 413 而非 400。
- 创建/触发返回 201/202 的正确状态；列表分页 DTO 一致。
- 所有 API 只调用 Application；不复制业务规则。

- [ ] **Step 1: 写失败测试**（真实 SQLite + fake parser/AiClient/PromptBuilder，直接构造 Application 服务；不使用共享 bootstrap，bootstrap 由 Task 13 单独测试）：
  - `documents_api_upload_list_pages_capabilities_and_errors`：Base64 上传 201、列表/详情无路径、invalid Base64/类型/银行/大小 413/415/422/404、页详情含 Base64 图、capabilities 200。
  - `jobs_api_list_get_logs_cancel_and_payload_hidden`：任务列表过滤/分页、详情/日志、cancel 语义、响应不含 payload。
  - `providers_api_key_never_returned_and_bindings_force_delete`：CRUD/测试/绑定/删除 force 409/40905；响应/错误无 Key。
  - `generation_api_create_idempotent_list_detail_and_review`：创建 202、同 key 同参数不重复、详情 items、批量确认/驳回/skipped、单题 review/reviews、默认题目列表隐藏 pending。
  - `phase4_error_envelope_and_status_mapping`：413/415/40905/422/409/404/400 的 envelope/request id/status。
- [ ] **Step 2: 跑红**：`cargo test -p aqb-api --test phase4_api`。
- [ ] **Step 3: 实现**：Axum routers/handlers/DTO 映射、错误状态、body limit/parse helper、挂载；review routes。
- [ ] **Step 4: 跑绿**：`cargo test -p aqb-api --test phase4_api`。
- [ ] **Step 5: 提交**：`git add crates/aqb-api`；`git commit -m "feat: expose phase 4 documents ai and job APIs"`。

---

### Task 15: Tauri 命令适配器（documents/jobs/AI/review）

**Files:**
- Create: `apps/desktop/src-tauri/src/commands_documents.rs`、`commands_jobs.rs`、`commands_ai.rs`（或按资源拆分）
- Modify: `apps/desktop/src-tauri/src/lib.rs`（注册全部新命令）
- Test: `apps/desktop/src-tauri/tests/phase4_commands.rs`

**Interfaces:**
- 覆盖 Task 14 所有资源的 Tauri 命令，命名与 HTTP 资源一致（snake_case）：documents/documents page/capabilities/parse/ocr；jobs/list/get/logs/cancel；providers/models/bindings/test/usage；knowledge extraction/generations/list/detail/confirm/reject；question review/reviews。
- 参数为 serde DTO（Base64 文件内容），返回 Application DTO；错误统一 `CommandError {code,message}`；不增加业务逻辑。
- `save_*` 类命令本阶段不需要（页图/上传均为 Base64）。
- 命令注册测试与关键命令行为测试：文档上传/页详情不泄路径、Provider 密钥不返回、任务/审核语义、错误码。

- [ ] **Step 1: 写失败测试**：`phase4_commands.rs` 调用 `_for` 包装或真实命令函数（构造 `Application`/`DesktopState`）：
  - `document_commands_upload_get_pages_and_no_paths`。
  - `ai_commands_provider_key_redaction_and_binding_errors`。
  - `job_and_review_commands_errors_and_results`。
  - `command_registration_includes_phase4_commands`（暴露的 handler 列表或文档命令注册测试，尽量检查 lib.rs 的 generate_handler 列表编译/常量；若不可直接内省，至少编译测试）。
- [ ] **Step 2: 跑红**：`cargo test -p aqb-desktop --test phase4_commands`。
- [ ] **Step 3: 实现**：commands 模块、`lib.rs` 注册、错误转换、DTO 参数/返回；保持现有 Phase 3 命令不变。
- [ ] **Step 4: 跑绿**：`cargo test -p aqb-desktop --test phase4_commands --test commands_contract`。
- [ ] **Step 5: 提交**：`git add apps/desktop/src-tauri`；`git commit -m "feat: add phase 4 tauri commands"`。

---

### Task 16: Web 客户端契约、HTTP/Tauri 实现、hooks 与 mocks

**Files:**
- Modify: `apps/web/src/lib/contracts/content.ts` 或新增 `contracts/documents.ts`/`contracts/ai.ts`
- Modify: `apps/web/src/lib/api-contract.ts`、`http-client.ts`、`tauri-client.ts`、`query-keys.ts`
- Create: `apps/web/src/features/documents/content-hooks.ts`、`features/ai/content-hooks.ts`、`features/jobs/content-hooks.ts`（或集中 content-hooks）
- Modify: `apps/web/src/test/mock-client.ts`
- Test: `apps/web/src/lib/http-client.test.ts`、`tauri-client.test.ts`、新增 hooks/client contract tests

**Interfaces:**
- 新增 TS 类型覆盖 Task 14 的所有 DTO（Document/DocumentPage/Capabilities/Job/JobLog/AiProvider/AiModel/AiBinding/AiUsage/AiProbe/Generation/GenerationItem/ReviewResult/请求类型/Page 响应）。
- `AqbClient` 新资源组：`documents`（list/get/create/delete/parse/ocr/listPages/getPage/capabilities）、`jobs`（list/get/logs/cancel）、`ai`（providers/models/bindings/test/usage/knowledgeExtractions/generations/getGeneration/confirm/reject）、`questions.review/reviews`（或 `content` review methods）。
- HTTP client 使用 Base64 上传/页图返回；错误 envelope 映射与现有 AqbClientError；Tauri client invoke 同名 camel/snake 参数转换与测试契约一致。
- Query keys/invalidation：documents list/detail/pages、jobs list/detail/logs、providers/models/bindings/usage、generations list/detail；文档解析/生成/审核后刷新对应缓存与 questions.
- Hooks：`useDocuments`/`useDocument`/`useDocumentPages`/`useDocumentPage`/`useDocumentCapabilities`/`useJobs`/`useJobLogs`/`useProviders`/`useModels`/`useBindings`/`useUsage`/`useGenerations`/`useGeneration`；mutation hooks 可由页面使用；轮询间隔仅在非终态时启用。
- 测试：HTTP/Tauri 方法参数/响应/错误契约，query key/invalidation，hooks 不启用无 id 的查询；mock-client 默认实现。

- [ ] **Step 1: 写失败测试**：断言新增 client 方法调用 fetch/invoke 的 URL/参数/返回映射；错误 envelope/业务码；base64 页图；query keys 精确字符串；mock client 支持新方法。
- [ ] **Step 2: 跑红**：`pnpm --dir apps/web exec vitest run src/lib/http-client.test.ts src/lib/tauri-client.test.ts <new tests>`。
- [ ] **Step 3: 实现**：contracts、client 接口、HTTP/Tauri 实现、query keys、hooks、mock 扩展。
- [ ] **Step 4: 跑绿**：`pnpm --dir apps/web test`（此时只新增客户端测试，页面尚未实现）。
- [ ] **Step 5: 提交**：`git add apps/web/src/lib apps/web/src/features apps/web/src/test/mock-client.ts`；`git commit -m "feat: extend web client for documents ai and jobs"`。

---

### Task 17: Web 资料页面与设置页引擎诊断

**Files:**
- Create: `apps/web/src/features/documents/{documents-page.tsx, document-detail-page.tsx, document-upload-dialog.tsx, document-pages-view.tsx, documents.test.tsx, document-detail.test.tsx}`
- Modify: `apps/web/src/app/App.tsx`、`apps/web/src/components/layout/nav-config.ts`、`apps/web/src/features/settings/settings-page.tsx`（+ tests）
- Test: `documents.test.tsx`、`document-detail.test.tsx`、`settings-page.test.tsx`、`routes.test.tsx`

**Interfaces:**
- `/documents`：上传对话框（文件选择、标题、题库、auto_parse、提交 Base64、错误/进度）、列表筛选（状态/题库/搜索/分页）、状态/页数/最新任务、空/错误/加载状态、导航到详情；上传成功刷新列表。
- `/documents/:id`：元数据/状态/错误、最新 job 进度轮询、解析/强制 OCR/重新 OCR/删除/提取知识点/生成题目入口、页分页列表、页详情（正文 + base64 图，不存在图时提示）、解析引擎能力提示；轮询在终态停止。
- 删除确认；触发解析/OCR 后刷新文档/任务；409/404/422 错误展示。
- 设置页增加只读“文档解析引擎”卡片（Poppler/Tesseract/语言/限制），加载失败降级显示。
- 路由测试将 `/documents` 从计划状态改为 ready；保留其他 planned。

- [ ] **Step 1: 写失败测试**（mock client）：
  - 列表加载/筛选/分页/空/错误；上传读取 FileReader → Base64，成功后 invalidate；上传非法文件显示错误。
  - 详情加载文档/页/capabilities/job；触发 parse/ocr 调用正确请求；删除确认发送 delete；页详情显示正文/图片；无图提示；终态停止轮询。
  - 设置页显示引擎诊断；路由存在 `/documents`、`/documents/:id` 且导航 ready。
- [ ] **Step 2: 跑红**：`pnpm --dir apps/web exec vitest run src/features/documents src/features/settings/settings-page.test.tsx src/app/routes.test.tsx`。
- [ ] **Step 3: 实现**：组件/页面/路由/nav；使用现有 UI 组件与 hooks；错误/toast。
- [ ] **Step 4: 跑绿**：`pnpm --dir apps/web test`。
- [ ] **Step 5: 提交**：`git add apps/web`；`git commit -m "feat: add web document pages and engine diagnostics"`。

---

### Task 18: Web AI Provider/Model/Binding/Usage 页面

**Files:**
- Create: `apps/web/src/features/ai/{ai-providers-page.tsx, provider-form-dialog.tsx, model-form-dialog.tsx, bindings-section.tsx, usage-section.tsx, ai-providers.test.tsx}`
- Modify: `apps/web/src/app/App.tsx`、`apps/web/src/components/layout/nav-config.ts`
- Test: `ai-providers.test.tsx`、`routes.test.tsx`

**Interfaces:**
- `/ai/providers`：Provider 列表（名称/Base URL/启用/测试状态/Key 是否存在），创建/编辑（密码 Key 输入，编辑可留空保留/清除）、删除（绑定冲突提示，force 选项或先解绑）、探测按钮/结果展示。
- Model 列表/创建/编辑：Provider、模型名/显示名、窗口/输出/温度、启用、能力编辑（structured_output/json_mode/vision 的 unknown/yes/no 或等价 UI）；删除/force 绑定提示。
- 绑定区：两个用途的模型选择（enabled models）保存/错误；Usage 表过滤/分页。
- Key 从不回显；显示 hint/has；错误码/消息展示。
- 路由 `/ai/providers` ready；导航“AI 服务商”ready。

- [ ] **Step 1: 写失败测试**：
  - Provider CRUD 表单 payload（含 Key 仅提交输入值）、编辑留空不传 Key、删除冲突/force、探测结果显示与刷新。
  - Model 表单/能力序列化/删除；绑定表单验证/保存/解绑；usage 列表。
  - 页面无明文 Key 出现（查询输入值/文本不包含 key），路由 ready。
- [ ] **Step 2: 跑红**：`pnpm --dir apps/web exec vitest run src/features/ai/ai-providers.test.tsx src/app/routes.test.tsx`。
- [ ] **Step 3: 实现**：页面/对话框/组件；client hooks/mutations/invalidation。
- [ ] **Step 4: 跑绿**：`pnpm --dir apps/web test`。
- [ ] **Step 5: 提交**：`git add apps/web`；`git commit -m "feat: add web ai provider management page"`。

---

### Task 19: Web 生成/审核、题目审核与来源选择器

**Files:**
- Create: `apps/web/src/features/ai/{generate-page.tsx, generations-page.tsx, generation-detail-page.tsx, generation-review.tsx, generation.test.tsx}`
- Modify: `apps/web/src/features/questions/{question-detail-page.tsx, question-form.tsx, question-form-schema.ts, question-form.tsx, question-detail-page.test.tsx}`
- Modify: `apps/web/src/app/App.tsx`、`apps/web/src/components/layout/nav-config.ts`
- Test: `generation.test.tsx`、question editor/detail tests、`routes.test.tsx`

**Interfaces:**
- `/generate`：题库、来源（资料或知识点，至少一种）、分类、count（默认 10/1-50）、题型多选（默认 4 项）、难度（默认 medium）、模型覆盖（enabled models）、instructions、auto_extract_knowledge；校验/提交创建 generation 并导航详情；资料预选 query 参数 `/generate?document_id=...`。
- `/generations`：任务类型/状态/资料/题库过滤、分页、状态/计数/时间/最新 job 进度；轮询非终态任务。
- `/generations/:id`：详情/参数/结果/跳过项/错误、最新 job 进度与日志；问题生成批次显示 items、题目摘要、审核状态、批量确认（选中/全部）、批量驳回（原因必填）、刷新与计数；知识点提取显示提取结果/created/existing/errors；轮询终态停止。
- 题目详情页：AI pending 题显示确认/驳回（原因必填）、审核记录（reviews）；状态、驳回原因；审核后刷新详情/列表/生成项。
- 题目编辑器创建模式来源选择器：资料下拉、页码输入（逗号/空格、正整数、1..page_count）、摘录；提交 source_document_id/page_numbers/excerpt；编辑模式只读来源保持不变。类型/校验/现有 tests 保持。
- 路由 `/generate`、`/generations`、`/generations/:id` ready；导航“AI 生成”ready。
- 测试：表单默认/校验/提交；generation 列表/详情/审核 payload/错误；轮询停止；题目审核与来源 payload/校验；无 Key/路径泄露。

- [ ] **Step 1: 写失败测试**：
  - Generate 表单默认值/选择资料或知识点（至少一个）/无来源错误/count 越界/提交 payload/导航。
  - Generation 详情展示 items/result/job；批量确认/驳回（原因）/skipped/counts；提取结果；终态停止轮询。
  - 题目 detail pending 审核按钮/原因/事件列表/刷新；question form source 选择器提交与页码校验；编辑来源只读。
  - 路由与 nav ready。
- [ ] **Step 2: 跑红**：`pnpm --dir apps/web exec vitest run src/features/ai/generation.test.tsx src/features/questions src/app/routes.test.tsx`。
- [ ] **Step 3: 实现**：页面/组件/表单/查询与 mutation；审核/来源；nav/routes。
- [ ] **Step 4: 跑绿**：`pnpm --dir apps/web test`。
- [ ] **Step 5: 提交**：`git add apps/web`；`git commit -m "feat: add web ai generation review and question source picker"`。

---

### Task 20: Web 任务页面

**Files:**
- Create: `apps/web/src/features/jobs/{jobs-page.tsx, job-detail-dialog.tsx, jobs.test.tsx}`
- Modify: `apps/web/src/app/App.tsx`、`apps/web/src/components/layout/nav-config.ts`
- Test: `jobs.test.tsx`、`routes.test.tsx`

**Interfaces:**
- `/jobs`：kind/status/关联实体筛选、分页、进度/attempt/时间/错误/最新任务；运行中轮询，终态停止；详情对话框显示脱敏日志与结果摘要（无 payload）；取消按钮（pending/running）调用 cancel 并刷新；取消中状态。
- 路由 `/jobs` ready；导航“任务”ready（不再 Phase 2 planned）。
- 测试：加载/筛选/分页/空/错误；日志/取消/轮询停止；响应 payload/路径不展示。

- [ ] **Step 1: 写失败测试**：mock client 覆盖 jobs 列表/详情/日志/cancel 与轮询；页面交互与错误；路由 ready。
- [ ] **Step 2: 跑红**：`pnpm --dir apps/web exec vitest run src/features/jobs/jobs.test.tsx src/app/routes.test.tsx`。
- [ ] **Step 3: 实现**：job 页面/对话框/组件；hooks 轮询/invalidation。
- [ ] **Step 4: 跑绿**：`pnpm --dir apps/web test`。
- [ ] **Step 5: 提交**：`git add apps/web`；`git commit -m "feat: add web job monitor page"`。

---

### Task 21: Phase 4 文档、运行验证、全量门禁、独立审查与报告

**Files:**
- Create: `docs/PHASE_4_REPORT.md`、`docs/DOCUMENT_ENGINES.md`、`docs/screenshots/phase4-*.png`
- Modify: `NEXT_README.md`、`docs/PHASE_4_PLAN.md`（状态/提交）、`docs/PHASE_4_DESIGN.md`（状态）
- Possibly fixtures under `crates/aqb-document/tests/fixtures/` or scripts in `/tmp` only（不提交临时证据）

**Steps:**
- [x] 安装并记录 Poppler/Tesseract/语言包（Debian 包名/版本/许可证/离线安装）；用真实 fixture 执行 PDF/DOCX/PPTX/XLSX/图片解析/OCR，运行可选真实引擎测试并记录。
- [x] 启动隔离数据根 server（最终代码），用本地假 OpenAI-compatible 服务完成 provider/绑定/资料解析/OCR/知识点提取/题目生成/审核/任务取消/重启恢复/同步 API 全流程，核对数据库（迁移 5、文档/页/chunks/生成/审核/usage/jobs）与日志脱敏；保存摘要。
- [x] Tauri debug no-bundle 构建并在 Xvfb + openbox + D-Bus 下用隔离 app-data 启动；验证/截图 `/documents`、`/documents/:id`、`/generate`、`/generations/:id`、`/ai/providers`、`/jobs` 等真实页面；不使用 Wayland。
- [x] 检查无 legacy 路径 diff、无 TODO/FIXME（排除 node_modules/dist/target）、`git diff --check`；`AGENT_EXECUTION.md` 未动。
- [x] 独立整分支审查（fresh subagent）针对 `main..phase-4-documents-ai`，只报 Critical/Important；修复并加入回归测试；rerun 全量。
- [x] 全量门禁：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`pnpm install --frozen-lockfile`、Web lint/typecheck/test/build、Tauri debug no-bundle；记录精确测试数量/日志。
- [x] 报告按 AGENT §18 十节写入：阶段目标/完成/新增文件/修改/架构/测试/结果/未完成/已知问题/下一阶段；记录引擎版本/许可证/离线、审查结果、延期项（Office 内嵌 OCR/公式、子集解析、FTS、SSE、异步导入导出、OpenAPI、真实 AI 凭据、Settings 完整配置、物理删除）。
- [x] 更新 README/计划/设计状态；提交 `docs: add phase 4 report and verification`；收尾执行 `executing-plans` ledger/task-done，最后等待用户确认后合并（不自动 push/merge）。

**Verification:**
- 每个任务完成后在 ledger 记录决策；最终用 `rg`/git diff/测试输出核对，不照抄未验证数字。
- 独立审查至少覆盖：文档栅栏/旧页保留/孤儿文件、生成幂等/事务/0 有效题、Key/路径/prompt 泄露、审核状态同步、外部引擎缺失/OCR 失败。
