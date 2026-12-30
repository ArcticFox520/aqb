# 阶段二：资料管理与文档解析实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 上传真实 PDF/DOCX/PPTX/XLSX/图片资料，完成校验、文本提取、扫描页 OCR、可选页重解析/重新 OCR、页面预览、解析任务管理与前端资料页面。

**Architecture:** 以 31 张既有表为基础，不新增表。解析器从数据库和任务队列解耦：`document_parser/` 只做文件解析和 OCR；`document_service.py` 负责资料/页面/任务持久化；Worker handler 负责状态机、取消、重试和任务结果。OCR 默认使用 `tesserocr`（wheel 内置 Tesseract 5.x 库）和 `docfgp-languages`（Apache-2.0 的 chi_sim/eng tessdata_fast）；同时保留通过 `ocr.tesseract_cmd`/`AQB_TESSERACT_CMD` 选择系统 Tesseract CLI 的兼容路径。前端使用既有原生 ES Modules，扩展为 `/documents` 和 `/documents/:id` 两个页面。

**Tech Stack:** FastAPI、SQLAlchemy 2.1、SQLite/WAL、PyMuPDF、python-docx、python-pptx、openpyxl、Pillow、pytesseract、tesserocr、docfgp-languages、原生 HTML/CSS/JS。

**Spec:** `AGENT.md` 7.1、阶段二；`docs/00-implementation-plan.md` 阶段二；`docs/01-database-schema.md` 3.2；`docs/02-api-schema.md` 第 3 章；`docs/03-frontend-pages-components.md` 2.4、2.5。

## Global Constraints

- 不得新增/修改 31 张既有表的字段或约束；本阶段不需要 Alembic 迁移。`app_settings` 新增一个配置项，使用既有 seed 机制。
- 所有 API 响应必须使用统一信封；不伪造/补齐不可用数据；未知资料返回 404；状态冲突返回 409；类型/内容不符返回 415；大小超限返回 413。
- 上传文件必须由服务端生成存储名；原始文件名仅作展示；文件不得通过静态文件服务直接暴露。
- 解析任务必须可取消、可重试、保留页级部分成功；旧任务不得覆盖新任务/软删除资料。
- 默认 OCR 必须真实执行；引擎或语言数据缺失时，页/任务明确失败并给出安装提示，不得返回假文本。
- 前端不放置不可用按钮；生成题目等阶段三功能不在本阶段出现。
- 页面文本、文件名、错误信息必须通过 DOM 文本节点/属性安全渲染，不拼接 `innerHTML`。

## Review Focus

- 合法扩展名但损坏/加密的 PDF、Office 容器、图片：上传应接受可识别容器（或明确拒绝），解析失败必须落到页级/文档级状态，不能崩溃或产生假内容。
- 含部分扫描页的 PDF 在 OCR 缺失/失败时：文本页成功、扫描页失败，`partially_parsed`；全部扫描页失败时任务与资料均应明确失败。
- 解析中重复点击/并发触发、切换 `force` 或重新 OCR：不得出现两个任务的终态互相覆盖；旧任务的进度/日志不能写坏新任务的页面。
- 上传路径/原始文件名/页面图路径的路径穿越与非法字符：落盘路径始终在 `data/uploads/` 下，原始文件名不参与存储路径。
- 超大文件、输出过大的 OCR/PDF、任务取消、Worker 租约过期后的重启：有时间上限或明确失败；任务终态和资料状态保持一致。

---

## 文件地图

**后端**
- `backend/app/document_parser/__init__.py`：包入口。
- `backend/app/document_parser/ocr.py`：OCR 服务、后端选择、诊断、语言和预处理。
- `backend/app/document_parser/types.py`：`ParsedPage`、`ParseOutcome`、`ParseOptions`、解析错误。
- `backend/app/document_parser/validation.py`：扩展名、魔数、MIME、文件名清洗。
- `backend/app/document_parser/pdf.py`、`office.py`、`images.py`、`pipeline.py`：具体解析器。
- `backend/app/services/document_service.py`：资料/页面查询、序列化、任务创建、取消、删除。
- `backend/app/services/document_upload.py`：上传流式落盘、大小限制、校验、哈希。
- `backend/app/api/v1/documents.py`：资料 API。
- `backend/app/workers/document_handlers.py`：`document_parse`、`ocr` handler。
- `backend/app/workers/handlers.py`：注册内置 handler。
- `backend/app/workers/context.py`、`worker.py`：如需传递设置/注册表，仅做最小修改。
- `backend/app/core/settings_defs.py`：新增 `ocr.text_threshold_chars` 默认 20。
- `backend/app/services/system_service.py`：健康检查改用统一 OCR 诊断。

