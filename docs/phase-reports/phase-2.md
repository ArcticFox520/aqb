# 阶段完成报告

**阶段名称：** 阶段二：资料管理与文档解析

**完成状态：** 实现、自动化测试、真实浏览器验证和独立代码审查修复完成；等待用户验收（当前分支 `phase-2-documents`）。

**本阶段完成内容：**

- 实现资料上传：PDF、DOCX、PPTX、XLSX、图片；扩展名/大小/魔数校验、UUID 存储名、SHA-256、标题与标题回退、可选归属题库、软删除、自动解析任务。
- 实现真实文档解析：PDF 文本层提取与逐页渲染、扫描页 OCR、多页及页面子集；DOCX 段落/表格/分页符逻辑页；PPTX 幻灯片文本与表格；XLSX 工作表内容（保留公式文本）；图片 OCR。支持损坏、加密、无页面、页级失败和部分成功。
- 实现 OCR 依赖与诊断：默认使用 `tesserocr` 2.13.0 wheel 内置的 Tesseract 5.5.4 库，以及 `docfgp-languages` 1.0.1 提供的 `chi_sim`/`eng` tessdata_fast；系统健康检查显示 OCR 后端、版本、语言和缺失语言；保留 `ocr.tesseract_cmd` / `AQB_TESSERACT_CMD` 作为外部 Tesseract CLI 覆盖路径。单次 OCR 在独立子进程中运行，有 120 秒超时；外部 CLI 路径额外使用 pytesseract 超时。
- 实现页面与任务状态机：逐页保存内容、提取方式、OCR 置信度、页面图、字符数与错误；任务取消、自动重试、手动重试、日志、进度与终态；文档状态包括 uploaded/queued/parsing/parsed/partially_parsed/failed/cancelled。重新 OCR 失败时保留既有页面内容，只有成功的 OCR 才更新页面；任务记录失败页。
- 并发与重试保护：任务状态写入按 worker_id+attempt 防护；文档/页面写入同时检查文档 latest_task_id 与当前任务 attempt；渲染图片按 task-attempt 隔离；取消请求在最终页面提交前优先；旧任务不能覆盖新任务或软删除资料。任务在处理器外取消、租约超时或重新排队时，资料状态也会与任务终态/排队状态对齐；重新 OCR 终态按已有页面重算资料状态。通用 `/tasks/{id}/retry` 对资料任务同步更新最新任务。
- 资源上限：PDF 最多 2000 页；单页渲染超过 40MP 或任一边超过 16000 像素时该页明确失败；单次 OCR 120 秒超时；单个解析/OCR 任务最长 30 分钟。
- 实现资料 API：上传、列表/筛选/搜索/分页、详情、软删除、触发解析/强制重解析、指定页重新解析、触发 OCR、页面列表/单页/页面图（二进制）、任务日志按阶段一接口读取。
- 实现前端资料页面：动态路由 `/documents`、`/documents/:id`；拖拽/选择上传、本地限制提示、上传进度与错误显示；资料列表筛选、状态、分页、操作与自动轮询；解析详情、任务进度/日志、页列表缩略图、文本与页面图预览、强制 OCR、重新解析/重新 OCR、失败页提示；深浅主题与 500px 布局验证。
- 修复正常页面加载触发的限流问题：静态资源与页面图 GET 不再占用 API 限流额度；资料详情轮询调整为 2 秒，避免 120 次/分钟默认限额被前端自身耗尽。
- 更新测试与辅助：`doc_samples.py` 生成真实 PDF/扫描 PDF/DOCX/PPTX/XLSX/图片/加密/损坏样本；中文 PDF 使用 PyMuPDF `china-s` 字体；测试引擎 fixture 在 create_all 前导入全部模型。

**修改的文件：**

- 后端新增：`backend/app/document_parser/`（`ocr.py`、`ocr_process.py`、`types.py`、`validation.py`、`pdf.py`、`office.py`、`images.py`、`pipeline.py`）、`backend/app/services/document_service.py`、`document_state.py`、`document_upload.py`、`backend/app/api/v1/documents.py`、`backend/app/workers/document_handlers.py`。
- 后端修改：`backend/app/api/v1/__init__.py`、`backend/app/core/settings_defs.py`、`backend/app/core/middleware.py`、`backend/app/services/system_service.py`、`backend/app/services/task_service.py`、`backend/app/workers/handlers.py`、`backend/app/worker.py`。
- 依赖：`requirements.txt`、`requirements.lock`（新增 `tesserocr==2.13.0`、`docfgp-languages==1.0.1`）。
- 测试新增/修改：`backend/tests/test_ocr_service.py`、`test_document_validation.py`、`test_document_parsers.py`、`test_document_worker.py`、`test_documents_api.py`、`test_document_e2e.py`、`test_document_frontend_static.py`、`doc_samples.py`、`conftest.py`、`test_security_middleware.py`。
- 前端新增/修改：`frontend/js/pages/documents.js`、`document-detail.js`、`document-ui.js`、`api.js`、`router.js`、`shell.js`、`app.js`、`frontend/css/documents.css`、`frontend/assets/favicon.svg`、`frontend/index.html`。
- 文档：`README.md`、`docs/00`、`docs/01`、`docs/02`、`docs/03`、`docs/04`、本报告、`docs/screenshots/phase-2-*.png`。