**测试**
- `backend/tests/doc_samples.py`：真实样本生成器（PDF 文本/扫描、DOCX、PPTX、XLSX、图片、损坏/加密）。
- `backend/tests/test_ocr_service.py`
- `backend/tests/test_document_validation.py`
- `backend/tests/test_document_parsers.py`
- `backend/tests/test_documents_api.py`
- `backend/tests/test_document_worker.py`
- `backend/tests/test_document_frontend_static.py`

**前端**
- `frontend/js/api.js`：GET/POST/DELETE/upload + 统一错误。
- `frontend/js/router.js`：动态路径参数、页面清理回调。
- `frontend/js/shell.js`：资料导航、当前导航高亮。
- `frontend/js/app.js`：路由注册。
- `frontend/js/pages/documents.js`：资料列表/上传。
- `frontend/js/pages/document-detail.js`：解析详情/页预览/重试。
- `frontend/css/documents.css`：资料页面样式；`frontend/index.html` 引入。

**依赖与文档**
- `requirements.txt`、`requirements.lock`：加入 `tesserocr==2.13.0`、`docfgp-languages==1.0.1`。
- `.gitignore`：忽略 `.tools/`。
- `README.md`、`docs/phase-reports/phase-2.md`、必要的 `docs/01`/`docs/02` 更新。

---

### Task 1: OCR 后端、语言数据与健康诊断

**Files:**
- Modify: `.gitignore`, `requirements.txt`, `requirements.lock`, `backend/app/core/settings_defs.py`, `backend/app/services/system_service.py`
- Create: `backend/app/document_parser/__init__.py`, `backend/app/document_parser/ocr.py`
- Test: `backend/tests/test_ocr_service.py`, `backend/tests/test_system_api.py`

**Interfaces:**
- Consumes: `Settings`, `get_settings_map`/settings map, existing health shape.
- Produces:
  - `OCRService.from_settings(settings_map: dict, app_settings: Settings) -> OCRService`
  - `OCRService.diagnose() -> OCRDiagnostics`
  - `OCRService.recognize(image_path: Path) -> OCRResult`
  - `OCRUnavailableError`, `OCRProcessingError`
  - `get_ocr_diagnostics(settings_map: dict, app_settings: Settings) -> dict`
  - `settings_defs.DEFAULT_SETTINGS["ocr.text_threshold_chars"] = 20` and `SETTING_SPECS` entry.

- [ ] Write failing tests:
  - `test_ocr_diagnostics_uses_bundled_tesserocr`: default settings map + test settings; assert `ok is True`, `chi_sim` and `eng` in languages, version non-empty.
  - `test_ocr_reads_chinese_and_english`: generate a white image with "人工智能 OCR 123" via `simhei.ttf` (skip if font absent); assert recognized text contains `人工智能` and `123`; confidence between 0 and 1.
  - `test_ocr_missing_language_is_clear`: languages `does_not_exist`; diagnose `ok is False` with message; recognize raises `OCRUnavailableError`.
  - `test_ocr_respects_invalid_configured_cli`: settings map `ocr.tesseract_cmd` points to a missing file; diagnose reports unavailable; no silent fallback to tesserocr.
  - `test_health_uses_ocr_diagnostics` (API): `/system/health` `checks.ocr.ok is True` when bundled backend is available.