**数据库变更：**

- 无表结构变更；31 张业务表与阶段一一致，无新 Alembic 迁移。
- 默认设置由 24 个增至 25 个：新增 `ocr.text_threshold_chars`（默认 20，范围 0–10000），用于判定 PDF 页面是否需要 OCR。通过既有 seed 机制写入，不覆盖用户已有值。

**测试情况：**

- 完整测试命令：`.\.venv\Scripts\python.exe -m pytest backend/tests -q`
  - 当前结果：**163 passed in 16.77s**（2026-12-30）。
- 测试覆盖：OCR 引擎/语言数据/中文识别与子进程超时；上传校验、大小限制、路径安全、自动解析、软删除；PDF 文本/扫描/多页/加密/损坏/页数上限/超大页面；DOCX 分页/表格；PPTX；XLSX；图片 OCR；页级失败与部分成功；取消、重试、任务尝试防护、旧任务覆盖竞态、待执行任务取消与租约超时/重排后的资料状态；重新 OCR 失败保留页面；页面 API；真实样本端到端；前端静态资源；资料限流与页面图/静态资源豁免。
- 迁移回归（临时数据目录）：`alembic upgrade head`、`downgrade base`、`upgrade head`、`current`（`initial_schema (head)`）、`alembic check`（无新升级操作）均通过。
- 启动烟雾测试 `test_startup.py` 通过（真实启动 API + Worker，轮询健康检查）。
- 真实浏览器验证（Chrome 无头，需完整权限启动）：
  - 通过界面选择文件完成上传（隐藏文件输入 + 可点击拖拽区），上传成功信息与列表刷新；进入资料详情后自动轮询至“已解析”。
  - 中文文本 PDF、扫描 PDF OCR（识别出“人工智能 OCR 123”，置信度约 93%）、DOCX、PPTX、XLSX、图片均经真实端到端解析。
  - 页列表缩略图、文本与页面图预览、页选择、任务进度、任务日志入口、页级重新 OCR；
  - 深色/浅色主题，1440px 布局和 500px 视口（`scrollWidth == innerWidth`，无横向溢出）；浏览器控制台无错误（修正 favicon 404 后）。
  - 截图见本报告末尾。

**独立审查与修复（2026-12-30）：**

- 独立审查：fresh reviewer，只读审查范围 `3d99fd0..a904a29`；结论 **With fixes**，Critical 0、Important 3、Minor 7；完整测试 154 passed。
- **I-1（已修复）**：任务在处理器外进入 cancelled/failed/pending 时资料状态未同步。修复：新增 `document_state.reconcile_document_task`，在 `cancel_task` 的 pending 取消路径和 `reclaim_expired_tasks` 的终态/重排路径同步资料；OCR 任务按页面恢复；新增关闭待执行任务、租约超时与重排回归测试。
- **I-2（已修复）**：失败的重新 OCR 会清空已有页面内容并把资料降级。修复：OCR 失败页保留原内容/状态/置信度，失败信息进入任务日志/结果；全部选中页失败时任务失败但资料按现有页面重算；新增回归测试。
- **I-3（已修复）**：PDF 渲染像素与页数无上限、长时间 OCR 无法中断。修复：PDF 页数/渲染尺寸上限、单次 OCR 子进程 120 秒超时、任务 30 分钟时间预算；新增页数/超大页面/超时回归测试。
- **I-4（复核中发现并修复）**：OCR 子进程在非 UTF-8 Windows 区域设置下可能输出 GBK，父进程按 UTF-8 解码失败。修复：子进程强制 `PYTHONIOENCODING=utf-8`/`PYTHONUTF8=1`，结果 JSON 使用 ASCII 转义，父进程捕获编码异常并转为明确错误；新增环境与解码回归测试。
- **已修复 Minor**：OCR CLI 全局命令竞态加锁（M-1）；图片/OCR 读取异常去除文件路径细节（M-3 部分）；超长原始文件名保留扩展名（M-4）；OCR 空 pages 与 API 保持同一拒绝契约（M-5）；文档注明“保存设置”延后（M-6）；主要审查回归测试补齐（M-7 部分）。
- **仍保留 Minor**：详情/列表轮询仍为 2 秒且无失败指数退避（两个详情页标签可能接近默认读限额，M-2）；部分解析器错误文本仍可能包含内部路径细节（M-3 其他入口）；Office 损坏容器、加密/损坏 PDF、损坏图片的 API/Worker 级自动化用例未全部补齐（M-7 其余）；Office ZIP 解压上限未实现。
- **复核结论**：reviewer 在 `264c97a` 上确认 I-1、I-2、I-3 已修复，UTF-8 复核问题（I-4）已解决；实际用非 UTF-8 子进程环境复测中文 OCR 成功；全量测试 163 passed。最终判定 **Ready to merge**，无剩余合并阻塞项。