- [ ] Implement `ocr.py`:
  - Resolver: explicit `ocr.tesseract_cmd`/`AQB_TESSERACT_CMD` → CLI; otherwise tesserocr; if neither, CLI on PATH if present.
  - tesserocr path from `TESSDATA_PREFIX` if set, else `docfgp_languages.TESSDATA`.
  - `recognize`: EXIF transpose, resize to `ocr.max_image_side`, grayscale/autocontrast, `PyTessBaseAPI`, text + `MeanTextConf()/100`; CLI path uses pytesseract text + data confidence.
  - Error messages include engine/language installation guidance; do not catch into empty text.
  - `diagnose` returns `{ok, engine, backend, version, languages, missing_languages, message}`; `ok` requires engine and configured languages.
  - Update `system_service._ocr_checks` to call this; keep existing frontend fields.
- [ ] Add dependencies and ignore `.tools/`; update `requirements.lock` with pinned versions.
- [ ] Add setting `ocr.text_threshold_chars` (default 20, range 0–10000); update description of `ocr.tesseract_cmd` to reflect optional CLI override.
- [ ] Run targeted tests and full suite; commit.

**Commit:** `feat: add OCR runtime and diagnostics`

---

### Task 2: 上传校验、落盘与资料 CRUD API

**Files:**
- Create: `backend/app/document_parser/validation.py`, `backend/app/services/document_upload.py`, `backend/app/services/document_service.py`, `backend/app/api/v1/documents.py`
- Modify: `backend/app/api/v1/__init__.py`
- Test: `backend/tests/test_document_validation.py`, `backend/tests/test_documents_api.py`

**Interfaces:**
- Consumes: `Settings`, `UploadFile`, `QuestionBank`, `BackgroundTask`, `document` models, `cancel_task`.
- Produces:
  - `SUPPORTED_DOCUMENT_EXTENSIONS: dict[str, str]` (ext -> MIME)
  - `sanitize_original_filename(name: str) -> str`
  - `detect_magic_matches(path: Path, ext: str) -> bool`
  - `validate_upload_signature(path: Path, ext: str) -> str`
  - `StoredUpload` dataclass: `stored_filename`, `relative_path`, `file_ext`, `mime_type`, `size_bytes`, `sha256`, `original_filename`
  - `save_upload_file(upload, *, settings, allowed_extensions, max_bytes) -> StoredUpload`
  - `serialize_document(doc, *, latest_task=None) -> dict`
  - `list_documents(session, ...)`, `get_document_or_404(session, id)`
  - `create_document_from_upload(session, stored, *, title, bank_id, auto_parse) -> tuple[Document, str | None]`
  - `delete_document(session, id) -> None`
  - API: `POST /documents` (201), `GET /documents`, `GET /documents/{id}`, `DELETE /documents/{id}`.
- [ ] Tests:
  - Valid PDF upload (201), fields/sha/file exists; default title; original filename sanitized; server storage name.
  - Invalid extension → 415; extension/magic mismatch → 415; empty file → 415; too large → 413 (set DB limit low).
  - Path-bearing filename (`..\\..\\evil.pdf`) does not escape uploads dir.
  - `auto_parse=true` creates a pending `document_parse` task and sets document `queued` + `latest_task_id`; `false` leaves `uploaded`.
  - Optional `bank_id` validates existing non-deleted bank (create bank directly in test); missing bank → 404.
  - List filters (`status`, `bank_id`, `q`, `from`/`to`), pagination; detail; soft delete returns `{deleted: true}`, file remains, list excludes, active task is cancel-requested.
  - Delete during active task: assert pending task is cancelled, running task gets `cancel_requested=1`.
- [ ] Implementation notes:
  - Magic only at upload: PDF `%PDF-`; Office `PK\\x03\\x04`/empty-zip; image signatures. Do not use original filename as path; no library deep parse at upload (so corrupt/encrypted files become parse failures, matching API contract).
  - Stream writes in 1 MiB chunks; delete partial file on any validation/DB error.
  - `auto_parse` creates `BackgroundTask` in same session; no handler needed until Task 4.
  - Soft delete cancels active parse/ocr tasks; no file deletion.
- [ ] Run tests; commit.

**Commit:** `feat: add document upload validation and CRUD API`

---

### Task 3: PDF/Office/图片解析器

**Files:**
- Create: `backend/app/document_parser/types.py`, `pdf.py`, `office.py`, `images.py`, `pipeline.py`
- Test: `backend/tests/doc_samples.py`, `backend/tests/test_document_parsers.py`

**Interfaces:**
- Consumes: Task 1 `OCRService`, `OCRUnavailableError`/`OCRProcessingError`; PyMuPDF/python-docx/python-pptx/openpyxl/Pillow.
- Produces:
  - `ParsedPage`, `ParseOutcome(total_pages, pages)`, `ParseOptions(force_ocr, pages, ocr_languages, text_threshold_chars, pdf_render_dpi, max_image_side)`, `DocumentParseError`.
  - `parse_pdf(source, *, images_dir, images_rel_prefix, options, ocr, on_page=None) -> ParseOutcome`
  - `parse_docx(source, *, options, on_page=None) -> ParseOutcome`
  - `parse_pptx(source, *, options, on_page=None) -> ParseOutcome`
  - `parse_xlsx(source, *, options, on_page=None) -> ParseOutcome`
  - `parse_image(source, *, relative_path, options, ocr, on_page=None) -> ParseOutcome`
  - `parse_document(document, *, source_path, images_dir, images_rel_prefix, options, ocr, on_page=None) -> ParseOutcome`
  - `on_page(processed: int, total_selected: int) -> None`.
- [ ] Tests using generated real files:
  - Text PDF: page_count, extraction method `text`, exact/expected text; multi-page; embedded image page.
  - Encrypted PDF: `parse_pdf` raises `DocumentParseError`; empty/corrupt PDF raises.
  - Scanned PDF: no text layer → OCR extraction; Chinese+English content recognized (use `simhei.ttf`, skip if unavailable); confidence in [0,1].
  - PDF page selection: only selected pages returned; invalid page numbers raise `DocumentParseError`.
  - OCR unavailable/injection: text pages succeed, OCR pages have status failed with the OCR message (parser must not swallow into fake text).
  - DOCX: paragraphs, tables, explicit page break creates logical pages; no break → 1 page; empty doc 1 page.
  - PPTX: each slide one page, shape text/tables; XLSX: each sheet one page, values/formulas readable.
  - Image: one page, OCR text; image path preserved.
  - Provide `ocr` fake for unit tests where OCR failure is injected; real OCR test for success.
- [ ] Implementation notes:
  - PDF: render every processed page to `images_dir/page-{n:04d}.png` 150 DPI; detect text layer by non-whitespace char count threshold; OCR if `force_ocr`; page-level errors continue; total physical pages.
  - DOCX: walk body paragraphs/tables in order; split at explicit `w:br[@w:type="page"]` and `w:lastRenderedPageBreak` by paragraph run segments; `pageBreakBefore` starts a new page; tables appended to current page.
  - PPTX: text frames and tables recursively; XLSX: `data_only=False`, sheet name + rows; include empty sheets as empty pages.
  - Office `pages` selection works on logical pages; invalid selections raise.
  - `parse_image` uses original relative path; page image path does not copy.
- [ ] Run tests; commit.

**Commit:** `feat: add PDF, Office and image parsers`

---

### Task 4: 后台解析/OCR handler、页面保存与任务状态

**Files:**
- Create: `backend/app/workers/document_handlers.py`
- Modify: `backend/app/workers/handlers.py`, `backend/app/worker.py`, `backend/app/services/document_service.py`
- Test: `backend/tests/test_document_worker.py`

**Interfaces:**
- Consumes: parser package, `TaskContext`, `TaskWorker`, `build_default_registry(settings)`, document service, OCR settings.
- Produces:
  - `build_default_registry(settings: Settings | None = None) -> HandlerRegistry` registering `document_parse` and `ocr`.
  - `handle_document_parse(ctx, settings)`, `handle_document_ocr(ctx, settings)` built via closure/factory.
  - `register_document_handlers(registry, settings) -> None`.
  - `build_default_registry` updated in `app.worker.main` to pass `settings`.
  - Document parse task lifecycle:
    - start: conditional latest-task guard; status parsing, `parse_started_at`.
    - per page: `ctx.set_progress`, `ctx.check_cancelled`.
    - end (single transaction): guard `latest_task_id` and `deleted_at`; delete/replace selected page rows; ensure all logical pages have rows (missing → pending); update counts/status/error/`parse_finished_at`; task result succeeded/partial or permanent failure.
    - cancelled/deleted: document `cancelled` only if still latest; no stale overwrite.
  - OCR task lifecycle: same guard; load existing pages, require image paths, re-OCR selected pages; update counts/status.