**未解决问题：**

- 系统 Tesseract CLI 未在本机安装；默认 OCR 通过 `tesserocr` wheel 验证。外部 CLI 覆盖路径在代码和诊断中保留，但未在本机用系统 `tesseract.exe` 实测；部署时需确保语言包为 `chi_sim`/`eng`。
- 上传页的“归属题库”选择器待阶段三题库管理完成后接入；资料 API 已支持 `bank_id` 校验与保存。题目生成入口属于阶段三。
- 页面缩略图复用完整页面图（`loading=lazy`）；超大页数的资料会带来额外带宽/缩略图加载成本，后续可在需要时生成专用缩略图或进一步降低分页大小。
- Office 容器上传目前做魔数与大小校验，未额外限制 ZIP 解压后总大小/条目数；当前面向可信局域网，后续可补解压上限。 
- 详情页/列表页的 2 秒轮询没有失败指数退避；两个详情页标签同时打开时仍需注意默认读限额。OCR 单次调用在子进程中最多等待 120 秒，任务取消在当前 OCR 调用结束后生效。
- 部分解析错误文本（尤其是 Office/其他异常入口）仍可能包含内部路径；已对图片解析和 OCR 读图错误做用户化处理，后续可统一错误映射。
- 30 分钟任务预算在 Office 解析器中通过 `on_page` 检查，无法中断单个正在构造页面的解析调用；超时失败时不会保留本次内存中尚未持久化的页面。PDF 渲染与单次 OCR 超时限制已独立生效。
- 阶段一已记录的 Minor 项（任务日志字段名、`/system/info` 绝对路径、前端首屏未读取服务端 `app.theme_default`、部分文档/历史标记等）仍未在本阶段处理。
- 根目录的 `AGENT.md`、`1.zip`、`2.zip` 是本阶段开始前已存在的用户文件，保持未跟踪、未修改。

**风险提示：**

- 无账号局域网模型下，任何可访问客户端都可上传资料、触发/取消解析、修改设置；部署仍需依赖 CIDR 白名单、可信局域网和防火墙。资料页面图与静态资源已从 API 限流中豁免，以避免前端自身耗尽 120 次/分钟默认额度；JSON/写请求仍受限。
- OCR 语言数据由第三方 `docfgp-languages` wheel 提供（Apache-2.0 的 tessdata_fast）；如果需要更多语言或更高精度，需要另行安装 tessdata 并通过设置/环境提供。
- 文档解析在 Worker 中执行，长时间大文档解析仍依赖租约/心跳和任务取消；解析期间不要修改或删除原始上传文件。
- SQLite 单机架构与单 API 进程假设不变；多 Worker 时依赖任务 attempt 防护，避免旧结果覆盖。

**下一阶段计划（阶段三，等待本阶段验收后开始）：**

1. 安装/配置 OpenAI-compatible 服务商与模型，密钥加密、脱敏、连通性测试。
2. 知识提取与题目生成任务，接入资料与页码来源。
3. 生成审核、人工编辑、题库管理、题目版本与来源快照。
4. 真实模型与真实资料验收；更新阶段三报告并等待用户验收。

**阶段二截图：**

![资料管理（深色）](../screenshots/phase2-documents-dark.png)

![资料解析详情（深色）](../screenshots/phase2-detail-dark.png)

![资料解析详情（浅色）](../screenshots/phase2-detail-light.png)

![扫描 PDF OCR 详情（深色）](../screenshots/phase2-ocr-dark.png)

![资料管理（浅色）](../screenshots/phase2-documents-light.png)

移动端 500px 布局截图：

- [资料管理 500px](../screenshots/phase2-documents-mobile.png)
- [资料详情 500px](../screenshots/phase2-detail-mobile.png)