- [ ] Tests:
  - `test_worker_registers_document_tasks`: registry has both type names and handler callable.
  - Upload + auto_parse + `TaskWorker.run_once()` → text PDF parsed; pages persisted; counts; task succeeded/logs.
  - Scanned PDF with valid OCR → page extraction `ocr`, confidence not null.
  - PDF with one text + one scanned page and invalid CLI OCR setting → text page succeeded, scanned page failed, doc `partially_parsed`, task `partial`; task log includes OCR error.
  - All-scanned PDF with invalid OCR → doc `failed`, task failed, no fake text.
  - Re-parse after fixing OCR setting succeeds; `force_ocr` re-runs OCR on text pages.
  - Page subset parse creates pending rows for unselected pages and doc `partially_parsed`.
  - Running cancellation: inject slow OCR (monkeypatch), cancel via task service, assert task cancelled and document status cancelled (or newer task unaffected).
  - Stale guard: change `document.latest_task_id` before final write; old handler cannot overwrite; page rows/status remain from newest task.
  - Lease/retry: fail a task, requeue via parse endpoint? (API in Task 5; handler retry check can be direct). At minimum task retry semantics tested in Task 5.
- [ ] Implementation notes:
  - Use task-scoped image dirs `pages/{doc_id}/{task_id}/...`; cleanup unreferenced dirs only; source image documents reference original upload path.
  - Never hold DB write transaction during page parsing/OCR; sessions are short.
  - Document statuses/error message are derived from all persisted page rows; placeholders for missing logical pages.
  - Handler setting resolution per task from `get_settings_map`; `OCRService.from_settings`.
  - On permanent all-page failure, write document failure state then raise `PermanentTaskError` so task is failed.
- [ ] Run tests; commit.

**Commit:** `feat: add document parse and OCR task handlers`

---

### Task 5: 解析/OCR 触发、页面 API 与端到端验证

**Files:**
- Modify: `backend/app/api/v1/documents.py`, `backend/app/services/document_service.py`
- Test: `backend/tests/test_documents_api.py`, `backend/tests/test_document_e2e.py`

**Interfaces:**
- Produces:
  - `POST /documents/{id}/parse` body `{force?, force_ocr?, pages?, ocr_languages?}` → 202 `{task_id}`
  - `POST /documents/{id}/ocr` body `{pages?, ocr_languages?}` → 202 `{task_id}`
  - `GET /documents/{id}/pages` (page/page_size) → `{items,total,page,page_size}`
  - `GET /documents/{id}/pages/{page_no}` → page detail
  - `GET /documents/{id}/pages/{page_no}/image` → image binary/404
  - Active task guard: pending/running `document_parse`/`ocr` for the doc; `force=false` → 409; `force=true` cancels active tasks then enqueues.
  - `ocr` requires at least one page with an image; otherwise 409.
  - Page serializer includes `page_no,status,extraction_method,content_text,char_count,ocr_confidence,image_url,width,height,error_message,updated_at`.
- [ ] Tests:
  - Upload → parse (auto_parse false, then manual) → worker → status/page list; `GET image` returns PNG; text page has image and text.
  - Auto parse upload → task pending; worker processing. 
  - Duplicate parse while active → 409 (no new task); force → cancels old and tasks latest/new; old task cannot overwrite (integration).
  - Retry failed parse after invalid OCR setting fixed.
  - Page subset parse; pages list has pending placeholders; status partial.
  - `POST /ocr` on image/PDF page updates content/confidence, keeps image; no-image Office doc → 409.
  - Page/range validation; page 404 for missing; image 404 for Office page.
  - Delete cancels active task and excludes doc; files remain.
  - Real e2e with generated text PDF, scanned PDF, DOCX, PPTX, XLSX, image; parse all via worker; assert contents/status.
  - Task logs show page failures and completion.
- [ ] Run tests; commit.

**Commit:** `feat: add document parse controls and page endpoints`

---

### Task 6: 前端资料列表、上传、进度与路由

**Files:**
- Modify: `frontend/js/api.js`, `frontend/js/router.js`, `frontend/js/shell.js`, `frontend/js/app.js`, `frontend/index.html`
- Create: `frontend/js/pages/documents.js`, `frontend/css/documents.css`
- Test: `backend/tests/test_document_frontend_static.py`

**Interfaces:**
- `apiGet(path)`, `apiPost(path, body)`, `apiDelete(path)`, `uploadDocument(file, options, onProgress)`.
- `startRouter(routes, pageRoot, fallback, { onRoute })` with dynamic patterns and cleanup callback; routes are an array of `{path, handler}` descriptors; path params `/:id`.
- Shell navigation `/` and `/documents`; `setActiveNav(pathname)`.
- Documents page:
  - upload dropzone/file input with client-side extension/size hints from `/system/info`;
  - optional title, auto-parse checkbox; progress bar; error with request ID; success refreshes or links to detail;
  - list filters status/q; status labels; counters; actions view/parse/retry/delete; delete confirmation; poll while queued/parsing; cleanup on route change;
  - empty/loading/error states; no dead buttons.
- [ ] Implementation notes:
  - Do not use `innerHTML`; build elements via `el`.
  - Upload uses XMLHttpRequest for progress; form fields `file`, `title`, `auto_parse`; optional bank field omitted until bank management in phase 3 (bank_id remains API-capable).
  - No generate button until phase 3.
- [ ] Tests: static files contain routes/handlers; index includes documents CSS; API client exports upload; browser manual later.
- [ ] Commit.

**Commit:** `feat: add documents list and upload frontend`

---

### Task 7: 前端资料解析详情页

**Files:**
- Create: `frontend/js/pages/document-detail.js`
- Modify: `frontend/js/app.js`, `frontend/css/documents.css`
- Test: `backend/tests/test_document_frontend_static.py`

**Interfaces:**
- Route `/documents/:id`.
- Page: header (title/status/size/pages/time/actions), latest task/progress/log polling, page list, text/image preview, force OCR/re-parse, per-page re-OCR, errors/empty.
- Poll only while latest task is pending/running; clear timeout on unmount; guard stale renders with pathname/generation.
- [ ] Tests: route/handler/static; API endpoint coverage. Browser verification.
- [ ] Commit.

**Commit:** `feat: add document parse detail page`

---

### Task 8: 真实样本、文档、阶段报告与审查

**Files:**
- Modify: `README.md`, `docs/01-database-schema.md` (new setting), `docs/02-api-schema.md` (only if behavior adds/clarifies), `docs/03-frontend-pages-components.md` (only status notes)
- Create: `docs/phase-reports/phase-2.md`
- Maybe add `scripts/generate_sample_documents.py` if useful.
- Test: full suite + migration check + startup + browser.

- [ ] Generate real samples (text/multipage/scan/with image PDF, DOCX, PPTX, XLSX, image) and run e2e via API/worker; record results in report.
- [ ] Browser verify `/documents` upload (drag/select + progress), list, detail, page preview, re-OCR, dark/light.
- [ ] Update README: phase 2 status, Tesseract/tesserocr language requirements, new endpoints, sample workflow.
- [ ] Update phase 2 report: completed tasks, test count, review findings/fixes, unresolved, OCR backend decision, no schema change, state of 24→25 settings.
- [ ] Run full suite and migration upgrade/downgrade/up; startup smoke; commit.
- [ ] Dispatch fresh reviewer (assuming subagent available). Re-grade, fix Critical/Important only with TDD, commit; ledger minors/rulings.
- [ ] Stop for phase 2 acceptance; do not start phase 3.

**Commit:** `docs: phase 2 verification and report`
